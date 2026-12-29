"""Check the database test, release, and benchmark contracts in GitHub Actions."""

import shlex
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import yaml


def jobs(filename):
    path = Path(__file__).resolve().parents[1] / ".github" / "workflows" / filename
    return yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"]


def commands(step):
    # Check direct commands in the parsed YAML without running shell scripts.
    script = step.get("run", "").replace("\\\n", "")
    return [shlex.split(line, comments=True) for line in script.splitlines()]


class WorkflowContracts(unittest.TestCase):
    def test_database_steps_run_ignored_tests_serially(self):
        steps = [
            step for job in jobs("ci.yml").values() for step in job.get("steps", [])
            if "NEXIS_TEST_DATABASE_URL" in step.get("env", {})
        ]
        self.assertTrue(steps, "CI must run the PostgreSQL tests")
        for step in steps:
            with self.subTest(step=step.get("name")):
                tests = [args for args in commands(step) if args[:2] == ["cargo", "test"]]
                self.assertTrue(tests, "Expected a cargo test invocation")
                for args in tests:
                    self.assertIn("--", args)
                    separator = args.index("--")
                    self.assertIn("db::tests::", args[2:separator])
                    flags = args[separator + 1 :]
                    self.assertIn("--ignored", flags)
                    self.assertEqual([x for x in flags if x.startswith("--test-threads")], ["--test-threads=1"])

    def test_release_checks_readiness_of_the_built_image(self):
        release = jobs("release.yml")["create-release"]
        self.assertIn("build-and-push", release["needs"])
        checks = [
            (step, index, args) for step in release["steps"]
            for index, args in enumerate(commands(step))
            if args[:2] == ["bash", "scripts/check_gateway_image.sh"]
        ]
        self.assertEqual(len(checks), 1, "Check readiness of the built image")
        step, index, args = checks[0]
        self.assertEqual(step["env"]["IMAGE"], "${{ needs.build-and-push.outputs.image }}")
        self.assertEqual(step["env"]["DIGEST"], "${{ needs.build-and-push.outputs.digest }}")
        self.assertEqual(len(args), 3)
        if args[2] != "$IMAGE@$DIGEST":
            self.assertTrue(args[2].startswith("$"))
            prefix = args[2][1:] + "="
            bindings = [cmd for cmd in commands(step)[:index] if cmd and cmd[0].startswith(prefix)]
            self.assertEqual(bindings, [[prefix + "$IMAGE@$DIGEST"]])

    def test_release_notes_use_the_publish_job_receipt_once(self):
        workflow = jobs("release.yml")
        release = workflow["create-release"]
        self.assertIn("publish-npm", release["needs"])
        self.assertIn("receipt", workflow["publish-npm"]["outputs"])
        receipt = "${{ needs.publish-npm.outputs.receipt }}"
        bindings = [
            (step, key) for step in release["steps"]
            for key, value in step.get("env", {}).items() if value == receipt
        ]
        self.assertEqual(len(bindings), 1)
        notes, variable = bindings[0]
        receipt_reads = [
            args for args in commands(notes)
            if args[:1] == ["jq"] and args[-2:] == ["<<<", f"${variable}"]
        ]
        self.assertEqual(len(receipt_reads), 1, "Notes must render the publish job receipt once")
        calls = [args[:3] for step in release["steps"] for args in commands(step)]
        self.assertNotIn(["node", "scripts/sdk-release.mjs", "verify"], calls)


class GatewayBenchmarkContract(unittest.TestCase):
    samples = (
        ("message/throughput/send_batch/1", 14_174),
        ("message/throughput/send_batch/10", 123_296),
        ("message/throughput/send_batch/100", 1_155_426),
        ("routing/create_room/throughput/single", 15_747),
        ("routing/health_latency", 2_202),
        ("routing/send_message/throughput/single_room", 14_595),
        ("websocket/connections/connect_auth/20", 1_726_582),
        ("websocket/connections/connect_auth/5", 471_619),
        ("websocket/connections/connect_auth/1", 241_638),
    )

    def compare(self, samples):
        script = Path(__file__).resolve().with_name("gateway_benchmarks.py")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "benchmark-results.txt"
            lines = [f"test {case} ... bench: {ns:>12} ns/iter (+/- 100)\n" for case, ns in samples]
            path.write_text("".join(lines), encoding="utf-8")
            return subprocess.run(
                [sys.executable, str(script), str(path)], cwd=directory, capture_output=True, text=True
            )

    def test_gateway_comparison_marks_only_results_above_120_percent_for_review(self):
        case, threshold = self.samples[-1]
        for timing in (threshold, threshold + 1):
            with self.subTest(timing=timing):
                result = self.compare((*self.samples[:-1], (case, f"{timing:,}")))
                self.assertEqual(result.returncode, 0, result.stderr)
                table = [line for line in result.stdout.splitlines() if line.startswith("|")]
                rows = [line.split("|")[1:-1] for line in table[2:]]
                self.assertEqual(len(rows), 9)
                by_case = {row[0].strip().strip("`"): row[1:] for row in rows}
                self.assertEqual(by_case.keys(), {name for name, _ in self.samples})
                current, median, *assessment = by_case[case]
                self.assertEqual(int(current.replace(",", "")), timing)
                self.assertEqual(int(median.replace(",", "")), 201_365)
                self.assertEqual("review" in " ".join(assessment).lower(), timing > threshold)

    def test_gateway_comparison_rejects_missing_duplicate_or_malformed_samples(self):
        case = self.samples[-1][0]
        for timings in ((), (1, 1), (0,), ("1,,000",), (1, "invalid")):
            with self.subTest(timings=timings):
                result = self.compare(self.samples[:-1] + tuple((case, ns) for ns in timings))
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(case, result.stderr)
                self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()
