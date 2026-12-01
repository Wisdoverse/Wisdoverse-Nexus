# Performance Benchmarks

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
| Context summarization | `crates/nexis-context/benches/context_summarization.rs` |
| Meeting SFU domain | `crates/nexis-meeting/benches/sfu_benchmark.rs` |
| Document CRDT domain | `crates/nexis-doc/benches/crdt_benchmark.rs` |
| In-memory A2A discovery | `crates/nexis-ai/tests/a2a_discovery_benchmark.rs` |

## Run Benchmarks

```bash
cargo bench --workspace
```

Run a focused benchmark:

```bash
cargo bench -p nexis-gateway --bench websocket_connections
cargo bench -p nexis-gateway --bench message_throughput
cargo bench -p nexis-gateway --bench routing
cargo bench -p nexis-context --bench context_summarization
cargo bench -p nexis-meeting --bench sfu_benchmark
cargo bench -p nexis-doc --bench crdt_benchmark
```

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
