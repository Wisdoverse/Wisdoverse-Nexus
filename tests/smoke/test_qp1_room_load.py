from array import array
import asyncio
import json
import unittest
from unittest.mock import patch

import httpx

from qp1_room_load import (
    ROOMS, WRITE_RATE, HttpResults, Subscriber, Workload, http_report, payload,
)


class Qp1AccountingTest(unittest.IsolatedAsyncioTestCase):
    async def test_expired_slots_keep_the_full_planned_denominator(self):
        workload = Workload([], self.fail, "", "synthetic-secret", warmup=1, duration=1)
        workload.clock = lambda: 10.0
        await workload.schedule("write", WRITE_RATE, None)
        report = http_report([workload.phases["measurement"]["write"]])
        self.assertEqual(report["planned"], WRITE_RATE)
        self.assertEqual(report["outcomes"], {"expired_before_attempt": WRITE_RATE})
        self.assertEqual(report["not_attempted"], WRITE_RATE)
        self.assertEqual(report["planned_success_fraction"], 0)

    async def test_http_success_after_scheduled_deadline_keeps_both_denominators(self):
        result = HttpResults(4, late_launches=1)
        result.outcomes.update(success=1, timeout=1, unexpected_status=1, in_flight_limit=1)
        result.delays.extend([0.75, 0, 0])
        result.latencies.append(1.5)
        result.scheduled_latencies.append(2.25)
        result.statuses.update({200: 1, 503: 1})
        report = http_report([result])
        self.assertEqual(report["attempted"], 3)
        self.assertEqual(report["good_within_2s_of_attempt"], 1)
        self.assertEqual(report["good_within_2s_of_schedule"], 0)
        self.assertEqual(report["launched_after_next_slot"], 1)
        self.assertEqual(report["successful_http_latency"]["p99_ms"], 1500)
        self.assertEqual(report["status_counts"][503], 1)

    async def test_subscriber_delivery_partitions_include_unconfirmed_writes(self):
        workload = Workload([], self.fail, "", "synthetic-secret", warmup=1, duration=2)
        workload.start = 100
        sub = Subscriber(0, 0, None, array("d", [0]) * (workload.writes // ROOMS), [None] * (workload.writes // ROOMS))
        workload.subscribers.append(sub)
        sub.duplicates = 1
        for offset in range(6):
            index = WRITE_RATE + ROOMS * offset
            sent = workload.start + index / WRITE_RATE
            workload.sent_at[index] = sent
            if offset != 1 and offset != 5:
                workload.ack_ids[index] = f"ack-{index}"
            if offset < 4:
                sub.arrivals[index // ROOMS] = sent + (3 if offset == 2 else 1)
                sub.message_ids[index // ROOMS] = f"ack-{index}" if offset != 3 else "wrong-id"
        result = workload.deliveries()["subscribers"]["0/0"]
        self.assertEqual(result["planned_deliveries"], 10)
        self.assertEqual(result["received_by_schedule_deadline"], 2)
        self.assertEqual(result["received_after_schedule_deadline"], 1)
        self.assertEqual(result["received_without_http_ack"], 1)
        self.assertEqual(result["ack_id_mismatch"], 1)
        self.assertEqual(result["missing_confirmed_write"], 1)
        self.assertEqual(result["missing_unconfirmed_write"], 1)
        self.assertEqual(result["write_not_attempted"], 4)
        self.assertEqual(result["duplicate_frames"], 1)

    def test_payload_has_exactly_one_kib_and_unique_content(self):
        self.assertEqual(len(payload(105000).encode("utf-8")), 1024)
        self.assertNotEqual(payload(1), payload(2))


class Qp1ReadValidationTest(unittest.IsolatedAsyncioTestCase):
    def workload(self, *handlers, replacement=None):
        def make_client(handler=replacement):
            http = httpx.AsyncClient(base_url="http://example.test", transport=httpx.MockTransport(handler))
            self.addAsyncCleanup(http.aclose)
            return http

        clients = [make_client(handler) for handler in handlers]
        workload = Workload(clients, make_client, "", "synthetic-secret", warmup=1, duration=3, write_rate=ROOMS)
        workload.rooms = [f"room-{room}" for room in range(ROOMS)]
        return workload

    def message(self, index):
        room = index % ROOMS
        return {"id": f"message-{index}", "roomId": f"room-{room}", "sender": f"qp1-{room}-0",
                "text": payload(index)}

    async def request(self, workload, kind, index):
        result = HttpResults(1)
        await workload.request(kind, index, workload.clock(), result)
        return http_report([result])

    async def test_overlapping_requests_use_distinct_clients_and_return_them(self):
        started = [asyncio.Event(), asyncio.Event()]
        finish = asyncio.Event()
        calls = []

        def transport(client):
            async def respond(request):
                index = int(json.loads(request.content)["text"].split(":")[1])
                calls.append((index, client))
                if index < len(started):
                    started[index].set()
                    await finish.wait()
                if index == 2:
                    raise httpx.ReadTimeout("synthetic timeout")
                if index == 3:
                    raise httpx.ConnectError("synthetic transport failure")
                return httpx.Response(201, json=self.message(index))
            return respond

        workload = self.workload(transport(0), transport(1), replacement=transport(2))
        interrupted = workload.clients[0]
        async with asyncio.timeout(5), asyncio.TaskGroup() as tasks:
            held = tasks.create_task(self.request(workload, "write", 0))
            await started[0].wait()
            cancelled = tasks.create_task(self.request(workload, "write", 1))
            await started[1].wait()
            held_client, cancelled_client = (client for _, client in calls)
            self.assertNotEqual(held_client, cancelled_client)
            cancelled.cancel()
            with self.assertRaises(asyncio.CancelledError):
                await cancelled
            self.assertTrue(interrupted.is_closed)
            for index, outcome in enumerate(("timeout", "transport_error", "success", "success"), 2):
                report = await self.request(workload, "write", index)
                self.assertEqual(report["outcomes"], {outcome: 1})
            finish.set()

        self.assertEqual(held.result()["outcomes"], {"success": 1})
        self.assertEqual(calls, [(0, held_client), (1, cancelled_client)] + [(index, 2) for index in range(2, 6)])
        self.assertEqual(len(workload.clients), 2)

    async def test_cancelled_response_close_does_not_block_later_requests(self):
        requests = []

        async def serve(reader, writer):
            try:
                while True:
                    headers = await reader.readuntil(b"\r\n\r\n")
                    requests.append(headers.split(b" ", 2)[1])
                    writer.write(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]")
                    await writer.drain()
            except (asyncio.IncompleteReadError, OSError):
                pass
            finally:
                writer.close()
                await writer.wait_closed()

        timer = asyncio.timeout(None)

        async def add_trace(request):
            async def trace(event, _):
                if event == "http11.response_closed.started":
                    timer.reschedule(asyncio.get_running_loop().time())

            request.extensions["trace"] = trace

        listener = await self.enterAsyncContext(await asyncio.start_server(serve, "127.0.0.1", 0))
        port = listener.sockets[0].getsockname()[1]
        limits = httpx.Limits(max_connections=1, max_keepalive_connections=1)

        def make_client():
            http = httpx.AsyncClient(base_url=f"http://127.0.0.1:{port}", trust_env=False,
                                     timeout=0.5, limits=limits)
            self.addAsyncCleanup(http.aclose)
            return http

        original = make_client()
        original.event_hooks["request"].append(add_trace)
        workload = Workload([original], make_client, "", "synthetic-secret", warmup=1, duration=1)
        workload.rooms[:3] = ["room-0", "room-1", "room-2"]

        with patch.object(asyncio, "timeout_at", return_value=timer):
            first = await self.request(workload, "history", 1)
        self.assertEqual(first["outcomes"], {"timeout": 1})
        for index in (3, 5):
            report = await self.request(workload, "history", index)
            self.assertEqual(report["outcomes"], {"success": 1})
        self.assertEqual(requests, [b"/v1/rooms/room-0/messages", b"/v1/rooms/room-1/messages",
                                    b"/v1/rooms/room-2/messages"])
        self.assertTrue(original.is_closed)
        self.assertEqual(len(workload.clients), 1)

    async def test_only_first_valid_ack_can_claim_an_id(self):
        for pair in ((0, ROOMS), (ROOMS, 2 * ROOMS), (ROOMS, ROOMS + 1)):
            for first, last in (pair, pair[::-1]):
                for reuse in (False, True):
                    with self.subTest(first=first, last=last, reuse=reuse):
                        messages = [self.message(first), self.message(last)]
                        if reuse:
                            messages[1]["id"] = messages[0]["id"]
                        responses = iter(messages)
                        accepted = messages[:1] if reuse else messages

                        def respond(request):
                            if request.method == "POST":
                                return httpx.Response(201, json=next(responses))
                            room_id = request.url.path.split("/")[3]
                            return httpx.Response(200, json=[m for m in accepted if m["roomId"] == room_id])

                        workload = self.workload(respond)
                        result = HttpResults(2)
                        for index in (first, last):
                            await workload.request("write", index, workload.clock(), result)

                        report = http_report([result])
                        outcomes = {"success": 1, "invalid_write_ack": 1} if reuse else {"success": 2}
                        self.assertEqual(report["outcomes"], outcomes)
                        self.assertEqual(report["status_counts"], {201: 2})
                        self.assertEqual(report["planned"], 2)
                        self.assertEqual(report["attempted"], 2)
                        self.assertEqual(report["planned_success_fraction"], len(accepted) / 2)
                        self.assertEqual(report["attempted_success_fraction"], len(accepted) / 2)
                        for room in {first % ROOMS, last % ROOMS}:
                            history = await self.request(workload, "history", 2 * room + 1)
                            self.assertEqual(history["outcomes"], {"success": 1})

    async def test_invalid_or_failed_writes_do_not_claim_an_id(self):
        messages = [dict(self.message(i * ROOMS), id="shared-id") for i in range(3)]
        responses = iter([
            httpx.Response(201, json=dict(messages[0], sender="wrong-sender")),
            httpx.Response(503, json=messages[1]),
            httpx.Response(201, json=messages[2]),
        ])
        workload = self.workload(lambda _: next(responses))
        for i, outcome in enumerate(("invalid_write_ack", "unexpected_status", "success")):
            report = await self.request(workload, "write", i * ROOMS)
            self.assertEqual(report["outcomes"], {outcome: 1})

    async def test_delivery_checks_ids_against_acks_received_after_the_frames(self):
        warmup, conflict, unconfirmed = [self.message(i * ROOMS) for i in range(3)]
        conflict["id"] = warmup["id"]
        warmup_started, finish_warmup = asyncio.Event(), asyncio.Event()

        async def respond(request):
            if json.loads(request.content)["text"] == warmup["text"]:
                warmup_started.set()
                await finish_warmup.wait()
                return httpx.Response(201, json=warmup)
            return httpx.Response(503)

        async def frames():
            for message in (conflict, unconfirmed, conflict):
                yield json.dumps({"type": "new_message", "message_id": message["id"],
                                  "room_id": message["roomId"], "sender_id": message["sender"],
                                  "content": message["text"]})

        workload = self.workload(respond, respond)
        workload.start = workload.clock()
        slots = workload.writes // ROOMS
        sub = Subscriber(0, 0, frames(), array("d", [0]) * slots, [None] * slots)
        workload.subscribers.append(sub)
        async with asyncio.timeout(5), asyncio.TaskGroup() as tasks:
            tasks.create_task(self.request(workload, "write", 0))
            await warmup_started.wait()
            await self.request(workload, "write", ROOMS)
            await self.request(workload, "write", 2 * ROOMS)
            await workload.observe(sub)
            finish_warmup.set()
        report = workload.deliveries()
        self.assertEqual(report["arrival_samples"], 1)
        self.assertEqual(report["totals"]["received_without_http_ack"], 1)
        self.assertEqual(report["totals"]["unconfirmed_write"], 2)
        self.assertEqual(report["totals"]["ack_id_mismatch"], 1)
        self.assertEqual(report["totals"]["duplicate_frames"], 1)
        self.assertEqual(report["totals"]["invalid_frames_including_warmup"], 0)

    async def test_room_list_checks_the_fixture_and_preserves_http_counts(self):
        room = {"id": "room-0", "name": "qp1-room-0"}
        for label, body, valid in (
            ("fixture", {"rooms": [room], "total": 1}, True),
            ("empty", {"rooms": [], "total": 0}, False),
            ("wrong id", {"rooms": [dict(room, id="room-9")], "total": 1}, False),
            ("wrong name", {"rooms": [dict(room, name="wrong")], "total": 1}, False),
            ("extra room", {"rooms": [room, room], "total": 2}, False),
            ("wrong total", {"rooms": [room], "total": 2}, False),
            ("boolean total", {"rooms": [room], "total": True}, False),
            ("wrong shape", [room], False),
            ("invalid JSON", None, False),
        ):
            with self.subTest(label=label):
                response = httpx.Response(200, json=body) if body is not None else httpx.Response(200, content=b"{")
                report = await self.request(self.workload(lambda _: response), "room_list", 0)
                self.assertEqual(report["outcomes"], {"success" if valid else "invalid_read_response": 1})
                self.assertEqual(report["status_counts"], {200: 1})
                self.assertEqual(report["attempted"], 1)
                self.assertEqual(report["planned"], 1)
                self.assertEqual(report["good_within_2s_of_attempt"], int(valid))

    async def test_history_checks_each_entry_and_covers_all_prior_acks(self):
        first, second, unacknowledged = [self.message(i * ROOMS) for i in range(3)]
        other = self.message(1)
        # Both rooms have ACK ordinal one. Only the payload sequence binds it to a room.
        substituted = dict(other, roomId=first["roomId"], sender=first["sender"])
        for label, body, valid in (
            ("reversed", [second, first], True),
            ("empty", [], False),
            ("omitted warm-up", [second, unacknowledged], False),
            ("with unacknowledged", [first, second, unacknowledged], True),
            ("wrong id", [dict(first, id="unknown"), second], False),
            ("wrong room", [dict(first, roomId="room-1"), second], False),
            ("wrong sender", [dict(first, sender="qp1-0-1"), second], False),
            ("wrong size", [dict(first, text=first["text"][:-1]), second], False),
            ("corrupt text", [dict(first, text=first["text"][:-1] + "y"), second], False),
            ("malformed row", [None, second], False),
            ("duplicate sequence", [first, second, unacknowledged, dict(unacknowledged, id="other")], False),
            ("duplicate id", [first, second, dict(unacknowledged, id=first["id"])], False),
            ("other room's id", [first, second, dict(unacknowledged, id=other["id"])], False),
            ("unattempted", [first, second, self.message(3 * ROOMS)], False),
            ("cross room", [substituted, second], False),
            ("invalid envelope", {"messages": [first, second]}, False),
            ("invalid JSON", None, False),
        ):
            with self.subTest(label=label):
                writes = iter([(201, first), (201, second), (503, unacknowledged), (201, other)])

                def respond(request):
                    if request.method == "POST":
                        status, message = next(writes)
                        return httpx.Response(status, json=message)
                    return httpx.Response(200, json=body) if body is not None else httpx.Response(200, content=b"{")

                workload = self.workload(respond)
                await self.request(workload, "write", 0)
                await self.request(workload, "write", ROOMS)
                await self.request(workload, "write", 2 * ROOMS)
                foreign = await self.request(workload, "write", 1)
                self.assertEqual(foreign["outcomes"], {"success": 1})
                report = await self.request(workload, "history", 1)
                self.assertEqual(report["outcomes"], {"success" if valid else "invalid_read_response": 1})
                self.assertEqual(report["status_counts"], {200: 1})
                self.assertEqual(report["good_within_2s_of_schedule"], int(valid))

    def timed_workload(self, elapsed, status, body, *following):
        now = int(asyncio.get_running_loop().time()) + 1

        class TimedResponse(httpx.Response):
            def json(self):
                nonlocal now
                value = super().json()
                now += elapsed
                return value

        responses = iter((TimedResponse(status, json=body), *following))
        workload = self.workload(lambda _: next(responses))
        workload.clock = lambda: now
        return workload

    deadline_cases = ((1.99, "success", 1, 1990), (2.0, "success", 1, 2000), (2.01, "timeout", 0, None))

    def assert_timing(self, report, status, outcome, good, p99_ms):
        self.assertEqual(report["outcomes"], {outcome: 1})
        self.assertEqual(report["status_counts"], {status: 1})
        self.assertEqual((report["attempted"], report["planned"]), (1, 1))
        self.assertEqual(report["good_within_2s_of_attempt"], good)
        self.assertEqual(report["good_within_2s_of_schedule"], good)
        self.assertEqual(report["successful_http_latency"]["p99_ms"], p99_ms)
        self.assertEqual(report["successful_schedule_to_response"]["p99_ms"], p99_ms)

    async def test_history_deadline_includes_json_decoding(self):
        for elapsed, outcome, good, p99_ms in self.deadline_cases:
            with self.subTest(elapsed=elapsed):
                workload = self.timed_workload(elapsed, 200, [])
                report = await self.request(workload, "history", 1)
                self.assert_timing(report, 200, outcome, good, p99_ms)

    async def test_write_ack_owns_id_even_after_deadline(self):
        message = self.message(ROOMS)
        conflict = dict(self.message(2 * ROOMS), id=message["id"])
        for elapsed, outcome, good, p99_ms in self.deadline_cases:
            with self.subTest(elapsed=elapsed):
                workload = self.timed_workload(
                    elapsed, 201, message, httpx.Response(200, json=[]),
                    httpx.Response(201, json=conflict), httpx.Response(200, json=[message]),
                )
                report = await self.request(workload, "write", ROOMS)
                self.assert_timing(report, 201, outcome, good, p99_ms)
                omitted = await self.request(workload, "history", 1)
                self.assertEqual(omitted["outcomes"], {"invalid_read_response": 1})
                reused = await self.request(workload, "write", 2 * ROOMS)
                self.assertEqual(reused["outcomes"], {"invalid_write_ack": 1})
                included = await self.request(workload, "history", 1)
                self.assertEqual(included["outcomes"], {"success": 1})

    async def test_overlapping_history_requires_only_prior_acks_and_checks_known_ids(self):
        for label, ack_status, wait_for_ack, include, valid in (
            ("concurrent ACK may be absent", 201, True, None, True),
            ("pending write may appear", 201, False, "correct", True),
            ("concurrent ACK must match if present", 201, True, "wrong", False),
            ("unacknowledged write may appear", 503, True, "correct", True),
        ):
            pending, prior = self.message(0), self.message(ROOMS)
            write_started, read_started = asyncio.Event(), asyncio.Event()
            finish_write, finish_read = asyncio.Event(), asyncio.Event()

            async def respond(request):
                if request.method == "POST":
                    if prior["text"].encode() in request.content:
                        return httpx.Response(201, json=prior)
                    write_started.set()
                    await finish_write.wait()
                    return httpx.Response(ack_status, json=pending)
                read_started.set()
                await finish_read.wait()
                body = [prior]
                if include is not None:
                    body.insert(0, dict(pending, id="wrong") if include == "wrong" else pending)
                return httpx.Response(200, json=body)

            workload = self.workload(respond, respond)
            async with asyncio.timeout(5), asyncio.TaskGroup() as tasks:
                write = tasks.create_task(self.request(workload, "write", 0))
                await write_started.wait()
                await self.request(workload, "write", ROOMS)
                read = tasks.create_task(self.request(workload, "history", 1))
                await read_started.wait()
                if wait_for_ack:
                    finish_write.set()
                    await write
                finish_read.set()
                report = await read
                finish_write.set()
            with self.subTest(label=label):
                self.assertEqual(report["outcomes"], {"success" if valid else "invalid_read_response": 1})

    async def test_malformed_write_ack_keeps_its_own_outcome(self):
        workload = self.workload(lambda _: httpx.Response(201, content=b"{"))
        report = await self.request(workload, "write", 0)
        self.assertEqual(report["outcomes"], {"invalid_write_ack": 1})
        self.assertEqual(report["status_counts"], {201: 1})

    async def test_empty_history_is_valid_before_the_first_ack(self):
        workload = self.workload(lambda _: httpx.Response(200, json=[]))
        report = await self.request(workload, "history", 1)
        self.assertEqual(report["outcomes"], {"success": 1})
