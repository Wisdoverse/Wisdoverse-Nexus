# Performance Benchmarks

[简体中文](../../zh-CN/performance/benchmark-report.md) · [Paired gateway runs](gateway-validation.md)

This page documents the benchmark entry points that are present in the
source-available repository. Results vary by hardware, operating system, runtime
configuration, and feature flags. Treat local results as capacity-planning input,
not as a guarantee.

## Benchmark Scope

| Area | Benchmark |
| --- | --- |
| Gateway WebSocket connections | `crates/nexis-gateway/benches/websocket_connections.rs` |
| Gateway message throughput | `crates/nexis-gateway/benches/message_throughput.rs` |
| Gateway routing | `crates/nexis-gateway/benches/routing.rs` |
| [PostgreSQL room pages](postgres-room-pages.md) | `tests/smoke/room_page_benchmark.py` |
| [QP-1 room load](qp1-room-load.md) | `tests/smoke/qp1_room_load.py` |
| In-memory room authorization | `crates/nexis-gateway/benches/room_membership.rs` |
| Context summarization | `crates/nexis-context/benches/context_summarization.rs` |
| Context window eviction | `crates/nexis-context/tests/context_window_benchmark.rs` |
| Meeting SFU domain | `crates/nexis-meeting/benches/sfu_benchmark.rs` |
| Document CRDT domain | `crates/nexis-doc/benches/crdt_benchmark.rs` |
| In-memory A2A discovery | `crates/nexis-ai/tests/a2a_discovery_benchmark.rs` |

## Gateway load tests

The [earlier workflow](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52137529826) passed after all three gateway targets failed.
The room requests lacked valid credentials. The WebSocket client expected a text echo before authentication.
CI now requires a successful gateway command and one timing for each of the nine cases.

- Routing covers health, room creation and a message in one room.
- Message batches contain 1, 10 or 100 sends. A fresh router and room isolate each batch.
  The room setup and 100 sends share a rate limit of 100 by default. Set the test limit as shown below.
- WebSocket batches connect and authenticate 1, 5 or 20 clients over loopback.
  Each reply must identify the expected human member. The timer excludes server startup and client disposal.

The changed fixtures start a new timing series.
The HTTP benchmarks call the router directly. The [stress tests](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/stress/README.md) use loopback HTTP.
Neither workload establishes [QP-1 qualification](../guides/roadmap-execution.md#qualification-profile-qp-1).

The [five main-branch runs](/benchmarks/gateway-hosted.csv) each produced nine unique gateway timings.
We checked the commit and the SHA-256 digest of each downloaded archive.
The optional storage step failed in all five runs because the remote had no `gh-pages` branch.
The results establish that the benchmarks ran. They do not verify historical alerts.

[a56685c](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52171425713) · [31d9033](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52178188057) · [232c93a](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52183724913) · [aea0859](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52186723050) · [feb92f6](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612273)

The job compares only the nine required cases in the raw gateway output against the fixed reference in `docs/public/benchmarks/gateway-hosted.csv`.
It shows the comparison table in the job summary and keeps the `benchmark-results` artifact.
The job posts no automatic comments and makes no writes to `gh-pages`.

The job flags a timing for review only if it exceeds 120% of that case's median across the five runs.
The comparison uses unrounded values. A flag does not fail the job.
Missing, duplicate, or malformed required timings fail the job.
Shared hosts and revisions vary, so a flag alone cannot establish a regression or predict production performance.

Download the `benchmark-results` artifact. Extract `benchmark-results.txt` into the repository root.
Run the comparison from that directory.

```bash
python3 scripts/gateway_benchmarks.py benchmark-results.txt
```

### How much the review flags varied

The [seven runs](/verification/gateway-comparisons.csv) contain 63 gateway timings.
For each run, we checked the source revision, the archive digest and one timing per case.
The CSV identifies the PR head for a `pull_request` event and the squash commit for a `push` event.

In the first four push runs, the optional storage step still failed to fetch `gh-pages`.
We calculated those flags from the artifacts. The CI jobs did not report them.
For #249 we also checked the table from the job log against the timings, reference medians and unrounded threshold.

| Revision | Event | Cases over 120% | Evidence |
| --- | --- | ---: | --- |
| [#245 (`120e41f`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52472166943) | `push` | 0/9 | Artifact only |
| [#246 (`f6f874e`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52483997005) | `push` | 8/9 | Artifact only |
| [#247 (`7a02bde`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52503774954) | `push` | 0/9 | Artifact only |
| [#248 (`e89bb50`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52517191607) | `push` | 8/9 | Artifact only |
| [#249 (`4d28685`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52543080087) | `push` | 4/9 | Summary and artifact |
| [#249 (`aeb46a4`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52529563954) | `pull_request` | 0/9 | Summary and artifact |
| [#249 (`79eb4bd`)](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52541063251) | `pull_request` | 8/9 | Summary and artifact |

Only two lines in `scripts/gateway_benchmarks.py` changed between the two PR revisions.
The script runs after the measurements. The number of flagged cases changed from zero to eight.
The gateway source was also identical for #245 and #246.
These runs show how much flags can vary with unchanged gateway code. They cannot isolate the cause.

## Run Benchmarks

```bash
NEXIS_RATE_LIMIT_RPM=20000 cargo bench --locked --workspace
```

Run a focused benchmark:

```bash
cargo bench --locked -p nexis-gateway --bench websocket_connections
NEXIS_RATE_LIMIT_RPM=20000 cargo bench --locked -p nexis-gateway --bench message_throughput
cargo bench --locked -p nexis-gateway --bench routing
cargo bench --locked -p nexis-gateway --bench room_membership
cargo bench -p nexis-context --bench context_summarization
cargo bench -p nexis-meeting --bench sfu_benchmark
cargo bench -p nexis-doc --bench crdt_benchmark
```

## Client reconnect

With 32,768 saved messages, Web recovered 52.12× faster and mobile recovered
94.06× faster by the median paired ratio. The timer starts at
`wsClient.connect(roomId)`. It includes WebSocket authentication, room entry,
one HTTP history request and the message store update. It excludes rendering
and native storage. [All 84 observations](/benchmarks/client-reconnect.csv)

| Client | Saved messages | Before (ms) | After (ms) | Paired ratio | Range |
| --- | ---: | ---: | ---: | ---: | ---: |
| Web | 32 | 44.89 | 41.70 | 1.33× | 0.32–1.97× |
| Mobile | 32 | 75.88 | 61.99 | 1.18× | 1.04–1.46× |
| Web | 2,048 | 99.81 | 58.56 | 1.98× | 1.33–4.07× |
| Mobile | 2,048 | 105.04 | 16.87 | 6.24× | 3.77–9.77× |
| Web | 32,768 | 12,833.51 | 220.85 | 52.12× | 36.88–88.93× |
| Mobile | 32,768 | 24,503.26 | 262.33 | 94.06× | 40.37–144.30× |

Each time is the median of six reconnects. Each ratio divides the old time
by the new time for one pair. The table gives the median and range of these
six ratios. Small rooms showed variable results on the shared machine.
These results do not establish a system-wide speedup or QP-1 capacity.

### Web room entry

The Web page previously fetched both room details and a separate history
before joining. Both responses included all saved messages.
Web now uses the details for the initial display. It still refreshes
history after joining to recover messages that arrived during entry.

| Saved rows | Socket admission | Reads before → after | Response bytes before → after |
| ---: | --- | ---: | ---: |
| 8 | Connected | 3 → 2 | 3,728 → 2,511 |
| 32 | Connected | 3 → 2 | 14,835 → 9,916 |
| 8 | Unavailable | 2 → 1 | 2,511 → 1,294 |
| 32 | Unavailable | 2 → 1 | 9,916 → 4,997 |

These are individual navigation checks in Chromium 156 with a local
in-memory gateway. The browser opened each synthetic room from the room
list in both production builds. The unavailable case closed the socket
before admission. The checks compared every rendered ID, sender, text
and position with the saved rows. The table counts only the room details
and history bodies. It measures data transfer, not latency.

### Typing in a Web room

With 8,192 messages, typing 12 characters took 1,655 ms at the median,
down from 4,897 ms. The input now keeps the draft. Each keystroke no
longer asks React to render the message list.

| Messages | Before (ms) | After (ms) | Median paired ratio | Range | Median paired script time ratio |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 32 | 365.37 | 156.01 | 1.86× | 1.30–6.87× | 5.21× |
| 512 | 582.61 | 232.77 | 2.48× | 0.30–6.57× | 16.52× |
| 2,048 | 861.29 | 200.20 | 3.99× | 1.46–8.26× | 36.75× |
| 8,192 | 4,897.29 | 1,654.57 | 3.15× | 0.60–16.06× | 251.36× |

The timer covers Playwright's `keyboard.type('draft sample')` call,
including automation overhead. The last column uses the change in
Chromium's `ScriptDuration` counter during the call. Neither timer
measures time to paint. At 512 and 8,192 messages, individual pairs
included slower results. The shared machine's one-minute load average
rose from 72 to 101. [All 56 samples](/benchmarks/room-typing.csv)

1. Build the Web app before and after the input change in production mode.
2. Connect both builds to one local in-memory gateway.
3. Invite two synthetic members to each room. Use one member per build.
4. Open each room in headless Chromium 156 at 1,280 × 840.
5. Check every rendered ID, sender, text and position against the saved rows.
6. Warm up each build once. Exclude these samples from the medians.
7. Type six times per build. Alternate the first build in each pair.
8. Clear and focus the input before each timed call.
9. Check each draft and verify that the browser sent no message.

The browser repeated the row checks after typing. A synthetic Enter
event with `isComposing` set kept the draft at all four sizes.
Native input methods need separate device checks.

### Receiving messages in a Web room

In rooms seeded with 8,192 messages, four new messages took a median of
9,131 ms before the change and 6,703 ms after it. The Web store now keeps
the same object for messages already marked as read. React can skip those
rows when the browser's time format stays the same. On the next update,
a change of locale or time zone refreshes existing timestamps.
The list still visits every message.

| Initial rows | Pairs | Faster batches | Elapsed ratio (range) | Script ratio |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 48 | 24 | 0.997× (0.179–4.849) | 0.880× |
| 512 | 12 | 9 | 1.821× (0.635–4.658) | 3.031× |
| 2,048 | 12 | 8 | 1.275× (0.407–3.346) | 2.645× |
| 8,192 | 12 | 7 | 1.404× (0.309–4.084) | 3.504× |

Ratios are medians of paired before/after times. Script time fell in 34 of
36 pairs at 512 rows and above. Elapsed time varied on the shared host.
At 8,192 rows, swapping the pages moved the median from 1.489× to 0.861×.
At 32 rows, page-one/page-two medians for two copies of the same build
were 0.676× for the original and 1.139× for the new build.
These runs show less script work in large rooms. They do not establish a
reliable elapsed-time improvement.

Build the Web app with `pnpm --filter @wisdoverse/nexus-web build`. Compare
`RoomDetailPage.tsx` blobs `6041212` and `d0fe4e6` and `messagesStore.ts`
blobs `6dd9019` and `11e7d52`. The run used Node 24.24, headless Chromium 156
and one local gateway built with `cargo build --locked -p nexis-gateway`
at the tree merged in [#209](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/209).
Use a separate room and invited viewer for each page. Post four messages
in sequence, waiting for each WebSocket delivery to appear as read before
the next post. Measure Chromium's elapsed and script time from the first
post through two animation frames after the last update. Check the draft,
delivery order, visible rows and server history against the acknowledged writes.

The [224 timing samples](/benchmarks/web-arrival.csv) include a warm-up
pair (0) followed by six pairs in alternating order per room. A is the
original build and B is the new one. Each size used both AB and BA page
assignments. At 32 rows we ran each assignment four times plus AA and BB
controls. Each batch adds four rows to that room. We discarded an earlier
version that kept stale timestamps. We also repeated an interrupted profile
after Chromium reported a network change during login. The complete profile
counted sender checks in the row component separately from the timing runs.
For a batch starting with `n` rows, the count fell from
`8n + 20` to 8. Each new row still renders on arrival and when marked read.

### Why the merge preserves order

The old check searched the entire saved list for each missing ID.
The new set contains exactly the saved IDs. For string IDs, set membership
and the old equality test agree. The merge starts with every saved row,
including duplicates. After each current row, the suffix contains all
unmatched rows seen so far, in order. Appending only unmatched rows preserves
this property. For `n` saved and `m` current messages, expected work is
`O(n + m)` with up to `n` temporary IDs.

### Repeat the reconnect comparison

1. Install the locked dependencies in both checkouts. Use `3ca257c` for the baseline.
2. Bundle both apps' message stores, session adapters and socket clients with Vite 8.4.0 in production mode.
3. Use Node.js 24.18.0 for both versions. Supply the same synthetic session.
4. Start one loopback gateway from the baseline workspace test build. Use in-memory rooms and a fixture limit of 1,000,000 requests per minute.
5. Create one room per size. Send numbered messages in order without retry keys. Check every acknowledgement.
6. Load each room once per build with an empty store. Exclude these 12 observations from the paired results.
7. Restore the saved IDs in order with stale text. Append one unconfirmed message.
8. Reconnect six times per build. Alternate the first build in each pair.
9. Check each saved ID, sender, text and position. Check the pending tail and Web read status.

All 72 reconnects returned the expected rows. Both builds transferred
5,210,113 bytes of history for the largest room. The shared 12-CPU machine's
one-minute load average went from 70 to 61. A separate profile at 32 and
8,192 messages attributed 1,168 of 1,829 samples to the old nested search.

### Reconnect from the original client baseline

At 65,536 saved rows, the median paired ratio exceeded 100× for both
message stores. It stayed below 100× at the three smaller sizes.
The result includes socket admission, one history request and the store
update. It excludes browser rendering, native storage and input handling.
[All 112 observations](/benchmarks/client-reconnect-scale.csv)

| Client | Saved messages | Before (ms) | After (ms) | Paired ratio | Range |
| --- | ---: | ---: | ---: | ---: | ---: |
| Web | 32 | 41.89 | 46.57 | 1.34× | 0.12–2.54× |
| Mobile | 32 | 10.41 | 9.83 | 1.18× | 0.77–2.27× |
| Web | 2,048 | 98.07 | 40.59 | 2.40× | 1.04–6.61× |
| Mobile | 2,048 | 93.15 | 20.35 | 3.82× | 3.14–13.57× |
| Web | 32,768 | 16,813.87 | 341.41 | 46.20× | 32.47–124.10× |
| Mobile | 32,768 | 21,529.34 | 625.50 | 41.50× | 16.49–96.10× |
| Web | 65,536 | 97,147.98 | 849.45 | 129.98× | 41.38–318.51× |
| Mobile | 65,536 | 90,277.42 | 623.64 | 124.55× | 85.72–194.24× |

This separate comparison uses the `5ffd1ca` clients and the message
store sources from [#205](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/205).
All declared source files and lockfiles matched those revisions by SHA-256.
Both sides used the same `c301151` gateway built with
`cargo build --locked --release -p nexis-gateway`.
To repeat this comparison, use these revisions and the four sizes above
in the preceding reconnect procedure.

The harness checked every saved row and the pending message in all 96 reconnects.
The 16 empty-store runs do not enter the ratios. Both clients read 10,420,225
bytes per request at the largest size. Paired client CPU ratios there were
119.48× for Web and 118.80× for mobile. The host load average fell from 87 to 44.
Individual pairs varied substantially. For 32 rows, the Web median elapsed time
increased even though the median paired ratio exceeded one.

## Legacy chat mentions

`AiApplication::handle_message` includes the most recent 20 messages by default.
The manager now copies the selected suffix under a read lock. For length
`n` and limit `k`, its start is `n.saturating_sub(k)`. It therefore contains
exactly the last `min(n, k)` messages in their original order, including for
zero and `usize::MAX`. The unbounded API still returns all messages.

A local provider echoed each prompt. The timer covered context selection,
provider lookup, prompt construction and the in-process response. This test
excludes network traffic, inference and the separate room assistant run API.

| Stored messages | µs per call, before → after | Paired ratio | Range | Thread CPU ratio | Fill and first call ratio |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 1.50 → 1.37 | 0.95× | 0.87–7.69× | 1.00× | 1.81× |
| 20 | 7.00 → 6.79 | 1.03× | 0.59–1.22× | 1.04× | 1.05× |
| 256 | 22.85 → 6.60 | 3.28× | 0.81–4.66× | 3.29× | 1.53× |
| 3,840 | 289.85 → 5.00 | 68.03× | 28.10–167.31× | 52.89× | 4.03× |
| 16,384 | 1,139.80 → 4.75 | 234.24× | 134.26–332.67× | 181.46× | 17.85× |
| 32,768 | 2,788.94 → 4.70 | 681.85× | 505.94–1,287.58× | 396.44× | 57.59× |

The table compares `5ffd1ca` with application blob `a071e2f5` and manager
blob `d0cb57d1`. Moving the application tests to an integration target
produced blob `3c5d11ed` with identical production code.
Each revision used its own lockfile. We built release
libraries with default features and pinned the process to CPU 10. The shared
host's one-minute load ranged from 54 to 57. Each size used six alternating
pairs after one excluded pair. Times are medians of batch means. Ratios
are medians of the six paired before/after values.

Each fresh process stored four-character messages with alternating user, AI
and system roles. The default 3,840-token budget covered the first four
sizes. Larger cases raised the budget to match the message count. We timed
filling the window, the first call and a batch of 128 additional calls
separately. Every prompt had to match exactly. At 32,768 messages the final
column ranged from 10.18× to 82.71×. No fill-plus-first median reached 100×.

The [168 raw samples](/benchmarks/ai-mention.csv) include a second comparison
against the previous implementation with the same lockfile and cached token
totals (`parent`). At 3,840 messages, the batch wall and CPU ratios were
185.44× and 48.13×. At 32,768, they were 833.52× and 360.07×. For that
largest population, the fill-plus-first ratio was 0.77× (0.22–3.85×).
Use the ranges when interpreting these shared-host results.

To repeat the workload, copy `crates/nexis-gateway/tests/ai_mentions.rs`
into both checkouts. Build each with
`cargo test --locked --release -p nexis-gateway --test ai_mentions --no-run`.
Run the two executables with `--ignored --exact mention_latency --nocapture`
on one CPU, alternating their order. The portable test reports wall time
and checks the complete prompts. The measurement harness also checked every
stored message, used a second room and sampled the calling thread's CPU clock.

## Filling a context window

We timed appending one-token messages to an empty conversation. The default
window has 3,840 available tokens. Larger rows use larger windows.
The two APIs accept a context ID or a room name. Neither run calls a provider.

| Messages | By ID, before → after (µs) | Paired ratio and range | By room, before → after (µs) | Paired ratio and range |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 3.89 → 3.81 | 0.99× (0.88–1.17) | 5.37 → 7.36 | 0.81× (0.67–3.36) |
| 256 | 75.89 → 56.99 | 1.39× (0.84–2.25) | 89.12 → 86.67 | 1.02× (0.81–2.09) |
| 3,840 | 7,816.77 → 1,360.28 | 6.95× (5.13–9.16) | 8,656.31 → 1,698.85 | 5.06× (3.59–5.57) |
| 16,384 | 181,872.84 → 5,164.92 | 37.97× (33.38–40.19) | 214,402.48 → 7,436.51 | 29.40× (14.58–64.94) |
| 32,768 | 975,275.58 → 16,934.18 | 59.69× (38.60–79.42) | 973,014.29 → 21,765.05 | 45.94× (17.95–66.48) |

Each row compares `5ffd1ca` with the production code in manager blob `fa221a13`.
Only the test module changed after measurement. The builds used their own
lockfiles and different Tokio artifacts. We ran release libraries with default
features on CPU 10 of a shared VM. The one-minute load ranged from 28 to 34.
Both builds
received prebuilt messages with a stale count of 999. Each check required
the original IDs, order, roles, text and timestamps, one token per message
and the exact total. All 280 runs passed. Each used a fresh process.
We excluded the first pair for each combination.
The table reports median time per fill and the median and range of six
paired before/after ratios, alternating the first build. The median for 16
messages by room name rose. The interval spans 1×, so the direction is
inconclusive. The manager now derives the room ID on every call.

The [raw samples](/benchmarks/context-append.csv) also compare the immediately
preceding manager (`lifecycle`, blob `8152b79f`) with the same candidate.
These builds used the same lockfile and room lookup. At 3,840 messages the
paired medians were 6.36× by ID and 4.85× by room. At 32,768 they were
85.77× and 55.83×. Thread CPU readings include the clock calls. The separate
final append (`extra_ns`) checks eviction and stays outside the fill timing.

To repeat the fill workload, copy the current test file into each checkout
and build with `cargo test --locked --release -p nexis-context --test context_window_benchmark --no-run`.
Run each executable with `--ignored --exact context_window_fill --nocapture`
on the same CPU. Divide each elapsed time by its repeat count. The portable
test reports wall time only. It fixes timestamps and IDs for validation.

## Context window eviction

The default window has 3,840 tokens available after reserving 256. Each
synthetic context starts with 3,840 one-token ASCII messages. The next message
has 0, 1, or 2,048 tokens and evicts that many messages.

| Messages evicted | Before p50 (µs) | After p50 (µs) | Median paired ratio | Paired ratio range |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 3.910 | 3.500 | 1.15× | 0.97–1.34× |
| 1 | 9.416 | 9.196 | 1.04× | 0.97–1.40× |
| 2,048 | 96,469.318 | 35.176 | 3,402.57× | 359.84–8,966.26× |

Each p50 pools 30 timed calls. For each of six pairs, divide the baseline p50
by the candidate p50. The table gives the median and range of those ratios.
All 180 timed calls and 36 warmups passed validation. [Per-call timings](/benchmarks/context-window-eviction.csv)

The shared Debian 13 VM ran Linux 6.12.118 on an AMD EPYC 7763 with 12 virtual
CPUs. Both builds used Rust 1.99.0, the repository release profile, and default
crate features. The benchmark ran on CPU 3.

The VM's one-minute load average was 212 before measurement and 193 afterward.
The timer includes scheduling delays. The wide range for bulk eviction shows
the variability of these synthetic calls under contention. The results describe
single in-memory calls to this API on that VM.

### Equivalent eviction

After scanning `k` messages, the token sum equals the weight of the first
`k` old messages capped at `usize::MAX`. The previous loop would have removed precisely that prefix.
Both methods read the same next weight, including zero for a missing token count.
Both stop when the sum covers the overflow or at most one old message remains.
One drain removes the counted prefix and preserves the order of the suffix.

The test exhausts up to five weights drawn from missing, zero, one, three and
`usize::MAX`. For targets of zero through 16 and `usize::MAX`, it compares
the count, suffix and token total with repeated front removal.

The truncation strategy accepts an oversized message and retains the newest
old message when one exists.

Without a summarizer, the summarize strategy truncates and appends the message.
On summarizer failure, the manager truncates the original history
and returns `SummarizationFailed`. The context keeps the retained old suffix.

With `n` old messages and `k` evictions, the previous loop shifted the suffix
after each removal. The new method scans the prefix and shifts the suffix once.
The eviction measurements above predate the running total. Today each append
estimates only the incoming text. Truncation subtracts the removed sum unless
the old total saturated. In that case, and after replacing a prefix with
a summary, the manager counts the retained messages again.

### Reproduce the context window comparison

Build the same benchmark in the baseline and candidate checkouts. Use a
separate Cargo target directory for each checkout. Select one available CPU.
Run six pairs and alternate which executable runs first.

```bash
set -e -o pipefail
git worktree add --detach ../context-before 39d264f489ad38f36eab2abe2af62e006db9c015
test_file=crates/nexis-context/tests/context_window_benchmark.rs
install -D "$test_file" "../context-before/$test_file"
build_bench() {
  cargo test --manifest-path "$1/Cargo.toml" --target-dir "$1/target" \
    --locked --release -j 1 -p nexis-context --test context_window_benchmark \
    --no-run --message-format json |
    jq -er 'select(.target.name=="context_window_benchmark" and .executable!=null) | .executable'
}
before=$(build_bench ../context-before)
after=$(build_bench .)
for pair in {1..6}; do
  binaries=("$before" "$after")
  if (( pair % 2 == 0 )); then
    binaries=("$after" "$before")
  fi
  for binary in "${binaries[@]}"; do
    printf 'pair=%s binary=%s\n' "$pair" "$binary"
    taskset -c 3 "$binary" --ignored --exact context_window_eviction --nocapture
  done
done
```

Each invocation runs one warmup and five timed samples for each case. Exclude
trial 0 from the statistics. The timer includes just the incoming
`ContextManager::add_message` call. Seeding and verification run outside the
timer. Every sample checks the result, retained message identities and fields,
their order, the message count, and the total token count.

The measured baseline executable SHA-256 was
`5aa5d344bc342fe05f325adc687b08d6eadf034946e4347bfcc0718a83be7b1e`.
The measured candidate executable SHA-256 was
`cfb6c20444bfeea6fcd3dab69c32a11f49134b6c07f36f73481c18fe8d703db0`.

## In-memory room message sources

In a room with 100,000 messages, a completed agent run cited the last 20 messages. Median authenticated read latency fell from 35.568 ms to 0.357 ms. Both gateways checked current room access and returned the requested source IDs in order. The first 20 messages provide a control. The earlier scan found these IDs near the start of the history.

| Messages in room | Explicit source IDs | Before p50 (ms) | Before p95 (ms) | After p50 (ms) | After p95 (ms) | Median paired p50 speedup |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 256 | First 20 | 0.306 | 0.415 | 0.303 | 0.427 | 1.02× |
| 256 | Last 20 | 0.319 | 0.432 | 0.304 | 0.433 | 1.02× |
| 10,000 | First 20 | 0.337 | 0.535 | 0.336 | 0.475 | 1.01× |
| 10,000 | Last 20 | 1.505 | 3.043 | 0.355 | 1.048 | 4.26× |
| 100,000 | First 20 | 0.339 | 0.478 | 0.347 | 0.468 | 0.98× |
| 100,000 | Last 20 | 35.568 | 81.092 | 0.357 | 0.459 | 103.22× |

Each percentile uses 1,000 sequential loopback HTTP reads per version and workload. Percentiles use the nearest rank. Speedup is the median of the five within-pair baseline/candidate p50 ratios. At 100,000 messages, the five last-20 ratios ranged from 92.03× to 124.45×. The ratio of the two pooled p50 values was 99.69×.

All 12,000 measured reads and 300 warmups passed. Pair 0 in the CSV contains the warmup requests. [Per-request timings (CSV, gzip)](/benchmarks/room-message-sources-2026-12-01.csv.gz)

| Messages in room | Before, empty (MiB) | Before, seeded (MiB) | After, empty (MiB) | After, seeded (MiB) |
| ---: | ---: | ---: | ---: | ---: |
| 256 | 7.23 | 8.14 | 6.88 | 7.90 |
| 10,000 | 7.00 | 10.34 | 7.01 | 11.39 |
| 100,000 | 7.21 | 31.58 | 7.12 | 40.42 |

The in-memory repository stores one hash entry and a copy of the key per distinct message ID, alongside the ordered history. The table shows each gateway process's resident set size (RSS) immediately before and after seeding. After 100,000 messages, the candidate used 8.84 MiB more resident memory.

Direct repository callers can append duplicate IDs. The index keeps the first position for each ID. Redaction keeps the ID and position, and room deletion drops both the history and its index. Z3 checks these sequential transitions and gives a counterexample for overwriting a duplicate's position. [Executable model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/ee83c150eacdd7e73676f160871f5d9d76f457e7/tests/models/room_message_index.smt2)

### Reproduce the room source measurements

The shared host ran Debian 13 and Linux 6.12.118 on an AMD EPYC 7763. Both release gateways used Rust 1.99.0, default features and in-memory storage with encryption disabled. The Python client and gateways shared CPUs 10 and 11.

Each gateway started fresh for each history size. Setup posted every message through the normal API and completed two runs per gateway. The client shuffled the 20 explicit IDs using a fixed seed. A local model fixture verified their content and order.

The time covers the HTTP request through the final response byte. The client validated the JSON after the timer stopped. The client alternated gateways and routes between pairs. Completed-run reads made zero provider calls. PostgreSQL latency and concurrent traffic require their own measurements.

Run from the checkout containing the benchmark, in a Python virtual environment. Select two available CPUs on your host. [Baseline source](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/5ffd1cae8f36a037912cd12b402e2fb76afefbf0) · [Candidate source](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/ee83c150eacdd7e73676f160871f5d9d76f457e7)

```bash
python3 -m pip install -r tests/smoke/m2_requirements.txt
git worktree add --detach ../room-before 5ffd1cae8f36a037912cd12b402e2fb76afefbf0
git worktree add --detach ../room-after ee83c150eacdd7e73676f160871f5d9d76f457e7
for tree in ../room-before ../room-after; do
  cargo build --locked --release --manifest-path "$tree/Cargo.toml" --target-dir "$tree/target" -p nexis-gateway --bin nexis-gateway
done
PYTHONPATH="$PWD/sdk/python" taskset -c 10,11 python3 tests/smoke/room_source_benchmark.py \
  ../room-before/target/release/nexis-gateway ../room-after/target/release/nexis-gateway > room-source.json
```

The measured executable SHA-256 digests were `e008fd1aa2ba0488920d3c3c7aa30596217d9422e4a1fb3d94772b8e83a57a1f` (baseline) and `ca68993704b9ce0ff552be7dcc741f772615a216948f0cbce4423a53698d058b` (candidate).

## In-memory room message retries

With 8,000 active keys, an authenticated HTTP replay took 650 µs per request at the median, down from 1,073 µs. Every replay returned the original message ID. The final history matched all 8,000 seeded messages in order.

| Path | Initial keys | Timed writes | Before (µs/op) | After (µs/op) | Speedup |
| --- | ---: | --- | ---: | ---: | ---: |
| Repository | 256 | 50% replay | 74.908 | 2.504 | 29.91× |
| Repository | 256 | 100% replay | 17.721 | 1.387 | 12.78× |
| Repository | 8,000 | 50% replay | 510.902 | 2.239 | 228.19× |
| Repository | 8,000 | 100% replay | 460.156 | 1.099 | 418.63× |
| Repository | 8,000 | Unkeyed | 0.830 | 0.833 | 0.996× |
| HTTP | 8,000 | 100% replay | 1072.960 | 649.829 | 1.65× |

Each sample reports elapsed time divided by operations. The table gives the median of six samples per revision and the ratio of those medians. The two revisions alternated first position across six pairs on one shared host. Individual HTTP pairs ranged from 1.12× to 2.14×. [Raw timings](/benchmarks/room-message-retries-2026-12-01.csv) · [Baseline](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/152ee3856f1a385d9417db5f5f8b9f979dc596d7) · [Measured revision](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/a12b777d92da959cb4d9e547dd66097cc1d48a97)

The repository test times 4,000 sequential writes by one authorized sender in one room, including result and ID checks. The 50% replay workload adds 2,000 keys. Unkeyed writes are the control. Input construction and seeding finish before the timer starts. The HTTP test times 8,000 replays over one loopback HTTP/1.1 connection, including Python JSON decoding and ID checks. It uses memory storage, a synthetic JWT, and a local limit of 20,000 requests per minute.

### Why checking the oldest key works

The writer holds the ledger mutex while recording each first acceptance. Acceptance times stay in ascending order. For times `a ≤ b`, observation time `n` and fixed window `T`, `n − b ≥ T` implies `n − a ≥ T`. Replays preserve acceptance times. Erasure preserves the relative order of surviving keys. Therefore the expired keys form a prefix after every operation. Reclaiming `k` keys takes expected `O(k + 1)` work, and each accepted entry can be removed once.

Z3 4.13.3 verified the implication and a counterexample to renewing a key in place. With a 3,600-second window, accept two keys at seconds 0 and 1. Renewing the first at second 2 would leave it live at second 3,601 while the following key had expired. Run `z3 tests/models/room_retry_expiry.smt2` to check both results. [Executable model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/a12b777d92da959cb4d9e547dd66097cc1d48a97/tests/models/room_retry_expiry.smt2)

### Reproduce the comparison

The host ran Debian 13 and Linux 6.12.118 on an AMD EPYC 7763 with 62.8 GiB RAM. Both binaries used Rust 1.99.0, the repository release profile, and default gateway features. Encryption was disabled. The repository test used CPU 11. The HTTP client and server shared CPUs 10 and 11.

Check out both revisions and set `after` to the absolute candidate checkout. Copy its `crates/nexis-gateway/tests/room_retry_benchmark.rs` to the same path in the baseline checkout. Run these commands in each checkout. Use available CPU numbers on your host and keep them fixed across revisions.

```bash
bench=$(cargo test --locked --release -p nexis-gateway --test room_retry_benchmark \
  --no-run --message-format json | jq -r 'select(.target.name=="room_retry_benchmark" and .executable!=null) | .executable')
env -u NEXIS_ENCRYPTION_KEY taskset -c 11 "$bench" --ignored --exact room_retry_benchmark --nocapture
cargo build --locked --release -p nexis-gateway --bin nexis-gateway
taskset -c 10,11 python3 "$after/tests/smoke/room_retry_benchmark.py" "$PWD/target/release/nexis-gateway"
```

The ledger holds up to 10,000 live keys across all rooms. At 50 distinct keyed commits per second, it fills in 200 seconds. The multi-client QP-1 workload and PostgreSQL performance require separate measurements. [Roadmap acceptance profile](../guides/roadmap-execution.md)

## In-memory room erasure

For a member who owned 9,999 rooms, the median deletion time fell from 920 ms to 56 ms.
The median of the six paired ratios was 27.69×.
Setup and listing results varied. At 4,096 owned rooms, the setup ratio was below one.
These measurements cover one in-memory repository. They exclude HTTP, concurrent
clients, PostgreSQL and the separate assistant cleanup.

| Owned rooms | Before (µs) | After (µs) | Deletion | Range | Setup | Listing |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1.106 | 0.659 | 1.73× | 0.30–6.19× | 2.21× | 1.98× |
| 16 | 11.407 | 6.452 | 1.74× | 0.31–7.33× | 1.56× | 2.43× |
| 128 | 251.303 | 51.825 | 2.98× | 0.54–6.86× | 1.95× | 8.37× |
| 1,024 | 10,661.300 | 669.189 | 12.38× | 5.53–23.83× | 1.49× | 3.03× |
| 4,096 | 89,206.378 | 7,771.605 | 10.60× | 4.77–29.02× | 0.80× | 1.19× |
| 9,999 | 920,002.400 | 56,240.656 | 27.69× | 12.54–63.68× | 1.07× | 1.61× |

The time columns show median deletion time per repository. The other columns
show paired old/new ratios. The range covers deletion. Pair zero warmed both
builds. Six measured pairs alternated the first build. Samples used
`max(1, floor(4096 / owned rooms))` repetitions.
[All 84 observations](/benchmarks/room-erase.csv)

Each retained retry key must reference a live room.
After removing owned rooms, the remaining room map therefore answers which
other members' keys can stay. The old code searched the removed IDs for each key.
With one guest key per removed room and one surviving key, the old searches
examined `n × (n + 1) / 2 + n` candidate IDs for `n` removed rooms.
At 9,999 rooms, this gives 50,004,999 candidates.
The new code makes 10,000 room lookups. Deletion also visits the messages.
Large reads can delay writers while they share the repository lock.

### Repeat the erasure comparison

1. Compare `c301151` with that revision using `rooms/infrastructure.rs` from Git blob `47037ed4f3b9`.
   The measured blob `789726d09f67` differs only in the cancellation test.
2. Run `cargo build --locked --release -p nexis-gateway --lib` in each checkout.
3. Use a single-thread Tokio runtime. Start with an empty `InMemoryRoomRepository`.
4. Create each owned room. Invite the same guest. Append one guest message with key `k` in each room.
5. Create one guest-owned room. Invite the member. Append an unkeyed member message, then a guest message with key `k`.
6. List all rooms for the guest. Time `delete_member_data` for the member separately.
7. Check every removed ID, both deletion counts, the remaining membership, the redaction and the guest export.
8. Retry the surviving guest write. Verify that it returns the original message ID.

Both release libraries used Rust 1.99.0. The comparison ran on shared CPU 10.
The one-minute load average ranged from 57 to 61. The timings have wide ranges.

## Checking access with one read lock

The in-memory repository now checks the owner and the invitation in one read.
It borrows the room without copying its ID, name or topic. Previously, a
non-owner check could read metadata and invitations at different times.

Let `O` mean the member owns the room. Let `I` mean the member has an invitation.
Let `A` denote an owner-only operation. For an existing room, read access requires `O ∨ I`.
The additional owner check gives `(O ∨ I) ∧ (¬A ∨ O) = O ∨ (I ∧ ¬A)`.
This matches the previous rule on one snapshot. A missing room still returns `RoomNotFound`.
Other repositories keep the previous lookup sequence by default.
The guard ends after the check. It cannot guarantee that a later operation sees the same state.

The benchmark made 8,192 ordinary access checks for each of five member positions
in rooms with 1, 32, 4,096 and 32,768 invitations. All 2,293,760 decisions matched,
including warm-up. CPU time covers process startup, room creation, invitations,
verification and all 163,840 checks in each process.

| Per process | Before, ms | After, ms | Median paired ratio | Range |
| --- | ---: | ---: | ---: | ---: |
| User and system CPU time | 100.884 | 71.547 | 1.44× | 1.14–1.76× |
| Elapsed time | 231.174 | 179.603 | 1.46× | 0.68–2.67× |

After one warm-up pair, six pairs alternated which build ran first on shared CPU 10.
The time columns show medians. Wall time varied in both directions.
[Raw measurements](/benchmarks/room-access.csv) repeat each process total on 20 rows.
Count each process once. These trials exclude database and network traffic.

Use `crates/nexis-gateway/benches/room_membership.rs` with Rust 1.99.0.
Both builds used the same lockfile, release settings and Tokio library.
The `rooms/application.rs` and `rooms/infrastructure.rs` file pairs were
`d3626ca2` and `47037ed4` before, and `c0d1e316` and `50a10d02` after.
Run `cargo bench --locked -p nexis-gateway --bench room_membership` for the individual scenarios.
For process totals, time the compiled executable separately from Cargo.

## In-memory room authorization

At 32,768 invitations, the median batch mean for the last member fell from 542.751 µs to 0.481 µs per call.
Last, missing, and mixed authorizations were faster at 4,096 and 32,768 invitations.
The creator, first-member, and small-room timing ranges overlap across versions.

Each cell gives the median batch mean before and after the change, in µs per call.
The two executables alternated first position across six pairs.

| Invitations | Creator | First | Last | Missing | Mixed |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0.527 to 0.585 | 0.920 to 0.635 | 0.550 to 0.580 | 0.943 to 0.954 | 0.775 to 0.726 |
| 32 | 0.543 to 0.202 | 1.500 to 0.353 | 1.277 to 0.976 | 0.860 to 0.406 | 0.671 to 0.346 |
| 4,096 | 0.265 to 0.529 | 1.009 to 0.544 | 55.755 to 0.726 | 78.650 to 1.488 | 36.058 to 1.669 |
| 32,768 | 0.293 to 0.387 | 0.496 to 0.486 | 542.751 to 0.481 | 742.358 to 1.672 | 277.640 to 1.927 |

At 32,768 invitations, the last-member batch means ranged from 479.879 to 821.209 µs before and from 0.296 to 2.178 µs after.
The six paired speedup ratios ranged from 295.34× to 1,823.82×.
All 1,966,080 timed calls returned the expected authorization result. [Paired runs and result counts](/benchmarks/room-membership.csv)

Both builds used Rust 1.99.0, the repository bench profile, and default gateway features.
The shared Debian 13 virtual machine ran Linux 6.12.121 on an AMD EPYC 7763 with 12 virtual CPUs.
Each process ran on CPU 8. The one-minute load average was 65.98 before the paired trials and 57.81 afterward.
The elapsed times include scheduling delays.

Each sample times 8,192 calls to `RoomApplication::authorize` on a single-threaded Tokio runtime.
The gateway calls this method when it accepts HTTP messages and delivers WebSocket events.
Setup creates the room, invites synthetic members, and checks the creator's room list before timing.

The timer includes authorization, result checks, and selection of the member ID.
The creator and invited members must succeed. The missing member must return `Forbidden`.
The mixed workload visits member IDs with a fixed stride.
HTTP and WebSocket transport, concurrent traffic, and PostgreSQL fall outside the measurement.

The old vector checked one entry for the first member and all entries for the last or missing member.
At 32,768 members, each last or missing batch performed 268,435,456 equality checks.
The set makes one membership lookup per call for non-creators, with expected constant cost in the number of invitations.
Creator authorization bypasses the membership lookup on both builds.

### Membership equivalence

Both maps start empty. A serial invitation adds one ID to the room bucket or preserves the existing ID.
Erasure removes the ID from each bucket and drops rooms that the member created.
Deleting a room drops its bucket. These operations preserve the membership and size of each bucket.

A room with no bucket omits the member count. Erasure of the last invitation leaves an empty bucket and reports zero.
Both implementations read membership and cardinality under the same guards. The generated test checks these serial transitions against the vector model.

### Reproduce room membership authorization

Run these commands from a checkout that contains the benchmark commit.
The two worktrees start from the published baseline, whose tree matches the measured baseline `fb6cfe018d593e966280725da7ef5c7aaa896974`.
Both worktrees receive the benchmark and its Cargo registration. The candidate also receives the membership adapter patch.
The script builds each worktree in its own Cargo target directory and pins both executables to the first CPU available to the shell.

```bash
set -e -o pipefail
base=b7c45a64f7263da0d26d9889e77589da92622aff
results=$(mktemp -d "${TMPDIR:-/tmp}/nexus-room-XXXXXX")
crate=crates/nexis-gateway
bench="$crate/benches/room_membership.rs"
phase=$(git log --diff-filter=A -1 --format=%H -- "$bench")
git diff "$phase^" "$phase" -- "$bench" > "$results/bench.patch"
git diff --unified=3 "$phase^" "$phase" -- "$crate/Cargo.toml" |
  awk 'BEGIN { RS = "\n@@ -" }
       NR == 1 { print; next }
       /\n\+name = "room_membership"\n/ { print "@@ -" $0; count++ }
       END { if (count != 1) exit 1 }' >> "$results/bench.patch"
for tree in before after; do
  git worktree add --detach "$results/$tree" "$base"
  git -C "$results/$tree" apply "$results/bench.patch"
done
git diff "$phase^" "$phase" -- "$crate/src/rooms/infrastructure.rs" |
  git -C "$results/after" apply
build_bench() {
  cargo bench --manifest-path "$1/Cargo.toml" --target-dir "$1/target" \
    --locked -p nexis-gateway --bench room_membership --no-run --message-format json |
    jq -er 'select(.target.name=="room_membership" and .executable!=null) | .executable'
}
cp "$(build_bench "$results/before")" "$results/base"
cp "$(build_bench "$results/after")" "$results/candidate"
affinity=$(taskset -pc "$$")
cpus=${affinity##*: }
cpu=${cpus%%[-,]*}
for pair in 1 2 3 4 5 6; do
  sides=(base candidate)
  if (( pair % 2 == 0 )); then sides=(candidate base); fi
  for side in "${sides[@]}"; do
    env -u NEXIS_ENCRYPTION_KEY taskset -c "$cpu" "$results/$side" > "$results/$side-$pair.csv"
  done
done
```

## In-memory A2A discovery

The Rust registry returns owned agent profiles in registration order. Unfiltered queries now copy only the requested page. Filtered queries scan the registry once to count all matches and copy only profiles on that page.

| Registry and query | Before (µs/query) | After (µs/query) | Median paired speedup | Paired range |
| --- | ---: | ---: | ---: | ---: |
| 10,000, no filter, return 20 | 9,104.446 | 9.147 | 817.47× | 698.79–1,284.89× |
| 10,000, status matches half, return 20 | 5,368.030 | 46.472 | 118.29× | 20.52–135.83× |
| 10,000, capability matches one quarter, return 20 | 2,301.563 | 138.877 | 14.96× | 6.70–18.25× |
| 10,000, return all profiles | 35,050.470 | 19,454.759 | 1.78× | 1.52–2.17× |
| 64, no filter, return 20 | 50.452 | 8.966 | 5.05× | 3.11–7.31× |

The two time columns show median elapsed time per query over seven pairs. Each pair ran both revisions on the same core. The first revision alternated between pairs. The last two columns summarize the seven individual before/after ratios. Host load varied between samples. The CSV also contains scheduler CPU readings, which can be zero for short batches. [Raw samples](/benchmarks/a2a-discovery-2026-12-01.csv) · [Baseline](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/fe52f11beef2dbbe6127b68052f3ba635166d6bc) · [Measured revision](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/566f4dade69c0f28316df393934fb1f5a4523215)

A single caller queried a prefilled registry through `nexis_ai::a2a`. Each profile had an endpoint and one capability. The harness checked total matches and all returned IDs before timing. Each timed query included dropping its result. The tests used in-process calls without network traffic. The 10,000-profile pages started halfway through the matches. The 64-profile page started at offset 22.

The host ran Debian 13 and Linux 6.12.118 on an AMD EPYC 7763 with 62.8 GiB RAM. Both binaries used CPU 5, Rust 1.99.0, default features and the workspace release profile. A separate Rust test package compiled the same harness against each revision's public library.

To repeat the comparison, check out both revisions in separate directories. Create `crates/nexis-ai/tests` in the baseline checkout. Copy `a2a_discovery_benchmark.rs` from the measured revision into that directory. Run this command in each checkout.

```bash
cargo test --locked --release -p nexis-ai --test a2a_discovery_benchmark -- --ignored --nocapture
```

## Meeting departures

With 32,768 publishers and three tracks each, removing all participants took
21.6 ms at the median. The old implementation took 17.7 seconds.
The paired ratio was 811.41× for departures and 44.91× including setup.
The timer covers the in-memory selective forwarding unit (SFU) room.
It excludes network traffic, codecs and media routing.

| Participants | Tracks each | Before (µs) | After (µs) | Departures | Range | With setup |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 0.336 | 0.207 | 1.57× | 0.60–6.91× | 1.34× |
| 1 | 3 | 0.155 | 0.102 | 1.43× | 0.75–1.70× | 0.93× |
| 16 | 1 | 3.644 | 1.112 | 2.67× | 0.47–5.69× | 2.05× |
| 16 | 3 | 8.399 | 2.622 | 3.62× | 1.87–5.46× | 2.12× |
| 64 | 1 | 20.699 | 4.452 | 3.30× | 0.90–8.47× | 2.26× |
| 64 | 3 | 91.588 | 14.419 | 5.11× | 2.13–13.34× | 2.46× |
| 512 | 1 | 783.667 | 71.725 | 9.14× | 3.58–41.40× | 3.04× |
| 512 | 3 | 3,854.881 | 250.872 | 15.31× | 10.75–31.59× | 4.06× |
| 4,096 | 1 | 60,275.799 | 2,037.477 | 30.57× | 13.74–114.70× | 6.61× |
| 4,096 | 3 | 165,870.287 | 3,000.028 | 51.76× | 21.67–123.54× | 8.25× |
| 32,768 | 1 | 5,318,078.379 | 25,277.450 | 191.52× | 69.35–488.04× | 18.01× |
| 32,768 | 3 | 17,724,728.707 | 21,621.645 | 811.41× | 454.30–1,219.70× | 44.91× |

The two time columns show median departure time per room.
The ratio columns show the median of six paired old/new measurements.
The range covers the departure ratios. Pair zero warmed both builds.
The first build alternated between pairs. Each sample repeated the room
`max(1, floor(16384 / participants))` times.
[All 168 observations](/benchmarks/sfu-departures.csv)

For one participant with three tracks, the median setup-inclusive ratio was 0.93× (0.62–1.49×).
[Sparse room trials](/benchmarks/sfu-sparse.csv) also found a 0.66× ratio
including setup for 4,096 participants who only subscribed. The six ratios ranged from 0.25× to 1.92×.
These trials compared three layouts in all six orders after warm-up.
The current layout uses the label `slots`. It reserves space for all three
tracks on first use. Idle participants need no media entry.

### Why departure removes only one member's media

An empty room has no media. A join adds only membership.
Only members can publish or subscribe. Each operation changes one slot
under that member's ID. Audio, video and screen sharing have distinct slots.
Removing the member deletes that key and leaves all other keys unchanged.
These steps preserve the property that every media owner belongs to the room.
The proof assumes distinct IDs. Checked joins enforce the limit.
The public `join_room` method still permits unchecked admission.

The old implementation scanned the publication map on each departure.
With `n` publishers and `t` tracks each, these scans visited
`t × n × (n + 1) / 2` occupied entries. The current implementation
removes one media key per participant. The expected work for all
departures is linear for the three supported tracks.

### Repeat the meeting comparison

1. Compare `5ffd1ca` with the current `SfuRoom` implementation (Git blob `1467b7e638a4`).
2. Compile both SFU modules with Rust 1.99.0, optimization level 3, thin LTO and one code generation unit.
3. Create a room at each listed limit. Admit each publisher with `try_join_room`.
4. Publish 1,024 bytes per track. Subscribe each member to those tracks. Use audio for the single track.
5. Check every payload and subscription. Time all departures in admission order. Check that every payload and subscription disappeared.
6. Exclude the checks. Add creation, admission, publication and subscription times for the last column.

Both builds shared CPU 11 on a busy Linux host. Small samples varied.
The repository benchmark exercises three tracks at 16, 512 and 4,096 publishers.

```bash
cargo bench --locked -p nexis-meeting --bench sfu_benchmark -- sfu/publisher_departures
```

## Reporting Results

When publishing benchmark numbers, include:

- Commit SHA
- Host CPU, memory, operating system, and kernel version
- Rust version
- Build profile and feature flags
- Benchmark command
- Load shape, connection count, message size, and duration
- Whether the run used localhost, container networking, or a remote network

## Capacity Planning Notes

- Gateway connection capacity depends on file descriptor limits, memory, CPU,
  kernel networking settings, and workload shape.
- AI summarization latency depends heavily on the configured provider and model.
- Container and Kubernetes deployments should set explicit CPU, memory, and file
  descriptor limits before load testing.
- Production claims should be based on repeatable benchmarks in the target
  environment.

## Monitoring During Tests

The gateway exposes Prometheus metrics at `/metrics` when running:

```bash
curl http://localhost:8080/metrics
```

Use these metrics together with host-level CPU, memory, network, and file
descriptor telemetry.
