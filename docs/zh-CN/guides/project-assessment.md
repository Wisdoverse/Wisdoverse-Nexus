# Wisdoverse Nexus 全项目分析

**基线为 2026-11-29 的 `main`，提交 `00b30dc7`。** 从客户端进入房间、发送消息、接收推送并在重连后恢复历史，是这个版本证据最完整的用户路径。房间助手已经能在受控的房间上下文中执行只读任务。把讨论转成可审阅的文档，并让获批任务的状态回到房间，仍缺少可恢复的业务状态和完整的审批链。[基线源码](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/00b30dc7be6daf5b12b878a6eec9b278c568bfbd) · [路线图](../roadmap.md)

## 系统怎样运行

Web、Expo 移动客户端和两个 SDK 使用同一套网关契约。外部签发 JWT，网关验证会话。HTTP 和 WebSocket 写入共用房间应用服务。服务在存储成功后发布房间事件。客户端用消息 ID 合并历史与实时消息，用调用者、房间和客户端重试键识别重复写入。[协作契约](../../en/guides/core-collaboration.md)

调用助手时，网关先验证房间权限，再读取来源消息。应用服务限制每次调用的上下文、工具、时间和输出。提供商适配器负责流式传输。客户端能观察来源、进度、用量和终态。网关内的工具与 HTTP MCP 接口复用同一条授权读取路径。运行记录、取消状态和运行重试表都依赖当前进程。[Agent 架构](../../en/architecture/adr/009-governed-room-agent.md)

| 范围 | 可以从源码或验收定位的能力 | 决定可用范围的边界 |
| --- | --- | --- |
| Web、移动端、TypeScript 和 Python SDK | 四种客户端的房间路径均有真实网关测试。浏览器测试覆盖令牌登录和房间列表渲染 | Chromium 登录测试拦截 HTTP 请求。移动测试执行适配器和状态逻辑。设备导航、原生输入和推送没有在这些测试中运行 |
| 网关、协议与 CLI | 网关承担 JWT、房间、消息、实时连接与可观测性。协议 crate 定义身份、消息和权限类型 | CLI 的 WebSocket 命令接受令牌。基线的 HTTP 房间命令没有向网关附加 Bearer 令牌 |
| AI、MCP、上下文、记忆与向量 | M2 有具名助手、显式调用、只读工具和引用来源。仓库另有提供商、摘要和 Qdrant 适配器 | 合成 HTTP/SSE 提供商能验证协议与失败处理。真实模型的回答质量、费用和人工评估需要单独记录。默认网关未配置搜索服务 |
| 文档、任务、会议与日历 | 有独立类型、输入校验和实验 HTTP 接口 | 基线文档同步回显请求，读取固定为空。任务完成返回固定状态，日历冲突返回固定布尔值。这些接口不能证明记录已保存 |
| 插件、技能、联邦、A2A 与计费 | 有注册表、执行上下文、联邦事件类型、SQLite 计费适配器及五个示例插件 | 这些库的跨实例产品路径仍待验收。11 月 29 日的独立 `nexis-a2a` 清单无法读取 Cargo 元数据。12 月 1 日已将它加入工作区 |
| 部署与运维 | 有网关镜像、Compose、Helm、原始 Kubernetes 清单、Prometheus 和 Grafana 资产 | Helm 限制为一个副本并采用 Recreate。实际服务所有权、状态恢复和跨实例事件传递须从部署与故障测试取证 |

## 对实现优先级有影响的发现

1. **已确认消息在基线重启后丢失。** 默认入口创建内存房间仓库。PostgreSQL 适配器和迁移文件已存在，但启动代码没有选择它们。单独接上 SQL 也无法保留进程内重试表。客户端会在丢失确认后重发，因此消息和重试记录需要在同一事务提交。验证应先收到 HTTP 和 WebSocket 确认，再强制终止网关，重启后核对原 ID、顺序、回复和成员权限。[网关装配](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/router/mod.rs#L44) · [消息重试](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/rooms/application.rs#L181)
2. **协作接口的成功响应不足以让用户恢复工作。** 文档的 CRDT（无冲突复制数据类型）包装器忽略输入，编码结果始终为空。两个副本输出相同空值也会通过现有性质测试。M4 应从两个不同编辑产生两个非空更新开始，交换后比较文本，重启后再检查修订、来源与审批记录。[CRDT 实现与测试](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-doc/src/crdt/document.rs#L39) · [协作应用服务](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/collaboration/application.rs#L61)
3. **核心路径之外的客户端契约有缺口。** Web 成员页请求的全局成员列表和邀请路径没有注册。实际可用的是房间创建者邀请成员。Web 和移动搜索把响应当作数组，服务接口返回包含 `results` 的对象。即使注入搜索适配器，客户端也需要转换响应并处理停用状态。成员目录、房间成员资格和个人数据导出应分别定义契约。[Web 成员 API](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/apps/web/src/shared/api/endpoints/members.ts) · [搜索响应](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/search/interfaces.rs#L52)
4. **持久化会放大基线的读取成本。** 房间列表先读取全部房间，逐个授权后再分页。授权本身读取完整房间历史。助手在等待提供商期间还会反复验证授权。监控中有三个指标使用原始 URI 作为标签，房间和运行 ID 会增加时间序列数量。应在存储层按成员分页、用轻量权限查询授权，并按路由模板聚合指标，再测端到端容量。[房间应用服务](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/rooms/application.rs#L322) · [指标标签](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/router/mod.rs#L201)
5. **发布流水线可能先公告、后发现 SDK 发布失败。** GitHub Release 只等待镜像构建。npm 发布是并行任务。镜像使用去掉 `v` 的 semver 标签，公告中的拉取命令使用原始 Git 标签。发布门槛应包含按摘要拉取镜像、从注册表全新安装 SDK、执行公告示例，再生成发布成功记录。[发布工作流](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/.github/workflows/release.yml#L45)
6. **隐私回执覆盖的存储范围有限。** 导出将成员 ID 拼成邮箱，把导出时间写入账户创建时间。删除回执计算 30 天后的日期，房间应用服务处理房间和消息数据。基线没有在网关启动时调度到期清理。Agent 的一小时终态清理依赖后续调用，普通读取不会触发。真实账户资料、助手派生内容以及从旧备份恢复后的再次清理，需要分别验证。[导出与删除](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/privacy/application.rs#L46) · [运行记录保留](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/crates/nexis-gateway/src/agent_runs/application.rs#L193)
7. **现有告警与路线图的可靠性目标采用不同口径。** 仓库规则监控 5% 的操作错误率和 500 毫秒的操作 p95，默认 Prometheus 配置只声明抓取目标。RD-012 的 HTTP p95 为 200 毫秒，成功率目标为滚动 30 天的 99.9%。应验证部署加载了目标规则，定义成功率分母，并在负载与故障演练中核对实际告警。[告警规则](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/ops/observability/prometheus-alert-rules.yaml) · [抓取配置](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/deploy/prometheus.yml)

## 架构与测试的实际覆盖

前端已按 Feature-Sliced Design 分层。架构检查扫描了 112 个前端模块和 5 个网关领域模块。前端检查解析相对导入方向和切片公共入口，后端检查领域文件中选定的运行时依赖。成员页和搜索的运行时问题说明，合法的导入方向还需要配合真实接口测试。[检查器](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/scripts/check_architecture.mjs)

后端已把房间、隐私、搜索与 Agent 的部分规则分入领域、应用和适配器。实际部署单元仍是网关，crate 表示代码边界。房间域应拥有自己的模式、重试记录与写入事务。文档和任务域应通过显式命令或事件接收批准结果。跨进程拆分还需要版本化契约、独立迁移、网络失败处理、幂等和可恢复交付。[服务架构决策](../../en/architecture/adr/008-fsd-ddd-cloud-native-services.md)

11 月 29 日的 Cargo 元数据列出 16 个工作区包、2 个二进制目标（网关和 CLI）和 6 个命名集成测试目标。实际网关直接依赖 8 个内部库。根目录 `tests/` 下的 Rust 源文件没有注册成这些测试目标。五个示例插件也需要逐包构建。CI 另外显式执行 Python 冒烟测试，所以工作区测试数、客户端场景数和外部互操作证据应分别统计。[工作区清单](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/00b30dc7be6daf5b12b878a6eec9b278c568bfbd/Cargo.toml#L1) · [M1 验收报告](../../en/guides/m1-acceptance.md)

## A2A 发现与包边界

2026-12-01，独立的 `nexis-a2a` 加入工作区。锁定的 Cargo 元数据列出 17 个工作区包。Rust 调用方可以直接使用 `nexis_a2a`，也可以沿用 `nexis_ai::a2a`。两条路径使用同一份类型定义。

发现查询按注册顺序返回记录。组织取自 `profile.identity.org`，团队取自代理 URI 的第二段，能力按 ID 或名称精确匹配。指定团队后，结果和分页前的总数都只包含匹配记录。无过滤条件时直接复制所请求的页，有过滤条件时扫描一次并只复制页内记录。

独立 Rust 调用程序从两条导入路径分别读回了 16 条旧格式样本。属性测试核对了过滤、总数、重复项和返回行序。Z3 验证了分页边界。跨实现的发现、鉴权、任务交接和取消仍需 M5 验收。[本地 Rust 契约](../../en/design/a2a-protocol-design.md) · [发现查询实测](../performance/benchmark-report.md#内存-a2a-发现查询)

同日额外启用 `NEXIS_RUN_NETWORK_TESTS=1` 运行 `cargo test --locked -p nexis-ai --lib`。基线 `fe52f11` 与候选 `566f4da` 复现相同的两个失败。OpenAI 向量测试返回 10 维样本，断言要求 1,536 维。Anthropic 流测试在响应结束时收到 `Transport("Stream ended")`。两个测试均使用本机模拟服务。

## Rust 提供商响应契约

基线 `a165ebc` 的真实 CLI 收到 Anthropic 完成帧后仍等待断连。收到 HTTP 307 时，OpenAI 和 Anthropic 客户端还会向重定向地址再次提交生成请求。流式适配器现在要求最终端点地址，在首次成功或错误后结束。消费者提前退出也会释放响应。两个 crate 的 Gemini 入口共用同一份实现。

独立构造的提供商各自持有流式连接池。同一实例可以复用连接。如果应用运行多个 Tokio 运行时，应为每个运行时构造实例，这样关闭其中一个运行时不会打断另一个实例正在读取的响应。

向量适配器现在逐项验证条数、索引和宽度，将向量放回输入所对应的位置。两个输入若都返回索引 0，旧实现会把两行都当作成功结果。新实现返回解码错误。两项可执行模型分别验证终态计数和向量放置的不变量。[提供商契约与模型](../../en/design/provider-system-design.md)

普通工作区测试直接运行本机提供商模拟服务。流式传输测试和向量测试均使用合成凭据。M2 的真实模型质量与人工试用仍需独立验收。[测试指南](../../en/guides/testing.md)

## 验证记录

| 检查 | 2026-11-29 观察结果 |
| --- | --- |
| Node 24.22.2、pnpm 10.30.3、冻结锁文件 | 工作区依赖安装成功。Web、TypeScript SDK、VitePress 文档构建通过 |
| Rust 默认工作区 | Rust 1.99.0 构建真实网关成功。锁文件工作区测试通过 400 项，忽略 1 项 |
| 客户端单元测试 | Web 60 项通过。移动端类型检查和 18 项测试通过 |
| 核心用户路径 | 从基线重新构建真实网关。M1 四客户端通过 21 组场景。M2 通过 158 个合成用例或场景组，包含 50 个场景各执行三次。独立 Chromium 登录测试通过 2 项 |
| 实验接口读回 | 在同一网关创建文档返回 201，同步返回 200 并回显提交值，立即读取返回 200 和空内容。Web 成员列表返回 404，默认搜索返回 503 `SEARCH_UNAVAILABLE` |
| 扩展构建 | 五个示例插件逐一通过 `cargo check --manifest-path`。随后逐包执行 `cargo test`，五个包均运行了 0 项测试。外部系统交互仍待验证 |
| Expo 在线兼容检查 | 基线锁定 55.0.31。Expo 检查要求 `~55.0.32`，退出码为 1 |
| 部署清单 | M1 Helm lint、模板渲染、危险副本配置拒绝、原始清单与 Compose 检查通过 |
| 安全维护 | 同一提交的托管任务报告 Rust 和 Node 依赖审计失败。Rust 日志报告 10 项漏洞和 4 项被拒绝的警告。本地 pnpm 全量审计报告 18 项 high、22 项 moderate、8 项 low。限定为生产依赖后为 13 项 high、13 项 moderate、7 项 low，critical 为 0。具体可达性需逐项分析。[托管运行](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/46233691640) |

## 里程碑的交付顺序

| 里程碑 | 决定能否进入下一阶段的证据 |
| --- | --- |
| M1 基础协作 | 已合并并有固定版本的四客户端验收。变更房间兼容性后重跑 HTTP、WebSocket、SDK 与客户端场景 |
| M2 受控 Agent | 在已有合成评测之外，记录真实提供商、模型与预算，完成回答质量和试用者复核 |
| M3 数据与可靠性 | 先做 RD-009 的已确认状态恢复。再做跨租户和删除传播、从空存储恢复，以及 QP-1 三轮负载与 24 小时稳定性测试。记录数据库故障期间的错误和就绪状态 |
| M4 讨论到产出 | 在同一权限模型下走完“讨论 → 带来源草稿 → 人工审批 → 任务 → 房间状态”。验证拒绝、撤权、重复提交、双人编辑和重启 |
| M5 扩展互操作 | 只对实际测试的版本和传输声明支持。用独立 A2A 实现完成发现、鉴权、交接、取消与结果回传 |

可重复构建、单机故障恢复、真实提供商、试点采用和正式发布分别需要证据。基线的容量目标、30 天可用性目标和生产部署仍待实测。[执行与质量门槛](roadmap-execution.md)

## 基线后的本地验证

第 3 项中的[搜索响应转换](roadmap-execution.md#搜索响应)已有两端回归测试和 Web 浏览器对照。
默认网关仍未配置搜索服务。全局成员目录仍缺少可用接口。

在同一模型、相同任务和网关默认限流下，基线的 Python SDK 在事件游标 53 收到 HTTP 429，清理请求也被限流。四种客户端的默认查询间隔从 200 毫秒改为一秒，仅在观察请求受到限流时退避。在 `a938acb1` 上，Qwen2.5-1.5B 给出了正确的蓝色封面决定和来源消息 ID，网关耗时 9.47 秒，房间清理通过。这次样本为 1。完整质量评测与人工验收仍待完成。[模型与配置记录](../../en/guides/room-agent.md)

移动端已对齐 Expo 55.0.32。冻结安装、Expo 在线兼容检查、移动端类型检查及 20 项移动端测试通过。Web 通过 62 项单元测试和 2 项 Chromium 登录测试。在 `707eb338` 上，Rust 工作区通过 405 项测试，忽略 1 项。另行启用 SQLx 后，6 项 PostgreSQL 合约测试与严格 Clippy 均通过。真实网关上 M1 通过 21 组，合成 M2 通过 158 个用例或场景组。

在同一提交上，单实例、单租户、关闭助手的 Compose 配置通过一次真实故障演练。强杀网关后 2.910 秒恢复就绪，3 条已确认消息保持顺序，零丢失、零重复。停数据库时，就绪探针及房间读取、隐私导出、消息写入均返回 503，存活探针返回 200。另用客户端写入 10 个房间、10,000 条消息并生成快照。从开始移除原测试存储，到在独立空库恢复并核对全部历史、权限和重试，共用 **16.027 秒**。定时备份 RPO 为 `NOT_RUN`。批量造数单独提高了请求限额，容量和 24 小时稳定性仍待测量。[恢复步骤与实测范围](../../en/guides/durable-rooms.md)

当前 PostgreSQL 实现用同一事务锁协调各房间的消息写入与删除，历史接口仍整段读取房间消息。QP-1 应测量并发房间写入的锁等待、长历史读取的延迟与内存，再决定是否细分锁或增加历史分页。

房间恢复之后，RD-009 下一项应保障 Agent 的 202 确认。应用服务先提交运行 ID、房间与调用者范围内的重试记录、来源引用和初始状态，再派发模型请求。每次可见进展要能恢复游标和用量，重启时将已中断的运行收敛到明确终态，并保留原运行 ID 供客户端重试。把来源删除、权限撤销及空闲期间留存到期纳入同批验收，再启用持久化助手。这是下一阶段的设计要求。[Agent 架构](../../en/architecture/adr/009-governed-room-agent.md)

## RD-009 单租户助手恢复阶段收尾

2026-11-29 在提交 `89e65b5d586aa10bf2ef4255f888d2121c180100` 上，PostgreSQL 网关先提交运行及重试记录再返回 202。对正在流式回答的进程发送 SIGKILL 后，客户端在 1.284 秒内核对了四项原运行。中断运行保留部分回答，在游标 5 追加一次 `AGENT_INTERRUPTED` 失败终态。已完成和已取消的运行保留原终态。九个独立请求各触发一次受控模型调用，重试和恢复均未增加派发。

验证擦除后另存快照。从开始移除原存储，到在空数据库还原并通过授权客户端核对，共用 **11.799 秒**。目标库有 5 项保留运行、5 条来源关联，已擦除的运行重试键为零。助手 Compose 容器也通过重启后原键重试与新请求对照。提供商为受控的本地流式服务。[配置与演练记录](../../en/guides/durable-rooms.md)

同一版本的默认 Rust 工作区通过 409 项，忽略 1 项。另行执行的真实 PostgreSQL 合约测试通过 12 项。Web 通过 65 项、移动端通过 23 项。真实网关 M1 通过 21 组。旧 M2 用例曾要求读回已擦除成员的运行，收到 404 后失败。仅修改这条测试契约的 `cc3fc6e2` 随后通过全部 158 个用例或场景组。多租户、定时备份 RPO、24 小时稳定性和生产验收仍待完成。
