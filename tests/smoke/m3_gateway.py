"""Exercise PostgreSQL crash recovery and backup restore through the M3 Compose profile."""

from __future__ import annotations

import asyncio
from contextlib import asynccontextmanager, suppress
from datetime import UTC, datetime
import hashlib
from ipaddress import ip_network
from itertools import product
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import tempfile
import time
import traceback

import httpx
import websockets

from m1_gateway import ROOT, receive, token

REPORT = ROOT / "artifacts/m3/report.json"
GATEWAY = "nexis-gateway"
EXPORT = "/v1/members/me/export"
ROOMS = 10
MESSAGES_PER_ROOM = 1_000
FIXTURE_RATE_LIMIT = 20_000
NO_EVENT_SECONDS = 0.5
COUNTS_SQL = """
WITH memberships AS (
    SELECT id AS room_id, creator_id AS member_id FROM rooms WHERE creator_id IS NOT NULL
    UNION
    SELECT room_id, member_id FROM room_members
)
SELECT json_build_object(
    'rooms', (SELECT count(*) FROM rooms),
    'messages', (SELECT count(*) FROM messages),
    'owners', (SELECT count(creator_id) FROM rooms),
    'invitations', (SELECT count(*) FROM room_members),
    'effective_memberships', (SELECT count(*) FROM memberships),
    'retry_keys', (SELECT count(*) FROM room_message_retries),
    'named_retry_keys', (
        SELECT count(DISTINCT (sender_id, client_message_id)) FROM room_message_retries
        WHERE (sender_id, client_message_id) IN (
            ('m3-peer', convert_to('http-key', 'UTF8')),
            ('m3-owner', convert_to('ws-key', 'UTF8')),
            ('m3-owner', convert_to('outage-key', 'UTF8'))
        )
    ),
    'schema_version', (SELECT COALESCE(max(version), 0) FROM _sqlx_migrations WHERE success)
)
"""


def expected_counts(probe_messages: int) -> dict[str, int]:
    return {
        "rooms": ROOMS + 1,
        "messages": ROOMS * MESSAGES_PER_ROOM + probe_messages,
        "owners": ROOMS + 1,
        "invitations": 1,
        "effective_memberships": ROOMS + 2,
        "retry_keys": 3,
        "named_retry_keys": 3,
    }


def verify_generated_membership_counts(psql) -> int:
    rooms = ("property-room-a", "property-room-b")
    members = ("property-member-a", "property-member-b")
    pairs = tuple(product(rooms, members))
    statements = [
        "BEGIN;",
        "CREATE TEMP TABLE rooms (LIKE public.rooms INCLUDING ALL);",
        "CREATE TEMP TABLE room_members (LIKE public.room_members INCLUDING ALL);",
    ]
    expected = []
    for owners, invited in product(
        product((None, members[0]), repeat=len(rooms)), product((False, True), repeat=len(pairs)),
    ):
        owner_pairs = {(room, owner) for room, owner in zip(rooms, owners) if owner is not None}
        invite_pairs = {pair for pair, include in zip(pairs, invited) if include}
        expected.append({
            "rooms": len(rooms),
            "owners": len(owner_pairs),
            "invitations": len(invite_pairs),
            "effective_memberships": len(owner_pairs | invite_pairs),
        })

        statements.append("TRUNCATE pg_temp.rooms, pg_temp.room_members;")
        # Form SQL literals only from the fixed synthetic identifiers above.
        room_values = ", ".join(
            f"('{room}', 'Synthetic', {repr(owner) if owner is not None else 'NULL'})"
            for room, owner in zip(rooms, owners)
        )
        statements.append(f"INSERT INTO pg_temp.rooms (id, name, creator_id) VALUES {room_values};")
        if invite_pairs:
            invite_values = ", ".join(f"('{room}', '{member}')" for room, member in sorted(invite_pairs))
            statements.append(f"INSERT INTO pg_temp.room_members (room_id, member_id) VALUES {invite_values};")
        statements.append(COUNTS_SQL + ";")
    statements.append("ROLLBACK;")

    receipts = [json.loads(line) for line in psql("\n".join(statements)) if line.startswith("{")]
    assert len(receipts) == len(expected), "Generated membership receipt count differs"
    for case, (receipt, counts) in enumerate(zip(receipts, expected), start=1):
        actual = {field: receipt[field] for field in counts}
        assert actual == counts, f"Membership receipt case {case}: expected {counts}, got {actual}"
    return len(expected)


def docker_diagnostic(stderr: bytes) -> str:
    # Keep failure context without retaining arbitrary command output.
    output = stderr.decode(errors="replace").lower()
    classifications = {
        "predefined address pools": "Docker address pools exhausted",
        "pool overlaps": "Docker subnet overlaps an existing network",
        "address already in use": "Docker could not bind the port",
        "no space left on device": "Insufficient disk space",
        "failed to resolve source metadata": "Docker could not resolve the base image",
        "pull access denied": "Docker image pull denied",
        "temporary failure resolving": "Build dependency DNS lookup failed",
        "unable to locate package": "OS package unavailable",
        "failed to download": "Build dependency download failed",
        "unhealthy": "A Docker service failed its health check",
    }
    for fragment, label in classifications.items():
        if fragment in output:
            return label
    if match := re.search(r"\berror\[(e\d{4})\]", output):
        return f"Rust compiler error {match.group(1).upper()}"
    if "failed to solve" in output:
        return "Docker image build failed"
    return "See the failed Docker command and exit status"


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=ROOT)


def source_identity() -> dict:
    changes = git("diff", "--binary", "HEAD")
    untracked = git("ls-files", "--others", "--exclude-standard", "-z")
    digest = hashlib.sha256()
    digest.update(changes)
    for name in untracked.split(b"\0"):
        if name:
            path = ROOT / os.fsdecode(name)
            content = os.fsencode(os.readlink(path)) if path.is_symlink() else path.read_bytes()
            digest.update(name + b"\0" + hashlib.sha256(content).digest())
    return {
        "commit_sha": git("rev-parse", "HEAD").decode().strip(),
        "working_tree_changes_sha256": digest.hexdigest(),
        "dirty": bool(changes or untracked),
    }


def now() -> str:
    return datetime.now(UTC).isoformat()


def elapsed(start: float) -> float:
    return round(time.monotonic() - start, 3)


class Compose:
    def __init__(self, project: str, override: Path, env: dict[str, str]):
        self.env = env
        self.project = project
        self.args = (
            "compose", "--env-file", os.devnull, "-p", project, "--profile", "m3",
            "-f", str(ROOT / "docker-compose.m3.yml"), "-f", str(override),
        )

    def docker(self, *args: str, data: bytes | None = None, timeout: int = 180) -> bytes:
        result = subprocess.run(
            ["docker", *args], cwd=ROOT, env=self.env, input=data,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout,
        )
        if result.returncode:
            command = args[len(self.args)] if args[:len(self.args)] == self.args else args[0]
            raise RuntimeError(f"Docker {command} exited {result.returncode}. {docker_diagnostic(result.stderr)}")
        return result.stdout

    def run(self, *args: str, **kwargs) -> bytes:
        return self.docker(*self.args, *args, **kwargs)

    def container(self, service: str) -> str:
        identifier = self.run("ps", "--all", "-q", service).decode().strip()
        assert len(identifier) == 64 and all(c in "0123456789abcdef" for c in identifier)
        return identifier

    def address(self) -> str:
        host, port = self.run("port", GATEWAY, "8080").decode().strip().rsplit(":", 1)
        assert host == "127.0.0.1" and 0 < int(port) < 65536, "Gateway must bind ephemeral loopback"
        return f"{host}:{port}"

    def psql(self, sql: str) -> list[str]:
        return self.run(
            "exec", "-T", "postgres", "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", "nexis",
            "-d", "nexis", "-c", sql,
        ).decode().splitlines()

    def database_counts(self) -> dict[str, int]:
        return json.loads(self.psql(COUNTS_SQL)[0])

    def backup(self, archive: Path) -> subprocess.CompletedProcess:
        return subprocess.run(
            ["bash", str(ROOT / "scripts/m3_backup.sh"), self.project, str(archive)],
            cwd=ROOT, env={**self.env, "COMPOSE_ENV_FILES": os.devnull}, capture_output=True, timeout=180,
        )

    def snapshot(self, archive: Path) -> tuple[bytes, dict]:
        starts_at = now()
        start = time.monotonic()
        result = self.backup(archive)
        assert result.returncode == 0, f"Backup exited {result.returncode}. {docker_diagnostic(result.stderr)}"
        completed_at = now()
        backup_seconds = elapsed(start)
        dump = archive.read_bytes()
        assert dump.startswith(b"PGDMP"), "PostgreSQL did not produce a custom archive"
        assert archive.stat().st_mode & 0o777 == 0o600, "Archive permissions are broader than expected"
        return dump, {
            "started_at": starts_at, "completed_at": completed_at, "seconds": backup_seconds,
            "bytes": len(dump), "sha256": hashlib.sha256(dump).hexdigest(),
        }

    def start_database(self, dump: bytes | None = None) -> None:
        self.run("up", "-d", "--wait", "--wait-timeout", "90", "postgres")
        assert self.psql("SELECT count(*) FROM pg_tables WHERE schemaname = 'public'") == ["0"]
        if dump is not None:
            self.run("exec", "-T", "postgres", "pg_restore", "--no-owner", "--no-privileges",
                     "--single-transaction", "--exit-on-error", "--username=nexis", "--dbname=nexis",
                     data=dump)

    def image_id(self, service: str) -> str:
        return self.docker("inspect", "--format", "{{.Image}}", self.container(service)).decode().strip()

    def down(self) -> None:
        self.run("down", "--volumes", "--timeout", "5")


def mark(report: dict, scenario: str, **observations) -> None:
    report["results"].append({"scenario": scenario, **observations})
    print(f"PASS {scenario}", flush=True)


async def wait_ready(http: httpx.AsyncClient) -> None:
    async with asyncio.timeout(90):
        while True:
            with suppress(httpx.TransportError):
                if (await http.get("/ready", timeout=3)).status_code == 200:
                    return
            await asyncio.sleep(0.25)


async def request(http, method, path, credential=None, *, status=200, body=None):
    headers = {"Authorization": f"Bearer {credential}"} if credential else {}
    response = await http.request(method, path, headers=headers, json=body)
    assert response.status_code == status, f"{method} {path} returned {response.status_code}, expected {status}"
    return response


async def verify_room_metric(http, expected: int | None) -> None:
    metrics = (await request(http, "GET", "/metrics")).text
    samples = re.findall(r"^[ \t]*nexis_rooms_active(?=[{ \t]|$).*", metrics, re.MULTILINE)
    expected_samples = [] if expected is None else [["nexis_rooms_active", str(expected)]]
    assert [sample.split() for sample in samples] == expected_samples, (
        f"Expected nexis_rooms_active count {expected!r}, found samples {samples!r}")
    if expected is None:
        assert re.search(r"^nexis_build_info\{[^}\n]+\}[ \t]+1[ \t]*$", metrics, re.MULTILINE), (
            "Expected a nexis_build_info sample during PostgreSQL outage")


async def frame(ws) -> dict:
    return json.loads(await asyncio.wait_for(ws.recv(), 5))


@asynccontextmanager
async def joined(address, credential, room):
    async with websockets.connect(f"ws://{address}/ws", proxy=None) as ws:
        await ws.send(json.dumps({"type": "auth", "token": credential}))
        await receive(ws, "auth_success")
        await ws.send(json.dumps({"type": "join_room", "room_id": room}))
        assert (await receive(ws, "room_joined"))["room_id"] == room
        yield ws


async def no_event(ws) -> None:
    try:
        await asyncio.wait_for(ws.recv(), NO_EVENT_SECONDS)
    except TimeoutError:
        return
    raise AssertionError("A suppressed or unauthorized broadcast arrived")


async def create_room(http, credential, name):
    return (await request(http, "POST", "/v1/rooms", credential, status=201,
                          body={"name": name})).json()["id"]


async def write(http, credential, body):
    return (await request(http, "POST", "/v1/messages", credential, status=201, body=body)).json()


class Fixture:
    def __init__(self, secret: str):
        expiry = int(time.time()) + 3_600
        self.tokens = {
            actor: token(secret, f"m3-{actor}", exp=expiry)
            for actor in ("owner", "peer", "outsider", "deleted")
        }
        self.tokens["tenant"] = token(secret, "m3-owner", exp=expiry, tenant_id="example-tenant")
        self.history: dict[str, list[dict]] = {}

    async def seed(self, source, report):
        address = source.address()
        async with httpx.AsyncClient(base_url=f"http://{address}", trust_env=False, timeout=15) as http:
            await wait_ready(http)
            await verify_room_metric(http, 0)
            self.room = await create_room(http, self.tokens["owner"], "Recovery room")
            for actor in ("peer", "deleted"):
                await request(http, "POST", f"/v1/rooms/{self.room}/invite", self.tokens["owner"],
                              body={"memberId": f"m3-{actor}"})
            address = await self.crash(source, http, address, report)
            await self.verify_access(http, address)
            await self.verify_retries(http, address)
            assert await self.read_history(http, self.room) == self.history[self.room]
            mark(report, "QG-04 retained acknowledged identities, order, reply and authorization",
                 retained_acknowledged_messages=len(self.history[self.room]), lost_acknowledged_messages=0,
                 duplicate_messages=0,
                 retry_no_broadcast_window_seconds=NO_EVENT_SECONDS)
            await self.outage(source, http, report)
            await self.fill(http, report)
            await self.verify_history(http)

    async def crash(self, source, http, address, report):
        room = self.room
        self.http_body = {"roomId": room, "text": "Concurrent HTTP message", "clientMessageId": "http-key"}
        async with joined(address, self.tokens["owner"], room) as owner:
            async with joined(address, self.tokens["peer"], room) as peer:
                accepted = await asyncio.gather(*(
                    write(http, self.tokens["peer"], self.http_body) for _ in range(8)
                ))
                self.http_message = accepted[0]
                assert all(item == self.http_message for item in accepted)
                event = await receive(owner, "new_message")
                assert event["message_id"] == self.http_message["id"]
                assert event["sender_id"] == "m3-peer"
                assert (await receive(peer, "new_message")) == event
                await asyncio.gather(no_event(owner), no_event(peer))

                self.ws_body = {"type": "send_message", "room_id": room, "content": "WS reply",
                                "reply_to": self.http_message["id"], "client_message_id": "ws-key"}
                await owner.send(json.dumps(self.ws_body))
                self.ws_ack = await frame(owner)
                assert self.ws_ack["type"] == "message_accepted"
                assert self.ws_ack["client_message_id"] == self.ws_body["client_message_id"]
                event = await receive(peer, "new_message")
                assert event["message_id"] == self.ws_ack["message_id"]
                assert event["reply_to"] == self.http_message["id"]
                assert event["sender_id"] == "m3-owner"
                assert (await receive(owner, "new_message")) == event

            personal = await write(http, self.tokens["deleted"], {
                "roomId": room, "text": "Remove this synthetic payload", "clientMessageId": "removed-key",
            })
            before_deletion = (await request(http, "GET", EXPORT, self.tokens["deleted"])).json()
            assert [item["id"] for item in before_deletion["messages"]] == [personal["id"]]
            deleted = await request(http, "DELETE", "/v1/members/me", self.tokens["deleted"],
                                    body={"confirm": True})
            assert deleted.json()["deleted_items"]["messages"] == 1
            self.deleted_id = personal["id"]
            history = await self.read_history(http, room)
            assert [item["id"] for item in history] == [
                self.http_message["id"], self.ws_ack["message_id"], personal["id"],
            ]
            assert history[1]["reply_to"] == self.http_message["id"]
            assert history[2]["sender"] == "[deleted]" and history[2]["text"] != personal["text"]
            self.history[room] = history

            gateway = source.container(GATEWAY)
            postgres = source.container("postgres")
            start = time.monotonic()
            source.run("kill", "--signal", "SIGKILL", GATEWAY)
            state = source.docker("inspect", "--format",
                                  "{{.State.Running}} {{.State.ExitCode}} {{.State.OOMKilled}}", gateway)
            assert state.strip() == b"false 137 false", "Gateway must exit from SIGKILL"
            try:
                await asyncio.wait_for(owner.wait_closed(), 5)
            except TimeoutError:
                raise AssertionError("SIGKILL did not disconnect the client") from None
            assert owner.close_code == 1006, "Gateway terminated without a WebSocket close frame"
            source.run("start", GATEWAY)
            new_address = source.address()
            http.base_url = f"http://{new_address}"
            await wait_ready(http)
            assert source.container("postgres") == postgres and source.container(GATEWAY) == gateway
            crash_to_ready = elapsed(start)
            await verify_room_metric(http, len(self.history))
            mark(report, "Gateway recovered after SIGKILL with the same PostgreSQL instance",
                 gateway_exit_code=137, crash_to_ready_seconds=crash_to_ready, concurrent_http_attempts=8,
                 acknowledged_message_effects=len(history), websocket_disconnect_code=owner.close_code)
            return new_address

    async def verify_access(self, http, address):
        for actor in ("owner", "peer"):
            session = (await request(http, "GET", "/v1/auth/session", self.tokens[actor])).json()
            assert session["memberId"] == f"m3-{actor}"
        expected = self.history[self.room]
        assert await self.read_history(http, self.room, actor="peer") == expected
        for actor in ("owner", "peer", "outsider", "deleted"):
            export = (await request(http, "GET", EXPORT, self.tokens[actor])).json()
            assert export["member"]["id"] == f"m3-{actor}"
            if actor == "owner":
                expected_ids = {item["id"] for messages in self.history.values() for item in messages
                                if item["sender"] == "m3-owner"}
                assert {item["id"] for item in export["messages"]} == expected_ids
                assert {item["id"] for item in export["rooms"]} == self.history.keys()
            elif actor == "peer":
                assert [item["id"] for item in export["messages"]] == [self.http_message["id"]]
                assert export["rooms"] == []
            else:
                assert export["messages"] == [] and export["rooms"] == []
                await request(http, "GET", f"/v1/rooms/{self.room}/messages", self.tokens[actor], status=403)
        await request(http, "DELETE", f"/v1/rooms/{self.room}", self.tokens["peer"], status=403)
        await request(http, "GET", EXPORT, self.tokens["tenant"], status=401)
        await request(http, "GET", f"/v1/rooms/{self.room}/messages", self.tokens["tenant"], status=401)
        async with websockets.connect(f"ws://{address}/ws", proxy=None) as ws:
            await ws.send(json.dumps({"type": "auth", "token": self.tokens["tenant"]}))
            assert (await frame(ws))["type"] == "auth_error"
        async with websockets.connect(f"ws://{address}/ws", proxy=None) as ws:
            await ws.send(json.dumps({"type": "auth", "token": self.tokens["outsider"]}))
            await receive(ws, "auth_success")
            await ws.send(json.dumps({"type": "join_room", "room_id": self.room}))
            event = await frame(ws)
            assert event["type"] == "error" and event["code"] == "FORBIDDEN"

    async def verify_retries(self, http, address):
        async with joined(address, self.tokens["owner"], self.room) as owner:
            async with joined(address, self.tokens["peer"], self.room) as peer:
                replayed = await write(http, self.tokens["peer"], self.http_body)
                assert replayed == self.http_message
                await request(http, "POST", "/v1/messages", self.tokens["peer"], status=409,
                              body={**self.http_body, "text": "Different payload"})
                await owner.send(json.dumps(self.ws_body))
                acknowledgement = await frame(owner)
                assert acknowledgement == self.ws_ack
                await asyncio.gather(no_event(owner), no_event(peer))

    async def outage(self, source, http, report):
        failed = {"roomId": self.room, "text": "Write during database outage", "clientMessageId": "outage-key"}
        gateway = source.container(GATEWAY)
        start = time.monotonic()
        source.run("stop", "--timeout", "5", "postgres")
        postgres = source.container("postgres")
        assert source.docker("inspect", "--format", "{{.State.Running}}", postgres).strip() == b"false"
        assert (await request(http, "GET", "/health")).text == "OK"
        await request(http, "GET", "/ready", status=503)
        failures = await asyncio.gather(
            request(http, "GET", "/v1/rooms", self.tokens["owner"], status=503),
            request(http, "GET", EXPORT, self.tokens["owner"], status=503),
            request(http, "POST", "/v1/messages", self.tokens["owner"], status=503, body=failed),
        )
        assert all(result.json()["code"] == "SERVICE_UNAVAILABLE" for result in failures)
        assert (await request(http, "GET", "/health")).text == "OK"
        unavailable = elapsed(start)
        await verify_room_metric(http, None)
        restart = time.monotonic()
        source.run("start", "postgres")
        await wait_ready(http)
        assert source.container(GATEWAY) == gateway and source.container("postgres") == postgres
        assert await self.read_history(http, self.room) == self.history[self.room]
        self.history[self.room].append(await write(http, self.tokens["owner"], failed))
        postgres_start_to_ready = elapsed(restart)
        await verify_room_metric(http, len(self.history))
        mark(report, "PostgreSQL outage failed closed and recovered",
             readiness_during_outage=503, liveness_during_outage=200,
             failed_routes={"room_list": 503, "privacy_export": 503, "message_write": 503},
             observed_outage_seconds=unavailable, postgres_start_to_ready_seconds=postgres_start_to_ready)

    async def fill(self, http, report):
        start = time.monotonic()
        for index in range(1, ROOMS):
            room = await create_room(http, self.tokens["owner"], f"Recovery room {index}")
            self.history[room] = []

        async def fill_room(room, expected):
            for index in range(len(expected), MESSAGES_PER_ROOM):
                expected.append(await write(http, self.tokens["owner"], {
                    "roomId": room, "text": f"Recovery message {index}",
                }))

        await asyncio.gather(*(fill_room(room, items) for room, items in self.history.items()))
        ids = [message["id"] for history in self.history.values() for message in history]
        assert len(ids) == len(set(ids)) == ROOMS * MESSAGES_PER_ROOM
        mark(report, "Client seeded and acknowledged the QG-06 fixture",
             rooms=len(self.history), messages=len(ids), fixture_write_seconds=elapsed(start))

    async def read_history(self, http, room, actor="owner"):
        return (await request(http, "GET", f"/v1/rooms/{room}/messages", self.tokens[actor])).json()

    async def verify_history(self, http):
        listing = (await request(http, "GET", "/v1/rooms", self.tokens["owner"])).json()
        assert listing["total"] == len(self.history)
        assert {room["id"] for room in listing["rooms"]} == self.history.keys()
        for room, expected in self.history.items():
            assert await self.read_history(http, room) == expected, "Acknowledged history differs"


def fixture_environment() -> dict[str, str]:
    env = {
        name: value for name, value in os.environ.items()
        if not name.startswith(("COMPOSE_", "NEXIS_", "JWT_")) and name != "RUST_LOG"
    }
    env.update(JWT_SECRET=secrets.token_hex(32), NEXIS_POSTGRES_PASSWORD=secrets.token_hex(32),
               NEXIS_M3_PORT="0", RUST_LOG="warn")
    return env


def write_override(override_path: Path, image: str) -> None:
    override = {
        "services": {GATEWAY: {"image": image, "environment": {
            "NEXIS_RATE_LIMIT_RPM": str(FIXTURE_RATE_LIMIT),
        }}},
        "networks": {},
    }
    for network in ("edge", "storage"):
        subnet = os.getenv(f"NEXIS_M3_{network.upper()}_SUBNET")
        if subnet:
            override["networks"][network] = {"ipam": {"config": [{"subnet": str(ip_network(subnet))}]}}
    override_path.write_text(json.dumps(override), encoding="utf-8")


async def exercise(report, temporary):
    stage = "configure Docker and Compose"
    active = []
    source = None
    owned_image = False
    try:
        suffix = secrets.token_hex(8)
        source_project = f"nexis-m3-{suffix}"
        image = f"{source_project}-gateway:smoke"
        env = fixture_environment()
        override_path = temporary / "compose.override.json"
        write_override(override_path, image)
        source = Compose(source_project, override_path, env)
        restore = Compose(f"{source_project}-restore", override_path, env)
        report["docker"] = source.docker("version", "--format", "{{.Server.Version}}").decode().strip()
        report["compose"] = source.docker("compose", "version", "--short").decode().strip()

        stage = "build source image and start Compose"
        print("Build and start the M3 Compose profile", flush=True)
        owned_image = True
        active.append(source)
        source.run("up", "-d", "--build", timeout=45 * 60)
        report["gateway_image_id"] = source.image_id(GATEWAY)
        report["postgres_image_id"] = source.image_id("postgres")
        report["postgres_version"] = source.psql("SHOW server_version")[0]

        stage = "verify crash and database outage recovery"
        fixture = Fixture(env["JWT_SECRET"])
        await fixture.seed(source, report)

        stage = "verify generated PostgreSQL membership counts"
        mark(report, "Generated owner and invitation counts match the effective membership model",
             cases=verify_generated_membership_counts(source.psql))

        stage = "capture PostgreSQL snapshot between acknowledged writes"
        archive = temporary / "rooms.dump"
        address = source.address()
        async with httpx.AsyncClient(base_url=f"http://{address}", trust_env=False, timeout=15) as http:
            credential = fixture.tokens["owner"]
            probe = await create_room(http, credential, "Recovery point probe")
            before = await write(http, credential, {"roomId": probe, "text": "Before backup"})
            last_restored_ack = time.monotonic()
            before_ack_at = now()
            fixture.history[probe] = [before]

            dump, backup = source.snapshot(archive)

            after = await write(http, credential, {"roomId": probe, "text": "After backup"})
            after_ack_at = now()
            assert await fixture.read_history(http, probe) == [before, after], "Source probe history differs"

        counts_at_loss = report["source_counts"] = source.database_counts()
        expected = expected_counts(probe_messages=2)
        assert {field: counts_at_loss[field] for field in expected} == expected, "Source row counts differ"
        assert counts_at_loss["schema_version"] >= 5, "Durable schema migration missing"
        report["backup"] = {
            "consistency_boundary": "One PostgreSQL snapshot between the two acknowledged probe writes.",
            **backup,
            "scheduled_rpo": "NOT_RUN",
        }
        mark(report, "Published a PostgreSQL snapshot between acknowledged client writes")

        stage = "lose source storage and preserve the last successful archive"
        start = time.monotonic()
        loss_at = now()
        source.run("stop", "--timeout", "5", "postgres")
        result = source.backup(archive)
        assert result.returncode != 0, "Backup unexpectedly succeeded with PostgreSQL stopped"
        assert archive.read_bytes() == dump, "Failed backup changed the last successful archive"
        assert not list(temporary.glob("rooms.dump.partial.*")), "Failed backup left a staging file"
        mark(report, "Failed PostgreSQL backup preserved the last successful archive", exit_status=result.returncode)
        source.down()
        active.remove(source)
        removal_seconds = elapsed(start)

        stage = "restore the last successful archive into empty storage"
        active.append(restore)
        restore.start_database(archive.read_bytes())
        restored_counts = restore.database_counts()
        report["restore"] = {
            **restored_counts, "target_started_empty": True, "source_removal_seconds": removal_seconds,
        }
        assert restored_counts == {**counts_at_loss, "messages": counts_at_loss["messages"] - 1}, (
            "Restored counts differ from the expected snapshot")
        restore.run("up", "-d", "--no-build", "--pull", "never", GATEWAY)
        assert restore.image_id(GATEWAY) == report["gateway_image_id"]
        address = restore.address()
        async with httpx.AsyncClient(base_url=f"http://{address}", trust_env=False, timeout=15) as http:
            await wait_ready(http)
            await fixture.verify_history(http)
            await fixture.verify_access(http, address)
            await fixture.verify_retries(http, address)
        rto = elapsed(start)
        report["restore"]["storage_loss_to_verified_client_seconds"] = rto
        assert rto <= 1_800, "Restore exceeded the 30-minute QG-06 target"
        async with httpx.AsyncClient(base_url=f"http://{address}", trust_env=False, timeout=15) as http:
            await verify_room_metric(http, restored_counts["rooms"])
        report["recovery_point"] = {
            "last_restored_ack_at": before_ack_at, "first_unrestored_ack_at": after_ack_at,
            "simulated_storage_loss_at": loss_at,
            "observed_acknowledgement_rpo_seconds": round(start - last_restored_ack, 3),
            "acknowledged_probe_messages": 2, "restored_probe_messages": 1,
            "unrestored_acknowledged_messages": counts_at_loss["messages"] - restored_counts["messages"],
        }
        mark(report, "Restored the acknowledged snapshot prefix to empty storage and verified client histories")
        stage = "verify source identity"
        assert source_identity() == report["source"], "Source changed while the drill ran"
    except Exception as error:
        site = traceback.extract_tb(error.__traceback__)[-1]
        report["failure"] = {"stage": stage, "type": type(error).__name__, "line": site.lineno,
                             "file": Path(site.filename).name}
        if type(error) in (AssertionError, RuntimeError):
            report["failure"]["detail"] = str(error)
    finally:
        cleanup_failed = []
        for project in reversed(active):
            try:
                project.down()
            except (RuntimeError, subprocess.TimeoutExpired):
                cleanup_failed.append("Compose project")
        if owned_image and source:
            try:
                tags = source.docker("image", "ls", "--format", "{{.Repository}}:{{.Tag}}", image)
                if image in tags.decode().splitlines():
                    source.docker("image", "rm", image)
            except (RuntimeError, subprocess.TimeoutExpired):
                cleanup_failed.append("gateway image")
        if cleanup_failed:
            report["cleanup_failure"] = cleanup_failed


def main() -> int:
    report = {
        "schema_version": 2, "started_at": now(), "passed": False,
        "source": source_identity(), "work_items": ["RD-009", "RD-010", "RD-011"],
        "configuration": {
            "profile": "M3 single instance, single tenant, synthetic plaintext data, agent disabled",
            "fixture_http_requests_per_minute": FIXTURE_RATE_LIMIT,
        },
        "results": [],
    }
    start = time.monotonic()
    try:
        if not __debug__:
            raise RuntimeError("Run the M3 smoke with Python assertions enabled")
        with tempfile.TemporaryDirectory(prefix="nexis-m3-") as temporary:
            asyncio.run(exercise(report, Path(temporary)))
        report["passed"] = "failure" not in report and "cleanup_failure" not in report
    finally:
        report["elapsed_seconds"] = elapsed(start)
        REPORT.parent.mkdir(parents=True, exist_ok=True)
        REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if not report["passed"]:
        print("M3 smoke failed. Read artifacts/m3/report.json for the failing stage.", flush=True)
        return 1
    print("M3 smoke passed. Read artifacts/m3/report.json for observations.", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
