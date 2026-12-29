#!/usr/bin/env python3
"""Compare gateway benchmark output with the five hosted reference runs."""

import csv
import re
import sys
from decimal import Decimal
from pathlib import Path
from statistics import median

CASES = (
    "routing/health_latency",
    "routing/create_room/throughput/single",
    "routing/send_message/throughput/single_room",
    *(f"message/throughput/send_batch/{n}" for n in (1, 10, 100)),
    *(f"websocket/connections/connect_auth/{n}" for n in (1, 5, 20)),
)
REFERENCE = Path("docs/public/benchmarks/gateway-hosted.csv")
COLUMNS = "pull_request main_commit run_id artifact_id zip_sha256 case ns_per_iteration storage".split()
CASE_LINE = re.compile(r"[ \t]*test[ \t]+(" + "|".join(map(re.escape, CASES)) + r")(?=[ \t]|\.{3}|$)")
NUMBER = r"(?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)"
RESULT = re.compile(
    rf"[ \t]+\.\.\.[ \t]+bench:[ \t]+({NUMBER})[ \t]+ns/iter"
    rf"(?:[ \t]+\(\+/-[ \t]+{NUMBER}\))?[ \t]*"
)


def positive_integer(value, error):
    try:
        if value.isascii() and value.isdecimal() and (number := int(value)):
            return number
    except ValueError:
        pass
    raise ValueError(error)


def record_timing(timings, case, value, source):
    if case in timings:
        raise ValueError(f"Duplicate {source} result for {case}.")
    timings[case] = positive_integer(value, f"Malformed {source} result for {case}.")


def require_cases(timings, source):
    if missing := [case for case in CASES if case not in timings]:
        raise ValueError(f"Missing {source} result for {', '.join(missing)}.")


def current_timings(lines):
    timings = {}
    for line in lines:
        line = line.rstrip("\r\n")
        if candidate := CASE_LINE.match(line):
            result = RESULT.fullmatch(line, candidate.end())
            value = result[1].replace(",", "") if result else ""
            record_timing(timings, candidate[1], value, "gateway")
    require_cases(timings, "gateway")
    return timings


def reference_timings(lines):
    rows = csv.DictReader(lines, strict=True)
    if rows.fieldnames != COLUMNS or any(not line.strip() for line in lines):
        raise ValueError("Invalid gateway benchmark reference header or empty row.")
    runs = {}
    for row in rows:
        case = row["case"]
        if case not in CASES or None in row or not all(field and field.strip() for field in row.values()):
            target = f" for {case}" if case in CASES else ""
            raise ValueError(f"Malformed reference row {rows.line_num}{target}.")
        run_id = positive_integer(row["run_id"], f"Invalid reference run ID for {case}.")
        record_timing(runs.setdefault(run_id, {}), case, row["ns_per_iteration"], f"reference run {run_id}")

    for run_id, timings in runs.items():
        require_cases(timings, f"reference run {run_id}")
    if len(runs) != 5:
        raise ValueError("Expected five gateway benchmark reference runs.")
    return runs


def summary(current, runs):
    run_ids = ", ".join(str(run_id) for run_id in sorted(runs))
    lines = [
        "## Gateway benchmarks\n",
        f"The median uses five runs from `{REFERENCE}` ({run_ids}).",
        "Review applies when the unrounded percentage exceeds 120%.\n",
        "| Case | Current (ns/iter) | Median (ns/iter) | % of median | Advisory |",
        "| --- | ---: | ---: | ---: | --- |",
    ]
    for case in CASES:
        timing = current[case]
        baseline = median(run[case] for run in runs.values())
        percent = Decimal(timing * 100) / baseline
        advisory = "Review" if timing * 100 > baseline * 120 else "Within threshold"
        lines.append(f"| `{case}` | {timing:,} | {baseline:,} | {percent:.2f}% | {advisory} |")
    return "\n".join(lines)


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python3 scripts/gateway_benchmarks.py PATH")

    reference = Path(__file__).resolve().parents[1] / REFERENCE
    try:
        with Path(sys.argv[1]).open(encoding="utf-8") as output:
            current = current_timings(output)
        runs = reference_timings(reference.read_text(encoding="utf-8").splitlines(keepends=True))
    except (OSError, UnicodeError, csv.Error):
        raise SystemExit("Cannot read the gateway output or its reference CSV.") from None
    except ValueError as error:
        raise SystemExit(str(error)) from None
    print(summary(current, runs))


if __name__ == "__main__":
    main()
