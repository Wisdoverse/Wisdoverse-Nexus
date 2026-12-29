# QP-1 after HTTP cancellation

[简体中文](../../zh-CN/performance/cancelled-clients.md) · [Room load](qp1-room-load.md) · [Paired gateway runs](gateway-validation.md)

All 12 [completed RD-012 runs](/benchmarks/qp1-slot-pairs.csv) failed the QP-1 gates for latency (QG-02) and HTTP success per attempt (QG-03).
Both runners used the same `d6d4b1c` gateway binary.
Runner A (`d6d4b1c`) reuses the client after cancellation.
Runner B (`2898d57`) replaces it after task cancellation or interruption by the runner's deadline.
Neither retries.

## What met the scheduled deadline

Totals cover six pairs. Changes show B’s on-time rate minus A’s in percentage points.

| Within two seconds of schedule | A | B | Median change | Pairs where B did worse |
| --- | --- | --- | --- | --- |
| HTTP validations | 586,125 | 606,335 | +3.2893 | 2, 3 |
| WebSocket deliveries | 4,291,960 | 4,659,892 | +7.9791 | 2 |

A skipped 79 HTTP requests at the concurrency limit. B skipped 7,954 at the limit and another 716 after their deadlines.
Subscribers received 1,060 deliveries late with A and 183,358 with B.
All ten subscribers eventually saw each acknowledged write in the measurement period.

On-time validations of full room histories fell from 70,784 to 38,525.
Median HTTP 95th-percentile latency rose from 802 to 1,550 ms.
For WebSocket deliveries it rose from 270 to 1,711 ms.
Shared host load varied. The runs cannot isolate the cause.

The schedule caps B’s totals at about 1.290× A’s HTTP count and 1.258× A’s WebSocket count.
These counts cannot establish a 100× end-to-end speedup.

## What remained after the drain

All eight `readback.checks` flags passed in every completed run.
Of 110,666 measured writes without HTTP acknowledgement in A, 32 appeared in room histories and subscribers observed 320 deliveries.
In B, 11,879 of 61,114 appeared, with 118,790 deliveries.
Readback cannot establish durability.

Of 960 `/ready` probes per runner, 511 in A and zero in B raised `PoolTimeout`.
All other probes and all 12 fresh clients received HTTP 200.
The probes cannot explain earlier timeouts.

## Why a free slot can fail to send

After an interruption, 0 of 24 later reads succeeded on time with runner A.
Runner B completed all 24 on time. Without an interruption, both runners completed all 18 reads on time.

The scheduler admits at most 160 tasks. Each task holds at most one of 160 clients.
Setup ends before scheduling starts. The event loop cannot switch tasks during a list removal or insertion.
If each borrower returns one client before it finishes, at most 159 other tasks can hold clients when an admitted task needs one.
That guarantees a list entry. It says nothing about whether the client can use its one connection.
The runner takes the last client returned, so consecutive requests can encounter the same problem.

### Which clients the runners return

| Runner | Revision | SHA-256 of `tests/smoke/qp1_room_load.py` |
| --- | --- | --- |
| A | `d6d4b1c978762d961d29b465b7ce1b26fed56938` | `dc9aea3f556361c62faef2db515756ba1ae4e0ae1a252a9f1041c34942daf0d4` |
| B | `2898d5769811401fc20032b18fa7cb8f4b798466` | `297a599ae2ffd3656f7b03919a6bf76f14c067131d6414b4302d7c760cb2eec2` |

A always returns the original client. B closes and replaces it when the runner's deadline interrupts the request or the task receives `asyncio.CancelledError`.
B records a deadline interruption as `timeout` and propagates task cancellation. Neither runner retries the request.
If HTTPX raises `httpx.TimeoutException` before the runner's deadline expires, both runners record `timeout` and return the original client.

### Three consecutive history reads

The control used Python 3.13.5, HTTPX 0.28.1, and httpcore 1.0.9 with a loopback server and one client slot.
The server returned status 200 and `[]`. The client allowed one connection and used a 0.5-second HTTPX timeout.
For each interruption, a trace hook advanced only the first read's `asyncio.timeout_at` deadline to the current time.
A ran first in odd rounds. B ran first in even rounds. All six rounds gave the same results for each sequence.
Each interruption point contributed two later reads per round, for 24 later reads per runner.

| First read | A reads 1, 2, 3 | B reads 1, 2, 3 | Requests at server with A | Requests at server with B |
| --- | --- | --- | --- | --- |
| No interruption | Success, success, success | Success, success, success | 3 | 3 |
| `http11.response_closed.started` | Timeout, timeout, timeout | Timeout, success, success | 1 | 3 |
| `connection.connect_tcp.complete` | Timeout, timeout, timeout | Timeout, success, success | 0 | 2 |

Only the first deadline expired in each interrupted sequence. Both runners ended with one slot.
With A, neither later read reached the server. With B, both reached it and passed validation within two seconds of starting.
The separate full runs used the same release gateway binary from `d6d4b1c`, with SHA-256 `e61e5b853190e7f6d0ff767da708cc8c50a1c15a113050a1b49fea7156626e8e`.
The control cannot establish how many timeouts in those runs had this cause.

### What the ownership check covers

The check ran `Workload.request` with two simulated clients. One request held one client while three successive steps used the other slot.
Each step selected success, deadline interruption, task cancellation, `httpx.ReadTimeout`, `httpx.ReadError`, or expiry before the attempt.
An attempt that expired before it started sent nothing. After each step, the check compared client identity, close history, and total clients created.
It required two distinct clients when the held request finished.

Of 216 sequences, 152 included an interruption. A violated the replacement rule in all 152, at 344 of 648 step boundaries.
A mismatch can persist across steps. The sequences contained 216 interruptions.
B passed all 648 checks. This result assumes that closing and creating clients succeed.
The enumeration covers one overlap pattern and three steps. It cannot establish connection availability or cover every task interleaving.

## How to read the paired runs

The study compares two runners in six pairs, in order `AB BA AB BA AB BA`. A is the baseline for that comparison.
The pairs exclude short checks and pilots. They retain runs that miss a [Qualification Profile 1 (QP-1) gate](../guides/roadmap-execution.md#qualification-profile-qp-1).
Each run starts fresh clients and one in-memory gateway on Linux loopback. The gateway uses the same release binary from `d6d4b1c` with default features.
The runners use Python 3.13.5, HTTPX 0.28.1, httpcore 1.0.9, AnyIO 4.16.0 and websockets 17.1. All runners use report version 3.

Each of ten empty rooms starts with ten authenticated WebSocket (WS) subscribers, including the sender.
Every second, the runner schedules 50 authenticated HTTP writes of 1 KiB each, ten room lists and ten full history reads.
The 300-second warm-up leaves its messages in place. The next 1,800 seconds include 126,000 planned HTTP requests and 900,000 planned deliveries.
The runner admits up to 160 concurrent requests, each with its own single-connection client. It never retries.
Expired slots and slots at the concurrency limit count only in the schedule. Each unsent write still has ten planned deliveries.

The scheduled rates allow two seconds from the planned request time for HTTP validation or from the planned write time for WS arrival.
After all HTTP tasks finish, the runner waits until four seconds after the scheduled measurement end.
If that time has passed, it proceeds immediately. Subsequent readback and probes contribute no workload outcomes or latency samples.

For each pair, subtract A’s rate from B’s and multiply by 100 for the change in percentage points (pp).
Scheduled rates divide timely counts by planned counts. The actual-start rate divides timely HTTP successes by HTTP attempts.
We report the median and range of the six differences.
For scheduled work with at least one timely result in A, the ratio of B to A cannot exceed `planned / timely A`.
This fixed workload cannot measure maximum capacity or establish a 100× end-to-end speedup.

We assess two qualification gates (QG) separately for each run. QG-03 requires successful validation within two seconds of actual start for at least 99.9% of HTTP attempts.
HTTP latency covers those successes from actual start through validation, including JSON decoding.
WS latency starts at the actual write attempt before payload preparation. It ends when the subscriber reads the first matching frame, before decoding.
WS samples include late arrivals and arrivals without HTTP acknowledgement. Missing deliveries have no latency sample.
QG-02 limits the 95th and 99th percentiles (p95 and p99) of HTTP latency to 200 and 500 ms respectively. It also limits WS p95 to 500 ms.

Each Linux control group has a 4 GiB memory limit and no swap. The gateway group has a two-core CPU quota.
The runner starts in the gateway group. Once the driver identifies the gateway, it moves the runner to the client group with the observer.
The client group has no local CPU quota. Early charges can remain in the gateway group.
Group totals include startup, warm-up, measurement, drain and subsequent checks through exit.

The runner samples gateway resident set size (RSS) and CPU time at one-second intervals during measurement. Samples can miss short peaks.
Neither group reserves cores. Shared host load can affect both sides, so these runs cannot establish dedicated QP-1 qualification or 24-hour stability.

### What the four counts measure

The gateway has no counter snapshot at the warm-up boundary.
For each route, the `both_` columns combine warm-up and measurement.

| Count | Observation |
| --- | --- |
| T, attempts | The runner starts the request before its scheduled deadline. Skipped slots do not count. |
| C, counted | The handler records success before it serializes the response. The first read of `/metrics` supplies this count. |
| K, status | The runner gets an HTTP status when HTTPX returns the buffered response. |
| S, timely | The runner finishes validation within two seconds of the actual start. The schedule uses a separate deadline. |

Use a fresh gateway with no other traffic or retries.
Check for zero handler errors, expected statuses only and no failed attempts except timeouts.
Under these conditions, check `0 ≤ S ≤ K ≤ C ≤ T`.
Timeouts total `(T − C) + (C − K) + (K − S)`.
The gaps count attempts without a recorded handler success, successes without a known status and late responses with a status.
The totals cannot show which requests waited in a queue or why they timed out.

After the drain and subscription close, an independent client reads `/metrics`, validates all ten histories and reads `/metrics` again.
Only the `list_messages` success count should increase, by ten.
Reject incomplete readbacks.
For writes, check that every recorded 201 has a valid acknowledgement, including late ones.
Match sequence numbers and message IDs across acknowledgements, histories and WebSocket arrivals.
Without an acknowledgement, `C − K` writes appear in history and `T − C` do not.
One visible write can have zero to ten observed deliveries. Neither observation establishes durability.

After readback, the probe sends one concurrent `/ready` request per slot and one through a fresh client.
It records the last returned slot separately.
Each probe allows two seconds to acquire a connection and 30 seconds for each other HTTPX phase.
The outer timeout is 31 seconds.
A `PoolTimeout` identifies a pool wait during this probe. It cannot explain an earlier timeout.


### What the readback can establish

The [earlier diagnostic](gateway-validation.md#post-drain-check) reported `TimeoutError` without the failed step.
A zero exit code then left eight checks unverified.
The error cannot identify a connection or tell us how many writes reached storage.

The archived driver uses one fresh client for readback, with a 30-second limit per request.
It keeps completed observations on failure, records the step, and returns a nonzero exit code for incomplete checks.
A room without a validated response cannot count as empty.

The outer session for the first 2B run exited with code 143. The last sample was at 1,458.152 seconds.
The [archive](/benchmarks/qp1-slot-pairs.json.gz) keeps its 24 samples under `interrupted`. No workload report was available.
We repeated 2B before starting 2A. The tables use the replacement run.
Host load and storage pressure varied. We cannot identify the cause of the interruption.

The gateway's sampled lifetime peak (`VmHWM`) fell during some runs.
In 1A, the final sample was 254,096 KiB. An earlier sample reached 254,816 KiB.
The [Linux manual](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html) describes both `VmHWM` and `VmRSS` as approximate.
The memory columns below use each control group's peak. A control group can account for several processes.

## Full runs on the same gateway

Download the [per-run counts](/benchmarks/qp1-slot-pairs.csv) or the [reports and drivers](/benchmarks/qp1-slot-pairs.json.gz).
The archive includes 500 lines of Python. The [room page pilot](/benchmarks/room-page-pilot.json.gz) includes 175 more.
The [source count](source-size.md) excludes these compressed records.

Each of the 160 clients gets one probe after the run. The table excludes the extra probe with a fresh client.

### Results by run

| Run | HTTP attempts | HTTP timely from actual start | HTTP timely from schedule | WS timely from schedule | HTTP 200 probes | PoolTimeout probes |
| --- | --- | --- | --- | --- | --- | --- |
| 1A | 125,921 | 74,433 | 73,940 | 557,620 | 30 | 130 |
| 1B | 121,890 | 81,919 | 79,154 | 638,091 | 160 | 0 |
| 2B | 125,635 | 106,517 | 104,911 | 823,994 | 160 | 0 |
| 2A | 126,000 | 120,038 | 119,696 | 865,400 | 125 | 35 |
| 3A | 126,000 | 123,483 | 123,221 | 886,980 | 142 | 18 |
| 3B | 126,000 | 119,322 | 117,823 | 898,992 | 160 | 0 |
| 4B | 122,817 | 106,178 | 105,631 | 763,752 | 160 | 0 |
| 4A | 126,000 | 80,254 | 79,784 | 590,520 | 29 | 131 |
| 5A | 126,000 | 92,250 | 91,793 | 673,750 | 63 | 97 |
| 5B | 125,323 | 99,320 | 98,050 | 753,704 | 160 | 0 |
| 6B | 125,665 | 101,806 | 100,766 | 781,359 | 160 | 0 |
| 6A | 126,000 | 98,172 | 97,691 | 717,690 | 60 | 100 |

### Paired changes (B minus A)

| Pair | HTTP timely from schedule (pp) | HTTP timely from actual start (pp) | WS timely from schedule (pp) |
| --- | --- | --- | --- |
| 1 | 4.1381 | 8.0964 | 8.9412 |
| 2 | -11.7341 | -10.4854 | -4.6007 |
| 3 | -4.2841 | -3.3024 | 1.3347 |
| 4 | 20.5135 | 22.7586 | 19.2480 |
| 5 | 4.9659 | 6.0369 | 8.8838 |
| 6 | 2.4405 | 3.0995 | 7.0743 |
| Minimum | -11.7341 | -10.4854 | -4.6007 |
| Median | 3.2893 | 4.5682 | 7.9791 |
| Maximum | 20.5135 | 22.7586 | 19.2480 |

### Route totals during measurement

| Route | Side | Attempts | Timely from actual start | Timely from schedule | Timeouts | No status | Late with status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Write | A | 539,936 | 429,260 | 429,205 | 110,676 | 110,666 | 10 |
| Write | B | 533,560 | 468,251 | 464,046 | 65,309 | 61,114 | 4,195 |
| History | A | 107,993 | 73,231 | 70,784 | 34,762 | 30,842 | 3,920 |
| History | B | 106,873 | 42,384 | 38,525 | 64,489 | 57,334 | 7,155 |
| Room list | A | 107,992 | 86,139 | 86,136 | 21,853 | 21,853 | 0 |
| Room list | B | 106,897 | 104,427 | 103,764 | 2,470 | 2,159 | 311 |

### Route totals across warm-up and measurement

| Route | Side | T | C | K | S | T − C | C − K | K − S |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Write | A | 629,862 | 518,862 | 518,800 | 518,747 | 111,000 | 62 | 53 |
| Write | B | 623,557 | 574,320 | 562,413 | 558,172 | 49,237 | 11,907 | 4,241 |
| History | A | 125,993 | 105,082 | 94,779 | 90,800 | 20,911 | 10,303 | 3,979 |
| History | B | 124,870 | 123,910 | 67,394 | 60,209 | 960 | 56,516 | 7,185 |
| Room list | A | 125,991 | 104,091 | 104,091 | 104,083 | 21,900 | 0 | 8 |
| Room list | B | 124,894 | 123,867 | 122,734 | 122,415 | 1,027 | 1,133 | 319 |

### Resource use and latency

| Metric | A (min / median / max) | B (min / median / max) |
| --- | --- | --- |
| HTTP p95 (ms) | 174.610 / 802.234 / 1129.185 | 368.248 / 1550.161 / 1720.564 |
| HTTP p99 (ms) | 1307.578 / 1862.574 / 1885.367 | 1778.804 / 1939.054 / 1957.946 |
| WS delivery p95 (ms) | 119.880 / 270.432 / 555.264 | 240.533 / 1710.908 / 2134.861 |
| WS delivery p99 (ms) | 193.653 / 519.519 / 1063.230 | 615.295 / 2269.086 / 2804.353 |
| Gateway mean CPU (cores) | 0.207 / 0.244 / 0.350 | 0.310 / 0.339 / 0.360 |
| Client cgroup CPU (s) | 896.914 / 1081.759 / 1435.814 | 880.365 / 1030.527 / 1397.514 |
| Client cgroup memory peak (MiB) | 755.598 / 1131.004 / 1839.566 | 631.980 / 991.910 / 1921.344 |
| Gateway cgroup memory peak (MiB) | 248.855 / 328.029 / 418.512 | 464.145 / 805.145 / 976.137 |
| Client cgroup CPU pressure some (s) | 36.753 / 579.567 / 762.343 | 109.255 / 585.442 / 817.505 |
| Initial shared cgroup (s) | 0.701 / 0.829 / 1.340 | 0.329 / 0.903 / 1.149 |
| Gateway cgroup CPU throttled (s) | 0.000 / 0.000 / 0.000 | 0.000 / 0.000 / 0.000 |
| Start load average (1 min) | 16.618 / 60.228 / 104.631 | 7.265 / 60.566 / 91.614 |

## Check the totals without a gateway

Run this command at the repository root.
It prints HTTP first and WS second.
Each row gives the two timely totals, the median paired change in percentage points and the maximum ratio against A's total.

```bash
python3 -I - docs/public/benchmarks/qp1-slot-pairs.json.gz <<'PY'
import gzip, json, statistics, sys
with gzip.open(sys.argv[1]) as source:
    trials = json.load(source)["measurements"]
def counts(pair, side):
    report = trials[f"trial-{pair}{side}"]["report"]
    http, ws = report["http"]["total"], report["websocket"]
    assert (http["planned"], ws["planned_deliveries"]) == (126000, 900000)
    return http["good_within_2s_of_schedule"], ws["totals"]["received_by_schedule_deadline"]
assert len(trials) == 12
for i, planned in enumerate([126000, 900000]):
    a, b = ([counts(p, side)[i] for p in range(1, 7)] for side in "AB")
    changes = [100 * (y - x) / planned for x, y in zip(a, b)]
    print(sum(a), sum(b), round(statistics.median(changes), 4), round(6 * planned / sum(a), 5))
PY
```

```text
586125 606335 3.2893 1.28983
4291960 4659892 7.9791 1.25817
```

## Repeat the client tests and full runs

We built for `x86_64-unknown-linux-gnu` with Rust 1.99.0. The binary records GCC 14.2.0 and LLD 23.1.1.
A clean checkout on the same host reproduced the binary digest. We did not check a second host.

Start a fresh Bash session at the root of a full Linux checkout.
Use Python 3.13.5, pip with `--python` support and Rust 1.99.0 with rustup.
Choose a temporary directory that permits execution.
Use a systemd user session with delegated cgroup v2 CPU and memory controllers.
Review the [archived inputs](/benchmarks/qp1-slot-pairs.json.gz) before execution.
The SHA-256 digests check contents. They cannot authenticate the archive.

```bash
set -euo pipefail
set -C
unset PYTHONOPTIMIZE PYTHONPATH
test "$(python3.13 --version)" = "Python 3.13.5"
test -r /sys/fs/cgroup/cgroup.controllers
systemd-run --user --scope --quiet -p Delegate=yes true
LAB=$(mktemp -d)
export LAB
echo "$LAB"
pool=$LAB/log/pool
mkdir -p "$LAB/controls" "$pool" "$LAB/log/driver"
A=d6d4b1c978762d961d29b465b7ce1b26fed56938
B=2898d5769811401fc20032b18fa7cb8f4b798466
python3.13 -I - "$LAB" "$A" "$B" <<'PY'
import gzip, hashlib, json, pathlib, sys
lab = pathlib.Path(sys.argv[1])
with gzip.open("docs/public/benchmarks/qp1-slot-pairs.json.gz") as archive:
    data = json.load(archive)
for name in ("pool-study.md", "cancellation.py", "ownership.py", "diagnostic.py", "probe.py", "run_trial.py"):
    item = data["inputs"][name]
    body = item["text"].encode()
    digest = hashlib.sha256(body).hexdigest()
    if digest != item["sha256"]:
        raise SystemExit(name)
    (lab / "controls" / name).write_bytes(body)
    (lab / "log/pool" / (name.split(".")[0] + ".sha256")).write_text(f"{digest}  {name}\n")
with (lab / "runners.sha256").open("x") as out:
    for side, tree, rev in zip("AB", ("baseline", "fixed"), sys.argv[2:]):
        entry = data["runner"][side]
        if entry["revision"] != rev:
            raise SystemExit(side)
        print(entry["sha256"], tree + "/tests/smoke/qp1_room_load.py", sep="  ", file=out)
PY
less "$LAB"/controls/*
```

Continue in the same shell after review.
Run the ownership check once per side and the cancellation check in six alternating pairs.
The requirements pin HTTPX 0.28.1 and websockets 17.1.

```bash
git fetch origin refs/pull/243/head
git merge-base --is-ancestor "$B" FETCH_HEAD
git worktree add --detach "$LAB/baseline" "$A"
git worktree add --detach "$LAB/fixed" "$B"
cd "$LAB"
sha256sum -c runners.sha256
(cd controls && sha256sum -c "$pool"/*.sha256)
echo "$A" > log/upstream
echo "$B" > "$pool/fixed.sha"
python3.13 -m venv --without-pip py
python=$LAB/py/bin/python
(cd baseline && pip3 --python "$python" install -r tests/smoke/requirements.txt httpcore==1.0.9 anyio==4.16.0)
order=(1A 1B 2B 2A 3A 3B 4B 4A 5A 5B 6B 6A)
declare -A tree=([A]=baseline [B]=fixed)
for side in A B; do
    work=${tree[$side]}
    (cd "$work" && PYTHONPATH=tests/smoke:sdk/python "$python" -B "$LAB/controls/ownership.py") > "$pool/ownership-$work.json"
done
for tag in "${order[@]}"; do
    side=${tag:1}
    (cd "${tree[$side]}" && PYTHONPATH=tests/smoke:sdk/python "$python" -B "$LAB/controls/cancellation.py") > "$pool/cancel-${tag:0:1}-$side.jsonl"
done
```

Compare `requests_at_server`, `expired` and `failed_boundaries` with the archived `cancellation` and `ownership` records.
Build the gateway once at A.
The archived driver rejects any other binary digest.
Record a new build as a separate series. Keep the archived inputs unchanged.

```bash
(cd baseline && CARGO_TARGET_DIR="$PWD/target" cargo +1.99.0 build --locked --release -p nexis-gateway --bin nexis-gateway)
gateway=target/release/nexis-gateway
echo "e61e5b853190e7f6d0ff767da708cc8c50a1c15a113050a1b49fea7156626e8e  baseline/$gateway" | sha256sum -c -
install -Dm755 "baseline/$gateway" "fixed/$gateway"
for name in smoke-A smoke-B "${order[@]/#/trial-}"; do
    systemd-run --user --scope --quiet -p Delegate=yes "$python" -B "$LAB/controls/run_trial.py" "$name" > "log/driver/$name.log" 2>&1
done
```

The driver selects `--smoke` for both short runs. Each uses two seconds of warm-up and five seconds of measurement.
Each group has 4 GiB of memory with swap disabled.
The client shares the gateway's two-core quota until the driver identifies the gateway process.
Keep the reports, limits and logs in `$LAB/log/pool` and driver output in `$LAB/log/driver`.
If a trial fails, preserve the directory for investigation.
Check all eight `readback.checks` flags, 160 slot outcomes and a fresh HTTP 200.

## In-memory room pages

Neither pilot met the criteria for an index change.
At 16,384 rooms, the reader's median had to reach both 1 ms and five times the median at 10 rooms.
The two medians were 0.478 ms and 0.740 ms, or 1.3937× and 2.0043× the respective medians at 10 rooms.
These synthetic requests cannot identify the bottleneck, predict production latency, or explain the PostgreSQL or QP-1 results.

Each independent pilot started a fresh gateway with the same release binary at `d6d4b1c978762d961d29b465b7ce1b26fed56938`.
On a shared host, the Python 3.13.5 client and gateway shared one control group with `CPUQuota=250%` and a `1400M` memory limit.
The client sent sequential requests over one loopback HTTP/1.1 connection.
It timed each request from submission through the last response byte, before decoding and validation.

Each pair shows the median in milliseconds for pilot 1 and pilot 2, in that order.
All three callers used authenticated `GET /v1/rooms?limit=100&offset=0`.
The owner could see all rooms, the reader could see two, and the stranger could see none.

| Rooms | Reader | Owner | Stranger | `/health` |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.343 / 0.369 | 0.379 / 0.417 | 0.344 / 0.414 | 0.284 / 0.262 |
| 2,048 | 0.356 / 0.376 | 0.558 / 0.503 | 0.391 / 0.354 | 0.351 / 0.303 |
| 16,384 | 0.478 / 0.740 | 1.710 / 0.861 | 0.544 / 0.525 | 0.281 / 0.281 |
| 65,536 | 2.203 / 2.192 | 6.726 / 6.512 | 2.520 / 1.872 | 0.260 / 0.393 |

The other four cases covered the owner's first, last, and past-end pages with limit 1 and the first page with limit 1,000.
At each size, each pilot checked two warmups and 20 measured requests per case.
Across both pilots, all 1,120 measured page requests, 160 measured health probes, and 128 warmups passed.
The client checked status, connection reuse, totals, page sizes, visibility, metadata, unique room IDs, and stable positions between writes.

We repeated the instructions twice in a fresh checkout. The archive keeps both repeats under `documentation_replay`, separate from the original `trials`.
At 16,384 rooms, the reader medians were 0.628 ms and 0.530 ms, or 0.4824× and 0.7684× their respective ten-room medians.
All 1,280 measured requests passed again. The ten-room median varied between runs. Its value directly affects the ratio.

The [pilot archive](/benchmarks/room-page-pilot.json.gz) contains the scope, driver, digests, and individual timings.
From the full checkout root, reuse the earlier `$LAB` setup with the `d6d4b1c` baseline on Linux.
Extract the driver.

```bash
set -euo pipefail
set -C
"$LAB/py/bin/python" - "$LAB/memory_pages.py" <<'PY'
import gzip, hashlib, json, pathlib, sys
with gzip.open("docs/public/benchmarks/room-page-pilot.json.gz") as archive:
    driver = json.load(archive)["driver"]
source = driver["text"].encode()
if hashlib.sha256(source).hexdigest() != driver["sha256"]:
    sys.exit("Driver digest mismatch")
with pathlib.Path(sys.argv[1]).open("xb") as target:
    target.write(source)
PY
cat "$LAB/memory_pages.py"
```

Review the driver before you run both pilots.

```bash
for trial in 1 2
do
  systemd-run --user --scope --quiet -p CPUQuota=250% -p CPUWeight=60 \
    -p MemoryMax=1400M -p MemorySwapMax=0 \
    env PYTHONPATH="$LAB/baseline/tests/smoke" "$LAB/py/bin/python" -B \
    "$LAB/memory_pages.py" "$LAB/baseline/target/release/nexis-gateway" > "$LAB/pages-$trial.jsonl"
done
```
