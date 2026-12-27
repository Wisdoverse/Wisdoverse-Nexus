"""M1 acceptance against a real isolated gateway, with synthetic identities only."""
from __future__ import annotations
import asyncio
import hashlib
from itertools import permutations, product
import json
import os
from pathlib import Path
import platform
import secrets
import subprocess
import tempfile
import time

import httpx
import jsonschema
import websockets
from websockets.exceptions import ConnectionClosed
from nexis import CreateRoomData, NexisClient, WebSocketConnection
from smoke_support import loopback_port, reset_smoke_artifacts, run_client_smoke, run_smoke, token

ROOT = Path(__file__).resolve().parents[2]
ARTIFACTS = ROOT / "artifacts/m1"
RESULTS: list[dict] = []


def passed(name: str) -> None:
    RESULTS.append({"scenario": name, "passed": True})
    print(f"PASS {name}", flush=True)


async def receive(ws, kind: str) -> dict:
    async with asyncio.timeout(5):
        while True:
            event = json.loads(await ws.recv())
            if event["type"] == kind:
                return event
            if event["type"] in ("error", "auth_error", "auth_required"):
                raise AssertionError(f"Expected {kind}, got {event['type']} ({event.get('code')})")


async def protocol_checks(base: str, ws_url: str, tokens: dict[str, str], secret: str) -> None:
    async with httpx.AsyncClient(base_url=base, timeout=10, trust_env=False) as http:
        owner = {"Authorization": f"Bearer {tokens['owner']}"}
        peer = {"Authorization": f"Bearer {tokens['peer']}"}
        document = (await http.get("/openapi.json")).json()
        for path, method in [("/v1/auth/session", "get"), ("/v1/rooms", "get"), ("/v1/rooms", "post"),
                             ("/v1/messages", "post"), ("/v1/rooms/{id}/messages", "get")]:
            assert method in document["paths"][path]
        def validate(path, method, status, payload):
            schema = document["paths"][path][method]["responses"][str(status)]["content"]["application/json"]["schema"]
            jsonschema.Draft7Validator({"allOf": [schema], "components": document["components"]}).validate(payload)
        for credential in [None, "invalid-token", tokens["expired"], token(secret, "bad-issuer", iss="other"),
                           token(secret, "bad-audience", aud="other"), token(secret, "", member_type="human"),
                           token(secret, "tenant-scoped", tenant_id="synthetic-tenant")]:
            headers = {} if credential is None else {"Authorization": f"Bearer {credential}"}
            session_response = await http.get("/v1/auth/session", headers=headers)
            rooms_response = await http.get("/v1/rooms", headers=headers)
            assert session_response.status_code == 401
            assert rooms_response.status_code == 401
        passed("HTTP rejects missing, invalid, expired, issuer/audience, empty-subject and tenant-scoped credentials")
        session = await http.get("/v1/auth/session", headers=owner)
        assert session.status_code == 200
        validate("/v1/auth/session", "get", 200, session.json())
        assert session.json()["memberId"] == "m1-owner"
        passed("verified session matches served OpenAPI schema")
        response = await http.post("/v1/rooms", headers=owner, json={"name": "protocol-smoke", "topic": "synthetic"})
        assert response.status_code == 201
        room_id = response.json()["id"]
        validate("/v1/rooms", "post", 201, response.json())
        listing = await http.get("/v1/rooms", headers=owner)
        validate("/v1/rooms", "get", 200, listing.json())
        assert listing.json()["rooms"][0]["id"] == room_id
        peer_listing = await http.get("/v1/rooms", headers=peer)
        assert peer_listing.json()["rooms"] == []
        passed("room create/list and member visibility match OpenAPI")
        for method, path, body in [("GET", f"/v1/rooms/{room_id}", None),
                                   ("GET", f"/v1/rooms/{room_id}/messages", None),
                                   ("POST", "/v1/messages", {"roomId": room_id, "text": "denied"}),
                                   ("POST", f"/v1/rooms/{room_id}/invite", {"memberId": "other"}),
                                   ("DELETE", f"/v1/rooms/{room_id}", None)]:
            response = await http.request(method, path, headers=peer, json=body)
            assert response.status_code == 403
        passed("HTTP denies nonmember reads, writes and administration")
        invite_response = await http.post(f"/v1/rooms/{room_id}/invite", headers=owner, json={"memberId": "m1-peer"})
        assert invite_response.status_code == 200
        denied_delete = await http.delete(f"/v1/rooms/{room_id}", headers=peer)
        assert denied_delete.status_code == 403
        passed("invited member can collaborate but cannot administer")
        for credential, expected in [("invalid-token", "AUTH_FAILED"), (tokens["expired"], "TOKEN_EXPIRED")]:
            async with websockets.connect(ws_url) as ws:
                await ws.send(json.dumps({"type": "auth", "token": credential}))
                event = json.loads(await asyncio.wait_for(ws.recv(), 5))
                assert event["type"] == "auth_error" and event["code"] == expected
        async with websockets.connect(ws_url) as ws:
            await ws.send(json.dumps({"type": "join_room", "room_id": room_id}))
            event = json.loads(await ws.recv())
            assert event["type"] == "auth_required"
        passed("WebSocket rejects invalid/expired credentials and operations before auth")
        async with websockets.connect(ws_url) as ws:
            short = token(secret, "m1-owner", exp=int(time.time()) + 2)
            await ws.send(json.dumps({"type": "auth", "token": short}))
            await receive(ws, "auth_success")
            event = json.loads(await asyncio.wait_for(ws.recv(), 4))
            assert event["type"] == "auth_error" and event["code"] == "TOKEN_EXPIRED"
        passed("WebSocket terminates established sessions on credential expiry")
        async with websockets.connect(ws_url) as ws:
            event = json.loads(await asyncio.wait_for(ws.recv(), 12))
            assert event["type"] == "auth_error" and event["code"] == "AUTH_TIMEOUT"
            await asyncio.wait_for(ws.wait_closed(), 3)
        passed("unauthenticated WebSocket delivers the timeout error and closes")
        async with websockets.connect(ws_url) as observer, websockets.connect(ws_url) as outsider:
            for ws, credential in [(observer, tokens["owner"]), (outsider, token(secret, "m1-outsider"))]:
                await ws.send(json.dumps({"type": "auth", "token": credential}))
                await receive(ws, "auth_success")
                await ws.send(json.dumps({"type": "join_room", "room_id": room_id}))
            await receive(observer, "room_joined")
            denial = json.loads(await outsider.recv())
            assert denial["type"] == "error" and denial["code"] == "FORBIDDEN"
            accepted = await http.post("/v1/messages", headers=peer,
                json={"roomId": room_id, "sender": "forged", "text": "HTTP to WS", "clientMessageId": "http-stable"})
            assert accepted.status_code == 201
            message = accepted.json()
            validate("/v1/messages", "post", 201, message)
            event = await receive(observer, "new_message")
            assert event["message_id"] == message["id"] and event["sender_id"] == "m1-peer"
            assert event["content"] == message["text"]
            passed("HTTP write delivers the same identity/content to subscribed WebSocket; sender cannot be forged")
            try:
                await asyncio.wait_for(outsider.recv(), .2)
                raise AssertionError("Unsubscribed member received a room event")
            except TimeoutError:
                # No frame before the deadline confirms the outsider was not subscribed.
                pass
            passed("nonmember WebSocket receives no room message")
            payload = {"roomId": room_id, "text": "HTTP to WS", "clientMessageId": "http-stable"}
            retries = await asyncio.gather(*(http.post("/v1/messages", headers=peer, json=payload) for _ in range(4)))
            assert all(item.status_code == 201 and item.json()["id"] == message["id"] for item in retries)
            try:
                await asyncio.wait_for(observer.recv(), .2)
                raise AssertionError("Retry broadcast a duplicate")
            except TimeoutError:
                # No frame before the deadline confirms idempotent retries were not rebroadcast.
                pass
            payload["text"] = "changed"
            conflict = await http.post("/v1/messages", headers=peer, json=payload)
            assert conflict.status_code == 409
            passed("concurrent HTTP retries return one stable message without duplicate broadcast; changed payload conflicts")
            ws_payload = {"type": "send_message", "room_id": room_id, "content": "WS to HTTP", "reply_to": message["id"], "client_message_id": "ws-stable"}
            await observer.send(json.dumps(ws_payload))
            ack = await receive(observer, "message_accepted")
            event = await receive(observer, "new_message")
            assert ack["message_id"] == event["message_id"] and event["reply_to"] == message["id"]
            await observer.send(json.dumps(ws_payload))
            retry_ack = await receive(observer, "message_accepted")
            assert retry_ack["message_id"] == ack["message_id"]
            history = await http.get(f"/v1/rooms/{room_id}/messages", headers=owner)
            rows = history.json()
            validate("/v1/rooms/{id}/messages", "get", 200, rows)
            details = await http.get(f"/v1/rooms/{room_id}", headers=owner)
            assert details.status_code == history.status_code == 200
            assert rows == details.json()["messages"] == [
                {"id": message["id"], "roomId": room_id, "sender": "m1-peer", "text": "HTTP to WS"},
                {"id": ack["message_id"], "roomId": room_id, "sender": "m1-owner",
                 "text": "WS to HTTP", "reply_to": message["id"]},
            ]
            assert message == rows[0]
            passed("WebSocket commit/retry acknowledgements match ordered HTTP history and reply references")
            await observer.send(json.dumps({"type": "heartbeat", "timestamp": 123}))
            heartbeat = await receive(observer, "heartbeat_ack")
            assert heartbeat["timestamp"] == 123
            passed("heartbeat matches documented flat contract")
            await observer.send(json.dumps({"type": "leave_room", "room_id": room_id}))
            await receive(observer, "room_left")
            await http.post("/v1/messages", headers=owner, json={"roomId": room_id, "text": "offline history"})
            try:
                await asyncio.wait_for(observer.recv(), .2)
                raise AssertionError("Left room still received a message")
            except TimeoutError:
                # No frame before the deadline confirms leaving the room stopped delivery.
                pass
            passed("leave stops live delivery; HTTP retains recoverable history")
        for body in [{"roomId": room_id, "text": " "}, {"roomId": room_id, "text": "x" * 32769},
                     {"roomId": room_id, "text": "bad reply", "replyTo": "missing-message"},
                     {"roomId": room_id, "text": "bad key", "clientMessageId": " "}]:
            response = await http.post("/v1/messages", headers=owner, json=body)
            assert response.status_code == 400
        missing_history = await http.get("/v1/rooms/missing/messages", headers=owner)
        assert missing_history.status_code == 404
        passed("invalid text/reply/retry inputs and missing rooms fail explicitly")


async def run_cli(base: str, owner: str, *args: str, commands=(), success=True) -> bytes:
    with tempfile.TemporaryDirectory() as home:
        client = await asyncio.create_subprocess_exec(
            ROOT / "target/debug/nexis-cli", *args,
            env={"HOME": home, "NEXIS_SERVER": base, "NEXIS_CLI_TOKEN": owner, "NO_COLOR": "1"},
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.STDOUT,
        )
        try:
            output, _ = await asyncio.wait_for(client.communicate(("\n".join(commands) + "\n").encode()), 20)
        finally:
            if client.returncode is None:
                client.kill()
                await client.wait()
        assert (client.returncode == 0) == success and owner.encode() not in output
        history = Path(home) / ".nexis-cli-history"
        assert not history.exists() or owner.encode() not in history.read_bytes()
        return output


async def cli_http_checks(base: str, owner: str, peer: str) -> None:
    async with httpx.AsyncClient(base_url=base, headers={"Authorization": f"Bearer {owner}"}, trust_env=False) as http:
        await run_cli(base, owner, "create-room", "cli-http")
        rooms = (await http.get("/v1/rooms")).json()["rooms"]
        room, = [r["id"] for r in rooms if r["name"] == "cli-http"]
        await run_cli(base, owner, "send-message", room, "m1-owner", "first")
        mismatch = await run_cli(base, owner, "send-message", room, "m1-peer", "wrong identity", success=False)
        assert b"does not match" in mismatch
        history_path = f"/v1/rooms/{room}/messages"
        first, = (await http.get(history_path)).json()
        commands = [
            "login m1-owner", f"join-room {room}", f"invite-member {room} m1-peer",
            "send second", f"reply {first['id']} third", "join-room missing", "send after rejection",
            f"join-room {room}", "join-room", "send after incomplete join",
            f"join-room {room}", "login m1-peer", "send after failed login", "create-room after-failure",
            "login m1-owner", f"join-room {room}", "logout", "create-room logged-out", "exit",
        ]
        output = await run_cli(base, owner, commands=commands)
        assert b"invited" in output and b"does not match" in output and output.count(b"http status 401") == 2
        assert (await http.get(history_path, headers={"Authorization": f"Bearer {peer}"})).status_code == 200
        saved = (await http.get(history_path)).json()
        assert [(m["sender"], m["text"]) for m in saved] == [
            ("m1-owner", "first"), ("m1-owner", "second"), ("m1-owner", "third")
        ]
        assert saved[-1]["reply_to"] == first["id"]
        assert (await http.get("/v1/rooms")).json()["total"] == len(rooms)
    passed("HTTP CLI authenticates the member, invites, replies and clears failed or logged-out destinations")


async def cli_room_checks(base: str, ws_url: str, owner: str) -> None:
    async with httpx.AsyncClient(base_url=base, headers={"Authorization": f"Bearer {owner}"}, trust_env=False) as http:
        rooms = []
        for name in ("cli-first", "cli-second"):
            response = await http.post("/v1/rooms", json={"name": name})
            assert response.status_code == 201
            rooms.append(response.json()["id"])
        first, second = rooms
        commands = [
            "first", f"/join {second}", "second", "/join missing", "after rejection",
            f"/join {second}", f"/leave {second}", "after leave", f"/join {first}", "third",
            "/join", "after incomplete join", "/quit",
        ]
        output = await run_cli(base, owner, "ws", "--url", ws_url, "--token", owner, "--room", first,
                               commands=commands)
        for room, expected in [(first, ["first", "third"]), (second, ["second"])]:
            history = await http.get(f"/v1/rooms/{room}/messages")
            assert history.status_code == 200
            assert [(row["sender"], row["text"]) for row in history.json()] == [("m1-owner", text) for text in expected]
        assert output.count(b"Join a room before sending messages.") == 3
    passed("CLI sends only to confirmed rooms across joins, rejection, leave and re-entry")


async def cli_join_order_checks() -> None:
    fixture_token = "synthetic-cli-token"
    interleaved = (
        {"type": "room_joined", "room_id": "other"},
        {"type": "new_message", "room_id": "initial", "message_id": "incoming",
         "sender_id": "peer", "content": "interleaved message", "reply_to": None, "timestamp": 1},
    )
    for index, (events, accepted) in enumerate(product(permutations(interleaved), (True, False))):
        marker = f"join-order-marker-{index}"
        case = f"{[event['type'] for event in events]}, accepted={accepted}"
        connected = asyncio.get_running_loop().create_future()

        async def handler(ws):
            connected.set_result(ws)
            await ws.wait_closed()

        async with websockets.serve(handler, "127.0.0.1", 0) as server:
            port = server.sockets[0].getsockname()[1]
            async with asyncio.TaskGroup() as tasks:
                tasks.create_task(run_cli(
                    f"http://127.0.0.1:{port}", fixture_token,
                    "ws", "--url", f"ws://127.0.0.1:{port}/ws", "--token", fixture_token,
                    "--room", "initial", commands=("/join target", marker, "/join recovery", "/quit"),
                ))
                async with asyncio.timeout(5):
                    ws = await connected

                    async def expect(kind, **fields):
                        frame = json.loads(await ws.recv())
                        expected = {"type": kind, **fields}
                        assert frame == expected, f"{case}: expected {expected}, got {frame}"

                    async def reply(kind, **fields):
                        await ws.send(json.dumps({"type": kind, **fields}))

                    await expect("auth", token=f"Bearer {fixture_token}")
                    await reply("auth_success", member_id="member", member_type="human")
                    await expect("join_room", room_id="initial")
                    await reply("room_joined", room_id="initial")
                    await expect("join_room", room_id="target")
                    for event in events:
                        await ws.send(json.dumps(event))
                    if accepted:
                        await reply("room_joined", room_id="target")
                        await expect("send_message", room_id="target", content=marker,
                                     reply_to=None, client_message_id=None)
                        await reply("message_accepted", room_id="target", message_id="accepted",
                                    client_message_id=None)
                    else:
                        await reply("error", message="Room not found", code="NOT_FOUND")
                    await expect("join_room", room_id="recovery")
                    await reply("room_joined", room_id="recovery")
                    try:
                        extra = await ws.recv()
                    except ConnectionClosed:
                        pass
                    else:
                        raise AssertionError(f"{case}: unexpected frame after recovery join: {extra}")
    passed("synthetic CLI peer verifies routing across interleaved join confirmations and rejections")


async def python_sdk_checks(base: str, ws_url: str, tokens: dict[str, str]) -> None:
    async with NexisClient(base) as client, NexisClient(base) as peer:
        await client.authenticate(tokens["owner"])
        await peer.authenticate(tokens["peer"])
        room = await client.create_room(CreateRoomData("python-smoke", "synthetic"))
        rooms = await client.list_rooms()
        assert room.id in [item.id for item in rooms]
        await client.invite_member(room.id, "m1-peer")
        ws = WebSocketConnection(ws_url, tokens["owner"], room_id=room.id, reconnect_delay=.05)
        try:
            await ws.connect()
            stream = ws.messages()
            message = await peer.send_message(room.id, "python event", client_message_id="python-stable")
            event = await asyncio.wait_for(anext(stream), 5)
            assert event["message_id"] == message.id and event["content"] == message.text
            retry = await peer.send_message(room.id, "python event", client_message_id="python-stable")
            assert retry.id == message.id
            history = await client.get_messages(room.id)
            assert len(history) == 1
            passed("Python SDK auth/create/list/send/history/retry observe the live gateway")
            async with websockets.connect(ws_url) as replacement:
                await replacement.send(json.dumps({"type": "auth", "token": tokens["owner"]}))
                await receive(replacement, "auth_success")
            offline = await peer.send_message(room.id, "during disconnect")
            pending = asyncio.create_task(anext(stream))
            async with asyncio.timeout(5):
                while not ws.is_connected:
                    await asyncio.sleep(.02)
            # Wait for the old stream to detect its close and replace the transport.
            await asyncio.sleep(.1)
            after = await peer.send_message(room.id, "after reconnect", reply_to=message.id)
            event = await asyncio.wait_for(pending, 5)
            assert event["message_id"] == after.id
            history = await client.get_messages(room.id)
            assert [item.id for item in history] == [message.id, offline.id, after.id]
            assert after.reply_to == message.id
            passed("Python SDK reconnect reauthenticates/resubscribes and history fills the offline gap without duplicates")
            await stream.aclose()
        finally:
            await ws.close()
        assert not ws.is_connected
        passed("Python explicit close cancels reconnect")


async def main() -> None:
    commands = [
        ("typescript-sdk", ["node", "sdk/typescript/tests/live_gateway.cjs"]),
        ("web-client", ["pnpm", "--filter", "@wisdoverse/nexus-web", "exec", "vitest", "run",
                        "--config", "vitest.smoke.config.ts", "smoke/collaboration.test.ts"]),
        ("mobile-client", ["pnpm", "--filter", "@wisdoverse/nexus-mobile", "exec", "vitest", "run",
                           "--config", "vitest.smoke.config.ts", "smoke/collaboration.test.ts"]),
    ]
    reset_smoke_artifacts(ARTIFACTS, (name for name, _ in commands))
    secret = secrets.token_urlsafe(48)
    tokens = {"owner": token(secret, "m1-owner"), "peer": token(secret, "m1-peer"), "expired": token(secret, "m1-owner", exp=int(time.time()) - 1)}
    port = loopback_port()
    base, ws_url = f"http://127.0.0.1:{port}", f"ws://127.0.0.1:{port}/ws"
    env = {**os.environ, "JWT_SECRET": secret, "JWT_ISSUER": "nexis", "JWT_AUDIENCE": "nexis", "NEXIS_ENV": "development", "NEXIS_BIND_ADDR": f"127.0.0.1:{port}", "NEXIS_DEFAULT_PROVIDER": "mock", "RUST_LOG": "warn", "NEXIS_HTTPS_REDIRECT_ENABLED": "false", "NEXIS_SMOKE_URL": base, "NEXIS_SMOKE_WS_URL": ws_url,
           "NEXIS_SMOKE_TOKEN": tokens["owner"], "NEXIS_SMOKE_PEER_TOKEN": tokens["peer"], "NEXIS_SMOKE_EXPIRED_TOKEN": tokens["expired"], "VITE_API_BASE_URL": base + "/v1", "VITE_WS_URL": ws_url, "EXPO_PUBLIC_API_BASE_URL": base + "/v1"}
    # Do not inherit optional encryption or database configuration into the default-feature qualification.
    for name in ("NEXIS_ENCRYPTION_KEY", "NEXIS_DATABASE_PATH", "DATABASE_URL"):
        env.pop(name, None)
    report = {"schema_version": 1, "work_items": ["RD-001", "RD-002", "RD-003", "RD-004"], "gate": "QG-01", "commit_sha": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(), "working_tree_diff_sha256": hashlib.sha256(subprocess.check_output(["git", "diff", "HEAD"], cwd=ROOT)).hexdigest(), "platform": platform.platform(), "python": platform.python_version(), "configuration": "default features, single tenant, in-memory, isolated loopback gateway", "results": RESULTS, "passed": False}
    with (ARTIFACTS / "gateway.log").open("w") as gateway_log:
        gateway = subprocess.Popen([str(ROOT / "target/debug/nexis-gateway")], cwd=ROOT, env=env, stdout=gateway_log, stderr=subprocess.STDOUT)
        try:
            async with httpx.AsyncClient(trust_env=False) as client:
                async with asyncio.timeout(30):
                    while True:
                        if gateway.poll() is not None:
                            raise RuntimeError("Isolated gateway exited before readiness")
                        try:
                            if (await client.get(base + "/health", timeout=1)).text == "OK": break
                        except httpx.TransportError:
                            # The isolated gateway is still starting; retry until ready or deadline.
                            pass
                        await asyncio.sleep(.05)
            await protocol_checks(base, ws_url, tokens, secret)
            await cli_room_checks(base, ws_url, tokens["owner"])
            await cli_http_checks(base, tokens["owner"], tokens["peer"])
            await cli_join_order_checks()
            await python_sdk_checks(base, ws_url, tokens)
            for name, command in commands:
                await run_client_smoke(
                    name, command, cwd=ROOT, env=env, artifacts=ARTIFACTS,
                    credentials=(secret, *tokens.values()), timeout=60,
                )
                passed(f"{name} real-gateway collaboration suite")
            report["passed"] = True
        except Exception as error:
            report["failure"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            gateway.terminate()
            try: gateway.wait(timeout=5)
            except subprocess.TimeoutExpired:
                gateway.kill()
                gateway.wait()
            report["sample_count"] = len(RESULTS)
            (ARTIFACTS / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"M1 acceptance passed: {len(RESULTS)} scenario groups; artifacts/m1/summary.json", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("M1 smoke checks require assertions; do not use Python -O or PYTHONOPTIMIZE")
    run_smoke(main)
