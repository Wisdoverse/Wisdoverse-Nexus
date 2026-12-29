# Room requests and delivery on a shared host

[简体中文](../../zh-CN/performance/gateway-validation.md) · [Cancelled clients](cancelled-clients.md)

We compared the release gateway at [`5ffd1cae`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/5ffd1cae8f36a037912cd12b402e2fb76afefbf0) with two later revisions.
Each comparison used the same client on both sides.
None establishes a 100× end-to-end speedup.
The fixed request rate also cannot measure maximum capacity.

## Short runs

Each series kept the order of six pairs. The baseline ran first in odd pairs and second in even pairs.
Each run used a fresh gateway, ten rooms and ten WebSocket subscribers per room on loopback.
After two seconds of warm-up, the client scheduled 70 HTTP requests and 500 deliveries over five seconds.
A timely outcome met its two-second deadline from the scheduled time.

The first two series used one HTTPX pool. The third gave each active request an exclusive client.
Each row gives baseline and candidate counts in that order. Each build had 420 planned HTTP requests and 3,000 planned deliveries.
Each CSV lists all 12 runs, binary SHA-256 digests and the one-minute host load average at launch.

| Series | Candidate | Runner | Timely HTTP | Timely deliveries | Complete pairs |
| --- | --- | --- | ---: | ---: | ---: |
| [1](/benchmarks/gateway-release-v3.csv) | [`973ad451`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/973ad4513777c67326ee3a8e63464afa86f080f3) | [`fa174150`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/fa174150f95990c2ee976ff369f859457bdd973f) | 420 / 420 | 3,000 / 3,000 | 6/6 |
| [2](/benchmarks/gateway-release-v3-shared.csv) | [`feb92f6b`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/feb92f6b1c45624e0eca00f097cf1a2bafadd816) | [`fa174150`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/fa174150f95990c2ee976ff369f859457bdd973f) | 420 / 420 | 3,000 / 3,000 | 6/6 |
| [3](/benchmarks/gateway-release-v3-exclusive.csv) | [`feb92f6b`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/feb92f6b1c45624e0eca00f097cf1a2bafadd816) | [`007fdebf`](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/007fdebfd06d0148ff431b6591ea4a8bd4fd14e3) | 420 / 420 | 3,000 / 3,000 | 6/6 |

Both builds must complete every scheduled operation on time for a pair to count.
A duplicate, invalid frame, acknowledgement mismatch or disconnect also disqualifies the pair.
Only a series with six complete pairs receives ratios.
Each cell gives the median of baseline latency divided by candidate latency and the range across pairs.
Values below one indicate a slower candidate.

| Series | HTTP p50 | HTTP p95 | Delivery p50 | Delivery p95 |
| --- | ---: | ---: | ---: | ---: |
| 1 | 1.43× (0.12–3.09) | 2.26× (0.09–6.25) | 1.44× (0.12–2.90) | 2.17× (0.09–6.90) |
| 2 | 0.95× (0.71–1.64) | 1.17× (0.75–1.42) | 0.94× (0.71–1.57) | 1.02× (0.72–1.30) |
| 3 | 0.96× (0.54–1.11) | 1.13× (0.59–1.70) | 0.98× (0.59–1.09) | 1.02× (0.64–1.56) |

These are version 3 reports. Earlier versions could count two distinct writes with the same message ID.
The [client comparison](qp1-room-load.md) describes both client configurations and changes in host load.
The first series has no separate resource receipt. The last two used a combined limit of two CPUs and 3 GiB with swap disabled.

## Repeat a short run

Use separate clean checkouts for each gateway revision and the runner revision.
Build each gateway with Rust 1.99.0 and a fresh output directory.

```sh
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p nexis-gateway
```

Use Python 3.13.5, HTTPX 0.28.1, httpcore 1.0.9, AnyIO 4.16.0 and websockets 17.1.
Install the [runner dependencies](../guides/roadmap-execution.md#local-room-workload).
Place the selected executable at `target/release/nexis-gateway` in the runner checkout.
Set `gateway_revision` to its full commit ID.
Run this command from the runner root.

```sh
python3 tests/smoke/qp1_room_load.py --smoke --gateway-revision "$gateway_revision"
```

Save `artifacts/qp1/report.json` after each run.
Check the runner revision and binary digest before calculating ratios.
The shared Debian 13 host exposed 12 logical CPUs on AMD EPYC 7763 and ran Linux `6.12.121+deb13-amd64`.
The measurements exclude remote access, external providers and durable storage.

## Six pairs of 30-minute runs

We kept the two gateway builds and the exclusive HTTP clients from series 3.
A is `5ffd1cae`. B is `feb92f6b`.
We ran A first in odd pairs and B first in even pairs.
Each run used a fresh gateway and a five-minute warm-up followed by 30 minutes of measurement.
We retained every measured run. The two short startup checks have separate denominators.

Each second the runner scheduled 50 writes of 1 KiB, ten room lists and ten full history reads.
Each write had ten recipients. A trial scheduled 126,000 HTTP requests and 900,000 deliveries.
The runner kept warm-up history. It limited HTTP requests in flight to 160 and made no retries.

### Scheduled work

The primary result is the change in the fraction of planned work that finished on time.
We subtract A's count from B's in each pair and multiply by 100 divided by the planned count.
The client must validate HTTP responses within two seconds of schedule.
Valid deliveries must arrive within two seconds of the scheduled write.
We report differences in percentage points (pp).
A positive difference means B finished more work on time. Missed launches stay in the denominator.

| Pair | Order | HTTP (pp) | Delivery (pp) |
| --- | ---: | ---: | ---: |
| 1 | AB | -1.64 | -2.31 |
| 2 | BA | -6.87 | -7.49 |
| 3 | AB | +10.94 | +11.59 |
| 4 | BA | -19.06 | -22.43 |
| 5 | AB | -4.44 | -2.98 |
| 6 | BA | -0.23 | +0.55 |
| Median | AB | -1.64 | -2.31 |
| Median | BA | -6.87 | -7.49 |
| Median (min, max) | All | -3.04 (-19.06, +10.94) | -2.65 (-22.43, +11.59) |

The two order groups each have only three pairs. Their medians cannot isolate the effect of host load.
A fixed arrival rate limits the possible number of timely responses.
A completed at least 41,536 requests and 299,743 deliveries on time in each trial.
Even a perfect B could achieve at most `126,000 / 41,536` for HTTP and `900,000 / 299,743` for deliveries.
These ratios are below 3.04× and 3.01×.
This bound applies to timely counts. It says nothing about maximum throughput or latency ratios.

### Timings and failures

The first table distinguishes the two HTTP clocks.
The percentage uses attempts as its denominator and allows two seconds from the actual start.
The scheduled count includes only successes within two seconds of the planned start.
QG-03 requires at least 99.9% of attempts to succeed within two seconds of the actual start.
QG-02 requires HTTP p95 at most 200 ms, HTTP p99 at most 500 ms and delivery p95 at most 500 ms.
A dash indicates missing samples.

| Run | Attempts | From start (%) | Timeouts | From schedule | Timely deliveries | QG-02 | QG-03 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A1 | 125,334 | 41,807 (33.36%) | 83,527 | 41,536 | 299,743 | fail | fail |
| B1 | 125,746 | 39,590 (31.48%) | 86,156 | 39,464 | 278,937 | fail | fail |
| B2 | 125,738 | 51,089 (40.63%) | 74,649 | 50,789 | 369,736 | fail | fail |
| A2 | 125,977 | 59,812 (47.48%) | 66,165 | 59,451 | 437,125 | fail | fail |
| A3 | 125,174 | 44,189 (35.30%) | 80,985 | 43,804 | 326,550 | fail | fail |
| B3 | 125,505 | 58,078 (46.28%) | 67,427 | 57,594 | 430,894 | fail | fail |
| B4 | 125,270 | 43,940 (35.08%) | 81,330 | 43,561 | 317,572 | fail | fail |
| A4 | 125,819 | 68,190 (54.20%) | 57,629 | 67,571 | 519,437 | fail | fail |
| A5 | 125,915 | 58,473 (46.44%) | 67,442 | 58,156 | 421,881 | fail | fail |
| B5 | 125,841 | 53,020 (42.13%) | 72,821 | 52,564 | 395,053 | fail | fail |
| B6 | 125,944 | 58,068 (46.11%) | 67,876 | 57,499 | 427,308 | fail | fail |
| A6 | 125,928 | 58,158 (46.18%) | 67,770 | 57,790 | 422,403 | fail | fail |

The first three B runs failed both gates. All 12 runs failed both gates.
Every qualifying run must meet both gates. These results cover the measured thresholds on a shared host.
QP-1 requires a dedicated gateway allocation.
The separate QG-05 check requires a 24-hour soak with a bounded working set.

Latencies are in milliseconds. Each HTTP sample is one success in the From start column.
Delivery latency starts when the client begins a write attempt, before it prepares the payload.
It ends when the subscriber reads the first matching frame. The subscriber timestamps the frame before decoding it.
The samples include late arrivals.
The runner reports percentiles to 0.001 ms. We used those values for the thresholds.
The peak resident set size (RSS) and mean CPU use come from the gateway process samples during measurement.
One-second samples can miss short peaks.

| Run | HTTP p50 / p95 / p99 | Delivery samples | Delivery p50 / p95 / p99 | Peak RSS (MiB) | CPU cores |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 | 123.9 / 1,083.8 / 1,767.1 | 300,360 | 84.6 / 617.5 / 1,180.5 | 113.0 | 0.09 |
| B1 | 106.5 / 914.4 / 1,638.4 | 278,980 | 74.5 / 385.5 / 692.0 | 101.7 | 0.09 |
| B2 | 95.9 / 1,012.2 / 1,710.4 | 370,950 | 64.3 / 580.3 / 1,250.3 | 141.3 | 0.12 |
| A2 | 138.6 / 1,113.9 / 1,830.7 | 437,520 | 101.5 / 519.6 / 915.2 | 149.2 | 0.15 |
| A3 | 175.5 / 1,150.2 / 1,796.0 | 328,560 | 127.9 / 840.0 / 1,429.0 | 130.6 | 0.12 |
| B3 | 188.4 / 1,301.4 / 1,853.2 | 431,590 | 142.9 / 745.2 / 1,260.7 | 182.2 | 0.16 |
| B4 | 176.7 / 1,271.9 / 1,847.8 | 318,240 | 123.6 / 569.4 / 1,074.5 | 128.2 | 0.12 |
| A4 | 201.3 / 1,282.8 / 1,881.5 | 521,160 | 159.5 / 740.3 / 1,380.8 | 187.6 | 0.18 |
| A5 | 111.6 / 1,219.7 / 1,831.3 | 422,780 | 79.6 / 401.5 / 874.5 | 156.6 | 0.15 |
| B5 | 187.1 / 1,239.3 / 1,876.3 | 396,650 | 138.6 / 707.3 / 1,243.2 | 154.1 | 0.14 |
| B6 | 178.1 / 1,387.9 / 1,904.7 | 427,640 | 133.9 / 508.6 / 918.1 | 164.8 | 0.16 |
| A6 | 124.2 / 1,183.2 / 1,810.7 | 423,610 | 92.8 / 491.1 / 1,007.7 | 149.1 | 0.15 |

Each build had 756,000 planned requests and 5,400,000 planned deliveries across its six trials.
The counts below overlap. A late launch can succeed, and an arrival can lack an HTTP acknowledgement.

| Outcome across six trials | A | B |
| --- | ---: | ---: |
| Attempted HTTP requests | 754,147 | 754,044 |
| Within 2 s of start | 330,629 | 303,785 |
| Within 2 s of schedule | 328,308 | 301,471 |
| Timeouts | 423,518 | 450,259 |
| Other failed attempts | 0 | 0 |
| Expired before the attempt | 0 | 0 |
| At the in-flight limit | 1,853 | 1,956 |
| Launched at or after the next slot | 476,780 | 500,302 |
| Timely deliveries | 2,427,139 | 2,219,500 |
| Late deliveries | 6,851 | 4,550 |
| Deliveries with no write attempt | 12,490 | 12,170 |
| Missing after acknowledgement | 0 | 0 |
| Missing without acknowledgement | 2,953,520 | 3,163,780 |
| Acknowledgement ID mismatch | 0 | 0 |
| Arrivals without HTTP acknowledgement | 3,010 | 2,120 |
| Duplicate frames | 0 | 0 |
| Invalid frames including warm-up | 0 | 0 |
| Disconnects | 0 | 0 |

[All runs and per-route counts](/benchmarks/qp1-release-pairs.csv) · [Compressed reports](/benchmarks/qp1-release-pairs.json.gz)

### What the timeouts tell us

B had 316,725 write timeouts, 60,677 room list timeouts and 72,857 history timeouts.
Hold the number of attempts and the write outcomes fixed in each run.
If every attempted read succeeded on time, the success fraction would be `1 - write_timeout / http_attempted`.
The six values range from 50.72% to 62.93%.
QG-03 allows at most `floor(http_attempted / 1000)` failures.
Even with perfect reads, each run would need 46,404 to 61,838 more timely writes.
This calculation cannot predict whether faster reads would also reduce write delays.

The [client](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/007fdebfd06d0148ff431b6591ea4a8bd4fd14e3/tests/smoke/qp1_room_load.py#L252-L260) records the status only after the HTTP call returns.
For each route, subtract the sum of `status_counts` from `attempted` in the compressed reports.
The client recorded no status for 448,074 of B's 450,259 timeouts, including 316,590 write timeouts.
These counters cannot separate client scheduling, transport and gateway delays.

Every 201 response in B had a valid ID. Subscribers also observed 2,120 deliveries without an HTTP acknowledgement.
Each measured sequence contributes at most one arrival per subscriber, and each room has ten subscribers.
Thus at least 212 writes produced a matching event despite the missing HTTP status.
The events alone cannot establish durable storage.

### Repeat the full comparison

Use the builds and dependencies from the short run instructions.
Set the resource limits described below. The command alone does not set them.
Use runner `007fdebfd06d0148ff431b6591ea4a8bd4fd14e3` on both sides.
Run A1, B1, B2, A2, A3, B3, B4, A4, A5, B5, B6 and A6 in order.
Set `gateway_revision` to the full commit ID for the binary.
Save each report separately.

```sh
python3 tests/smoke/qp1_room_load.py --gateway-revision "$gateway_revision"
```

Each run used two Linux cgroups. The gateway had `cpu.max=200000 100000`. The client had no CPU quota.
Both had a 4 GiB memory limit and no swap. These limits did not reserve any CPU.
The one-minute host load average at process start ranged from 64.4 to 113.1 across the 12 trials.
The launcher initially put both processes in the gateway group.
It moved the client out 1.303–3.084 seconds after launch.
The resource log has no timestamp for the start of warm-up.
Early charges can remain with the gateway group. Group totals span startup through exit.

The compressed file includes exact revisions, SHA-256 digests, subscriber counts and resource records.
Each `resources.samples` row lists elapsed seconds, one-, five- and fifteen-minute host load averages,
then gateway and client group memory in bytes. CPU pressure totals use microseconds.
The process series records planned and actual offsets for 1,801 samples per trial.

Recalculate the paired differences from the repository root.

```sh
python3 - <<'PY'
import csv, statistics
with open('docs/public/benchmarks/qp1-release-pairs.csv') as f:
    rows = list(csv.DictReader(f))
assert len(rows) == 12
for field, total in [('http_timely_from_schedule', 126000), ('ws_on_time', 900000)]:
    delta = []
    for trial in range(1, 7):
        pair = [r for r in rows if int(r['trial']) == trial]
        assert [r['build'] for r in pair] == ['baseline', 'candidate'][::1 if trial % 2 else -1]
        a, b = [int(r[field]) for r in sorted(pair, key=lambda x: x['build'])]
        delta.append(100 * (b - a) / total)
    print(field, statistics.median(delta), min(delta), max(delta))
    print('AB', statistics.median(delta[::2]), 'BA', statistics.median(delta[1::2]))
PY
```

## A late acknowledgement still identifies the message

In B3 the gateway returned 43,137 HTTP 201 responses to measured writes.
The client accepted all 43,137 message IDs. It finished validating 43,123 within two seconds of the actual start.
Of those, 103 missed the deadline relative to the schedule. That left 43,020 writes on time by both measures.

The [runner](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/007fdebfd06d0148ff431b6591ea4a8bd4fd14e3/tests/smoke/qp1_room_load.py#L235-L304) records a valid acknowledgement before it checks elapsed time.
A timely write requires a valid acknowledgement. A valid acknowledgement requires a 201 response.
A response with a reused ID can have status 201 and fail validation.

Each measured write has one sequence number and at most one attempt.
The [delivery loop](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/007fdebfd06d0148ff431b6591ea4a8bd4fd14e3/tests/smoke/qp1_room_load.py#L325-L361) visits that number once for each of the ten subscribers in the room.
It counts each accepted ID ten times in `confirmed_write`, even if a frame never arrives.
Warm-up writes stay outside these counts.

B3 recorded 431,370 expected deliveries for confirmed writes.
Dividing by ten gives 43,137 valid acknowledgements. Fourteen finished late.
No confirmed delivery was missing. No ID mismatched.
The 431,590 observed arrivals include 220 without an HTTP acknowledgement.

Run `python3 -m unittest discover -s tests/smoke -p test_qp1_room_load.py` from a checkout that includes `test_write_ack_owns_id_even_after_deadline`.
The test moves the validation clock to 1.99, 2.00 and 2.01 seconds.
Only the last case times out. All three require the message in later history and reject a second claim on its ID.
We repeated the test with the original single-client constructor on `3c942c1`. That runner accepted the second claim in all three cases.

## Time spent reading a buffered response

In [three earlier 30-minute runs](qp1-room-load.md) on `973ad45`, the exclusive clients attempted 53,893 history reads.
They recorded 20,544 timeouts. Of those, 1,075 had HTTP status 200.
The other 19,469 had no recorded status. The reports cannot attribute these timeouts to a specific component.

The runner decodes and checks one history response at a time on the event loop.
At ten reads per second, this thread has one second to check ten responses and do its other work.
The table shows median seconds for ten checks and the range across five batches.
The [samples](/benchmarks/qp1-history-budget.csv) exclude network traffic and gateway execution.

| Messages per response | Response bytes | Thread CPU (s) | Elapsed time (s) |
| ---: | ---: | ---: | ---: |
| 1,500 | 1,722,001 | 0.105 (0.091–0.117) | 0.107 (0.092–0.118) |
| 6,000 | 6,888,001 | 0.392 (0.381–0.412) | 0.403 (0.395–0.416) |
| 10,500 | 12,054,001 | 0.703 (0.677–0.777) | 0.726 (0.678–0.858) |

The control used the `c794b42` client and one synthetic room on the same `973ad45` release.
We set `NEXIS_RATE_LIMIT_RPM=20000` only to prepare this separate fixture.
We wrote the messages for room zero in sequence, with indices 0, 10, 20 and so on.
At each size, we kept the complete response and the acknowledgement state. We stopped the gateway before timing.

For each size, the validator rejected a missing acknowledged message, a repeated ID and a changed body.
Repeat `workload.valid_history(response.json(), 0, count)` ten times to warm up each size.
Run five batches of ten checks per size. Reverse the order of the sizes after each round.
Measure `time.thread_time_ns()` and `time.perf_counter_ns()` around each batch.

Each batch took less than one second of thread CPU.
Other tasks, scheduling delays and network activity can still cause missed deadlines.
This control cannot establish a gateway limit.

## Post-drain check

A separate run of B finished the 30-minute measurement. The extra check then failed with `TimeoutError`.
The report lacks the request name, operation counts and final room histories for this check.
We cannot tell how many writes without HTTP status appeared in history.
We excluded the diagnostic from the six pairs. We did not run two planned repeats.

The client attempted 89,775 writes during measurement and recorded 35,615 HTTP 201 responses.
That leaves 54,160 writes without a status.
Subscribers observed 310 deliveries without an acknowledgement, so at least 31 of those writes produced an event.
This lower bound gives no guarantee of durability.

The check starts after subscriptions close. It reads `/metrics`, fetches all ten histories as the sender and reads `/metrics` again.
The [handler](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/feb92f6b1c45624e0eca00f097cf1a2bafadd816/crates/nexis-gateway/src/rooms/interfaces.rs#L289-L303) counts a successful send before returning the HTTP response.
In the short control, both readings counted 70 successful sends.
The ten histories contained all 70 distinct messages, including 20 from warm-up.
Only the history counter increased, by ten.

[Short control and failed diagnostic](/benchmarks/qp1-write-readback.json.gz) · Inspect `smoke-1.report.readback` and `trial-1.report.readback`.
The measurement process exited with status zero in both cases.
The separate check rejected the full run because it lacked all eight flags.
The [later experiment](cancelled-clients.md) used an independent client for readback. Its driver returns a nonzero exit code for incomplete checks.

### Repeat the check

Use runner `007fdeb` and build B with the resource limits from the full comparison.
Save the code below outside the runner checkout.
Use UTF-8 with Unix line endings and exactly one final newline.
The copy button omits that newline.

Set `probe` to the file path.
Check the file's SHA-256 digest against `e5c2f20347d5d6221fb4984da6c1dbae772ed64b27a8ef2d0928759067270a9b`.
Run the command from the runner root.
The 30-second limit applies only to extra requests after measurement.

```sh
PYTHONPATH=tests/smoke:sdk/python python3 "$probe" --gateway-revision "$gateway_revision"
```

For the short control, add `--smoke`.
Check that all eight flags in `readback.checks` are true in `artifacts/qp1/report.json`.
An `error_type` in place of these flags means that the check failed.

::: details Python code for the post-drain check

```python
"""Compare QP-1 observations with in-memory room histories after the final drain."""
import asyncio
from collections import Counter
import re

import qp1_room_load as q

OPERATIONS = {"write": "send_message", "history": "list_messages", "room_list": "list_rooms"}
exercise = q.Workload.exercise


async def get(http, path, headers=None):
    async with asyncio.timeout(30):
        response = await http.get(path, headers=headers, timeout=30)
        response.raise_for_status()
        return response


async def metrics(http):
    body = (await get(http, "/metrics")).text
    counts = {op: {} for op in OPERATIONS.values()}
    for line in body.splitlines():
        if not line.startswith(("nexis_operation_throughput_total{", "nexis_operation_errors_total{")):
            continue
        name, labels = line.split("{", 1)
        labels, value = labels.split("} ")
        op = dict(re.findall(r'(\w+)="([^"]*)"', labels))["operation"]
        if op in counts:
            key = "success" if name.endswith("throughput_total") else "errors"
            counts[op][key] = counts[op].get(key, 0) + int(value)
    if any(row.keys() != {"success", "errors"} for row in counts.values()):
        raise ValueError("Missing operation counters")
    return counts


def route_counts(result):
    attempted = len(result.delays)
    known = sum(result.statuses.values())
    return dict(attempted=attempted, status_known=known, no_status=attempted - known,
                timeout=result.outcomes["timeout"], success=result.outcomes["success"])


def compare(work, visible, indices):
    totals = Counter(dict.fromkeys("""
        attempted acked visible_acked visible_unacked absent_acked absent_unacked
        ack_history_mismatch ws_seen_unacked ws_all_unacked deliveries_unacked
        ws_missing_acked ws_missing_unacked ws_ack_mismatch ws_history_mismatch
        ws_without_history ws_conflicting_sequences
    """.split(), 0))
    subscribers = [[s for s in work.subscribers if s.room == room] for room in range(q.ROOMS)]
    for i in indices:
        if not work.sent_at[i]:
            continue
        ack = work.ack_ids[i]
        stored = visible.get(i)
        suffix = "acked" if ack else "unacked"
        totals["attempted"] += 1
        totals["acked"] += bool(ack)
        totals[("visible_" if stored else "absent_") + suffix] += 1
        totals["ack_history_mismatch"] += bool(ack and stored and ack != stored)
        ids = [s.message_ids[i // q.ROOMS] for s in subscribers[i % q.ROOMS] if s.arrivals[i // q.ROOMS]]
        totals["ws_missing_" + suffix] += q.SUBSCRIBERS - len(ids)
        totals["ws_conflicting_sequences"] += len(set(ids)) > 1
        totals["ws_ack_mismatch"] += sum(not work.consistent_with_acks(i, mid) for mid in ids)
        if stored:
            totals["ws_history_mismatch"] += sum(mid != stored for mid in ids)
        else:
            totals["ws_without_history"] += len(ids)
        if not ack:
            totals["ws_seen_unacked"] += bool(ids)
            totals["ws_all_unacked"] += len(ids) == q.SUBSCRIBERS
            totals["deliveries_unacked"] += len(ids)
    return dict(totals)


async def readback(work):
    http = work.clients[-1]
    before = await metrics(http)
    visible = {}
    valid_rooms = rows = 0
    for room, room_id in enumerate(work.rooms):
        response = await get(http, f"/v1/rooms/{room_id}/messages", work.headers(work.tokens[room][0]))
        messages = response.json()
        valid_rooms += work.valid_history(messages, room, work.room_ack_counts[room])
        rows += len(messages)
        for msg in messages:
            i = work.message_index(room, msg["roomId"], msg["sender"], msg["text"], msg["id"])
            visible.setdefault(i, msg["id"])
    after = await metrics(http)
    split = work.warmup * work.write_rate
    phases = {}
    for phase, indices in (("warmup", range(split)), ("measurement", range(split, work.writes))):
        routes = {route: route_counts(result) for route, result in work.phases[phase].items()}
        phases[phase] = dict(routes=routes, writes=compare(work, visible, indices))
    checks = {
        "client_pool": len(work.clients) == q.MAX_IN_FLIGHT and not work.in_flight,
        "subscribers": sorted((s.room, s.member) for s in work.subscribers) ==
                       [(r, m) for r in range(q.ROOMS) for m in range(q.SUBSCRIBERS)],
        "attempts": all(p["routes"]["write"]["attempted"] == p["writes"]["attempted"] for p in phases.values()),
        "acks": sum(p["writes"]["acked"] for p in phases.values()) == sum(work.room_ack_counts),
        "histories": valid_rooms == q.ROOMS and rows == len(visible) == len(set(visible.values())),
        "ws_consistent": not any(p["writes"][key] for p in phases.values() for key in
                                 ("ws_conflicting_sequences", "ws_ack_mismatch",
                                  "ws_history_mismatch", "ws_without_history")),
        "send_count": before["send_message"]["success"] == len(visible),
        "metrics_delta": all(after[op]["success"] - before[op]["success"] == (q.ROOMS if op == "list_messages" else 0)
                             and after[op]["errors"] == before[op]["errors"] for op in before),
    }
    return dict(before=before, after=after, history_rows=rows, valid_rooms=valid_rooms,
                unique_sequences=len(visible), unique_ids=len(set(visible.values())), phases=phases, checks=checks)


async def with_readback(self, process):
    report = await exercise(self, process)
    try:
        report["readback"] = await readback(self)
    except Exception as error:
        report["readback"] = {"error_type": type(error).__name__}
    return report


if __name__ == "__main__":
    q.Workload.exercise = with_readback
    q.main()
```

:::
