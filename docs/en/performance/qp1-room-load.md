# QP-1 room load on a shared host

[简体中文](../../zh-CN/performance/qp1-room-load.md) · [Paired gateway runs](gateway-validation.md) · [Cancelled clients](cancelled-clients.md)

The load generator stalled during some runs with many requests in one HTTPX connection pool.
With progress sampling, exclusive clients completed more requests on time in all six pairs.
Without sampling, the median paired ratio of timely HTTP counts was close to one.
Both generators used the same gateway binary. These measurements cannot establish a gateway speedup or qualify QP-1.

## Measurements

Each run started a fresh in-memory gateway on loopback.
Ten subscribers joined each of ten rooms.
Every second the runner scheduled 50 writes, ten room lists and ten full history reads.
Each write carried 1,024 bytes of text.
The rooms retained warm-up writes. History grew throughout each run.

The planned success fraction allows two seconds from the scheduled time.
The attempted fraction uses two seconds from the actual start.
A late launch started at least one stream interval behind schedule.
Unsent requests remain in the planned count.
Each planned write contributes ten deliveries, even when the runner cannot start the write.
The [workload definition](../guides/roadmap-execution.md#local-room-workload) specifies validation and the drain.

### Six pairs with progress sampling

The client and gateway shared a two-CPU quota and 3 GiB of memory with swap disabled.
Each pair used a 20-second warm-up and a 180-second measurement for each runner.
Odd pairs started with the shared pool. Even pairs reversed the order.

| Total across six runs | Shared pool | Exclusive clients |
| --- | ---: | ---: |
| Planned HTTP requests | 75,600 | 75,600 |
| Attempted HTTP requests | 42,214 | 74,610 |
| Successful HTTP responses within two seconds of schedule | 7,120 | 61,098 |
| HTTP timeouts | 34,364 | 12,147 |
| Late launches | 41,255 | 54,753 |
| Deliveries within two seconds of schedule, out of 540,000 | 55,226 | 448,629 |
| Final-minute samples with no additional HTTP success, out of 36 | 36 | 0 |

The median paired ratio of timely HTTP counts was 14.54×. The range was 4.01× to 556×.
In the last pair, only 16 shared-pool requests finished on time.
The small denominator explains the high ratio.
The exclusive clients started more requests. Late launches increased in four pairs.
The share of late launches among attempts fell from 97.7% to 73.4%.

The observer sampled cumulative counts every ten seconds.
Each progress entry records the scheduled and observed offsets in seconds, valid write acknowledgements, successful HTTP responses, active tasks and client CPU seconds.
Those counters include warm-up. The final-minute comparison uses six differences between offsets 140 and 200.
Sampling itself can run late.

[Paired totals and percentiles](/benchmarks/qp1-client-pairs.csv) · [Per-route, subscriber, resource and progress data](/benchmarks/qp1-client-pairs.json.gz)

### Six pairs without progress sampling

We repeated the same schedule, quotas and alternating order with the direct command below.
The first shared-pool run completed 12,434 of 12,600 HTTP requests on time.
We kept that pair and ran five more.
Both series used the same gateway and runner revisions.
The direct runs did not record progress intervals.

| Total across six runs | Shared pool | Exclusive clients |
| --- | ---: | ---: |
| Attempted HTTP requests | 75,600 | 75,554 |
| Timely HTTP responses out of 75,600 scheduled | 75,341 | 75,359 |
| HTTP timeouts | 243 | 132 |
| Late launches | 3,255 | 5,546 |
| Timely deliveries out of 540,000 scheduled | 538,380 | 538,353 |

Exclusive clients completed more HTTP requests on time in one pair, as many in two and fewer in three.
They launched more requests late in every pair.
The median paired ratio of timely HTTP counts was 0.99992×. The range was 0.98881× to 1.01335×.
The host load also changed. The two series cannot isolate the effect of sampling.
The first direct pair has no starting load average.

[Direct runs](/benchmarks/qp1-direct-pairs.csv) · [Per-route, subscriber and resource data](/benchmarks/qp1-direct-pairs.json.gz)

### Three full runs per generator

Each run scheduled 126,000 HTTP requests and 900,000 deliveries after five minutes of warm-up.
Each measurement lasted 30 minutes. The gateway had a two-CPU quota, 4 GiB of memory and no swap.
The client had a separate 4 GiB limit and no CPU quota.
The launcher moved the client out of the gateway group after process creation.
The resource logs do not establish when warm-up began.
The three shared-pool runs came first. The two groups ran at different times under different host loads.
The host also ran other workloads. The quota did not reserve exclusive CPUs.

| Run | HTTP attempts | Within 2 s of start | Within 2 s of schedule | Timely deliveries |
| --- | ---: | ---: | ---: | ---: |
| Shared 1 | 47,782 | 0 (0.00%) | 0 (0.00%) | 0 (0.00%) |
| Shared 2 | 45,133 | 0 (0.00%) | 0 (0.00%) | 0 (0.00%) |
| Shared 3 | 47,471 | 0 (0.00%) | 0 (0.00%) | 0 (0.00%) |
| Exclusive 1 | 125,617 | 80,976 (64.46%) | 80,534 (63.92%) | 582,077 (64.68%) |
| Exclusive 2 | 125,902 | 96,313 (76.50%) | 95,966 (76.16%) | 698,949 (77.66%) |
| Exclusive 3 | 125,740 | 86,304 (68.64%) | 85,807 (68.10%) | 634,561 (70.51%) |

| Run | HTTP p95 (ms) | HTTP p99 (ms) | Delivery p95 (ms) | Peak RSS (MiB) | Mean CPU (cores) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shared 1 | — | — | — | 52.01 | 0.0007 |
| Shared 2 | — | — | — | 42.77 | 0.0007 |
| Shared 3 | — | — | — | 38.78 | 0.0007 |
| Exclusive 1 | 909.049 | 1,737.831 | 506.594 | 205.10 | 0.1971 |
| Exclusive 2 | 734.327 | 1,762.278 | 308.727 | 276.20 | 0.2424 |
| Exclusive 3 | 896.962 | 1,801.793 | 628.550 | 229.81 | 0.2252 |

HTTP percentiles include successful attempts. Delivery latency runs from the start of the write attempt to the first matching frame at the subscriber.
A dash indicates no samples. RSS and CPU refer to the gateway process during measurement.
The runner samples RSS once per second. It can miss shorter peaks.

All 140,386 shared-pool attempts timed out. The other 237,614 planned requests never started.
The shared-pool count of timely responses was zero, so a ratio of timely counts would be undefined.
The exclusive clients started 377,259 requests. They recorded 113,666 timeouts and 262,307 responses within two seconds of schedule.
Late launches rose from 140,386 to 175,710.

For the exclusive clients, 1,915,587 of 2,700,000 planned deliveries arrived on time.
All 1,918,430 deliveries for acknowledged writes arrived before the drain ended.
The runner also observed 3,980 deliveries without an HTTP acknowledgement.
An HTTP timeout alone cannot establish that the gateway rejected a write.

No run met the QG-03 target of 99.9% successful attempts within two seconds.
The reports recorded no duplicate frames, invalid frames, mismatched acknowledgements or subscriber disconnects.
These runs cannot qualify QP-1 or replace the 24-hour soak with a bounded working set.

[Full runs and percentiles](/benchmarks/qp1-full-rooms.csv) · [Per-route, subscriber and resource data](/benchmarks/qp1-full-rooms.json.gz)

## Why full history grows expensive

Assume every scheduled write, including warm-up, receives a valid acknowledgement within two seconds of schedule.
Assume every history read succeeds and the gateway retains all writes.

Each room receives five writes per second. During second `s`, each read must include the writes scheduled before second `s - 2`.
Their acknowledgement deadlines have already passed.
Ten history reads per second must therefore cover at least `50 × (s - 2)` messages.
Summing from second 300 through 2,099 gives 107,775,000 message bodies, or 102.78 GiB of decoded text.
The final second alone requires at least 102.39 MiB.

This bound describes a fully successful schedule. It excludes JSON overhead and says nothing about compression or measured network traffic.
Paging or truncating the reads would change this workload.

## Why the clients stay bounded

The shared pool searched pending requests and available connections when requests had to wait.
The exclusive runner in these measurements used 160 clients with one connection each.
It reused the last client that a task returned.

The scheduler admits at most 160 tasks. Each task holds at most one client.
An expired slot takes none. An admitted task that needs a client has at most 159 other tasks ahead of it.
Setup finishes before scheduling starts. The event loop cannot switch tasks during a list removal or insertion.
If each task returns one client before it finishes, the pool always has an entry for the next admitted attempt.

An entry can still fail to send. With HTTPX 0.28.1 and httpcore 1.0.9, a deadline interrupted the first response during close.
All three reads timed out. The loopback server saw only the first one.

The current runner closes the interrupted client and returns one replacement.
In the [regression test](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/smoke/test_qp1_room_load.py), the first read still times out. Both later reads reach the server and succeed.
This argument assumes one event loop, the same admission limit and successful client creation.
It cannot bound service time or identify which earlier timeouts had this cause.

## Repeat the measurements

Build the gateway from `973ad4513777c67326ee3a8e63464afa86f080f3` with the locked default features.
Use a fresh target directory for this build.

```sh
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p nexis-gateway
```

The measured binary had SHA-256 `e48ec91c14bed97e483ada1e605e4774a14a2b0a97842d30e91ed4bd57894fc2`.
Use the same binary at `target/release/nexis-gateway` in both runner checkouts.
Use `fa174150f95990c2ee976ff369f859457bdd973f` for the shared pool.
Use `c794b42282102c7418fa85f813aaef8e8f824290` for exclusive clients.
The subsequent source edit removed one comment.
Both runners use report version 3. Keep the two timing series separate.

The shared Debian 13 host exposed 12 logical CPUs on AMD EPYC 7763 and ran Linux `6.12.121+deb13-amd64`.
The build used Rust 1.99.0. The runners used Python 3.13.5, HTTPX 0.28.1, httpcore 1.0.9, AnyIO 4.16.0 and websockets 17.1.
Install `tests/smoke/requirements.txt` from each checkout root.
Pin the transitive dependencies to the versions above.

For the short comparison, use this invocation for each position in a pair.
It repeats the workload without the separate progress observer.

```sh
PYTHONPATH=tests/smoke:sdk/python python3 - <<'PY'
import asyncio, json, qp1_room_load as runner
runner.ARTIFACTS.mkdir(parents=True, exist_ok=True)
print(json.dumps(asyncio.run(runner.run(20, 180, 50, 20))))
PY
```

For the full runs, apply the resource limits above. Run this command three times per checkout.
Save `artifacts/qp1/report.json` after each invocation.

```sh
python3 tests/smoke/qp1_room_load.py --gateway-revision 973ad4513777c67326ee3a8e63464afa86f080f3
```

The CSV files show aggregate outcomes and p50, p95 and p99 in milliseconds.
Empty latency cells mean no samples. The compressed reports include gateway and runner digests.
They omit request content, credentials and process identifiers.
