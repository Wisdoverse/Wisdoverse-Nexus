"""Measure authenticated reads of completed room agent runs over loopback HTTP."""

import argparse
from contextlib import ExitStack, contextmanager
import hashlib
from http.client import HTTPConnection
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import random
import secrets
import signal
import subprocess
import sys
import tempfile
import threading
import time

from m2_gateway import ANSWER, ProviderFixture
from room_retry_benchmark import wait_ready
from smoke_support import loopback_port, token

OWNER = "room-source-benchmark-owner"
SOURCE_COUNT = 20
SOURCE_ORDER_SEED = 1


def rss_kib(gateway: subprocess.Popen) -> int:
    for line in Path(f"/proc/{gateway.pid}/smaps_rollup").read_text().splitlines():
        if line.startswith("Rss:"):
            return int(line.split()[1])
    raise RuntimeError(f"No RSS reading for gateway process {gateway.pid}")


@contextmanager
def start_gateway(binary: Path, provider_port: int, rate_limit: int):
    port = loopback_port()
    secret = secrets.token_urlsafe(48)
    bearer = token(secret, OWNER)
    env = {
        "JWT_SECRET": secret,
        "JWT_ISSUER": "nexis",
        "JWT_AUDIENCE": "nexis",
        "NEXIS_ENV": "development",
        "NEXIS_BIND_ADDR": f"127.0.0.1:{port}",
        "NEXIS_DEFAULT_PROVIDER": "mock",
        "NEXIS_ROOM_STORAGE": "memory",
        "NEXIS_HTTPS_REDIRECT_ENABLED": "false",
        "NEXIS_RATE_LIMIT_RPM": str(rate_limit),
        "NEXIS_AGENT_ENABLED": "true",
        "OPENAI_API_BASE": f"http://127.0.0.1:{provider_port}/v1",
        "OPENAI_DEFAULT_MODEL": "synthetic-fixture-v1",
        "OPENAI_API_KEY": "synthetic-provider-key",
        "RUST_LOG": "warn",
    }
    headers = {"Authorization": f"Bearer {bearer}", "Content-Type": "application/json"}
    with tempfile.TemporaryDirectory(prefix="nexus-room-source-http-") as directory:
        with tempfile.TemporaryFile() as logs:
            gateway = subprocess.Popen(
                [binary], cwd=directory, env=env, stdout=logs, stderr=subprocess.STDOUT
            )
            http = HTTPConnection("127.0.0.1", port, timeout=5)

            def request(method: str, path: str, status: int, body: dict | None = None):
                data = None if body is None else json.dumps(body).encode()
                started = time.perf_counter_ns()
                http.request(method, path, body=data, headers=headers)
                response = http.getresponse()
                payload = response.read()
                elapsed_ns = time.perf_counter_ns() - started
                if response.status != status:
                    raise RuntimeError(
                        f"{method} {path}: expected {status}, got {response.status}: {payload[:300]!r}"
                    )
                return json.loads(payload), elapsed_ns

            try:
                wait_ready(http, gateway)
                yield gateway, http, request
            except Exception:
                logs.seek(0)
                output = logs.read().decode(errors="replace")
                output = output.replace(secret, "[REDACTED]").replace(bearer, "[REDACTED]")
                print(f"{binary} gateway log:\n{output}", file=sys.stderr)
                raise
            finally:
                http.close()
                if gateway.poll() is None:
                    gateway.terminate()
                    try:
                        gateway.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        gateway.kill()
                        gateway.wait()


def seed_room(request, size: int):
    room_id = request("POST", "/v1/rooms", 201, {"name": "room-source-benchmark"})[0]["id"]
    ids = set()
    first, last = [], []
    for index in range(size):
        message_text = f"Synthetic room message {index:06d}"
        message, _ = request("POST", "/v1/messages", 201, {"roomId": room_id, "text": message_text})
        message_id = message["id"]
        if message_id in ids:
            raise RuntimeError(f"Write {index + 1} of {size} returned a duplicate message ID")
        ids.add(message_id)
        source = {"roomId": room_id, "messageId": message_id, "sender": OWNER, "text": message_text}
        if index < SOURCE_COUNT:
            first.append(source)
        if index >= size - SOURCE_COUNT:
            last.append(source)
    return room_id, {"last_20": last, "first_20": first}


def verify_run(run: dict, expected: dict) -> None:
    for key, value in expected.items():
        if run[key] != value:
            raise RuntimeError(
                f"Run {run['id']} returned {key}={run[key]!r}; expected {value!r}"
            )


def complete_run(request, room_id: str, label: str, sources: list[dict]):
    random.Random(SOURCE_ORDER_SEED).shuffle(sources)
    source_ids = [message["messageId"] for message in sources]
    prompt = f"Summarize synthetic benchmark sources for {label}."
    path = f"/v1/rooms/{room_id}/agent-runs"
    before = len(ProviderFixture.calls)
    accepted, _ = request(
        "POST",
        path,
        202,
        {
            "clientRunId": label,
            "prompt": prompt,
            "sourceMessageIds": source_ids,
            "deadlineMs": 5000,
        },
    )
    verify_run(accepted, {"sourceMessageIds": source_ids})
    path = f"{path}/{accepted['id']}"
    deadline = time.monotonic() + 6
    while True:
        run, _ = request("GET", path, 200)
        if run["status"] in {"completed", "failed", "cancelled"}:
            break
        if time.monotonic() >= deadline:
            raise RuntimeError(f"Agent run {accepted['id']} failed to complete")
        time.sleep(0.01)

    expected = {
        "id": accepted["id"],
        "sourceMessageIds": source_ids,
        "status": "completed",
        "answer": ANSWER,
    }
    verify_run(run, expected)
    calls = ProviderFixture.calls[before:]
    if calls != [{"task": prompt, "untrustedRoomMessages": sources}]:
        raise RuntimeError(
            f"{label} had {len(calls)} provider calls or sent different source content or order"
        )
    return path, expected


def measure(request, http: HTTPConnection, run, sample: dict, count: int) -> None:
    path, expected = run
    connection = http.sock
    for _ in range(count):
        sample["requests"] += 1
        try:
            observed, elapsed_ns = request("GET", path, 200)
            verify_run(observed, expected)
            if connection is None or http.sock is not connection:
                raise RuntimeError("The HTTP keep-alive connection changed")
        except Exception:
            sample["failures"] += 1
            raise
        sample["request_ns"].append(elapsed_ns)


def compare_size(args, server, binaries, rate_limit: int, size_report: dict) -> None:
    size = size_report["history_size"]
    calls_before_setup = len(ProviderFixture.calls)
    with ExitStack() as stack:
        setups = {}
        for role, binary in binaries.items():
            state = size_report["gateways"].setdefault(role, {})
            gateway, http, request = stack.enter_context(
                start_gateway(binary, server.server_port, rate_limit)
            )
            state["empty_rss_kib"] = rss_kib(gateway)
            started = time.perf_counter_ns()
            room_id, sources = seed_room(request, size)
            state["seed_ns"] = time.perf_counter_ns() - started
            state["seed_writes"] = size
            state["seeded_rss_kib"] = rss_kib(gateway)
            runs = {
                route: complete_run(request, room_id, f"{role}-{size}-{route}", selection)
                for route, selection in sources.items()
            }
            setups[role] = (http, request, runs)
            state["completed_runs"] = {route: expected for route, (_, expected) in runs.items()}

        calls_after_setup = len(ProviderFixture.calls)
        size_report["provider_calls_during_setup"] = calls_after_setup - calls_before_setup
        if size_report["provider_calls_during_setup"] != 2 * len(binaries):
            raise RuntimeError("The provider did not receive exactly one call per completed run")
        for pair in range(args.samples + 1):
            roles = list(binaries) if pair % 2 else list(reversed(binaries))
            for role in roles:
                http, request, runs = setups[role]
                routes = list(runs) if pair % 2 else list(reversed(runs))
                for route in routes:
                    count = args.requests if pair else args.warmup
                    sample = {"pair": pair, "gateway": role, "route": route,
                              "requests": 0, "failures": 0, "request_ns": []}
                    size_report["samples"].append(sample)
                    measure(request, http, runs[route], sample, count)
        size_report["provider_calls_during_reads"] = len(ProviderFixture.calls) - calls_after_setup
        if size_report["provider_calls_during_reads"] != 0:
            raise RuntimeError("Reading completed runs unexpectedly dispatched a provider call")


def main() -> None:
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Run with the M2 smoke dependencies and PYTHONPATH=sdk/python. "
        "Run on Linux for process RSS. Redirect standard output to a JSON file for the raw "
        "timings. Pair 0 is warmup.",
    )
    parser.add_argument("baseline", type=Path, help="path to a built nexis-gateway binary")
    parser.add_argument("candidate", type=Path, nargs="?", help="optional second gateway binary")
    parser.add_argument("--sizes", type=int, nargs="+", default=[256, 10_000, 100_000],
                        help="room history sizes (default 256 10000 100000)")
    parser.add_argument("--samples", type=int, default=5, help="measured pairs per room (default 5)")
    parser.add_argument("--requests", type=int, default=200, help="requests per sample (default 200)")
    parser.add_argument("--warmup", type=int, default=25, help="warmup requests per route (default 25)")
    args = parser.parse_args()
    if any(size < SOURCE_COUNT for size in args.sizes):
        parser.error(f"Room history sizes must be at least {SOURCE_COUNT}")
    if min(args.samples, args.requests, args.warmup) < 1:
        parser.error("Sample, request, and warmup counts must be positive")
    if not __debug__:
        parser.error("The provider fixture requires assertions")

    rate_limit = max(args.sizes) + 2 * (args.samples * args.requests + args.warmup) + 1000
    binaries = {"baseline": args.baseline.resolve(strict=True)}
    if args.candidate is not None:
        binaries["candidate"] = args.candidate.resolve(strict=True)
    evidence = {"schema_version": 1, "passed": False, "storage": "memory",
                "transport": "loopback HTTP/1.1 keep-alive", "concurrency": 1,
                "source_count": SOURCE_COUNT, "source_order_seed": SOURCE_ORDER_SEED,
                "rate_limit_rpm": rate_limit, "requests_per_sample": args.requests,
                "warmup_requests_per_route": args.warmup, "measured_pairs": args.samples,
                "rss_source": "Linux /proc/PID/smaps_rollup Rss", "binaries": {}, "sizes": []}
    try:
        for role, binary in binaries.items():
            with binary.open("rb") as binary_file:
                evidence["binaries"][role] = {
                    "path": str(binary),
                    "sha256": hashlib.file_digest(binary_file, "sha256").hexdigest(),
                }
        with ThreadingHTTPServer(("127.0.0.1", 0), ProviderFixture) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                for size in args.sizes:
                    report = {"history_size": size, "gateways": {}, "samples": []}
                    evidence["sizes"].append(report)
                    compare_size(args, server, binaries, rate_limit, report)
                    print(f"Verified reads at history size {size}", file=sys.stderr, flush=True)
            finally:
                server.shutdown()
                thread.join()
        evidence["passed"] = True
    except Exception as error:
        evidence["failure"] = f"{type(error).__name__}: {error}"
        parser.exit(1, f"{evidence['failure']}\n")
    finally:
        evidence["provider_calls"] = len(ProviderFixture.calls)
        print(json.dumps(evidence), flush=True)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda signum, _frame: sys.exit(128 + signum))
    main()
