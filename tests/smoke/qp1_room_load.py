"""Measure the local single-writer room workload for RD-012."""
from __future__ import annotations

import argparse
from array import array
import asyncio
from collections import Counter
from contextlib import AsyncExitStack, suppress
from dataclasses import dataclass, field
from datetime import datetime, timezone
import hashlib
from importlib.metadata import version
import json
import math
import os
from pathlib import Path
import platform
import secrets
import ssl
import subprocess
import tempfile
import time

import httpx
import websockets

from m1_gateway import receive
from smoke_support import loopback_port, token

ROOT = Path(__file__).resolve().parents[2]
GATEWAY = ROOT / "target/release/nexis-gateway"
ARTIFACTS = ROOT / "artifacts/qp1"
ROOMS = 10
SUBSCRIBERS = 10
WRITE_RATE = 50
READ_RATE = 20
PAYLOAD_BYTES = 1024
DEADLINE = 2
DRAIN = 2
MAX_IN_FLIGHT = 160
HTTP_RPM = 6000


def percentiles(values):
    ordered = sorted(values)
    return {
        f"p{p}_ms": round(1000 * ordered[math.ceil(len(ordered) * p / 100) - 1], 3)
        if ordered else None
        for p in (50, 95, 99)
    }


def payload(index):
    return f"qp1:{index:08d}:".ljust(PAYLOAD_BYTES, "x")


def room_index(kind, index):
    return (index if kind == "write" else index // 2) % ROOMS


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, timeout=10).strip()


@dataclass
class HttpResults:
    planned: int
    late_launches: int = 0
    outcomes: Counter = field(default_factory=Counter)
    statuses: Counter = field(default_factory=Counter)
    delays: list = field(default_factory=list)
    latencies: list = field(default_factory=list)
    scheduled_latencies: list = field(default_factory=list)


def http_report(results):
    planned = sum(r.planned for r in results)
    outcomes = sum((r.outcomes for r in results), Counter())
    statuses = sum((r.statuses for r in results), Counter())
    delays = [value for r in results for value in r.delays]
    latencies = [value for r in results for value in r.latencies]
    scheduled = [value for r in results for value in r.scheduled_latencies]
    attempted = len(delays)
    good = len(latencies)
    scheduled_good = sum(value <= DEADLINE for value in scheduled)
    return {
        "planned": planned, "attempted": attempted, "not_attempted": planned - attempted,
        "launched_after_next_slot": sum(r.late_launches for r in results),
        "good_within_2s_of_attempt": good, "bad_attempted": attempted - good,
        "good_within_2s_of_schedule": scheduled_good,
        "attempted_success_fraction": good / attempted if attempted else None,
        "planned_success_fraction": scheduled_good / planned,
        "outcomes": dict(outcomes), "status_counts": dict(statuses),
        "launch_delay": percentiles(delays), "successful_http_latency": percentiles(latencies),
        "successful_schedule_to_response": percentiles(scheduled),
    }


@dataclass
class Subscriber:
    room: int
    member: int
    ws: object
    arrivals: array
    message_ids: list
    duplicates: int = 0
    invalid_frames: int = 0
    disconnected: bool = False


class Workload:
    def __init__(self, clients, make_client, ws_url, secret, warmup, duration,
                 write_rate=WRITE_RATE, read_rate=READ_RATE):
        self.clients = clients
        self.make_client = make_client
        self.ws_url = ws_url
        self.warmup = warmup
        self.duration = duration
        self.write_rate = write_rate
        self.read_rate = read_rate
        self.total = warmup + duration
        self.clock = asyncio.get_running_loop().time
        expires = int(time.time()) + self.total + 900
        self.members = [[f"qp1-{room}-{i}" for i in range(SUBSCRIBERS)] for room in range(ROOMS)]
        self.tokens = [[token(secret, name, exp=expires) for name in room] for room in self.members]
        self.rooms = [None] * ROOMS
        self.subscribers = []
        self.writes = self.total * self.write_rate
        self.sent_at = array("d", [0]) * self.writes
        self.ack_ids = [None] * self.writes
        self.ack_index_by_id = {}
        self.ack_ordinals = array("I", [0]) * self.writes
        self.room_ack_counts = [0] * ROOMS
        self.event_ids = {}
        self.phases = {
            label: {
                "write": HttpResults(seconds * self.write_rate),
                "room_list": HttpResults(seconds * self.read_rate // 2),
                "history": HttpResults(seconds * self.read_rate // 2),
            }
            for label, seconds in (("warmup", warmup), ("measurement", duration))
        }
        self.in_flight = set()
        self.start = 0.0

    @staticmethod
    def headers(credential):
        return {"Authorization": f"Bearer {credential}"}

    async def create_room(self, room):
        http = self.clients[-1 - room]
        headers = self.headers(self.tokens[room][0])
        created = await http.post("/v1/rooms", headers=headers, json={"name": f"qp1-room-{room}"})
        if created.status_code != 201:
            raise RuntimeError(f"Synthetic room setup returned {created.status_code}")
        room_id = created.json()["id"]
        self.rooms[room] = room_id
        for name in self.members[room][1:]:
            invite = await http.post(f"/v1/rooms/{room_id}/invite", headers=headers, json={"memberId": name})
            if invite.status_code != 200:
                raise RuntimeError(f"Synthetic member setup returned {invite.status_code}")

    async def subscribe(self, stack, room, member):
        ws = await stack.enter_async_context(websockets.connect(self.ws_url, proxy=None, close_timeout=1))
        await ws.send(json.dumps({"type": "auth", "token": self.tokens[room][member]}))
        if (await receive(ws, "auth_success"))["member_id"] != self.members[room][member]:
            raise RuntimeError("Wrong authenticated subscriber")
        await ws.send(json.dumps({"type": "join_room", "room_id": self.rooms[room]}))
        if (await receive(ws, "room_joined"))["room_id"] != self.rooms[room]:
            raise RuntimeError("Wrong room subscription")
        slots = self.writes // ROOMS
        self.subscribers.append(Subscriber(room, member, ws, array("d", [0]) * slots, [None] * slots))

    def message_index(self, room, room_id, sender, text, message_id):
        if not isinstance(text, str) or len(text) != PAYLOAD_BYTES:
            raise ValueError("Invalid message text")
        index = int(text[4:text.index(":", 4)])
        if not (
            0 <= index < self.writes and index % ROOMS == room and self.sent_at[index]
            and room_id == self.rooms[room] and sender == self.members[room][0]
            and text == payload(index) and isinstance(message_id, str) and message_id
        ):
            raise ValueError("Invalid workload message")
        return index

    async def observe(self, sub):
        with suppress(websockets.ConnectionClosed):
            async for raw in sub.ws:
                observed = self.clock()
                if observed > self.start + self.total + DEADLINE + DRAIN:
                    return
                try:
                    event = json.loads(raw)
                    kind = event["type"]
                    if kind != "new_message":
                        if kind in ("error", "auth_error", "auth_required"):
                            sub.invalid_frames += 1
                        continue
                    message_id = event["message_id"]
                    index = self.message_index(
                        sub.room, event["room_id"], event["sender_id"], event["content"], message_id
                    )
                except (KeyError, ValueError, TypeError, RecursionError):
                    sub.invalid_frames += 1
                    continue
                slot = index // ROOMS
                if sub.arrivals[slot]:
                    if index >= self.warmup * self.write_rate:
                        sub.duplicates += 1
                else:
                    sub.arrivals[slot] = observed
                    sub.message_ids[slot] = self.event_ids.setdefault(message_id, message_id)
        sub.disconnected = True

    def consistent_with_acks(self, index, message_id):
        known = self.ack_ids[index]
        return message_id == known if known is not None else message_id not in self.ack_index_by_id

    def valid_history(self, messages, room, required_acks):
        if not isinstance(messages, list) or len(messages) < required_acks:
            return False
        seen_ids = set()
        seen_indices = set()
        covered_acks = 0
        for message in messages:
            message_id = message["id"]
            index = self.message_index(
                room, message["roomId"], message["sender"], message["text"], message_id
            )
            if message_id in seen_ids or index in seen_indices or not self.consistent_with_acks(index, message_id):
                return False
            seen_ids.add(message_id)
            seen_indices.add(index)
            covered_acks += 0 < self.ack_ordinals[index] <= required_acks
        return covered_acks == required_acks

    async def request(self, kind, index, due, result):
        start = self.clock()
        if start >= due + DEADLINE:
            result.outcomes["expired_before_attempt"] += 1
            return
        result.delays.append(start - due)
        rate = self.write_rate if kind == "write" else self.read_rate
        result.late_launches += int(start >= due + 1 / rate)
        room = room_index(kind, index)
        headers = self.headers(self.tokens[room][0 if kind == "write" else (index // (2 * ROOMS)) % SUBSCRIBERS])
        room_id = self.rooms[room]
        # Capture the HTTP ACK boundary before the GET can yield.
        required_acks = self.room_ack_counts[room]
        status = None
        outcome = "success"
        interrupted = False
        deadline = asyncio.timeout_at(start + DEADLINE)
        http = self.clients.pop()
        try:
            async with deadline:
                if kind == "write":
                    self.sent_at[index] = start
                    text = payload(index)
                    response = await http.post("/v1/messages", headers=headers, json={"roomId": room_id, "text": text})
                else:
                    path = "/v1/rooms" if kind == "room_list" else f"/v1/rooms/{room_id}/messages"
                    response = await http.get(path, headers=headers)
            status = response.status_code
            if status != (201 if kind == "write" else 200):
                outcome = "unexpected_status"
            elif kind == "write":
                message = response.json()
                message_id = message["id"]
                valid = (
                    message["roomId"] == room_id and message["sender"] == self.members[room][0]
                    and message["text"] == text and isinstance(message_id, str) and bool(message_id)
                    and self.consistent_with_acks(index, message_id)
                )
                if not valid:
                    outcome = "invalid_write_ack"
                else:
                    self.ack_ids[index] = message_id
                    self.ack_index_by_id[message_id] = index
                    self.room_ack_counts[room] += 1
                    self.ack_ordinals[index] = self.room_ack_counts[room]
            elif kind == "room_list":
                listing = response.json()
                rooms, total = listing["rooms"], listing["total"]
                if not (
                    type(total) is int and total == 1 and isinstance(rooms, list) and len(rooms) == 1
                    and rooms[0]["id"] == room_id and rooms[0]["name"] == f"qp1-room-{room}"
                ):
                    outcome = "invalid_read_response"
            elif not self.valid_history(response.json(), room, required_acks):
                outcome = "invalid_read_response"
        except (TimeoutError, httpx.TimeoutException):
            interrupted = deadline.expired()
            outcome = "timeout"
        except asyncio.CancelledError:
            interrupted = True
            raise
        except httpx.TransportError:
            outcome = "transport_error"
        except (KeyError, TypeError, ValueError, RecursionError):
            outcome = "invalid_write_ack" if kind == "write" else "invalid_read_response"
        finally:
            try:
                if interrupted:
                    await http.aclose()
            finally:
                self.clients.append(self.make_client() if interrupted else http)
        complete = self.clock()
        if status is not None:
            result.statuses[status] += 1
        if outcome == "success" and complete - start > DEADLINE:
            outcome = "timeout"
        result.outcomes[outcome] += 1
        if outcome == "success":
            result.latencies.append(complete - start)
            result.scheduled_latencies.append(complete - due)

    async def schedule(self, stream, rate, requests):
        for index in range(self.total * rate):
            due = self.start + index / rate
            delay = due - self.clock()
            if delay > 0:
                await asyncio.sleep(delay)
            kind = "write" if stream == "write" else ("history" if index % 2 else "room_list")
            phase = "warmup" if index < self.warmup * rate else "measurement"
            result = self.phases[phase][kind]
            if self.clock() >= due + DEADLINE:
                result.outcomes["expired_before_attempt"] += 1
            elif len(self.in_flight) >= MAX_IN_FLIGHT:
                result.outcomes["in_flight_limit"] += 1
            else:
                task = requests.create_task(self.request(kind, index, due, result))
                self.in_flight.add(task)
                task.add_done_callback(self.in_flight.discard)

    def deliveries(self):
        totals = Counter()
        latency = []
        by_subscriber = {}
        for sub in sorted(self.subscribers, key=lambda value: (value.room, value.member)):
            outcomes = Counter()
            for i in range(self.warmup * self.write_rate + sub.room, self.writes, ROOMS):
                arrival = sub.arrivals[i // ROOMS]
                if not self.sent_at[i]:
                    outcomes["write_not_attempted"] += 1
                    continue
                ack = self.ack_ids[i]
                outcomes["confirmed_write" if ack else "unconfirmed_write"] += 1
                if arrival and not self.consistent_with_acks(i, sub.message_ids[i // ROOMS]):
                    outcomes["ack_id_mismatch"] += 1
                    continue
                if not arrival:
                    outcomes["missing_confirmed_write" if ack else "missing_unconfirmed_write"] += 1
                    continue
                if not ack:
                    outcomes["received_without_http_ack"] += 1
                latency.append(arrival - self.sent_at[i])
                if arrival <= self.start + i / self.write_rate + DEADLINE:
                    outcomes["received_by_schedule_deadline"] += 1
                else:
                    outcomes["received_after_schedule_deadline"] += 1
            outcomes["duplicate_frames"] = sub.duplicates
            outcomes["invalid_frames_including_warmup"] = sub.invalid_frames
            outcomes["disconnected"] = int(sub.disconnected)
            totals.update(outcomes)
            by_subscriber[f"{sub.room}/{sub.member}"] = {
                "planned_deliveries": self.duration * self.write_rate // ROOMS,
                **outcomes,
            }
        return {
            "planned_deliveries": self.duration * self.write_rate * SUBSCRIBERS,
            "arrival_samples": len(latency), "send_to_recipient": percentiles(latency),
            "totals": dict(totals), "subscribers": by_subscriber,
        }

    async def exercise(self, process):
        async with AsyncExitStack() as stack:
            async with asyncio.TaskGroup() as setup:
                for room in range(ROOMS):
                    setup.create_task(self.create_room(room))
            async with asyncio.TaskGroup() as setup:
                for room in range(ROOMS):
                    for member in range(SUBSCRIBERS):
                        setup.create_task(self.subscribe(stack, room, member))
            self.start = self.clock() + 0.1
            async with asyncio.TaskGroup() as observation:
                observers = [observation.create_task(self.observe(sub)) for sub in self.subscribers]
                try:
                    async with asyncio.TaskGroup() as requests:
                        requests.create_task(self.schedule("write", self.write_rate, requests))
                        requests.create_task(self.schedule("read", self.read_rate, requests))
                        resources = requests.create_task(self.resources(process))
                    await asyncio.sleep(max(0, self.start + self.total + DEADLINE + DRAIN - self.clock()))
                finally:
                    for observer in observers:
                        observer.cancel()
        results = self.phases["measurement"]
        return {
            "warmup_http": http_report(list(self.phases["warmup"].values())),
            "http": {"total": http_report(list(results.values())),
                     **{kind: http_report([result]) for kind, result in results.items()}},
            "websocket": self.deliveries(), "gateway_resources": resources.result(),
        }

    async def resources(self, process):
        measure_start = self.start + self.warmup
        proc = Path(f"/proc/{process.pid}")
        ticks = os.sysconf("SC_CLK_TCK")
        samples = []
        for second in range(self.duration + 1):
            due = measure_start + second
            await asyncio.sleep(max(0, due - self.clock()))
            stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
            status = dict(line.split(":", 1) for line in (proc / "status").read_text().splitlines())
            samples.append({"planned_offset_s": second, "offset_s": round(self.clock() - measure_start, 4),
                            "cpu_seconds": (int(stat[11]) + int(stat[12])) / ticks,
                            "rss_kib": int(status["VmRSS"].split()[0]),
                            "lifetime_peak_rss_kib": int(status["VmHWM"].split()[0])})
        elapsed = samples[-1]["offset_s"] - samples[0]["offset_s"]
        return {
            "sampled_rss_peak_kib": max(item["rss_kib"] for item in samples),
            "lifetime_peak_rss_kib_at_measurement_end": samples[-1]["lifetime_peak_rss_kib"],
            "mean_cpu_cores": (samples[-1]["cpu_seconds"] - samples[0]["cpu_seconds"]) / elapsed if elapsed else None,
            "samples": samples,
        }


async def ready(http, process, port):
    # Check that the isolated process owns the listener before sending any traffic.
    address = f"0100007F:{port:04X}"
    proc = Path(f"/proc/{process.pid}")
    async with asyncio.timeout(30):
        while process.poll() is None:
            with suppress(FileNotFoundError, ProcessLookupError, httpx.TransportError):
                sockets = set()
                for fd in (proc / "fd").iterdir():
                    with suppress(FileNotFoundError):
                        sockets.add(os.readlink(fd))
                for entry in (proc / "net/tcp").read_text().splitlines()[1:]:
                    row = entry.split()
                    if row[1] == address and row[3] == "0A" and f"socket:[{row[9]}]" in sockets:
                        if (await http.get("/ready")).status_code == 200 and process.poll() is None:
                            return
            await asyncio.sleep(0.1)
    raise RuntimeError("Local gateway exited before readiness")


async def run(warmup, duration, write_rate, read_rate):
    port = loopback_port()
    base = f"127.0.0.1:{port}"
    secret = secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix="nexis-qp1-") as temporary:
        env = {
            "HOME": temporary, "NEXIS_BIND_ADDR": base, "NEXIS_ENV": "development",
            "NEXIS_ROOM_STORAGE": "memory", "NEXIS_HTTPS_REDIRECT_ENABLED": "false",
            "NEXIS_DEFAULT_PROVIDER": "mock", "NEXIS_AGENT_ENABLED": "false",
            "NEXIS_RATE_LIMIT_RPM": str(HTTP_RPM), "RUST_LOG": "warn",
            "JWT_SECRET": secret, "JWT_ISSUER": "nexis", "JWT_AUDIENCE": "nexis",
        }
        with (ARTIFACTS / "gateway.log").open("w") as log:
            process = subprocess.Popen([GATEWAY], env=env, cwd=temporary, stdout=log, stderr=subprocess.STDOUT)
            try:
                limits = httpx.Limits(max_connections=1, max_keepalive_connections=1)
                context = ssl.create_default_context()

                def make_client():
                    return httpx.AsyncClient(base_url=f"http://{base}", trust_env=False, verify=context,
                                             timeout=DEADLINE, limits=limits)

                clients = []
                try:
                    for _ in range(MAX_IN_FLIGHT):
                        clients.append(make_client())
                    await ready(clients[-1], process, port)
                    workload = Workload(clients, make_client, f"ws://{base}/ws", secret,
                                        warmup, duration, write_rate, read_rate)
                    return await workload.exercise(process)
                finally:
                    async with AsyncExitStack() as stack:
                        for http in clients:
                            stack.push_async_callback(http.aclose)
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true", help="Run the same topology at 10 writes and 4 reads per second for 2+5 seconds")
    parser.add_argument("--gateway-revision", required=True, help="Git revision used to build the local release binary")
    args = parser.parse_args()
    warmup, duration, write_rate, read_rate = (2, 5, 10, 4) if args.smoke else (300, 1800, WRITE_RATE, READ_RATE)
    source = git("rev-parse", "HEAD").decode()
    gateway_revision = git("rev-parse", "--verify", "--end-of-options", f"{args.gateway_revision}^{{commit}}").decode()
    report = {
        "schema_version": 3, "work_item": "RD-012",
        "profile": "QP-1 smoke" if args.smoke else "QP-1 local memory measurement",
        "qualification": "not_established", "started_at": datetime.now(timezone.utc).isoformat(),
        "runner_revision": source,
        "runner_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "tracked_change_sha256": hashlib.sha256(git("diff", "HEAD", "--binary")).hexdigest(),
        "gateway_build_revision_declared": gateway_revision,
        "host": {"machine": platform.machine(), "kernel": platform.release(), "visible_cpus": len(os.sched_getaffinity(0))},
        "clients": {"python": platform.python_version(), "httpx": version("httpx"),
                    "httpcore": version("httpcore"), "websockets": version("websockets")},
        "configuration": {"storage": "memory", "gateway_processes": 1, "rooms": ROOMS,
                          "subscribers_per_room": SUBSCRIBERS, "payload_utf8_bytes": PAYLOAD_BYTES,
                          "writes_per_s": write_rate, "reads_per_s": read_rate, "warmup_s": warmup,
                          "measurement_s": duration, "deadline_s": DEADLINE, "additional_drain_s": DRAIN,
                          "http_rate_limit_rpm": HTTP_RPM, "max_in_flight_http": MAX_IN_FLIGHT,
                          "http_client_pool": {"clients": MAX_IN_FLIGHT, "max_connections_per_client": 1,
                                               "reuse": "lifo", "replace_on_cancellation": True}},
    }
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    try:
        with GATEWAY.open("rb") as binary:
            report["gateway_binary_sha256"] = hashlib.file_digest(binary, "sha256").hexdigest()
        report.update(asyncio.run(run(warmup, duration, write_rate, read_rate)))
        report["status"] = "measured"
        if args.smoke and (
            not report["websocket"]["arrival_samples"]
            or any(not report["http"][kind]["good_within_2s_of_attempt"] for kind in ("write", "room_list", "history"))
        ):
            report["status"] = "incomplete"
            raise RuntimeError("Smoke did not observe a successful write, each read route, and a delivery")
    except (Exception, KeyboardInterrupt) as error:
        report["status"] = "incomplete"
        report["error_type"] = type(error).__name__
        raise
    finally:
        (ARTIFACTS / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print("See artifacts/qp1/report.json for the local measurement and its limits.")


if __name__ == "__main__":
    main()
