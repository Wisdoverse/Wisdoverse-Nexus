"""Generated traces for bounded agent event observation."""
import asyncio
from email.utils import formatdate
from itertools import product
from types import SimpleNamespace
from unittest import IsolatedAsyncioTestCase
from unittest.mock import patch

import httpx
from nexis import NexisClient

WALL_TIME = 1_800_000_000


def event_log(terminal):
    return [{"sequence": n, "kind": "delta", "text": f"token-{n}"} for n in range(1, 6)] + [
        {"sequence": 6, "kind": terminal},
    ]


def page(events, status="running"):
    return httpx.Response(200, json={"events": events, "status": status})


def throttle(retry_after):
    return httpx.Response(429, headers={"Retry-After": retry_after})


class AgentObservationTest(IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.client = NexisClient("https://example.test")
        self.addAsyncCleanup(self.client.close)

    async def observe(self, responses, *, timeout=40, expires=False):
        elapsed = 0.0
        polls = []
        events = []

        async def advance(seconds):
            nonlocal elapsed
            self.assertGreaterEqual(seconds, 0)
            elapsed += seconds

        def transport(request):
            if request.url.path == "/v1/auth/session":
                return httpx.Response(200, json={"memberId": "synthetic", "memberType": "human", "expiresAt": 123})
            self.assertEqual(request.url.path, "/v1/rooms/room/agent-runs/run/events")
            self.assertLess(elapsed, timeout, "Event read exceeded the observation budget")
            self.assertLess(len(polls), len(responses), "Unexpected event read")
            response = responses[len(polls)]
            polls.append((int(request.url.params["after"]), elapsed))
            return response

        await self.client._client.aclose()
        self.client._client = httpx.AsyncClient(
            base_url=self.client.base_url, transport=httpx.MockTransport(transport),
        )
        await self.client.authenticate("synthetic")

        async def collect():
            async for event in self.client.observe_agent_run("room", "run", timeout=timeout):
                events.append(event)

        with patch.multiple(
            "nexis.client",
            asyncio=SimpleNamespace(wait_for=asyncio.wait_for, sleep=advance),
            time=SimpleNamespace(monotonic=lambda: elapsed, time=lambda: WALL_TIME + elapsed),
        ):
            if expires:
                with self.assertRaises(TimeoutError):
                    await collect()
                self.assertEqual(elapsed, timeout)
            else:
                await collect()
                self.assertEqual(elapsed, polls[-1][1], "The terminal page ended observation")
        self.assertEqual(len(polls), len(responses))
        return events, polls

    async def test_generated_pages_emit_the_source_log_once_with_bounded_pacing(self):
        retry_options = ((), ("2", "3"), ("2", formatdate(WALL_TIME + 7, usegmt=True)))
        for head, overlap, terminal, retries in product(
            (2, 3), (1, 2), ("completed", "failed", "cancelled"), retry_options,
        ):
            with self.subTest(head=head, overlap=overlap, terminal=terminal, retries=retries):
                source = event_log(terminal)
                responses = [
                    page(source[:head]), page([]), *(throttle(value) for value in retries),
                    page(source[head - overlap:4]), page(source[4 - overlap:], terminal),
                ]
                events, polls = await self.observe(responses)
                self.assertEqual(events, source)
                cursors, times = zip(*polls)
                self.assertEqual(cursors, (0, head, *(head for _ in retries), head, 4))
                self.assertEqual(times[:3], (0, 1, 2))
                self.assertEqual(times[-1] - times[-2], 1)
                if retries:
                    self.assertGreaterEqual(times[3] - times[2], 2)
                    if retries[1] == "3":
                        self.assertGreaterEqual(times[4] - times[3], 3)
                    else:
                        self.assertGreaterEqual(times[4], 7)

    async def test_generated_consecutive_rate_limits_stop_at_the_observation_budget(self):
        for prefix, timeout in product((0, 2), (4, 6)):
            with self.subTest(prefix=prefix, timeout=timeout):
                observed_prefix = event_log("completed")[:prefix]
                responses = [page(observed_prefix)] if prefix else []
                responses.extend((throttle("2"), throttle("120")))
                events, polls = await self.observe(responses, timeout=timeout, expires=True)
                self.assertEqual(events, observed_prefix)
                self.assertEqual([cursor for cursor, _ in polls], [0, prefix, prefix] if prefix else [0, 0])
                self.assertGreaterEqual(polls[-1][1] - polls[-2][1], 2)
