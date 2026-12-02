"""Verify saved provider receipts with synthetic gateway responses."""

from contextlib import asynccontextmanager, chdir, nullcontext, redirect_stdout
from io import StringIO
from itertools import product
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import IsolatedAsyncioTestCase
from unittest.mock import patch

import httpx
from nexis import NexisClient

import real_provider


FIXTURE_ENV = {
    "NEXIS_REAL_PROVIDER_SMOKE": "true",
    "NEXIS_REAL_GATEWAY_URL": "https://example.test",
    "NEXIS_REAL_SMOKE_TOKEN": "synthetic-provider-test-token",
    "NEXIS_REAL_MODEL_NAME": "synthetic-model",
    "NEXIS_REAL_PRICE_DATE": "2026-01-01",
    "NEXIS_REAL_INPUT_USD_PER_MILLION": "2",
    "NEXIS_REAL_OUTPUT_USD_PER_MILLION": "3",
    "NEXIS_REAL_COST_BUDGET_USD": "1",
}


class RealProviderReceiptTest(IsolatedAsyncioTestCase):
    async def verify_receipt(self, status, code, missing_usage, measurements, cleanup_status):
        input_tokens, output_tokens, latency_ms = measurements
        usage = {
            "inputTokens": None if missing_usage else input_tokens,
            "outputTokens": output_tokens,
            "outputBytes": output_tokens * 4,
            "toolCalls": 0,
        }
        run_path = "/v1/rooms/fixture-room/agent-runs"
        answer = "Use a blue cover, as recorded in fixture-source."
        responses = {
            ("GET", "/v1/auth/session"): httpx.Response(
                200, json={"memberId": "fixture-owner", "memberType": "human", "expiresAt": 123},
            ),
            ("POST", "/v1/rooms"): httpx.Response(201, json={"id": "fixture-room", "name": "Synthetic"}),
            ("POST", "/v1/messages"): httpx.Response(201, json={
                "id": "fixture-source", "roomId": "fixture-room", "sender": "fixture-owner", "text": "Blue cover",
            }),
            ("GET", "/v1/rooms/fixture-room/agents"): httpx.Response(200, json={"enabled": True}),
            ("POST", run_path): httpx.Response(202, json={"id": "fixture-run"}),
            ("GET", f"{run_path}/fixture-run/events"): httpx.Response(200, json={
                "events": [{"sequence": 1, "kind": status}], "status": status,
            }),
            ("GET", f"{run_path}/fixture-run"): httpx.Response(200, json={
                "status": status, "errorCode": code, "latencyMs": latency_ms,
                "answer": answer if status == "completed" else None,
                "usage": {key: value for key, value in usage.items() if value is not None},
            }),
            ("DELETE", "/v1/rooms/fixture-room"): httpx.Response(cleanup_status),
        }
        calls = []

        def respond(request):
            route = (request.method, request.url.path)
            calls.append(route)
            return responses[route]

        @asynccontextmanager
        async def fixture_client(url):
            async with NexisClient(url) as client:
                await client._client.aclose()
                client._client = httpx.AsyncClient(base_url=url, transport=httpx.MockTransport(respond))
                yield client

        verified = status == "completed" and not missing_usage
        cleaned = cleanup_status == 204
        failure = None if verified and cleaned else (httpx.HTTPStatusError if verified else RuntimeError)
        outcome = nullcontext() if failure is None else self.assertRaises(failure)
        with TemporaryDirectory() as temporary, chdir(temporary), patch.dict(os.environ, FIXTURE_ENV), \
                patch.object(real_provider, "NexisClient", fixture_client), redirect_stdout(StringIO()):
            with outcome:
                await real_provider.main()
            raw = Path("artifacts/real-provider/summary.json").read_text(encoding="utf-8")
        report = json.loads(raw)

        self.assertEqual(calls, list(responses))
        self.assertEqual(report["passed"], verified and cleaned)
        self.assertEqual(report["run_status"], status)
        self.assertEqual(report["gateway_error_code"], code)
        self.assertEqual(report["usage"], usage)
        self.assertEqual(report["latency_ms"], latency_ms)
        self.assertNotIn(FIXTURE_ENV["NEXIS_REAL_SMOKE_TOKEN"], raw)
        self.assertNotIn(answer, raw)
        expected_cleanup = {"passed": cleaned}
        if not cleaned:
            expected_cleanup.update(failure_type="HTTPStatusError", status=cleanup_status)
        self.assertEqual(report["room_cleanup"], expected_cleanup)
        if verified:
            self.assertTrue(report["synthetic_grounding_passed"])
            self.assertEqual(report["estimated_cost_usd"], (input_tokens * 2 + output_tokens * 3) / 1_000_000)
        if failure is None:
            self.assertNotIn("stage", report)
            self.assertNotIn("failure_type", report)
        else:
            self.assertEqual(report["stage"], "cleanup" if verified else "terminal_result")
            self.assertEqual(report["failure_type"], failure.__name__)
            self.assertEqual(report.get("status"), cleanup_status if verified else None)

    async def test_generated_terminal_receipts_preserve_result_and_cleanup_evidence(self):
        outcomes = (
            ("completed", None, False),
            ("completed", None, True),
            ("failed", "AGENT_PROVIDER_FAILED", False),
            ("failed", "AGENT_TIMEOUT", True),
        )
        for (status, code, missing_usage), measurements, cleanup_status in product(
            outcomes, ((0, 0, 1), (32, 7, 419)), (204, 503),
        ):
            with self.subTest(status=status, code=code, missing_usage=missing_usage,
                              measurements=measurements, cleanup_status=cleanup_status):
                await self.verify_receipt(status, code, missing_usage, measurements, cleanup_status)
