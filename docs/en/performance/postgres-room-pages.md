# PostgreSQL room pages

[简体中文](../../zh-CN/performance/postgres-room-pages.md)

For an owner who requested one room, the median paired speedup was 13.25× over HTTP and 219.58× for the page query.
The HTTP ratio was 2.85× for 1,000 rooms.
This comparison covers one authenticated reader on a shared host.
The [QP-1 workload](../guides/roadmap-execution.md#qualification-profile-qp-1) has separate requirements.

## What changes with the page size

The fixture has 2,048 rooms with the same creation time.
One owner can see every room. The fixture starts with 128 invitations per room.
The reader has two additional invitations, to the first and last rooms.
The database contains 262,146 invitations.

The old query joined all invitations before grouping and paging.
For the owner's first room, PostgreSQL scanned 262,146 invitation rows and grouped 2,048 rooms.
The new query used one index scan for 129 invitations.
It used no count lookup for the empty page at offset 2,048.

### Authenticated requests

The client times each `GET /v1/rooms` from request submission through the last response byte.
This includes the separate visible total, the page query and response transfer.
After timing, the client checks the HTTP status, connection, total and every returned field in order.

| Caller | Limit | Offset | Old (ms) | New (ms) | Median paired speedup | Range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| owner | 1 | 0 | 328.996 | 24.871 | 13.25× | 4.20–25.28× |
| owner | 1 | 2,047 | 416.209 | 43.659 | 9.31× | 4.94–26.33× |
| owner | 1 | 2,048 | 418.989 | 34.183 | 14.84× | 5.32–90.99× |
| owner | 100 | 0 | 358.885 | 40.778 | 7.98× | 3.75–47.82× |
| owner | 1000 | 0 | 379.009 | 127.363 | 2.85× | 1.31–7.07× |
| reader | 1 | 0 | 115.880 | 29.444 | 5.81× | 1.43–22.27× |

Each of six pairs alternated the build order. Each trial used one gateway and one HTTP connection.
For each case, the client checked two warmup requests and ten measured requests.
The time columns show the medians of the six trial medians.
The speedup column shows the median of the six paired old-to-new time ratios. The range covers those same ratios.
[All 2,160 request times and binary digests](/benchmarks/postgres-room-pages-http.csv)

### Page statement alone

| Caller | Limit | Offset | Old (ms) | New (ms) | Median paired speedup | Range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| owner | 1 | 0 | 309.946 | 1.339 | 219.58× | 188.56–281.60× |
| owner | 1 | 2,047 | 292.023 | 2.613 | 105.53× | 76.74–176.07× |
| owner | 1 | 2,048 | 307.354 | 2.024 | 131.16× | 49.37–216.36× |
| owner | 100 | 0 | 307.266 | 6.622 | 41.46× | 25.40–56.21× |
| owner | 1000 | 0 | 324.986 | 72.856 | 4.58× | 3.60–7.16× |
| reader | 1 | 0 | 52.418 | 1.078 | 49.56× | 31.66–83.15× |

Each case used two warmup pairs and six measured pairs of prepared statements.
The times cover PostgreSQL execution only. They exclude planning, the total, network transfer and decoding.
The first owner page had 1,686 shared buffer hits before the change and 20 after it.
For 1,000 rooms, the counts were 1,686 and 3,399. More index probes increased buffer accesses on large pages.
[Timing and buffer counts from 216 executions](/benchmarks/postgres-room-pages-sql.csv)

### Sparse rooms

The preceding tables use `--invitations 128`.
The controls use zero or one per room and keep the two extra reader invitations.
These are median paired ratios for the owner at offset zero. Parentheses give the range across six pairs.
A ratio below one means the new build took longer.

| `--invitations` | Limit | Page SQL | HTTP |
| ---: | ---: | ---: | ---: |
| 0 | 1 | 3.65× (2.61–5.50) | 1.99× (0.48–3.52) |
| 0 | 1,000 | 1.05× (0.67–1.26) | 1.14× (0.38–2.57) |
| 1 | 1 | 4.93× (1.57–10.57) | 1.60× (0.37–3.23) |
| 1 | 1,000 | 0.92× (0.67–1.33) | 0.94× (0.41–6.65) |

Both large-page ranges include parity at both low densities. The measurements show no consistent gain there.
Both CSV files identify the three densities with `invitations`.
The sparse SQL controls used separate tables with the same columns and indexes.
The HTTP controls ran migrations on fresh databases.

After adding the density option, we repeated the six pairs with the default 128 invitations per room.
The first owner page had an HTTP ratio of 23.14× (18.13–38.20×) for one room and 3.74× (2.39–5.80×) for 1,000 rooms.
[All 720 requests from the separate repeat](/benchmarks/postgres-room-pages-repeat.csv)

## Why the results agree

The room primary key gives each room one group.
The old left join counted non-null member IDs. Each stored invitation has a non-null member ID.
Counting the matching rows therefore gives the same number, including zero.
The creator counts only when the room has an explicit invitation for that creator.

The gateway reads the total and the page in one read-only, repeatable-read transaction.
Visibility depends on the creator and invitations. The count does not affect visibility or the order by `created_at` and `id`.
The unique ID resolves timestamp ties. Both the page selection and the final output specify this order.

In [Rooms.lean](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/lean/Rooms.lean), `pageBeforeInvitationCounts` proves that adding a fixed count to each visible room commutes with pagination.
The proof assumes the same ordered rows and counts.
Taking a page before checking visibility breaks the rule. If a hidden room comes first, a one-row page can miss the next visible room.
The theorem `pageBeforeVisibilityCounterexample` checks this case.

The PostgreSQL test `paginates_visible_rooms_with_explicit_invitation_counts` covers four caller profiles, six offsets and four limits.
Lean checks the list model. It does not check the SQL planner, migrations or Rust binary.

### Can the tests detect a wrong page?

The PostgreSQL test checks 96 combinations on four rooms.
It verifies the total and all returned fields, including position and invitation count.
Run this command against a separate test database with `NEXIS_TEST_DATABASE_URL` set.

```sh
cargo test --locked -p nexis-gateway --features persistence-sqlx --lib \
  paginates_visible_rooms_with_explicit_invitation_counts -- --ignored --test-threads=1
```

On `63fa273`, the test passed with both the old and new queries.
An isolated test build selected one change to the SQL at a time.
All seven changes compiled and reached a result mismatch in the unchanged test.
The table shows the first failing input for each change. An unscoped call selects all rooms.

| Change to the query | Caller | Limit | Offset |
| --- | --- | ---: | ---: |
| Add one to each invitation count | Unscoped | 1 | 0 |
| Omit invitations to the creator | Unscoped | 4 | 0 |
| Filter for visibility after pagination | Owner | 1 | 0 |
| Reverse the ID tie-breaker in the inner selection | Unscoped | 2 | 0 |
| Reverse the creation order of the final result | Unscoped | 2 | 0 |
| Use zero for every offset | Unscoped | 1 | 1 |
| Add one to the visible total | Unscoped | 0 | 0 |

For local coverage, Rust 1.99.0 compiled the library tests with `-C instrument-coverage -C opt-level=0 -C debuginfo=1`.
All 13 ignored database tests passed with `persistence-sqlx` on PostgreSQL 16.16.
LLVM counted 100 calls to `list_rooms` at line 401 of `crates/nexis-gateway/src/rooms/postgres.rs`.
It assigned no independent line counters to the new SQL string at lines 419–428.
The changed-line percentage is undefined. These checks cover selected mistakes and cannot establish the 80% target.

## Recalculate the page ratios

Run this command from the repository root.
It reads the three CSV files for the owner at offset zero.
Each line gives the series, invitations per room, page limit and median of six paired ratios.

```sh
python3 - <<'PY'
import csv
from collections import defaultdict
from statistics import median

for series, field, samples in (("sql", "execute_ms", 1), ("http", "ns", 10), ("repeat", "ns", 10)):
    times = defaultdict(list)
    with open(f"docs/public/benchmarks/postgres-room-pages-{series}.csv") as f:
        for r in csv.DictReader(f):
            if r["caller"] == "owner" and r["offset"] == "0":
                key = r["invitations"], r["limit"], int(r["pair"]), r["version"]
                times[key].append(float(r[field]))
    for invitations, limit in sorted({k[:2] for k in times}):
        ratios = []
        for pair in range(1, 7):
            old, new = (times[invitations, limit, pair, v] for v in ("old", "candidate"))
            assert len(old) == len(new) == samples
            ratios.append(median(old) / median(new))
        print(series, invitations, limit, round(median(ratios), 2))
PY
```

## Reproduce the comparison

Use Rust 1.99.0 and each revision's lockfile.
Build the releases in separate target directories. A shared cache returned the old binary for both revisions during setup.
The driver rejects identical binaries.

Run these commands from a checkout that contains the benchmark driver.
Use a Python 3.13 environment and Docker. The driver creates and removes its own PostgreSQL container.

```bash
git worktree add --detach ../pages-old 36d168b536ec9db0eb2b3ef6479931a4a4ca5e39
git fetch origin 02cb5f7d5f261f1ccffe95d5a546fdd70dec2777
git worktree add --detach ../pages-new 02cb5f7d5f261f1ccffe95d5a546fdd70dec2777
for tree in ../pages-old ../pages-new; do
  cargo build --locked --release --features persistence-sqlx -p nexis-gateway \
    --manifest-path "$tree/Cargo.toml" --target-dir "$tree/target"
done
python3 -m pip install -r tests/smoke/requirements.txt
PYTHONPATH=sdk/python python3 tests/smoke/room_page_benchmark.py \
  ../pages-old/target/release/nexis-gateway ../pages-new/target/release/nexis-gateway > pages.csv
```

The default is 128 invitations per room.
For the sparse controls, run the driver with `--invitations 0` and then with `--invitations 1`.
Save each run to a separate CSV file.
For direct psql runs, add `-v invitations=0` or `-v invitations=1`.

The host ran Debian 13 on an AMD EPYC 7763 with 12 visible CPUs. The client and gateway shared the host.
PostgreSQL 16.16 used the `postgres:16-alpine` image and limits of two CPUs and 1 GiB of memory.
The image digest was `sha256:32d89e53fae4fdd5b1dfc4d5b3bab30ddc63bc11828467ac89f80e4fcb9ae585`.

For the SQL comparison, apply the gateway migrations to a separate empty database.
Load [the same fixture](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/smoke/room_page_fixture.sql) with `psql -X -v ON_ERROR_STOP=1`.
For each case, start a new session with `plan_cache_mode=auto`.
Prepare the second statement from each revision's `SqlxRoomRepository::list_rooms` with parameters `(text, bigint, bigint)`.
Use `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) EXECUTE` with the caller, limit and offset.
Alternate the order from old-first to new-first. Record the execution time and root buffer counts.
