#!/usr/bin/env python3
"""Verify the expected Z3 verdicts for the repository's SMT models."""

import subprocess
from pathlib import Path


def main():
    models = Path(__file__).resolve().parents[1] / "tests" / "models"
    expected = {}
    for line in (models / "expected.txt").read_text(encoding="utf-8").splitlines():
        fields = line.split()
        if not fields:
            continue
        name, *verdicts = fields
        if name in expected or not verdicts or set(verdicts) - {"sat", "unsat"}:
            raise SystemExit(f"Invalid model expectation: {line}")
        expected[name] = verdicts

    files = {path.name for path in models.glob("*.smt2")}
    if not expected or files != expected.keys():
        raise SystemExit(
            f"Model inventory differs from expected.txt. "
            f"Missing: {sorted(expected.keys() - files)}. "
            f"Unlisted: {sorted(files - expected.keys())}."
        )

    for name, verdicts in expected.items():
        try:
            result = subprocess.run(
                ["z3", "-smt2", str(models / name)],
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise SystemExit(f"{name}: {error}") from error

        output = result.stdout.splitlines()
        observed = [line for line in output if line in {"sat", "unsat", "unknown"}]
        if (
            result.returncode
            or result.stderr
            or any(line.startswith("(error") or line == "unsupported" for line in output)
            or observed != verdicts
        ):
            raise SystemExit(
                f"{name}: expected {', '.join(verdicts)} (exit status {result.returncode})\n"
                f"{result.stdout}{result.stderr}"
            )
        print(f"{name}: {', '.join(observed)}", flush=True)


if __name__ == "__main__":
    main()
