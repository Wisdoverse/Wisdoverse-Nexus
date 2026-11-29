"""Regression tests for bounded agent event observation."""
from unittest import IsolatedAsyncioTestCase
from unittest.mock import AsyncMock, patch

import httpx
from nexis import NexisClient


class AgentObservationTest(IsolatedAsyncioTestCase):
    async def test_honors_retry_after_and_preserves_exclusive_cursor(self):
        cursors = []

        def transport(request):
            if request.url.path == "/v1/auth/session":
                return httpx.Response(200, json={"memberId": "synthetic", "memberType": "human", "expiresAt": 123})
            cursors.append(request.url.params["after"])
            if len(cursors) == 1:
                return httpx.Response(200, json={"events": [{"sequence": 1}], "status": "running"})
            if len(cursors) == 2:
                return httpx.Response(429, headers={"Retry-After": "3"})
            return httpx.Response(200, json={
                "events": [{"sequence": 1}, {"sequence": 2}], "status": "completed",
            })

        async with NexisClient("https://example.test") as client:
            await client._client.aclose()
            client._client = httpx.AsyncClient(base_url=client.base_url, transport=httpx.MockTransport(transport))
            await client.authenticate("synthetic")
            with patch("nexis.client.asyncio.sleep", new_callable=AsyncMock) as delay:
                events = [event async for event in client.observe_agent_run("room", "run")]
        self.assertEqual([event["sequence"] for event in events], [1, 2])
        self.assertEqual(cursors, ["0", "1", "1"])
        self.assertEqual([call.args[0] for call in delay.await_args_list], [1, 3])

    async def test_rate_limit_wait_obeys_observation_budget(self):
        async with NexisClient("https://example.test") as client:
            request = httpx.Request("GET", "https://example.test")
            response = httpx.Response(429, headers={"Retry-After": "120"}, request=request)
            with (
                patch.object(client, "get_agent_events", side_effect=httpx.HTTPStatusError(
                    "rate limited", request=request, response=response,
                )) as read,
                patch("nexis.client.time") as clock,
                patch("nexis.client.asyncio.sleep", new_callable=AsyncMock) as delay,
            ):
                clock.monotonic.side_effect = [0, 0, 0, 5]
                with self.assertRaises(TimeoutError):
                    await anext(client.observe_agent_run("room", "run", timeout=5))
                read.assert_awaited_once_with("room", "run", 0)
                delay.assert_awaited_once_with(5)
