"""Check durable agent runs with an actual gateway, PostgreSQL and a loopback SSE fixture."""
from __future__ import annotations

import asyncio
from collections import Counter
from contextlib import AsyncExitStack, suppress
from dataclasses import dataclass, field
from datetime import datetime
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import subprocess
import tempfile
import threading
import time
import traceback

import httpx
from nexis import CreateRoomData, NexisClient

from m1_gateway import ROOT, token
from m3_gateway import docker_diagnostic, elapsed, mark, now, request, source_identity
from smoke_support import loopback_port

REPORT = ROOT / "artifacts/m3-agent/report.json"
PARTIAL = "Synthetic first fragment"
FINAL = " and final fragment"
USAGE = {"prompt_tokens": 21, "completion_tokens": 7}
TERMINAL = {"completed", "failed", "cancelled"}
RATE_LIMIT = 2_000
PG_IMAGE = "postgres:16-alpine"
COUNTS_SQL = """
SELECT json_build_object(
    'rooms', (SELECT count(*) FROM rooms),
    'runs', (SELECT count(*) FROM agent_runs),
    'sources', (SELECT count(*) FROM agent_run_sources),
    'active', (SELECT count(*) FROM agent_runs WHERE finished_at IS NULL),
    'schema_version', (SELECT COALESCE(max(version), 0) FROM _sqlx_migrations WHERE success)
)
"""


class SmokeError(RuntimeError):
    """An error with safe diagnostic text."""


def digest(path: Path) -> str:
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


class Database:
    def __init__(self):
        self.port = loopback_port()
        self.password = secrets.token_hex(32)
        self.container = None

    @property
    def url(self):
        return f"postgres://nexis:{self.password}@127.0.0.1:{self.port}/nexis"

    @staticmethod
    def docker(*args, data=None, env=None):
        result = subprocess.run(["docker", *args], input=data, env=env, cwd=ROOT,
                                capture_output=True, timeout=120)
        if result.returncode:
            raise SmokeError(f"Docker {args[0]} exited {result.returncode}. {docker_diagnostic(result.stderr)}")
        return result.stdout

    def create(self):
        env = {**os.environ, "POSTGRES_PASSWORD": self.password}
        identifier = self.docker(
            "create", "--network", "bridge", "--name", f"nexis-agent-smoke-{secrets.token_hex(8)}",
            "--publish", f"127.0.0.1:{self.port}:5432", "--env", "POSTGRES_DB=nexis",
            "--env", "POSTGRES_USER=nexis", "--env", "POSTGRES_PASSWORD", PG_IMAGE, env=env,
        ).decode().strip()
        assert len(identifier) == 64 and all(c in "0123456789abcdef" for c in identifier)
        self.container = identifier
        self.start()

    def start(self):
        self.docker("start", self.container)
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            try:
                self.execute("pg_isready", "-h", "127.0.0.1", "-U", "nexis", "-d", "nexis")
                return
            except SmokeError:
                time.sleep(.25)
        raise SmokeError("PostgreSQL did not become ready")

    def execute(self, *args, data=None):
        return self.docker("exec", "-i", self.container, *args, data=data)

    def sql(self, statement):
        return self.execute("psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "nexis", "-d", "nexis",
                            "-c", statement).decode().strip()

    def counts(self):
        return json.loads(self.sql(COUNTS_SQL))

    def dump(self):
        archive = self.execute("pg_dump", "-Fc", "--no-owner", "--no-privileges", "-U", "nexis", "-d", "nexis")
        assert archive.startswith(b"PGDMP")
        return archive

    def load_archive(self, archive):
        self.create()
        assert self.sql("SELECT count(*) FROM pg_tables WHERE schemaname = 'public'") == "0"
        self.execute("pg_restore", "--no-owner", "--no-privileges", "--exit-on-error",
                     "--single-transaction", "-U", "nexis", "-d", "nexis", data=archive)

    def remove(self):
        if self.container:
            self.docker("rm", "--force", "--volumes", self.container)
            self.container = None


@dataclass
class Stream:
    label: str
    release: threading.Event = field(default_factory=threading.Event)
    done: threading.Event = field(default_factory=threading.Event)


class ModelHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def frame(self, value):
        self.wfile.write(f"data: {json.dumps(value)}\n\n".encode())
        self.wfile.flush()

    def do_POST(self):
        model = self.server
        stream = None
        self.close_connection = True
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if self.path != "/v1/chat/completions" or not 0 < length <= 65_536:
                raise ValueError
            payload = json.loads(self.rfile.read(length))
            if (
                self.headers.get("Authorization") != f"Bearer {model.key}"
                or payload["model"] != "durable-smoke"
                or payload["stream"] is not True
                or payload["stream_options"]["include_usage"] is not True
            ):
                raise ValueError
            task = json.loads(payload["messages"][1]["content"])["task"]
            with model.lock:
                stream = model.streams[task]
                model.calls[stream.label] += 1
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Connection", "close")
            self.end_headers()
            self.frame({"choices": [{"delta": {"content": PARTIAL}}]})
            if not stream.release.wait(55):
                with model.lock:
                    model.errors += 1
                return
            self.frame({"choices": [{"delta": {"content": FINAL}}]})
            self.frame({"choices": [], "usage": USAGE})
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            # A cancellation or a killed gateway can close the SSE response mid-frame.
            return
        except (ValueError, KeyError, TypeError, IndexError):
            with model.lock:
                model.errors += 1
            self.send_error(400)
        finally:
            if stream:
                stream.done.set()


class Model(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), ModelHandler)
        self.key = secrets.token_hex(32)
        self.lock = threading.Lock()
        self.calls = Counter()
        self.streams = {}
        self.errors = 0
        self.thread = threading.Thread(target=self.serve_forever, daemon=True)
        self.thread.start()

    def handle_error(self, *_):
        with self.lock:
            self.errors += 1

    def prepare(self, label, hold):
        prompt = f"Synthetic {secrets.token_hex(16)}"
        stream = Stream(label)
        if not hold:
            stream.release.set()
        with self.lock:
            self.streams[prompt] = stream
        return prompt, stream

    def counts(self):
        with self.lock:
            return dict(self.calls)

    def close(self):
        with self.lock:
            streams = list(self.streams.values())
        for stream in streams:
            stream.release.set()
        self.shutdown()
        self.server_close()
        self.thread.join(5)
        assert not self.thread.is_alive(), "Provider fixture did not stop"
        for stream in streams:
            if stream.label in self.counts():
                assert stream.done.wait(5), "Provider handler did not stop"


class Gateway:
    def __init__(self, binary, cwd, secret, model, database):
        self.binary = binary
        self.cwd = cwd
        self.port = loopback_port()
        self.process = None
        self.env = {
            name: value for name, value in os.environ.items()
            if not name.startswith(("NEXIS_", "JWT_", "OPENAI_", "OTEL_")) and name != "RUST_LOG"
        }
        self.env.update(
            JWT_SECRET=secret, NEXIS_ENV="production", NEXIS_ROOM_STORAGE="postgres",
            NEXIS_DATABASE_URL=database.url, NEXIS_AGENT_ENABLED="true",
            OPENAI_API_BASE=f"http://127.0.0.1:{model.server_port}/v1",
            OPENAI_DEFAULT_MODEL="durable-smoke", OPENAI_API_KEY=model.key,
            NEXIS_RATE_LIMIT_RPM=str(RATE_LIMIT), RUST_LOG="warn",
        )

    @property
    def base(self):
        return f"http://127.0.0.1:{self.port}"

    def spawn(self, listen_port):
        return subprocess.Popen(
            [str(self.binary)], cwd=self.cwd,
            env={**self.env, "NEXIS_BIND_ADDR": f"127.0.0.1:{listen_port}"},
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )

    async def ready(self):
        assert self.process is not None
        async with httpx.AsyncClient(base_url=self.base, trust_env=False) as http:
            async with asyncio.timeout(45):
                while True:
                    if self.process.poll() is not None:
                        raise SmokeError(f"Gateway exited {self.process.returncode} before readiness")
                    with suppress(httpx.TransportError):
                        if (await http.get("/ready", timeout=3)).status_code == 200:
                            return
                    await asyncio.sleep(.25)

    async def start(self):
        self.process = self.spawn(self.port)
        await self.ready()

    def kill(self):
        assert self.process.poll() is None, "Gateway must be running before SIGKILL"
        self.process.kill()
        exit_code = self.process.wait(10)
        self.process = None
        assert exit_code == -signal.SIGKILL
        return exit_code

    def stop(self):
        if self.process is None:
            return
        process, self.process = self.process, None
        if process.poll() is None:
            process.terminate()
        try:
            exit_code = process.wait(10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(10)
            raise SmokeError("Gateway required forced cleanup") from None
        assert exit_code == 0, "Gateway shutdown was unsuccessful"


@dataclass
class Invocation:
    label: str
    actor: str
    room: str
    command: dict
    stream: Stream
    identifier: str = ""

    @property
    def path(self):
        return f"/v1/rooms/{self.room}/agent-runs"

    @property
    def run_path(self):
        return f"{self.path}/{self.identifier}"


class Fixture:
    def __init__(self, secret, model):
        self.model = model
        self.tokens = {actor: token(secret, f"m3-agent-{actor}") for actor in
                       ("owner", "peer", "outsider", "revoked", "author")}
        self.retained = []
        self.erased = []

    async def connect(self, stack, base):
        self.http = await stack.enter_async_context(httpx.AsyncClient(base_url=base, trust_env=False, timeout=15))
        self.clients = {}
        for actor, credential in self.tokens.items():
            client = await stack.enter_async_context(NexisClient(base, timeout=15))
            assert (await client.authenticate(credential)).member_id == f"m3-agent-{actor}"
            self.clients[actor] = client

    async def call(self, method, path, actor="owner", *, status=200, body=None):
        return await request(self.http, method, path, self.tokens[actor], status=status, body=body)

    def case(self, label, actor, room, source, *, hold=False):
        prompt, stream = self.model.prepare(label, hold)
        command = {"clientRunId": f"key-{label}", "prompt": prompt, "sourceMessageIds": [source],
                   "tool": "room_history", "maxOutputTokens": 128, "deadlineMs": 60_000}
        return Invocation(label, actor, room, command, stream)

    async def invoke(self, case):
        accepted = (await self.call("POST", case.path, case.actor, status=202, body=case.command)).json()
        if case.identifier:
            assert accepted["id"] == case.identifier, "Same key changed the run identity"
        else:
            case.identifier = accepted["id"]
            assert accepted["status"] == "queued"
            assert accepted["sourceMessageIds"] == case.command["sourceMessageIds"]
        return accepted

    async def conflict(self, case):
        conflict = await self.call("POST", case.path, case.actor, status=409,
                                   body={**case.command, "prompt": "Different synthetic request"})
        assert conflict.json()["code"] == "AGENT_RETRY_CONFLICT"

    async def read(self, case, actor=None):
        return await self.clients[actor or case.actor].get_agent_run(case.room, case.identifier)

    async def partial(self, case):
        async with asyncio.timeout(15):
            while True:
                run = await self.read(case)
                assert run["status"] not in TERMINAL, "Held stream became terminal"
                if run["status"] == "running" and run["answer"] == PARTIAL:
                    assert run["events"][-1]["kind"] == "delta"
                    return run
                await asyncio.sleep(.15)

    async def release(self, case):
        case.stream.release.set()
        assert await asyncio.to_thread(case.stream.done.wait, 10), "Provider did not attempt final frames"

    async def complete(self, case, *, retain=True):
        await self.invoke(case)
        client = self.clients[case.actor]
        events = [event async for event in client.observe_agent_run(case.room, case.identifier, timeout=15)]
        run = await self.read(case)
        assert run["status"] == "completed" and run["errorCode"] is None
        assert run["answer"] == PARTIAL + FINAL
        assert run["usage"]["inputTokens"] == USAGE["prompt_tokens"]
        assert run["usage"]["outputTokens"] == USAGE["completion_tokens"]
        assert run["events"] == events
        if retain:
            self.retained.append((case, run))
        return run

    async def terminal_cursor(self, case, run):
        events = run["events"]
        assert [e["sequence"] for e in events] == list(range(1, len(events) + 1))
        assert [e["kind"] for e in events if e["kind"] in TERMINAL] == [run["status"]]
        assert events[-1]["kind"] == run["status"] and run["finishedAt"] is not None
        client = self.clients[case.actor]
        last = events[-1]["sequence"]
        assert (await client.get_agent_events(case.room, case.identifier, after=last - 1))["events"] == events[-1:]
        assert (await client.get_agent_events(case.room, case.identifier, after=last))["events"] == []
        return last

    async def seed(self, database, gateway, report):
        owner = self.clients["owner"]
        room = (await owner.create_room(CreateRoomData("Synthetic durable assistant room"))).id
        for actor in ("peer", "revoked", "author"):
            await owner.invite_member(room, f"m3-agent-{actor}")
        source = (await owner.send_message(room, "Synthetic owner context", client_message_id="owner-source")).id
        self.room, self.source = room, source
        assert (await owner.agent_capabilities(room))["enabled"]
        await self.complete(self.case("owner-completed", "owner", room, source))
        await self.complete(self.case("peer-completed", "peer", room, source))
        cancelled = self.case("cancelled", "owner", room, source, hold=True)
        await self.invoke(cancelled)
        partial = await self.partial(cancelled)
        terminal = await owner.cancel_agent_run(room, cancelled.identifier)
        assert terminal["status"] == "cancelled"
        assert terminal["answer"] == partial["answer"] and terminal["usage"] == partial["usage"]
        assert terminal["events"][:-1] == partial["events"]
        await self.release(cancelled)
        assert await self.read(cancelled, "peer") == terminal
        self.retained.append((cancelled, terminal))

        held = self.case("interrupted", "owner", room, source, hold=True)
        await self.invoke(held)
        before = await self.partial(held)
        assert (await self.invoke(held))["status"] == "running"
        await self.conflict(held)
        capacity = self.case("capacity-reclaimed", "owner", room, source)
        rejected = await self.call("POST", capacity.path, status=503, body=capacity.command)
        assert rejected.json()["code"] == "AGENT_CAPACITY_EXCEEDED"
        assert self.model.counts() == {label: 1 for label in ("owner-completed", "peer-completed",
                                                             "cancelled", "interrupted")}
        active = database.counts()
        assert active["active"] == 1 and active["runs"] == 4
        contender = gateway.spawn(loopback_port())
        try:
            exit_code = await asyncio.to_thread(contender.wait, 15)
            assert exit_code > 0, "A second gateway started against the same agent store"
            assert await self.read(held) == before
        finally:
            if contender.poll() is None:
                contender.kill()
                contender.wait(10)
        mark(report, "Second gateway failed to acquire the active PostgreSQL owner", contender_exit_code=exit_code)

        start = time.monotonic()
        killed = gateway.kill()
        await self.release(held)
        await gateway.start()
        run = await self.read(held)
        assert run["status"] == "failed" and run["errorCode"] == "AGENT_INTERRUPTED"
        assert run["answer"] == before["answer"] and run["usage"] == before["usage"]
        assert run["events"][:-1] == before["events"]
        last = await self.terminal_cursor(held, run)
        self.retained.append((held, run))
        await self.verify_retained()
        await self.conflict(held)
        mark(report, "SIGKILL retained prior terminals and interrupted the active run once",
             gateway_exit_code=killed, crash_to_verified_seconds=elapsed(start), terminal_cursor=last,
             retained_runs=len(self.retained), provider_calls=self.model.counts())
        await self.complete(capacity)
        mark(report, "Recovered capacity accepted the previously rejected invocation once")

    async def outage(self, database, gateway, report):
        retained, snapshot = self.retained[0]
        probe = self.case("outage-denied", "owner", self.room, self.source)
        calls = self.model.counts()
        start = time.monotonic()
        database.docker("stop", "--time", "5", database.container)
        assert (await request(self.http, "GET", "/health")).text == "OK"
        await request(self.http, "GET", "/ready", status=503)
        failures = await asyncio.gather(
            self.call("GET", retained.run_path, status=503),
            self.call("GET", f"{retained.run_path}/events", status=503),
            self.call("POST", probe.path, status=503, body=probe.command),
            self.call("GET", "/v1/members/me/export", status=503),
        )
        assert all(r.json()["code"] == "AGENT_STORAGE_UNAVAILABLE" for r in failures[:3])
        assert (await request(self.http, "GET", "/health")).text == "OK"
        outage_seconds = elapsed(start)
        start = time.monotonic()
        database.start()
        await gateway.ready()
        assert await self.read(retained) == snapshot and self.model.counts() == calls
        mark(report, "Storage outage failed agent reads, events, invocation and export closed",
             outage_seconds=outage_seconds, recovery_seconds=elapsed(start),
             readiness=503, liveness=200, agent_requests=503, privacy_export=503)

    async def privacy(self, database, receipt_path, report):
        revoked = self.case("revoked", "revoked", self.room, self.source, hold=True)
        await self.invoke(revoked)
        await self.partial(revoked)
        own = await self.clients["revoked"].export_data()
        assert [item["id"] for item in own["agent_runs"]] == [revoked.identifier]
        await self.erase_subject("revoked", 1)
        await self.release(revoked)
        await self.call("GET", revoked.run_path, "revoked", status=403)
        await self.call("POST", revoked.path, "revoked", status=403, body=revoked.command)
        self.erased.append((revoked, 404))

        self.author_message = await self.clients["author"].send_message(
            self.room, "Synthetic erasure context", client_message_id="author-source",
        )
        self.derived = self.case("erased-derived-result", "owner", self.room, self.author_message.id)
        self.derived_result = await self.complete(self.derived, retain=False)
        older_archive = database.dump()
        archive_completed_at = now()

        active = self.case("erased-active-source", "owner", self.room, self.author_message.id, hold=True)
        await self.invoke(active)
        await self.partial(active)
        deletion = await self.erase_subject("author", 2)
        assert deletion["deleted_items"] == {"messages": 1, "rooms_created": 0, "agent_runs": 2}
        assert datetime.fromisoformat(archive_completed_at) < datetime.fromisoformat(deletion["deleted_at"])
        receipt_path.write_text(
            json.dumps({"subject": "m3-agent-author", "confirmation": deletion}), encoding="utf-8",
        )
        await self.release(active)
        self.erased.extend(((self.derived, 404), (active, 404)))

        room = (await self.clients["owner"].create_room(CreateRoomData("Disposable synthetic room"))).id
        source = (await self.clients["owner"].send_message(room, "Synthetic room deletion context")).id
        removed = self.case("erased-room", "owner", room, source, hold=True)
        await self.invoke(removed)
        await self.partial(removed)
        await self.call("GET", removed.run_path, "peer", status=403)
        await self.clients["owner"].delete_room(room)
        await self.release(removed)
        self.erased.append((removed, 404))

        await self.verify_rights()
        mark(report, "Erasure and room deletion removed results and fenced late provider frames",
             erased_runs=len(self.erased))
        return older_archive

    async def erase_subject(self, actor, count):
        deletion = await self.clients[actor].delete_data()
        assert deletion["status"] == "deleted"
        assert deletion["deleted_items"]["agent_runs"] == count
        return deletion

    async def verify_rights(self):
        for actor, client in self.clients.items():
            expected = {case.identifier: run for case, run in self.retained if case.actor == actor}
            rows = (await client.export_data())["agent_runs"]
            assert {row["id"] for row in rows} == expected.keys() and len(rows) == len(expected)
            for row in rows:
                run = expected[row["id"]]
                assert row["room_id"] == run["roomId"] and row["answer"] == run["answer"]
                assert row["status"] == run["status"] and row["error_code"] == run["errorCode"]
                assert row["source_message_ids"] == run["sourceMessageIds"]
                assert row["usage"] == run["usage"]
                assert row["created_at"] == run["createdAt"] and row["finished_at"] == run["finishedAt"]
        for case, status in self.erased:
            await self.call("GET", case.run_path, status=status)
            await self.call("GET", f"{case.run_path}/events", status=status)
        retained, _ = self.retained[0]
        await self.call("GET", retained.run_path, "outsider", status=403)
        await self.call("GET", f"{retained.run_path}/events", "revoked", status=403)
        assert {room.id for room in await self.clients["owner"].list_rooms()} == {self.room}

    def erased_replays(self, database):
        # The fixture keys contain only known text and remain outside evidence.
        digests = ", ".join(
            f"'{hashlib.sha256(case.command['clientRunId'].encode()).hexdigest()}'"
            for case, _ in self.erased
        )
        return int(database.sql(
            f"SELECT count(*) FROM agent_runs WHERE encode(replay_digest, 'hex') IN ({digests})"
        ))

    async def verify_retained(self):
        before = self.model.counts()
        for case, expected in self.retained:
            assert await self.read(case) == expected, "Retained run changed"
            assert await self.read(case, "peer") == expected, "Authorized peer cannot observe retained run"
            await self.terminal_cursor(case, expected)
            assert await self.invoke(case) == expected, "Replay changed the retained result"
        assert self.model.counts() == before, "A retained run dispatched another model request"

    async def reconcile_erasure(self, database, receipt_path, counts):
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        subject = receipt["subject"]
        confirmation = receipt["confirmation"]
        assert subject == "m3-agent-author" and confirmation["status"] == "deleted"
        actor = subject.removeprefix("m3-agent-")
        assert confirmation["deleted_items"] == {"messages": 1, "rooms_created": 0, "agent_runs": 2}
        author = self.clients[actor]
        owner = self.clients["owner"]
        calls = self.model.counts()
        author_keys = "SELECT count(*) FROM room_message_retries WHERE sender_id = 'm3-agent-author'"
        assert database.sql(author_keys) == "1"
        assert self.erased_replays(database) == 1
        assert self.author_message in await author.get_messages(self.room)
        messages = (await author.export_data())["messages"]
        assert [(message["id"], message["content"]) for message in messages] == [
            (self.author_message.id, self.author_message.text),
        ]
        assert await self.read(self.derived, actor) == self.derived_result
        cursor = await self.terminal_cursor(self.derived, self.derived_result)
        assert await self.invoke(self.derived) == self.derived_result
        await self.call("GET", self.derived.run_path, "outsider", status=403)

        replay_counts = []
        for runs, messages in ((1, 1), (0, 0)):
            deletion = await self.erase_subject(actor, runs)
            assert deletion["deleted_items"] == {"messages": messages, "rooms_created": 0, "agent_runs": runs}
            replay_counts.append(deletion["deleted_items"])
            assert (await author.export_data())["messages"] == []
            await self.call("GET", f"/v1/rooms/{self.room}/messages", actor, status=403)
            await self.call("GET", self.derived.run_path, actor, status=403)
            await self.call("GET", f"{self.derived.run_path}/events?after={cursor}", status=404)
            await self.call("POST", self.derived.path, actor, status=403, body=self.derived.command)
            await self.verify_rights()
            await self.verify_retained()
            history = await owner.get_messages(self.room)
            assert [(message.id, message.sender, message.text) for message in history] == [
                (self.source, "m3-agent-owner", "Synthetic owner context"),
                (self.author_message.id, "[deleted]", "[Content removed per GDPR request]"),
            ]
            retained_source = await owner.send_message(self.room, "Synthetic owner context",
                                                       client_message_id="owner-source")
            assert retained_source.id == self.source, "Retained message retry changed identity"
            assert database.sql(author_keys) == "0"
            assert {**database.counts(), "erased_replay_keys": self.erased_replays(database)} == counts
            assert self.model.counts() == calls, "Erasure reconciliation dispatched a model request"

        return {"source_confirmed_at": confirmation["deleted_at"], "restored_terminal_cursor": cursor,
                "replay_deleted_items": replay_counts, "provider_dispatches": 0}


async def exercise(report, binary, temporary):
    source = Database()
    restore = Database()
    model = Model()
    secret = secrets.token_hex(32)
    gateway = Gateway(binary, temporary, secret, model, source)
    restored_gateway = Gateway(binary, temporary, secret, model, restore)
    fixture = Fixture(secret, model)
    receipt_path = temporary / "erasure-confirmation.json"
    try:
        report["stage"] = "start isolated PostgreSQL and gateway"
        source.create()
        report["postgres_version"] = source.sql("SHOW server_version")
        await gateway.start()
        async with AsyncExitStack() as stack:
            await fixture.connect(stack, gateway.base)
            report["stage"] = "restart and durable run history"
            await fixture.seed(source, gateway, report)
            report["stage"] = "database outage and recovery"
            await fixture.outage(source, gateway, report)
            report["stage"] = "authorization and erasure"
            older_archive = await fixture.privacy(source, receipt_path, report)
            await fixture.verify_retained()

        report["stage"] = "capture post-erasure snapshot"
        counts = report["source_counts"] = source.counts()
        counts["erased_replay_keys"] = fixture.erased_replays(source)
        expected_sources = sum(len(run["sourceMessageIds"]) for _, run in fixture.retained)
        assert counts == {"rooms": 1, "runs": len(fixture.retained), "sources": expected_sources,
                          "active": 0, "schema_version": 6, "erased_replay_keys": 0}, "Post-erasure snapshot counts differ"
        calls = model.counts()
        assert len(calls) == 9 and set(calls.values()) == {1} and model.errors == 0
        start = time.monotonic()
        dump = source.dump()
        report["backup"] = {"bytes": len(dump), "sha256": hashlib.sha256(dump).hexdigest(),
                            "duration_seconds": elapsed(start), "boundary": "After verified erasure",
                            "scheduled_rpo": "NOT_RUN"}

        report["stage"] = "restore to empty PostgreSQL"
        start = time.monotonic()
        gateway.stop()
        source.remove()
        restore.load_archive(dump)
        restored = report["restore"] = {"counts": restore.counts(), "target_started_empty": True}
        restored["counts"]["erased_replay_keys"] = fixture.erased_replays(restore)
        assert restored["counts"] == counts
        await restored_gateway.start()
        async with AsyncExitStack() as stack:
            await fixture.connect(stack, restored_gateway.base)
            await fixture.verify_retained()
            await fixture.verify_rights()
        assert {**restore.counts(), "erased_replay_keys": fixture.erased_replays(restore)} == counts
        assert model.counts() == calls
        restored["storage_loss_to_verified_seconds"] = elapsed(start)
        mark(report, "Restored authorized runs and cursors without erased state or model redispatch",
             retained_runs=counts["runs"], source_links=counts["sources"])

        report["stage"] = "restore the older snapshot and reconcile confirmed erasure"
        post_erasure_container = restore.container
        restored_gateway.stop()
        restore.remove()
        restore.load_archive(older_archive)
        assert restore.container != post_erasure_container
        await restored_gateway.start()
        async with AsyncExitStack() as stack:
            await fixture.connect(stack, restored_gateway.base)
            replay = await fixture.reconcile_erasure(restore, receipt_path, counts)
        restored_gateway.stop()
        assert model.counts() == calls
        report["erasure_replay"] = {
            "target_started_empty": True,
            "older_archive_bytes": len(older_archive),
            "older_archive_sha256": hashlib.sha256(older_archive).hexdigest(),
            **replay,
        }
        mark(report, "Replayed confirmed erasure twice after restoring a pre-erasure backup",
             retained_runs=counts["runs"])
    finally:
        failed = []
        for name, cleanup in (
            ("restore gateway", restored_gateway.stop), ("source gateway", gateway.stop),
            ("restore database", restore.remove), ("source database", source.remove),
            ("provider fixture", model.close),
        ):
            try:
                cleanup()
            except Exception:
                failed.append(name)
        report["provider_calls"] = model.counts()
        report["provider_errors"] = model.errors
        if failed:
            report["cleanup_failure"] = failed


def main():
    report = {"schema_version": 1, "work_items": ["RD-009", "RD-010", "RD-011"],
              "source": source_identity(), "started_at": now(), "passed": False, "results": [],
              "configuration": {"storage": "PostgreSQL 16, single tenant, one writer",
                                "provider": "independent synthetic loopback SSE",
                                "fixture_http_requests_per_minute": RATE_LIMIT}}
    start = time.monotonic()
    try:
        if not __debug__:
            raise SmokeError("Run with Python assertions enabled")
        # Keep every gateway and SDK request for this drill on loopback.
        os.environ["NO_PROXY"] = os.environ["no_proxy"] = "127.0.0.1"
        report["stage"] = "build the SQLx gateway from the checked-out source"
        build = subprocess.run(
            ["cargo", "build", "--locked", "-p", "nexis-gateway",
             "--features", "persistence-sqlx", "--message-format=json-render-diagnostics"],
            cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True, timeout=1_800,
        )
        manifest = ROOT / "crates/nexis-gateway/Cargo.toml"
        executables = [
            Path(item["executable"]).resolve()
            for item in map(json.loads, build.stdout.splitlines())
            if item.get("reason") == "compiler-artifact"
            and item.get("executable")
            and item["target"]["name"] == "nexis-gateway"
            and "bin" in item["target"]["kind"]
            and "persistence-sqlx" in item["features"]
            and Path(item["manifest_path"]).resolve() == manifest
        ]
        assert len(executables) == 1, "Cargo must report exactly one SQLx gateway executable"
        binary, = executables
        report["binary_sha256"] = digest(binary)
        with tempfile.TemporaryDirectory(prefix="nexis-m3-agent-") as directory:
            temporary = Path(directory)
            gateway_binary = temporary / "nexis-gateway"
            shutil.copy2(binary, gateway_binary)
            assert digest(gateway_binary) == report["binary_sha256"], "Cargo artifact changed during copy"
            asyncio.run(exercise(report, gateway_binary, temporary))
            report["stage"] = "verify source and binary identity"
            assert source_identity() == report["source"], "Source changed during acceptance"
            assert digest(gateway_binary) == report["binary_sha256"], "Gateway binary changed during acceptance"
        report["passed"] = "cleanup_failure" not in report and report["provider_errors"] == 0
        if report["passed"]:
            report.pop("stage")
    except Exception as error:
        site = traceback.extract_tb(error.__traceback__)[-1]
        report["failure"] = {"type": type(error).__name__, "file": Path(site.filename).name,
                             "line": site.lineno}
        if type(error) in (AssertionError, SmokeError):
            report["failure"]["detail"] = str(error)
    finally:
        report["elapsed_seconds"] = elapsed(start)
        REPORT.parent.mkdir(parents=True, exist_ok=True)
        REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"{'PASS' if report['passed'] else 'FAIL'} durable agent recovery. Read artifacts/m3-agent/report.json.",
          flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
