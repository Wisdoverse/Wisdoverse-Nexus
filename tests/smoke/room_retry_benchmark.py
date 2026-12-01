"""Measure authenticated HTTP retries against an isolated single-tenant Gateway."""

import argparse
from http.client import HTTPConnection
import json
from pathlib import Path
import secrets
import signal
import subprocess
import sys
import tempfile
import time

from smoke_support import loopback_port, token


def wait_ready(http: HTTPConnection, gateway: subprocess.Popen) -> None:
    deadline = time.monotonic() + 30
    while gateway.poll() is None and time.monotonic() < deadline:
        try:
            http.request("GET", "/health")
            response = http.getresponse()
            if response.read() == b"OK" and response.status == 200:
                return
        except OSError:
            http.close()
        time.sleep(0.05)
    raise RuntimeError(f"Gateway failed readiness (exit status {gateway.poll()})")


def measure(http: HTTPConnection, secret: str, keys: int, retries: int) -> dict:
    headers = {"Authorization": f"Bearer {token(secret, 'retry-benchmark-owner')}",
               "Content-Type": "application/json"}

    def request(method: str, path: str, status: int, body: bytes | None = None):
        http.request(method, path, body=body, headers=headers)
        response = http.getresponse()
        payload = response.read()
        if response.status != status:
            raise RuntimeError(f"{method} {path}: expected {status}, got {response.status}: {payload[:300]!r}")
        return json.loads(payload)

    room_id = request("POST", "/v1/rooms", 201, b'{"name":"retry-benchmark"}')["id"]
    payloads = [json.dumps({"roomId": room_id, "text": "retry fixture",
                            "clientMessageId": f"key-{index:05}"}).encode()
                for index in range(keys)]
    ids = [request("POST", "/v1/messages", 201, payload)["id"] for payload in payloads]
    if len(set(ids)) != keys:
        raise RuntimeError("Prefill returned duplicate message IDs")

    connection = http.sock
    started = time.perf_counter_ns()
    for attempt in range(retries):
        index = attempt % keys
        reply = request("POST", "/v1/messages", 201, payloads[index])
        if reply["id"] != ids[index]:
            raise RuntimeError(f"Retry {attempt} returned a different message ID")
        if connection is None or http.sock is not connection:
            raise RuntimeError(f"HTTP keep-alive connection changed on retry {attempt}")
    elapsed_ns = time.perf_counter_ns() - started

    history = request("GET", f"/v1/rooms/{room_id}/messages", 200)
    if [message["id"] for message in history] != ids:
        raise RuntimeError(f"History differs from the {keys} prefilled messages (got {len(history)})")
    return {"elapsed_ns": elapsed_ns, "prefill_keys": keys, "retry_requests": retries,
            "history_count": len(history), "retry_fraction": 1.0, "storage": "memory",
            "transport": "loopback HTTP/1.1 keep-alive", "concurrency": 1}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gateway", type=Path, help="path to a built nexis-gateway binary")
    parser.add_argument("--keys", type=int, default=8_000, help="unique keys to prefill (default 8000)")
    parser.add_argument("--retries", type=int, default=8_000, help="measured replays (default 8000)")
    args = parser.parse_args()
    if not 1 <= args.keys <= 10_000 or args.retries < 1:
        parser.error("--keys must be between 1 and 10000 and --retries must be positive")

    binary = args.gateway.resolve(strict=True)
    secret = secrets.token_urlsafe(48)
    port = loopback_port()
    rate_limit = max(20_000, args.keys + args.retries + 10)
    env = {"JWT_SECRET": secret, "JWT_ISSUER": "nexis", "JWT_AUDIENCE": "nexis",
           "NEXIS_ENV": "development", "NEXIS_BIND_ADDR": f"127.0.0.1:{port}",
           "NEXIS_DEFAULT_PROVIDER": "mock", "NEXIS_ROOM_STORAGE": "memory",
           "NEXIS_HTTPS_REDIRECT_ENABLED": "false", "NEXIS_RATE_LIMIT_RPM": str(rate_limit),
           "RUST_LOG": "warn"}
    with tempfile.TemporaryDirectory(prefix="nexus-retry-http-") as directory:
        with tempfile.TemporaryFile() as logs:
            gateway = subprocess.Popen([binary], cwd=directory, env=env, stdout=logs,
                                       stderr=subprocess.STDOUT)
            http = HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                wait_ready(http, gateway)
                result = measure(http, secret, args.keys, args.retries)
            except Exception as error:
                logs.seek(0)
                parser.exit(1, f"{error}\n{logs.read().decode(errors='replace')}")
            finally:
                http.close()
                if gateway.poll() is None:
                    gateway.terminate()
                    try:
                        gateway.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        gateway.kill()
                        gateway.wait()
    print(json.dumps({**result, "gateway": str(binary), "rate_limit_rpm": rate_limit}))


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda signum, _frame: sys.exit(128 + signum))
    main()
