# 性能基准

本页记录源码可用仓库中存在的 benchmark 入口。结果会受到硬件、操作系统、运行时配置和
feature flags 影响。本地结果应作为容量规划输入，而不是性能保证。

## Benchmark 范围

| 区域 | Benchmark |
| --- | --- |
| Gateway WebSocket 连接 | `crates/nexis-gateway/benches/websocket_connections.rs` |
| Gateway 消息吞吐 | `crates/nexis-gateway/benches/message_throughput.rs` |
| Gateway 路由 | `crates/nexis-gateway/benches/routing.rs` |
| 上下文摘要 | `crates/nexis-context/benches/context_summarization.rs` |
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
cargo bench -p nexis-context --bench context_summarization
cargo bench -p nexis-meeting --bench sfu_benchmark
cargo bench -p nexis-doc --bench crdt_benchmark
```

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
