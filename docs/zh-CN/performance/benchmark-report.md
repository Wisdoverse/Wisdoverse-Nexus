# 性能基准

本页记录源码可用仓库中存在的 benchmark 入口。结果会受到硬件、操作系统、运行时配置和
feature flags 影响。本地结果应作为容量规划输入，而不是性能保证。

## Benchmark 范围

| 区域 | Benchmark |
| --- | --- |
| Gateway WebSocket 连接 | `crates/nexis-gateway/benches/websocket_connections.rs` |
| Gateway 消息吞吐 | `crates/nexis-gateway/benches/message_throughput.rs` |
| Gateway 路由 | `crates/nexis-gateway/benches/routing.rs` |
| 内存房间授权 | `crates/nexis-gateway/benches/room_membership.rs` |
| 上下文摘要 | `crates/nexis-context/benches/context_summarization.rs` |
| 上下文窗口逐出 | `crates/nexis-context/tests/context_window_benchmark.rs` |
| Meeting SFU 域 | `crates/nexis-meeting/benches/sfu_benchmark.rs` |
| Document CRDT 域 | `crates/nexis-doc/benches/crdt_benchmark.rs` |
| 内存 A2A 发现查询 | `crates/nexis-ai/tests/a2a_discovery_benchmark.rs` |

## 运行 Benchmark

```bash
cargo bench --workspace
```

运行单个 benchmark：

```bash
cargo bench -p nexis-gateway --bench websocket_connections
cargo bench -p nexis-gateway --bench message_throughput
cargo bench -p nexis-gateway --bench routing
cargo bench --locked -p nexis-gateway --bench room_membership
cargo bench -p nexis-context --bench context_summarization
cargo bench -p nexis-meeting --bench sfu_benchmark
cargo bench -p nexis-doc --bench crdt_benchmark
```

## 客户端重连

房间有 32,768 条历史消息时，Web 的配对提速中位数为 52.12 倍，移动端为 94.06 倍。
从调用 `wsClient.connect(roomId)` 开始计时，经过 WebSocket 认证、入房和一次 HTTP 历史读取，到消息状态更新完成为止。
计时不含画面渲染和原生存储。[全部 84 条原始记录](/benchmarks/client-reconnect.csv)

| 客户端 | 历史消息数 | 改动前 (ms) | 改动后 (ms) | 配对提速中位数 | 范围 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Web | 32 | 44.89 | 41.70 | 1.33× | 0.32–1.97× |
| 移动端 | 32 | 75.88 | 61.99 | 1.18× | 1.04–1.46× |
| Web | 2,048 | 99.81 | 58.56 | 1.98× | 1.33–4.07× |
| 移动端 | 2,048 | 105.04 | 16.87 | 6.24× | 3.77–9.77× |
| Web | 32,768 | 12,833.51 | 220.85 | 52.12× | 36.88–88.93× |
| 移动端 | 32,768 | 24,503.26 | 262.33 | 94.06× | 40.37–144.30× |

耗时列分别取六次重连的中位数。每组用旧版耗时除以新版耗时，再取六组比值的中位数和范围。
共享主机上的小房间结果波动较大。以上结果不能推断全系统加速比或 QP-1 容量。

### 合并顺序证明

旧实现为每条未命中的消息扫描整个历史列表。新集合恰好包含所有历史消息的 ID。
对字符串 ID，集合成员判断与原来的相等判断等价。输出先复制全部历史消息，保留重复项。
每处理一条当前消息，仅在 ID 未命中时追加该消息。因此，输出尾部始终是已处理且未命中的消息，顺序不变。
历史有 `n` 条、当前有 `m` 条时，预期工作量为 `O(n + m)`，临时集合最多保存 `n` 个 ID。

### 复现重连对比

基线为 `3ca257c`。用 Vite 8.4.0 按生产模式打包两端的消息状态、会话和 WebSocket 客户端。
在 Node.js 24.18.0 上运行两版，连接同一个本地内存网关。每个规模建一个房间，按序写入并核对回执。
每版先用空列表读取一次。配对统计排除这 12 次首次加载。

每次重连前，按原序恢复历史 ID，替换为旧文本，再追加一条未确认消息。每组轮换两版的先后顺序。
72 次重连均通过 ID、发送者、正文、顺序、待确认消息和 Web 已读状态校验。
最大房间两版每次传输的历史响应均为 5,210,113 字节。
共享主机有 12 个虚拟 CPU，一分钟平均负载从 70 降到 61。
另一次对 32 和 8,192 条消息的采样中，1,829 个样本有 1,168 个位于旧版嵌套查找。
[完整复现步骤](../../en/performance/benchmark-report.md#repeat-the-reconnect-comparison)

## 上下文窗口逐出

默认窗口预留 256 个词元，可用容量为 3,840 个词元。每个合成上下文先写入 3,840 条各占
一个词元的 ASCII 消息。待写入消息分别占 0、1 或 2,048 个词元，并逐出相应数量的旧消息。

| 逐出消息数 | 优化前 p50（µs） | 优化后 p50（µs） | 配对比值中位数 | 配对比值范围 |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 3.910 | 3.500 | 1.15× | 0.97–1.34× |
| 1 | 9.416 | 9.196 | 1.04× | 0.97–1.40× |
| 2,048 | 96,469.318 | 35.176 | 3,402.57× | 359.84–8,966.26× |

每组 p50 取自 30 次计时调用。六轮配对各用基线 p50 除以候选 p50，再统计比值的中位数和范围。
180 次计时调用和 36 次预热均通过校验。[逐次调用计时](/benchmarks/context-window-eviction.csv)

共享虚拟机使用 AMD EPYC 7763 和 12 个虚拟 CPU，运行 Debian 13 和 Linux 6.12.118。
两版均用 Rust 1.99.0、仓库的 release 配置和 crate 默认功能构建。基准固定在 CPU 3。

虚拟机的一分钟平均负载在测量前为 212，测量后为 193。计时包含调度等待。
批量逐出的配对比值范围很宽，反映了这组合成调用在共享环境中的波动。数据只适用于该虚拟机上的单次内存 API 调用。

### 逐出结果等价

扫描 `k` 条消息后，累计词元数等于最早 `k` 条旧消息的词元数。原循环此时已移除同一个前缀。
两种方法读取同一条下一消息的词元数。缺失的词元数按零计算。
腾出的词元足够或至多剩下一条旧消息时停止。一次移除扫描到的前缀，剩余消息保持原顺序。

测试穷举最多五条消息的序列。每条消息的词元数取缺失、零、一或三。对每个目标词元数（零至 16），
用逐次删除首条消息的参考实现核对逐出数量和剩余消息。

截断策略允许写入超出窗口容量的消息。有旧消息时会保留最新的一条。

摘要策略在未配置摘要器时截断旧消息，再追加新消息。摘要器失败时，管理器先恢复取出的消息，再截断历史。
此时返回 `SummarizationFailed`，上下文只保留截断后的旧消息。

旧实现每次逐出都移动剩余消息。新实现扫描前缀，只移动一次剩余消息。
公开调用仍会计算已有消息的词元总数，并估算待写入消息的词元数。

### 复现上下文窗口对比

在基线和候选工作树构建同一个基准测试。两个工作树使用各自的 Cargo 构建目录。
选择一个可用 CPU。执行六轮配对，每轮交替先运行的版本。
构建和运行命令见[英文页面](../../en/performance/benchmark-report.md#reproduce-the-context-window-comparison)。

每次运行对每种情况执行一次预热和五次计时。统计排除第 0 次。计时范围仅含待写入消息的
`ContextManager::add_message` 调用。数据写入准备和结果核验均在计时之外。
每次都核对调用结果、保留消息的标识与字段、消息顺序、消息总数和词元总数。

## 内存房间消息来源查询

在有 100,000 条消息的房间里，读取一个已完成且引用末尾 20 条消息的助手运行时，经过鉴权的 HTTP 请求延迟中位数从 35.568 ms 降至 0.357 ms。两个网关都重新检查房间访问权限，并按请求顺序返回来源 ID。开头 20 条作为对照，原有顺序扫描在此处很快就能找到匹配项。

| 房间消息数 | 显式指定的来源 | 优化前 p50（ms） | 优化前 p95（ms） | 优化后 p50（ms） | 优化后 p95（ms） | 各轮 p50 加速比中位数 |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 256 | 开头 20 条 | 0.306 | 0.415 | 0.303 | 0.427 | 1.02× |
| 256 | 末尾 20 条 | 0.319 | 0.432 | 0.304 | 0.433 | 1.02× |
| 10,000 | 开头 20 条 | 0.337 | 0.535 | 0.336 | 0.475 | 1.01× |
| 10,000 | 末尾 20 条 | 1.505 | 3.043 | 0.355 | 1.048 | 4.26× |
| 100,000 | 开头 20 条 | 0.339 | 0.478 | 0.347 | 0.468 | 0.98× |
| 100,000 | 末尾 20 条 | 35.568 | 81.092 | 0.357 | 0.459 | 103.22× |

每组延迟汇总了 1,000 次串行本机 HTTP 请求，百分位使用最近秩算法。每轮先计算两个版本的 p50 之比，再取五轮的中位数。10 万条消息的末尾查询在五轮中加速 92.03 至 124.45 倍。合并五轮全部样本后，两个版本的 p50 之比为 99.69。

12,000 次计时读取和 300 次预热均通过。CSV 中第 0 轮为预热。[逐次请求计时（CSV，gzip）](/benchmarks/room-message-sources-2026-12-01.csv.gz)

| 房间消息数 | 优化前空载（MiB） | 优化前写入后（MiB） | 优化后空载（MiB） | 优化后写入后（MiB） |
| ---: | ---: | ---: | ---: | ---: |
| 256 | 7.23 | 8.14 | 6.88 | 7.90 |
| 10,000 | 7.00 | 10.34 | 7.01 | 11.39 |
| 100,000 | 7.21 | 31.58 | 7.12 | 40.42 |

内存仓库为每个不同的消息 ID 保存一个哈希表条目和一份键，同时保留按写入顺序排列的历史。表中是各网关进程在写入前后的常驻内存快照。在 10 万条消息时，优化版本写入后的常驻内存（RSS）比基线高 8.84 MiB。

直接调用仓库时，重复 ID 始终指向第一次写入的位置。擦除内容保留 ID 和位置，删除房间同时释放历史和索引。Z3 验证了这些顺序操作，也给出了覆盖重复 ID 位置会读错内容的反例。[可执行模型](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/ee83c150eacdd7e73676f160871f5d9d76f457e7/tests/models/room_message_index.smt2)

### 复现房间消息来源查询结果

共享主机采用 AMD EPYC 7763，运行 Debian 13 和 Linux 6.12.118。两个 Release 网关使用 Rust 1.99.0、默认功能和内存存储，关闭加密。Python 客户端和网关共用 CPU 10 和 11。

每种房间规模都启动新进程，通过正常接口写入全部消息。客户端用固定种子打乱选中的 20 个 ID，本地模型核对来源内容和顺序。每个网关完成两次助手运行。

计时从发出 HTTP 请求开始，到读完响应为止，随后校验 JSON。每轮交换网关和查询的执行顺序。读取已完成运行期间模型调用数为零。PostgreSQL 延迟及多客户端负载需单独测量。

在包含该基准的检出目录中激活 Python 虚拟环境，按本机资源选择两个可用 CPU。[基线源码](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/5ffd1cae8f36a037912cd12b402e2fb76afefbf0) · [实测版本源码](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/ee83c150eacdd7e73676f160871f5d9d76f457e7)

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

两个可执行文件的 SHA-256 分别为 `e008fd1aa2ba0488920d3c3c7aa30596217d9422e4a1fb3d94772b8e83a57a1f`（基线）和 `ca68993704b9ce0ff552be7dcc741f772615a216948f0cbce4423a53698d058b`（实测版本）。

## 内存房间消息重试

预填 8,000 个有效键后，经过鉴权的 HTTP 重放从 1,073 µs/次降至 650 µs/次。每次重放都返回原消息 ID。读回的历史仍是最初写入的 8,000 条消息，顺序一致。

| 路径 | 初始键数 | 计时写入 | 修改前 (µs/次) | 修改后 (µs/次) | 加速比 |
| --- | ---: | --- | ---: | ---: | ---: |
| 内存仓库 | 256 | 50% 重放 | 74.908 | 2.504 | 29.91× |
| 内存仓库 | 256 | 100% 重放 | 17.721 | 1.387 | 12.78× |
| 内存仓库 | 8,000 | 50% 重放 | 510.902 | 2.239 | 228.19× |
| 内存仓库 | 8,000 | 100% 重放 | 460.156 | 1.099 | 418.63× |
| 内存仓库 | 8,000 | 无重试键 | 0.830 | 0.833 | 0.996× |
| HTTP | 8,000 | 100% 重放 | 1072.960 | 649.829 | 1.65× |

每个样本按总耗时除以操作数计算，表中给出六轮样本的中位数。加速比为两版中位数之比。六轮配对测试在同一台共享主机运行，两版交替先运行。各轮 HTTP 加速比为 1.12× 至 2.14×。[原始计时](/benchmarks/room-message-retries-2026-12-01.csv) · [基线](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/152ee3856f1a385d9417db5f5f8b9f979dc596d7) · [实测版本](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/a12b777d92da959cb4d9e547dd66097cc1d48a97)

仓库测试由一个已获授权的发送者在同一房间串行写入 4,000 次，并核对提交或重放结果及消息 ID。50% 重放会增加 2,000 个键。无键写入作为对照。造数、预填在计时前完成。HTTP 测试用一条本机 HTTP/1.1 长连接重放 8,000 次，计入 Python 解析 JSON 和核对 ID 的时间。网关使用内存存储和合成 JWT，测试限流为每分钟 20,000 次请求。

### 为什么只需检查最早的键

首次接受写入时，网关持有同一把锁，接受时间单调有序。设两个接受时间为 `a ≤ b`，观察时间为 `n`，有效期固定为 `T`。如果 `n − b ≥ T`，必有 `n − a ≥ T`。重放保留原接受时间，删除保留其余记录的相对顺序，因此过期记录总在队首连续排列。清理 `k` 条过期记录的期望成本为 `O(k + 1)`，每条记录最多移除一次。

Z3 4.13.3 验证了上述蕴含式，也验证了原位续期的反例。设有效期为 3,600 秒，两条记录分别在第 0、1 秒被接受。如果第一条在第 2 秒续期，那么第 3,601 秒时第一条仍有效，第二条已过期。运行 `z3 tests/models/room_retry_expiry.smt2` 可核对这两个结果。[可执行模型](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/a12b777d92da959cb4d9e547dd66097cc1d48a97/tests/models/room_retry_expiry.smt2)

### 复现条件

主机运行 Debian 13 和 Linux 6.12.118，配备 AMD EPYC 7763 和 62.8 GiB 内存。两版使用 Rust 1.99.0、仓库 release 配置和默认网关功能，关闭加密。仓库测试绑定 CPU 11，HTTP 客户端和网关共用 CPU 10、11。复现时将候选版的 Rust 基准文件复制到基线的相同位置，再在两个检出目录运行同一组命令。[完整命令](../../en/performance/benchmark-report.md#reproduce-the-comparison)

所有房间合计最多保留 10,000 个有效键。若每秒提交 50 个不同的键，200 秒便会用满。多客户端 QP-1 负载与 PostgreSQL 性能仍待单独测量。[路线图验收配置](../guides/roadmap-execution.md)

## 内存房间授权

有 32,768 项邀请时，末位成员授权的批次均值中位数从 542.751 微秒/次降至 0.481 微秒/次。
有 4,096 或 32,768 项邀请时，末位、缺失和混合负载均更快。
两版的创建者、首位和小房间对照结果范围重叠。

表中给出修改前后的批次均值中位数，单位为微秒/次。两版在六轮配对测试中交替先运行。

| 邀请数 | 创建者 | 首位 | 末位 | 缺失 | 混合 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0.527 至 0.585 | 0.920 至 0.635 | 0.550 至 0.580 | 0.943 至 0.954 | 0.775 至 0.726 |
| 32 | 0.543 至 0.202 | 1.500 至 0.353 | 1.277 至 0.976 | 0.860 至 0.406 | 0.671 至 0.346 |
| 4,096 | 0.265 至 0.529 | 1.009 至 0.544 | 55.755 至 0.726 | 78.650 至 1.488 | 36.058 至 1.669 |
| 32,768 | 0.293 至 0.387 | 0.496 至 0.486 | 542.751 至 0.481 | 742.358 至 1.672 | 277.640 至 1.927 |

有 32,768 项邀请时，末位授权的批次均值从 479.879 至 821.209 微秒降至 0.296 至 2.178 微秒。
六轮配对加速比为 295.34 至 1,823.82 倍。1,966,080 次计时调用的授权结果均符合预期。[配对耗时和结果计数](/benchmarks/room-membership.csv)

两版均用 Rust 1.99.0、仓库的 bench 配置和默认网关功能构建。
共享虚拟机采用 AMD EPYC 7763 和 12 个虚拟 CPU，运行 Debian 13 和 Linux 6.12.121。
两版均绑定 CPU 8。虚拟机的一分钟平均负载在配对前为 65.98，结束后为 57.81。计时包含调度等待。

每个样本在 Tokio 单线程运行时上计时 8,192 次 `RoomApplication::authorize` 调用。
网关接收 HTTP 消息及投递 WebSocket 事件时调用此方法。
计时前创建房间、邀请合成成员，并校验创建者的房间列表。

计时包含选择成员、执行授权和核对结果。创建者和已邀请成员必须通过授权。
缺失成员必须收到 `Forbidden`。混合负载按固定步长访问成员 ID。
计时范围仅涵盖内存服务的串行授权调用。

旧向量为首位成员检查一个元素，为末位或缺失成员检查全部元素。
有 32,768 名成员时，末位和缺失两组各执行 268,435,456 次相等性检查。
新集合每次为非创建者执行一次成员查找，期望成本不随邀请人数增长。
两版均跳过创建者的成员查找。

两版的成员表起初为空。按串行操作推导，邀请只添加一次成员 ID。
擦除从各房间移除该 ID，并删除由该成员创建的房间。删除房间同时移除对应的成员集合。
没有成员集合的房间省略成员数。擦除最后一项邀请后保留空集合，并报告零。
两版在同样的锁保护下查找成员和读取人数。生成测试用顺序扫描模型核对串行操作。

从含有该 benchmark 提交的检出目录运行复现命令。两个临时检出从同一个已发布基线开始。
两版都接收基准源码和对应的 Cargo 注册。候选版再应用成员存储补丁。
两版分别使用独立的 Cargo 构建目录，并绑定到当前 shell 可用的第一个 CPU。
[完整复现命令](../../en/performance/benchmark-report.md#reproduce-room-membership-authorization)

## 内存 A2A 发现查询

Rust 注册表按注册顺序返回代理记录的独立副本。无过滤条件时只复制请求的页。有过滤条件时扫描一次取得匹配总数，只复制页内记录。

| 注册表与查询 | 修改前 (µs/次) | 修改后 (µs/次) | 配对加速比中位数 | 配对范围 |
| --- | ---: | ---: | ---: | ---: |
| 10,000 条，无过滤，返回 20 条 | 9,104.446 | 9.147 | 817.47× | 698.79–1,284.89× |
| 10,000 条，状态匹配 50%，返回 20 条 | 5,368.030 | 46.472 | 118.29× | 20.52–135.83× |
| 10,000 条，能力匹配 25%，返回 20 条 | 2,301.563 | 138.877 | 14.96× | 6.70–18.25× |
| 10,000 条，返回全部记录 | 35,050.470 | 19,454.759 | 1.78× | 1.52–2.17× |
| 64 条，无过滤，返回 20 条 | 50.452 | 8.966 | 5.05× | 3.11–7.31× |

两列耗时是七轮实测的中位数。每轮在同一 CPU 核心运行两个版本，各轮交替先运行的版本。最后两列是逐轮计算的加速比及其范围。共享主机各轮的负载有波动。CSV 另含调度器的 CPU 计时，较短批次的读数可能为零。[原始样本](/benchmarks/a2a-discovery-2026-12-01.csv) · [基线](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/fe52f11beef2dbbe6127b68052f3ba635166d6bc) · [实测版本](https://github.com/Wisdoverse/Wisdoverse-Nexus/commit/566f4dade69c0f28316df393934fb1f5a4523215)

一个 Rust 调用程序通过 `nexis_ai::a2a` 查询预填的注册表。每个代理都有一个端点和一项能力。计时前核对匹配总数和每个返回的 ID，计时包含释放结果所用的时间。查询全部在进程内执行。10,000 条记录的分页从匹配结果的中点开始，64 条记录的分页从偏移量 22 开始。

主机运行 Debian 13 和 Linux 6.12.118，配备 AMD EPYC 7763 和 62.8 GiB 内存。两版都绑定 CPU 5，采用 Rust 1.99.0、默认功能和工作区 release 配置。独立 Rust 测试包用相同的基准代码调用各版的公开库。复现时，在基线检出目录创建 `crates/nexis-ai/tests`，从实测版本复制同名基准文件，然后在两个检出目录运行测试。[复现命令](../../en/performance/benchmark-report.md#in-memory-a2a-discovery)

## 报告结果要求

发布 benchmark 数字时应包含：

- Commit SHA
- CPU、内存、操作系统和 kernel version
- Rust version
- Build profile 和 feature flags
- Benchmark command
- 负载形态、连接数、消息大小和持续时间
- 是否使用 localhost、容器网络或远程网络

## 容量规划说明

- Gateway 连接容量取决于 file descriptor limits、内存、CPU、kernel 网络参数和负载形态。
- AI 摘要延迟主要取决于配置的 provider 和模型。
- 容器和 Kubernetes 部署在压测前应显式设置 CPU、内存和 file descriptor limits。
- 生产性能声明应基于目标环境中的可重复 benchmark。

## 测试期间监控

gateway 运行时在 `/metrics` 暴露 Prometheus metrics：

```bash
curl http://localhost:8080/metrics
```

建议同时采集主机 CPU、内存、网络和 file descriptor telemetry。
