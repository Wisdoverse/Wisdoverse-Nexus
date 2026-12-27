"""Regression checks for client smoke artifacts with synthetic subprocesses."""
import asyncio
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from smoke_support import reset_smoke_artifacts, run_client_smoke


class ClientSmokeArtifacts(unittest.IsolatedAsyncioTestCase):
    def test_termination_reaps_the_running_client(self):
        worker = """import os, signal, sys, time
from pathlib import Path
Path('pid').write_text(str(os.getpid()))
os.kill(int(sys.argv[1]), signal.SIGTERM)
time.sleep(15)
"""
        runner = """import asyncio, os, sys
from pathlib import Path
from smoke_support import run_client_smoke, run_smoke
async def main():
    command = [sys.executable, '-c', sys.argv[1], str(os.getpid())]
    await run_client_smoke('web', command, cwd=Path.cwd(), env={},
                           artifacts=Path.cwd(), credentials=(), timeout=12)
try:
    run_smoke(main)
except asyncio.CancelledError:
    print('cancelled')
"""
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(
                [sys.executable, "-B", "-c", runner, worker], cwd=directory,
                env={"PYTHONPATH": str(Path(__file__).resolve().parent)},
                check=True, capture_output=True, text=True, timeout=10,
            )
            self.assertEqual(result.stdout.strip(), "cancelled")
            with self.assertRaises(ProcessLookupError):
                os.kill(int((Path(directory) / "pid").read_text()), 0)

    async def test_failed_run_replaces_previous_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            artifacts = Path(directory)
            web_log = artifacts / "web.log"
            mobile_log = artifacts / "mobile.log"
            summary = artifacts / "summary.json"
            gateway_log = artifacts / "gateway.log"
            unrelated = artifacts / "keep.txt"
            secret = "synthetic-client-secret"
            options = {
                "cwd": artifacts, "env": {"SMOKE_VALUE": secret},
                "artifacts": artifacts, "credentials": (secret,),
            }
            print_secret = "import os; print(os.environ['SMOKE_VALUE'], flush=True)"
            success = [sys.executable, "-c", print_secret]

            await run_client_smoke("web", success, **options, timeout=5)
            await run_client_smoke("mobile", success, **options, timeout=5)
            self.assertEqual(web_log.read_text(), "[REDACTED]\n")
            for path in (summary, gateway_log, unrelated):
                path.write_text("previous")

            reset_smoke_artifacts(artifacts, ("web", "mobile"))
            for path in (web_log, mobile_log, summary, gateway_log):
                self.assertFalse(path.exists())
            self.assertEqual(unrelated.read_text(), "previous")

            failure = [sys.executable, "-c", print_secret + "; raise SystemExit(1)"]
            with self.assertRaisesRegex(RuntimeError, "web failed"):
                await run_client_smoke("web", failure, **options, timeout=5)
            self.assertEqual(web_log.read_text(), "[REDACTED]\n")

            timeout = ["/bin/sh", "-c", 'echo "$SMOKE_VALUE"; sleep 30 &']
            reset_smoke_artifacts(artifacts, ("web", "mobile"))
            with self.assertRaisesRegex(RuntimeError, "web timed out"):
                await asyncio.wait_for(
                    run_client_smoke("web", timeout, **options, timeout=3), timeout=10,
                )
            log = web_log.read_text()
            self.assertIn("web timed out after 3s", log)
            self.assertIn("[REDACTED]", log)
            self.assertNotIn(secret, log)
            self.assertFalse(mobile_log.exists())
