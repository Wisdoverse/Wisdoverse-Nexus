# PostgreSQL 房间分页

[English](../../en/performance/postgres-room-pages.md)

房主读取首页一个房间时，HTTP 请求的配对提速中位数为 13.25 倍，分页 SQL 为 219.58 倍。
一次读取 1,000 个房间时，HTTP 请求的配对提速中位数为 2.85 倍。
本次对照使用共享主机和一个已认证的读取客户端。[QP-1 负载](../guides/roadmap-execution.md)另有验收条件。

## 页大小与实际工作量

测试库有 2,048 个创建时间相同的房间。同一位房主能看到所有房间。
每个房间初始有 128 名受邀者。首尾两个房间还邀请了同一位读者。
全库共有 262,146 条邀请记录。

旧查询先关联所有邀请，再分组和分页。
房主只取首页一个房间时，PostgreSQL 仍扫描了 262,146 条邀请，并按 2,048 个房间分组。
新查询只做了一次邀请计数索引扫描，读取 129 条记录。
偏移量为 2,048 的空页不执行邀请计数查询。

### 已认证的 HTTP 请求

客户端从发出 `GET /v1/rooms` 开始计时，直到收到响应的最后一个字节。
耗时包括单独查询可见房间总数、读取分页和传输响应。
计时结束后，客户端核对 HTTP 状态、连接、总数和每个房间的顺序及全部字段。

| 身份 | 数量 | 偏移 | 旧版 (ms) | 新版 (ms) | 配对提速中位数 | 范围 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 房主 | 1 | 0 | 328.996 | 24.871 | 13.25× | 4.20–25.28× |
| 房主 | 1 | 2,047 | 416.209 | 43.659 | 9.31× | 4.94–26.33× |
| 房主 | 1 | 2,048 | 418.989 | 34.183 | 14.84× | 5.32–90.99× |
| 房主 | 100 | 0 | 358.885 | 40.778 | 7.98× | 3.75–47.82× |
| 房主 | 1000 | 0 | 379.009 | 127.363 | 2.85× | 1.31–7.07× |
| 受邀者 | 1 | 0 | 115.880 | 29.444 | 5.81× | 1.43–22.27× |

六对试验交替运行两个版本。每次试验启动一个网关，使用一条 HTTP 连接。
每种场景先预热两次，再测十次请求。客户端校验所有响应。
时间列先取每次试验的中位数，再取六次试验的中位数。
提速列取六个配对耗时比的中位数，每对都用旧版耗时除以新版耗时。范围列出其中的最小值和最大值。
[全部 2,160 次请求的耗时和二进制摘要](/benchmarks/postgres-room-pages-http.csv)

### 单条分页 SQL

| 身份 | 数量 | 偏移 | 旧版 (ms) | 新版 (ms) | 配对提速中位数 | 范围 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 房主 | 1 | 0 | 309.946 | 1.339 | 219.58× | 188.56–281.60× |
| 房主 | 1 | 2,047 | 292.023 | 2.613 | 105.53× | 76.74–176.07× |
| 房主 | 1 | 2,048 | 307.354 | 2.024 | 131.16× | 49.37–216.36× |
| 房主 | 100 | 0 | 307.266 | 6.622 | 41.46× | 25.40–56.21× |
| 房主 | 1000 | 0 | 324.986 | 72.856 | 4.58× | 3.60–7.16× |
| 受邀者 | 1 | 0 | 52.418 | 1.078 | 49.56× | 31.66–83.15× |

每种场景在同一会话中预热两对预编译语句，再测六对。
表中只统计 PostgreSQL 执行分页查询的时间。计时不含生成执行计划、查询总数、网络传输和解码。
房主只取首页一个房间时，共享缓冲区命中数从 1,686 降到 20。
取 1,000 个房间时，命中数从 1,686 增至 3,399。大页需要更多索引查找。
[全部 216 次执行的计时与缓冲区计数](/benchmarks/postgres-room-pages-sql.csv)

### 邀请很少时

上述表格使用每个房间 128 条普通邀请的数据。
对照组改为零条或一条，仍保留受邀者在首尾两个房间的额外邀请。
下表是房主在偏移零时的配对比值中位数，括号内为六对结果的范围。小于 1 表示新版更慢。

| 每个房间的普通邀请数 | 页大小 | 分页 SQL | HTTP |
| ---: | ---: | ---: | ---: |
| 0 | 1 | 3.65× (2.61–5.50) | 1.99× (0.48–3.52) |
| 0 | 1,000 | 1.05× (0.67–1.26) | 1.14× (0.38–2.57) |
| 1 | 1 | 4.93× (1.57–10.57) | 1.60× (0.37–3.23) |
| 1 | 1,000 | 0.92× (0.67–1.33) | 0.94× (0.41–6.65) |

稀疏数据下，大页的 SQL 和 HTTP 范围都跨过 1，无法证明稳定提速。
两个 CSV 用 `invitations` 区分三种密度。稀疏 SQL 对照使用单独的表，复制了原列定义和索引。
HTTP 对照在新数据库中运行迁移。

驱动支持设置邀请数后，又按默认的 128 条普通邀请复测了六对。
第一页取一个房间时，HTTP 比值为 23.14× (18.13–38.20×)，取 1,000 个时为 3.74× (2.39–5.80×)。
[独立复测的 720 次请求](/benchmarks/postgres-room-pages-repeat.csv)

## 结果为何一致

房间主键保证每个房间只形成一个分组。旧查询用左连接统计非空成员 ID。
每条邀请的成员 ID 都非空。因此，对匹配记录计数会得到相同的人数，没有记录时结果为零。
只有存在显式邀请记录时，房主才计入受邀人数。

网关在同一个只读、可重复读事务中查询可见总数和分页。
可见性取决于房主和邀请记录。受邀人数不参与过滤，也不影响 `created_at` 和 `id` 的排序。
创建时间相同时，唯一 ID 决定顺序。选取分页和最终输出都显式指定了这一顺序。

[Rooms.lean](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/lean/Rooms.lean) 中的 `pageBeforeInvitationCounts` 证明了先分页再附加邀请人数的等价性。
证明假设输入的可见房间顺序和每个房间的计数固定。
如果先分页再过滤，第一行被隐藏时，只取一行的请求就会漏掉下一间可见房间。
`pageBeforeVisibilityCounterexample` 验证了这个反例。

PostgreSQL 测试 `paginates_visible_rooms_with_explicit_invitation_counts` 覆盖四种调用身份、六种偏移和四种页大小。
Lean 只检查列表模型，未验证 SQL 优化器、迁移或 Rust 二进制。

### 测试能否识别错误的分页结果

PostgreSQL 测试在 4 个房间上检查 96 种组合，核对总数以及返回字段、顺序和邀请数。
请将 `NEXIS_TEST_DATABASE_URL` 指向独立测试库，然后运行以下命令。

```sh
cargo test --locked -p nexis-gateway --features persistence-sqlx --lib \
  paginates_visible_rooms_with_explicit_invitation_counts -- --ignored --test-threads=1
```

在 `63fa273` 上，原查询和新查询都通过了这组测试。
隔离构建每次选用一处故意改错的 SQL。7 种错误都通过了编译，随后由原测试的结果断言检出。
表中列出每次首次失败的输入。未限定调用者时，查询面向所有房间。

| 查询改动 | 调用者 | 条数上限 | 偏移量 |
| --- | --- | ---: | ---: |
| 每个房间的邀请数加一 | 未限定 | 1 | 0 |
| 排除对创建者的显式邀请 | 未限定 | 4 | 0 |
| 先分页后过滤可见性 | 创建者 | 1 | 0 |
| 内层选择时颠倒同时间戳房间的 ID 顺序 | 未限定 | 2 | 0 |
| 最终结果按创建时间倒序返回 | 未限定 | 2 | 0 |
| 强制偏移量为零 | 未限定 | 1 | 1 |
| 可见总数加一 | 未限定 | 0 | 0 |

本地覆盖率构建使用 Rust 1.99.0 和 `-C instrument-coverage -C opt-level=0 -C debuginfo=1` 参数。
启用 `persistence-sqlx` 后，默认忽略的 13 项数据库测试在 PostgreSQL 16.16 上全部通过。
LLVM 在 `crates/nexis-gateway/src/rooms/postgres.rs` 第 401 行记录到 `list_rooms` 的 100 次调用。
第 419 至 428 行的新 SQL 字符串没有独立的行计数。改动行覆盖率的分母为零。
以上检查能识别列出的错误，无法证明达到 80% 门槛。

## 复算分页比值

在仓库根目录执行[复算命令](../../en/performance/postgres-room-pages.md#recalculate-the-page-ratios)。
命令从三份 CSV 中选取房主在偏移量为零时的样本。
每行依次给出数据来源、每间房的邀请数、每页上限和六组配对比值的中位数。

## 复现步骤

使用 Rust 1.99.0 和两个版本各自的锁文件。
为两个发布构建分别指定输出目录。准备阶段曾因共用缓存而得到两份旧版二进制。
基准程序会拒绝摘要相同的文件。

在包含基准程序的代码检出目录中执行下列命令。
准备 Python 3.13 环境和 Docker。程序会自行创建并移除 PostgreSQL 容器。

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

默认每个房间有 128 条普通邀请。复测稀疏数据时，分别使用 `--invitations 0` 和 `--invitations 1`。
每轮保存到单独的 CSV 文件。直接使用 psql 时，分别加上 `-v invitations=0` 或 `-v invitations=1`。

共享主机使用 Debian 13 和 AMD EPYC 7763，进程可见 12 个 CPU。客户端和网关运行在同一主机。
PostgreSQL 16.16 使用 `postgres:16-alpine` 镜像，容器限额为 2 个 CPU 和 1 GiB 内存。
镜像摘要为 `sha256:32d89e53fae4fdd5b1dfc4d5b3bab30ddc63bc11828467ac89f80e4fcb9ae585`。

如需复现 SQL 对照，请另建空数据库并应用网关迁移。
用 `psql -X -v ON_ERROR_STOP=1` 加载[相同的测试数据](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/smoke/room_page_fixture.sql)。
为每种场景新建会话，使用 `plan_cache_mode=auto`。
取两个版本 `SqlxRoomRepository::list_rooms` 中的第二条查询，以 `(text, bigint, bigint)` 为参数类型分别预编译。
用 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) EXECUTE` 依次传入调用身份、页大小和偏移。
第一对先运行旧版，第二对先运行新版，此后继续交替。记录执行时间和根节点的缓冲区计数。
