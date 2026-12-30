# 路线图执行标准

本指南通过范围明确的工作包、责任、量化门槛和可复现证据，把[路线图](../roadmap.md)
转化为执行计划。适用于项目已说明的评估范围内、计划中的 M1–M5 能力。
[英文指南](../../en/guides/roadmap-execution.md)是主版本，两种语言保持相同规则。

## 当前基础与计划门槛

以下数值均为**等待验证的 Nexus 拟定目标**。实测值、实际负责人和完成证据在工作项中记录前，
均保持未指定状态。公开工程实践用于指导流程；这些数字是项目自己的选择，不构成公司认证或 SLA。

| 领域 | 仓库当前检查 | 计划增加的检查 |
| --- | --- | --- |
| 构建与正确性 | Rust 格式/Clippy/工作区测试、移动端检查、Web/SDK/文档构建及 M1 真实网关与浏览器检查 | 随支持范围扩展验收契约与配置 |
| 覆盖率 | CI 中工作区行覆盖率下限为 60% | 保留下限；为认证、租户、工具/批准和持久化路径增加至少 80% 的变更可执行行覆盖率，并要求关键行为测试（RD-004、RD-008、RD-012） |
| 安全 | 依赖/公告、许可证、密钥、CodeQL 和容器检查 | 权限撤销、上下文泄露、提示注入和副作用批准测试（RD-005、RD-007、RD-010、RD-015） |
| 性能 | 已有 benchmark 入口和通用网关指标 | 版本化端到端负载配置、SLI 测量、预算和回归门槛（RD-008、RD-012） |
| 发布 | 按 tag 触发的容器/SDK 工作流、容器 SBOM/provenance 配置 | 验证发布产物、验收证据、升级/恢复和分阶段启用（RD-011、RD-012、RD-016、RD-020） |

新增门槛在相应测量和 CI 工作落地后才实际执行。覆盖率不能替代可观察的行为检查。
确认每个必测场景都有 CI 可执行的测试目标；仅存在测试文件不足以证明它已被执行。
新增检查时保留现有检查。已审阅的安全公告例外应记录责任角色、原因、缓解措施，
以及到期时间或重新检查上游的条件。

## 执行工作包

RD-001–RD-004 **实现已合并**，自动化通过证据见
[PR #110](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/110)和
[M1 报告](../../en/guides/m1-acceptance.md)。RD-005–RD-008 有合成测试和一次[本地真实模型验证](../../en/guides/room-agent.md)，完整模型质量与人工验收待完成。RD-009 的[单租户 PostgreSQL 配置](../../en/guides/durable-rooms.md)已实现房间和助手运行恢复。演练覆盖消息与运行确认、运行中断、空库恢复，也覆盖 RD-010 和 RD-011 的部分导出与擦除场景。[备份命令和演练](../../en/guides/durable-rooms.md#back-up-and-restore)验证两次已确认写入之间的本地恢复点。
[PostgreSQL 分页对照](../performance/postgres-room-pages.md)覆盖 RD-009 中的房间顺序、可见范围和邀请人数。
多租户隔离、其他索引、部署环境中的备份调度、容量与发布仍待验收。

`nexis-doc` 领域库应用 Yrs V1 更新，并导出包含待处理编辑和删除的完整状态。
它兼容旧版空快照，并通过 `small-client` 保持旧版客户端标识范围。
对 Yrs 0.28.2，库会在同一写事务内重投一次待处理更新。
常规有序更新只应用一次。
待已发布的 Yrs 版本通过跨客户端回归后，移除此兼容步骤。[上游待处理更新修复](https://github.com/y-crdt/y-crdt/pull/780)

应用报错后，先检查文档状态再重试。Yrs 返回错误前可能已修改状态。
库级测试覆盖编解码与副本状态。观察者注册仍是占位实现。
#167 的回归测试覆盖四次有依赖关系的编辑的全部 24 种交付顺序。
每种顺序都在五个位置分别恢复快照，再应用剩余编辑。
全部 120 次恢复都必须得到与参照副本相同的文本，且没有待处理更新。
运行 `cargo test --locked -p nexis-doc --lib cross_client_dependencies_integrate_after_reordering` 可复查结果。
RD-014 的服务授权、持久版本和协作流程仍待验收。

人工 DRI 与验收审阅者的实际指派尚未记录；责任列仅表示建议角色。
维护者在工作包进入 Ready 前，指定一位以公开身份标识的直接责任人（DRI）和适当的审阅者。
这些编号是本地规划 ID，不是已有 GitHub issue 编号。每个工作包拆成独立可审阅的小 PR，
并由相应工作项关联。

| ID | 里程碑 | 主要责任角色 | 依赖 | 必须提供的退出证据 |
| --- | --- | --- | --- | --- |
| RD-001 | M1 | 协议 / 网关 | 无 | 认证、房间成员资格、HTTP/WS 错误及载荷契约、支持模式矩阵 |
| RD-002 | M1 | 客户端 / SDK | RD-001 | Web、移动端、TypeScript 和 Python 验证同一房间/消息流程 |
| RD-003 | M1 | 网关 | RD-001 | 消息 ID、重放窗口、顺序、重试/幂等和重连失败测试 |
| RD-004 | M1 | 测试基础设施 | RD-002、RD-003 | 从全新 checkout 运行真实网关 CI，记录可执行测试目标及契约样例 |
| RD-005 | M2 | AI / 安全 | RD-004 | 上下文选择和权限撤销测试，拒绝跨房间/租户读取 |
| RD-006 | M2 | AI / 客户端 | RD-005 | 身份明确的 Agent 执行，展示进度、流式输出、来源、取消及终态 |
| RD-007 | M2 | 工具 / 安全 | RD-005、RD-006 | 一个只读 MCP 工具、允许列表、执行时授权及失败场景 |
| RD-008 | M2 | AI 评测 | RD-006、RD-007 | 版本化评测集、提供商冒烟证据、执行硬预算和用量报告 |
| RD-009 | M3 | 存储 | RD-004、RD-006 | 版本化持久化 schema，已确认状态的崩溃/重启测试 |
| RD-010 | M3 | 安全 / 存储 | RD-005、RD-009 | 启用的存储及索引中租户隔离和留存/导出/删除验证 |
| RD-011 | M3 | 平台 | RD-009、RD-010 | 备份/恢复、升级/迁移演练及实测恢复时间 |
| RD-012 | M3 | 可靠性 | RD-008、RD-010、RD-011 | 负载/持续运行报告、资源限制、SLI 仪表盘/告警、事件和恢复手册 |
| RD-020 | M3 | 发布工程 | RD-011、RD-012 | 发布容器/SDK 的全新安装检查、摘要/provenance 验证及发布门槛报告 |
| RD-013 | M4 | 协作 / AI | RD-008、RD-012 | 草稿及检索的来源引用和统一权限检查 |
| RD-014 | M4 | 文档 | RD-012 | 双成员 CRDT 收敛、冲突、未授权编辑和持久版本测试 |
| RD-015 | M4 | 任务 / 安全 | RD-013、RD-014 | 人类批准的任务/文档写入，以及拒绝、权限撤销和幂等证据 |
| RD-016 | M4 | 客户端 / 测试基础设施 | RD-013、RD-014、RD-015 | 房间到草稿、批准任务再到房间状态的完整场景及试用报告 |
| RD-017 | M5 | 扩展 | RD-008、RD-016 | 版本化 MCP/skills/插件契约、能力范围、凭据/失败隔离 |
| RD-018 | M5 | Agent 互操作 | RD-017 | A2A 版本决定及身份/发现/任务/取消/产物映射 |
| RD-019 | M5 | 互操作测试 | RD-018 | 一个外部实现通过支持的传输/认证/超时一致性场景 |

首轮产品验证的关键路径为 RD-001 → RD-002/RD-003 → RD-004 → RD-005
→ RD-006/RD-007 → RD-008。存储设计可以提前开展；扩大部署范围和 M4 仍需 M3 的验收证据。
依赖和实际能力明确后再记录范围及工作量估算；交付日期需要实际负责人和经过审阅的估算。

## 工作项生命周期

使用[路线图工作项模板](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/.github/ISSUE_TEMPLATE/roadmap_work_item.md)
记录 Planned（计划中）→ Ready（可开始）→ In progress（进行中）→ In review（审阅中）
→ Validated（已验证）→ Released（已发布）。Blocked（阻塞）状态记录依赖或失败门槛及下一步。
Validated 表示指定提交已通过约定验收；Released 还需要发布产物验证及适用的启用检查。

进入 Ready 前记录：

- 用户/运维结果、范围、非目标、依赖 ID、DRI、审阅者和受影响的 DDD/FSD 边界。
- 契约示例，以及相关身份、schema/协议变更、数据流、权限、兼容性和迁移的设计决定。
- 可复现验证计划，包含正常、拒绝、失败及恢复场景；写明配置、目标、测量窗口和预期结果。
- 对运行中服务或持久状态有影响的变更，记录资源/token/费用预算、运维风险和回滚或禁用策略。

进入 Validated 前记录：

- 已审阅 PR 和提交、通过的适用必需检查、可独立复现的行为证据。
  按变更影响确定验证范围：文档检查构建/链接，行为变更需要适当回归测试。
- 更新后的契约、客户端/SDK 示例、changelog 和迁移说明。
- 与受影响运行/数据路径匹配的运维信号、失败处理和演练证据。
- 实测门槛值和未解决风险。调整目标需记录版本化理由并重新评估，保留之前的失败证据。

## 已合并改动与托管检查

[合并记录](/verification/roadmap-checks.csv)覆盖 #227 至 #231、#233 至 #241 共 14 项改动。
每个 PR 的末次提交与压缩合并提交的 Git 文件树一致。合并时报告的 355 项 PR 检查全部通过。
#229 首次运行 Rust 测试时，网关无法绑定端口。相同提交复跑通过。
[PR #230](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/230) 取消了这些测试中的端口交接。

CSV 还列出了 14 个合并提交上由推送触发的 61 次 GitHub Actions 运行 ID。这些工作流均成功。
基准字段空白表示改动路径没有触发该工作流。
五次[基准测量](../performance/benchmark-report.md)都保留了结果，可选的历史存储步骤均失败。
这些检查无法证明已获人工批准或通过生产验收。

`7dac2f9578` 的[主线 CI](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52270720638) 通过 24 组 M1、158 项合成 M2 和 15 项 M3 恢复场景。
我们核对了四个归档的摘要及各报告中的源码提交。
房间和助手数据从空库恢复分别耗时 8.356 秒和 3.013 秒。定时备份检查仍为 `NOT_RUN`。

以下 6 个主线版本分别通过了 24 组 M1 测试、158 项合成 M2 测试和 15 项 M3 恢复场景。
我们核对了 [24 份归档的摘要及报告中的源码提交](/verification/gateway-contracts.csv)。
两项演练都从 PostgreSQL 16.16 空库开始恢复。定时备份检查仍为 `NOT_RUN`。

| PR | 主线 CI | 房间恢复至客户端验证完成 | 助手恢复至验证完成 |
| --- | --- | ---: | ---: |
| #247 | [`7a02bde`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52503775225) | 7.928 秒 | 2.305 秒 |
| #249 | [`4d28685`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52543079916) | 8.442 秒 | 2.439 秒 |
| #252 | [`aa9592a`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52727546937) | 8.744 秒 | 2.996 秒 |
| #251 | [`ab571a7`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52742414042) | 9.116 秒 | 1.788 秒 |
| #254 | [`e26879f`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52777057002) | 8.423 秒 | 2.443 秒 |
| #255 | [`a690acd`](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52791236718) | 9.27 秒 | 2.57 秒 |

从 #254 开始，房间恢复计时包含在 HTTP 和 WebSocket 重试后再次读取历史记录的时间。各版本仅跑一次，无法据此判断恢复速度的变化。

## 网关改动与行覆盖率

[逐行数据](/verification/gateway-line-hits.csv)覆盖 `crates/nexis-gateway/src` 下选定改动的新增行和替换行。
默认配置的 CI 作业运行 `cargo llvm-cov --workspace --lcov --output-path lcov.info`。
`feb92f6` 的工作区行覆盖率为 85.85%（13,375/15,580），CI 下限为 60%。

| 版本 | 配置 | 变更行 | 有计数器 | 命中 |
| --- | --- | ---: | ---: | ---: |
| [31d9033](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52178188043) | `default` | 21 | 8 | 8 |
| [232c93a](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52183724944) | `default` | 10 | 0 | 0 |
| `63fa273` | `sqlx` | 10 | 0 | 0 |
| [aea0859](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52186722560) | `default` | 116 | 111 | 111 |
| [feb92f6](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612267) | `default` | 38 | 35 | 35 |
| [120e41f](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52472166921) | `default` | 21 | 11 | 11 |
| [7a02bde](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52503774982) | `default` | 102 | 31 | 31 |
| [f111db1](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/247) | `sqlx-scrape` | 102 | 64 | 60 |
| `f111db1` | `sqlx-api` | 102 | 64 | 35 |

用 `git diff -U0` 比较每次合并和它的第一个父提交。
排除 `tests.rs` 文件和文件末尾的 `#[cfg(test)] mod tests` 测试模块。
按路径和新增行号匹配 LCOV 报告中的 `DA` 记录。CSV 中的 `hits` 留空表示没有计数器。零表示测试未执行该行。

本地 `sqlx` 测试与 `232c93a` 的源码树相同，启用了 `persistence-sqlx`。
两种配置都没有为十行 SQL 改动单独分配计数器。
[七种查询改动](../performance/postgres-room-pages.md)分别使相同的性质测试失败。
持久化路径的变更行覆盖率是否达到 80% 仍无法验证。

在 `7a02bde` 上，工作区默认配置命中 15,604 行中的 13,408 行（85.93%）。
该配置没有为 `rooms/postgres.rs` 分配计数器。
本地两次运行均使用文件树相同的 `f111db1` 并启用 `persistence-sqlx`。
我们用 Rust 1.99.0 为网关插桩，用 LLVM 23.1.1 分别导出两份覆盖率报告。

- `sqlx-scrape` 连接实际的 PostgreSQL 16.16 实例，命中 `rooms/postgres.rs` 中全部 32 个有计数器的新增行。
- `sqlx-api` 使用两个内存路由实例执行 `api_integration`，覆盖进程级指标导出和默认计数逻辑。

两份报告为相同的 64 行分配了计数器。其中 31 行两次均命中，合计命中全部 64 行。
其余 38 行没有计数器。命中某一行无法证明测试检查了所有结果。

## 历史修复的验证范围

截至 `5ffd1ca`，公开历史共有 30 个提交。5 个提交标题和 squash 提交正文中的 25 条记录使用了 Conventional Commit 的 `fix` 类型。
同一修复可以重复出现。例如，PR #150 的标题提到数据恢复，正文另列了 9 项修复。

| 变更 | 行为或范围 | 可执行证据 |
| --- | --- | --- |
| #49、#155 | 成员标识保留每一段，JSON 和文本解析接受同一语法。 | 协议性质测试 `identifiers_preserve_all_segments`、`json_and_text_recognize_the_member_id_grammar` |
| #55 | 网关 JWT 与路由兼容性、Gemini HTTPS 与解析后的 URL、CLI lint。 | 网关测试套件、CodeQL 工作流、严格 Clippy |
| `d41773f`、#63、#108、#111、#119、#150 | 依赖、编译器、锁文件、Expo 与网关镜像维护。 | 锁定构建、Expo 兼容性检查、受影响依赖或镜像的审计 |
| #110、`105e294` | 每轮恢复只读取和验证一次已保存的凭据。暂时离线后，重试成功即可恢复原会话。 | 移动端会话测试用模拟认证检查 39 个生成的调用序列。 |
| #110、`105e294` | 网关正常关停时，每个已接纳的 HTTP 请求都能收到完整响应。 | `shutdown_delivers_all_accepted_http_responses` 覆盖 1 至 4 个已接纳的本机请求的全部 33 种放行顺序。每种顺序都按请求 ID 核对完整响应。 |
| #150 | SDK 观察保留事件顺序和游标，控制轮询节拍，并在观察时限内遵守 `Retry-After`。 | `scripts/m2_smoke.sh` 运行 Python 生成场景和 40 个 TypeScript 模拟时钟场景。TypeScript 测试也保留固定时序及取消用例。 |
| #112、#150 | 网关事件和工具限额，以及协作领域的限流策略。 | `event_budget_reserves_the_final_cursor` 检查终止游标、字节限额和终止状态。生成的助手运行分别检查启用和省略 `room_history` 时的工具调用计数。协作领域测试检查限流阈值和键标识。固定 HTTP 测试直接调用该策略。 |
| #150 | 提供商冒烟回执保留终止状态、失败分类、用量、延迟和清理结果。 | `scripts/m2_smoke.sh` 用合成 HTTP 响应检查生成场景的回执。真实提供商冒烟需显式启用，用于检查已配置的模型。 |
| #150 | PostgreSQL 写锁和恢复 SQL。冒烟回执合并所有者与受邀者，每个房间和成员的组合只计一次。 | 固定存储测试、成员资格撤销性质测试和 M3 恢复演练。`scripts/m3_smoke.sh` 在 PostgreSQL 临时表中生成数据，并与集合模型对比计数。 |
| #150 | 重放新旧 Qdrant 记录时保留向量的有限分量。 | 向量性质测试 `legacy_and_current_dense_vectors_preserve_finite_components` |
| #150 | 每条已提交请求日志只计入日用量一次。事务失败时，两张表均保持原状。 | SQLite 性质测试 `request_log_and_daily_usage_commit_together` |
| #154、#156 | 已到期的重试键构成接收顺序的前缀。发现服务先统计全部匹配项，再返回分页结果。 | Rust 扫描参考模型性质测试、重试过期和分页的 Z3 模型 |
| #157 | 流在第一个终止结果处结束。成功的一批嵌入结果对每个输入位置只写一次。 | Rust 流和嵌入性质测试、适配器测试、两个 Z3 模型 |
| #157 | Gemini 适配器类型隔离、无文本终止和提供商连接隔离。 | 两个公开 Gemini 适配器均覆盖生成的文本前缀与三种无文本终止形式。公开类型区分和连接隔离使用固定契约测试。 |
| #166 | 一次扫描和移除与逐条移除选择相同的前缀，并保留最后一条旧消息。 | Rust 有限枚举和 `context_window_eviction.smt2` 模型，包含两条消息合计超出窗口的反例。 |
| #169 | 房间处理器可用率统计成功和不可用的处理结果。计入流量为零时不产生比率。 | Promtool 2.48.0 运行 64 个生成的计数器场景和五项原固定用例。 |
| #171 | 注册表查询返回所请求的确切版本或确认该版本不存在。无效响应和暂时故障会中止查询。 | SDK 发布测试检查 52 个生成的版本映射和 17 个无效或失败的响应。 |
| #196 | 每个采样请求导出一个带有对应关联 ID 的 HTTP 根跨度，导出内容不含查询参数值。 | 网关处理 SIGTERM 后，本地采集器核对三个请求的追踪记录。 |
| #167 | 四次有依赖的编辑在不同交付顺序下都能恢复。 | `cross_client_dependencies_integrate_after_reordering` 检查 24 种顺序和 120 次恢复。 |
| #170、#186 | 提及匹配保留提示词，重复任务 ID 分别计数。 | `matches_mention_case_and_order_without_matching_prefixes`、`repeated_task_ids_count_each_accepted_task` 和 `dropping_queue_drains_accepted_work_and_releases_service` |
| #171、#189 | 就绪检查使用构建摘要，发布说明复用发布回执，共用数据库的测试串行运行。 | `scripts/test_workflow_contracts.py` 检查工作流的直接命令。旧工作流上的三项检查均失败。 |
| #197、#200 | 测试数据兼容自定义 JWT 声明。未支持的租户模式拒绝房间操作。 | CI 用自定义声明重跑四组网关测试。[网关基准](../performance/benchmark-report.md#网关负载测试)也检查这些声明。`multi_tenant_core_rest_rejects_room_operations` 和 `multi_tenant_core_websocket_rejects_upgrade` 检查拒绝行为。 |
| #203、#205 | 旧房间访问的结果不能覆盖当前消息。重试快照会跳过已确认的消息。 | `testMessageHistory`、Web 队列调度用例和 `Clients.lean` |
| #208、#210 | 取消等待锁的操作后，房间和连接容量保持不变。 | `cancelled_deletion_preserves_the_complete_room` 和 `canceling_lock_wait_preserves_membership_and_slots` |
| #211、#212、#213 | 提供方重试有上限，Unicode 补全保留前缀，切换房间需要匹配的响应。 | `http_provider_honors_retry_budget`、`completion_replaces_only_the_prefix_after_unicode_whitespace` 和 `cli_join_order_checks` |
| #216、#217 | 等待摘要时保留原会话，并发选择和注册提供方都能结束。 | `cancelling_a_pending_summary_preserves_existing_messages` 和 `queued_selection_registration_and_lookup_all_complete` |
| #161、#214、#227、#228 | 不同写入不能共用消息 ID。第一次有效确认取得该 ID，预热阶段也遵守此规则。 | `test_only_first_valid_ack_can_claim_an_id` 与 `Nexus.Qp1Ack.from_empty` |
| #110、#197、#229 | 网关基准命令成功时，九项用例必须各输出一个耗时。 | [网关基准结果](../performance/benchmark-report.md) |
| #196、#214、#230 | 网关成功绑定后才报告监听地址。在 Unix 上，报告地址前必须先注册退出信号处理程序。 | `an_occupied_address_fails_before_reporting_a_listener` 与 `shutdown_signals_work_as_soon_as_the_gateway_announces_its_address` |
| #231 | 先判断可见性，再分页。每条显式邀请恰好计数一次。 | `paginates_visible_rooms_with_explicit_invitation_counts` 与 `pageBeforeVisibilityCounterexample` |
| #188、#233 | 无状态的加入和离开预览保留路径 ID 和现有响应格式。 | `collaboration_round_trips_path_ids` |
| #234 | HTTP 令牌按整秒补充。满桶补充后不能超过容量。 | `refill_and_retry_match_whole_seconds` 和 [HTTP 边界](#http-请求限流) |
| #235 | 重叠请求分别使用不同客户端。历史读取延迟包括 JSON 解码。 | `test_overlapping_requests_use_distinct_clients_and_return_them` 与 `test_history_deadline_includes_json_decoding` |
| #237 | 浏览器测试在指定窄屏宽度下可操作房间控件并查看成员详情。 | [浏览器回归](../../en/guides/testing.md#web-browser-paths) |
| #238 | 控件进入视口后，还需检查键盘焦点和轮廓。 | [Tab 和 Shift+Tab](../../en/guides/testing.md#web-browser-paths) |
| #239 | 保留消息的顺序和可选房间链接。过期请求成功或失败都不改写当前结果。 | [客户端核对](#搜索响应)和 [Lean 比对](#lean-证明) |
| [#240](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/240) | 语言菜单和架构决策索引必须指向构建产物中的文件。 | [导航回归检查](../../en/guides/testing.md#documentation-commands) |
| [#241](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/241) | 有效回执的校验即使超时，消息 ID 仍归原写入，后续历史仍须包含该消息。 | `test_write_ack_owns_id_even_after_deadline` |
| [#243](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/243) | 如果在清理响应时取消请求，QP-1 会更换客户端。回环测试中，随后两次历史读取均成功。 | `test_cancelled_response_close_does_not_block_later_requests` 和[取消请求测试](../performance/cancelled-clients.md) |
| [#245](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/245) | 同一进程内的路由器共用 WebSocket 处理器计数。活跃数包含等待认证的处理器。即使认证失败，启动次数也计入总数。 | `websocket_metrics_follow_upgraded_handlers_across_apps` |
| [#246](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/246) | 日志写入任务退出后，测试要求请求日志表和每日用量表各有且仅有一行。测试还核对费用，并检查两行记录的 UTC 日期是否一致。 | `test_logger_persists_entry` |
| [#247](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/247) | 每次采集指标时，各路由器统计各自存储的房间数。PostgreSQL 不可用时，网关省略 `nexis_rooms_active`，保留 `nexis_build_info`。 | `room_api_counts_each_completion_once` 和 `verify_room_metric` |
| [#248](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/248) | OpenAI 适配器使用首个候选项。Anthropic 适配器只按顺序拼接文本块。两项测试均使用模拟 HTTP 响应。 | `default_openai_provider_sends_bearer_and_decodes_completion` 和 `generate_calls_anthropic_api` |
| [#249](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/249) | 脚本按网关基准用例分别计算五次参考运行的耗时中位数。仅当本次耗时超过该中位数的 120% 时，脚本才提示复核。 | `test_gateway_comparison_marks_only_results_above_120_percent_for_review` 和[基准报告](../performance/benchmark-report.md) |

在 `e26879f` 上启用 `multi-tenant` 后，19 个本地测试仍预期单租户行为，因此失败。默认配置下，这 19 个测试全部通过。
[PR #256](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/256) 将这些测试保留在默认模式下，并在拒绝测试中加入全为空格的房间名。
默认模式仍通过 179 项，忽略 4 项。
[`85b1194` 的可选模式运行](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52798754870)通过 196 项，忽略 2 项。每个测试所属的目标、名称和结果均与本地一致。

两组测试共有 161 项重合，合计保留了全部 220 个不同的网关测试。
运行 `cargo test --locked -p nexis-gateway --features multi-tenant --tests` 可复现可选模式的检查。
同一个全为空格的房间名在默认模式下返回 400，启用该特性后返回 503。
这验证了针对该输入的检查顺序。M1 房间仍仅支持单租户模式。

在 #246 的本地对照测试中，另一个 SQLite 写入连接持锁 2.5 秒。
旧测试在两秒后查到零条日志，锁释放后查到一条。
相同延迟下，新测试通过。缺行、重复行和写入被拒的对照用例均按预期失败。
日志进入队列后，仍无法保证 SQLite 会提交该记录。
#245 的托管 CI 中有一次测试失败，原因仍不明。

针对 #228，本地对照覆盖三个序号的全部六种顺序，每次写入从三个候选 ID 中选一个。
162 种调度共得到 486 次观测。第 2 版客户端与模型有 180 次不一致，第 3 版全部一致。
对照使用合成 HTTP 传输和格式有效的响应。有限样本不能证明所有输入上的等价性。

#169 场景覆盖全部七类计入统计的房间操作、忽略的流量和 5% 告警阈值附近的比率。
在临时规则副本中移除正分母条件后，两项固定用例和 15 项生成用例均在零流量时产生 NaN。
网关测试在每次操作成功或返回 HTTP 503 后核对全部七类计数器。
测试在首次查询前关闭延迟连接的 PostgreSQL 连接池，无需运行数据库即可覆盖处理器的错误路径。
运行 `cargo test --locked -p nexis-gateway --features persistence-sqlx --test api_integration`。
在 Unix 上运行 `cargo test --locked -p nexis-gateway --features otel --test otel_integration`，验证 #196 的进程退出行为。

旧测试提前释放预留端口，其他监听进程可能在网关启动前占用该端口。网关也会在绑定前就输出请求的地址。
进程测试现在使用端口零，从子进程日志读取系统实际分配的地址。
运行 `cargo test --locked -p nexis-gateway --test startup_configuration`，检查探针和端口占用场景。
绑定失败时，日志中不得出现正在监听的消息。绑定成功后仍需单独检查就绪状态。
在 Unix 上，Axum 可能先处理请求，再首次轮询关闭任务。
网关现在会在绑定前注册 `SIGTERM` 和 `SIGINT`。
测试在网关报告监听地址后立即发送信号，确认每个进程都能正常关闭。

#171 场景使用合成响应，在一至八个其他版本之间检查所请求版本的每个插入位置。
在临时副本中，目标版本缺失时返回首个版本会导致查询性质测试失败。
注册表场景无需连接真实 npm 服务。

回执测试针对一个已验证的合成 SDK 版本生成 12 种排列。
目标版本在审计列表中有三个可选位置，另两个条目属于其他包或版本。
目标包在主体列表中有两个可选位置，目标源码地址在依赖列表中也有两个可选位置。
每种排列都必须返回原始包标识、完整性值、仓库、工作流和源提交。

运行 `pnpm --filter @wisdoverse/nexus-mobile exec vitest run src/entities/session/__tests__/sessionStore.test.ts` 可检查移动端会话恢复。
运行 `cargo test --locked -p nexis-gateway --bin nexis-gateway shutdown_delivers_all_accepted_http_responses` 可检查网关关停。
关停性质测试覆盖本机 HTTP 请求接纳并发出关停信号后的放行顺序。WebSocket 排空和进程信号需要单独验证。

成员资格撤销性质测试在一个隔离的 PostgreSQL 模式中运行 20 个场景。每个场景使用独立的房间和成员。
测试穷举三次写入在删除前、与删除并发及删除后的分组。每种分组分别覆盖无重试键和各次写入使用不同重试键的情况。
测试按成功写入核对删除计数和匿名化后的历史消息 ID。测试也检查拒绝写入及删除后导出为空。
各并发场景中的事务顺序由 PostgreSQL 决定。
将 `NEXIS_TEST_DATABASE_URL` 设为测试数据库的连接地址。
运行 `cargo test --locked -p nexis-gateway --features persistence-sqlx --lib membership_revocation_and_network_writes_have_a_serial_outcome -- --ignored`。

Python 生成场景使用受控时钟和独立的源事件日志。
回退到 `152ee38` 的父提交中的观察方法时，过早轮询和未处理的 429 响应均导致失败。
#55 的提交标题还记录了网关套件修复。无 `fix` 标记的修复仍需逐项核对。
配置和依赖变更需要执行适用的构建、兼容性和审计门槛。
性质测试和模型命令见[测试指南](../../en/guides/testing.md)。

历史备份 `1e20b2d` 包含 176 个提交，与 `5ffd1ca` 可追溯的 30 个主线提交没有共同祖先。
关键词在备份中匹配了 46 个候选标题，另有 13 个候选仅在正文中匹配。一次提交可能包含多项修复，也可能重复描述先前修复。
缺少这些关键词的修复仍需逐项核对。

[基线清单](history-replay.md)包含 300 个不同提交。
通过公开引用可复核 30 个主线提交以及 24 个已合并 PR 的 94 个分支提交，本地归档另含 176 个提交。
#50 和 #121 合并前，主线各前进了一个提交。以实际合并时的父提交为基础重放，各次合并都得到对应的主线文件树。

后续盘点逐一核对了其余 117 个提交的 `git show --numstat` 和过滤生成文件后的补丁。
其中 69 个归为新功能，35 个归为工具或格式调整，13 个归为混合变更或无法确认。
盘点未识别出新增的普通功能修复。大型混合补丁难以归因到单项修复，未保留在备份中的外部历史也超出盘点范围。

旧版聊天提及（`98d2d4c`）与索引重试（`f3765e2`）的评审记录了生成的提及用例和受控重试结果。[PR #170](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/170)
`ce2c65a` 在上下文管理器中重命名了截断指标使用的计数变量。前缀移除算法早于该提交。

当工作协程等待将重试任务放到已接收任务之后时，容量为 1 的后台索引队列可能停滞。
队列也曾将同一任务 ID 的两次提交计为一项待处理任务。

在计数器未溢出的前提下，`已接收 = 待处理 + 已完成 + 已失败`。
每次入队增加一项已接收任务和一项待处理任务。重试不改变这两个计数。
每个终止结果将一项待处理任务计为已完成或已失败。

[队列计数模型](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/index_queue_accounting.smt2)使用无界计数器检查这些串行更新，并给出旧版 ID 集合的反例。

只要工作协程持续运行且每次索引尝试均返回，每项已接收任务最终都会完成或失败。
尝试次数上限约束队列已满时的原地重试次数。
运行 `cargo test --locked -p nexis-gateway --lib indexing::queue::tests` 可检查这些场景和生产者退出后的重试顺序。

[后续提交清单](/verification/retained-history.csv)逐项列出分支提交及对应测试、模型或相关检查。
截至 `7dac2f9578`，在原盘点范围上新增 66 个主线提交和 143 个分支提交，去重后共 508 个。
`dad72af` 同时出现在 #188 的分支历史中，只计一次。各分支最终文件树均与对应的主线文件树一致。

清单将配置和依赖检查与性质测试分开。文件树相同只能说明最终内容一致，不能说明测试覆盖了每条中间变更。
例如，#197 在自定义声明下重跑网关测试，未单独证明测试数据与进程环境完全隔离。

### 提供商流的终止行为（#157）

每条流只能以一次错误或一个 `Done` 结束。
回放 [#157](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/157) 时，模拟服务器先发送 `null`，随后发送有效的终止事件。
在 `a165ebc` 上，六个适配器都在解码错误之后又返回了 `Done`。
在 `5ffd1ca` 上，六个适配器都在错误后停止输出。

[#252](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/252) 新增的生成式测试在 `319daff` 和 `aa9592a` 上均通过。
`nexis-ai` 和 `nexis-mcp` 各有 OpenAI、Anthropic 和 Gemini 三种适配器。
六个适配器各通过模拟服务器接收 65 个抽象事件序列，每轮共调用 390 次。
这些序列包括空序列和恰好含三个事件的全部 64 种序列。
每个事件可以是 Unicode 文本增量、保活注释、成功标记或提供商错误。

测试检查文本顺序，并要求流恰好返回一个终止结果。
流在首次遇到成功标记或错误时停止输出。
如果流结束时两者都未出现，适配器必须报告传输错误。

`tests/models/provider_stream_terminal.smt2` 逐步检查解码后的事件，禁止流在终止后继续输出。
模型中的反例在错误后追加了 `Done`。
模型不覆盖帧解码和网络行为。

旧版本缺少这项测试。在旧版本上直接按名称筛选会运行零项测试。
请在完整克隆的根目录执行以下 Bash 命令。
命令将 `aa9592a` 的同一份测试文件写入两份导出的源码，其他文件保持原样。
命令检查两个构建是否都通过了指定测试。第一行输出给出保留这两个构建的临时目录。

```bash
(
set -euo pipefail
tmp=$(mktemp -d)
echo "$tmp"
old=319daff661f27f504aae1af33064597a86dc64b3
new=aa9592ad985694e16f745b688cd2ce21c95262df
test_file=crates/nexis-mcp/tests/stream_contract.rs
case_name=streams_preserve_text_until_the_first_terminal_event
for rev in "$old" "$new"; do
  tree="$tmp/$rev"
  mkdir "$tree"
  git archive "$rev" | tar -x -C "$tree"
  git show "$new:$test_file" > "$tree/$test_file"
  cargo test --locked --manifest-path "$tree/Cargo.toml" --target-dir "$tree/target" \
    -p nexis-mcp --test stream_contract "$case_name" -- --exact | tee "$tree/test.log"
  grep -Fxq "test $case_name ... ok" "$tree/test.log"
done
)
```

在 Linux 的完整克隆中执行[历史回放命令](../../en/guides/roadmap-execution.md#provider-stream-termination)。
命令从固定版本读取适配器的构造函数，每次调用最多读取两个结果。
两个版本的构建产物保留在首行输出的临时目录中。
预期输出先出现 `violations 6 of 6`，随后出现 `violations 0 of 6`。

### PostgreSQL 存储测试

[PR #251](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/251) 仅修改了两个测试模块，净减少 63 行。网关实现和迁移脚本均未改变。
12 个场景共用数据库结构初始化步骤。迁移场景仍从空结构开始。
改动前后的 13 个测试名称、183 处字符串字面量和 89 条断言均一致。

在 `aa9592a` 和 `882b003` 上各运行两次，四次本地运行都使用全新的 PostgreSQL 16.16 数据库，全部通过了 13 个场景。

复现第二个版本时可以使用主线提交 `ab571a7`。它与 `882b003` 的 Git 文件树相同。
每次运行前，将 `NEXIS_TEST_DATABASE_URL` 设为全新测试数据库的连接地址。
本地命令为 `cargo test --locked -p nexis-gateway --features persistence-sqlx --lib db::tests:: -- --ignored --test-threads=1`。
另一次[托管运行 52742414042](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52742414042) 在 `ab571a7` 上通过了相同的 13 个场景和一项 PostgreSQL API 测试。

### M3 重试后的房间消息历史

[PR #254](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/254) 将消息历史比对移入 `Fixture.verify_retries`。
崩溃恢复演练保留了原有检查。备份恢复演练现在也会在两个 WebSocket 连接关闭后再次读取目标房间的消息历史。
即使重试确认与原记录一致，且两个连接在 0.5 秒内都没有收到事件，也无法证明消息历史未变。

有限模型以三条合成消息为基准，用预设的 HTTP 和 WebSocket 响应运行该方法。
44 种不同的历史包括 6 种排列（含原序列）、3 种删除、13 种插入、12 种字段修改、4 种回复关系修改和 6 种用已有消息替换另一条消息的情况。
在 `152ee38`、`221c114`、`a192f3a`、`7a02bde`、`aa9592a` 和 `ab571a7` 上，该方法均未读取历史，接受了全部 44 种情况。
在 `11c9510` 上，该方法只接受原序列，拒绝了全部 43 种改动。
七个版本都拒绝了 5 种协议异常，涵盖 HTTP 响应错误、WebSocket 确认错误、未返回冲突以及任一连接收到额外事件。

两次 Docker Compose 对照演练都让客户端在两个连接关闭后额外写入一条消息。
对照脚本确认，恢复后的目标房间保留了原来的 1,000 条消息，末尾新增一条 ID 不同的消息。
在 `ab571a7` 上，八个场景全部通过。在 `11c9510` 上，演练在 `m3_gateway.py:413` 比对历史时失败，尚未记录恢复耗时。
额外消息来自对照客户端。该结果不能证明网关重复写入了消息。

在没有并发写入的前提下，两次 HTTP 读取结果的长度、顺序及字段值都必须与保存的序列一致。
比对无法发现之后的变化或 HTTP 接口未呈现的变化。

在 `11c9510` 上，常规命令 `bash scripts/m3_smoke.sh` 在 PostgreSQL 16.16 上通过了全部八个场景。
这次单租户演练使用合成数据，关闭了助手。
从模拟存储丢失到客户端验证完成，恢复 11 个房间和 10,001 条消息共耗时 13.778 秒。
快照未包含之后确认的一条探测消息。定时备份 RPO 为 `NOT_RUN`。生产环境的恢复能力仍未验证。

按[恢复演练指南](../../en/guides/durable-rooms.md#reproduce-the-recovery-drill)准备冒烟测试环境。
运行 `NEXIS_SMOKE_PYTHON=.venv/bin/python bash scripts/m3_smoke.sh` 执行常规演练。

#### 重放 M3 重试检查

运行前先检查[两份重放脚本及结果](/verification/retry-readback.json)中的 `scripts.model.text` 和 `scripts.controlled.text`。
两份脚本共 290 行 Python，单独记录，不计入[源码统计](../performance/source-size.md)。摘要可核对内容是否一致，无法验证提供者身份。

使用完整的 Git 仓库，在仓库根目录打开新的 Bash 会话。
按[恢复演练指南](../../en/guides/durable-rooms.md#reproduce-the-recovery-drill)的前两条命令准备 `.venv`。
第一段命令创建独立副本，在七个版本上运行模拟检查。重放 PR 版本时，先核对 Git 文件树，再用合并提交执行相同的检查。

```bash
set -euo pipefail
test "$(git rev-parse --is-shallow-repository)" = false
test -x .venv/bin/python
work=$(mktemp -d)
echo "$work"
git clone --quiet --no-hardlinks --no-checkout . "$work/repo"
cat > "$work/replay.py" <<'PY'
import hashlib, json, os, re, subprocess, sys, tempfile
from pathlib import Path

kind = sys.argv[1]
work = Path(__file__).parent
repo = work / "repo"
data = json.loads(Path("docs/public/verification/retry-readback.json").read_bytes())
candidate = data["candidate"]
script = data["scripts"][kind]
source = script["text"].encode()
assert hashlib.sha256(source).hexdigest() == script["sha256"]
driver = work / "driver.py"
driver.write_bytes(source)
env = dict(os.environ, PYTHONPATH=f"{repo}/tests/smoke:{repo}/sdk/python")
assert len(data[kind]) == {"model": 7, "controlled": 2}[kind]
for row in data[kind]:
    rev = row["revision"]
    merged = rev == candidate["revision"]
    if merged:
        rev = candidate["squash"]
    assert re.fullmatch("[a-f0-9]{40}", rev)
    subprocess.run(["git", "switch", "--quiet", "--detach", rev], cwd=repo, check=True)
    if merged:
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=repo)
        assert tree.decode().strip() == candidate["tree"]
    fixture = (repo / "tests/smoke/m3_gateway.py").read_bytes()
    assert hashlib.sha256(fixture).hexdigest() == row["fixture_sha256"]
    expected = row["result"]
    command = [sys.executable, "-B", driver]
    if kind == "model":
        command.append(expected["mode"])
    else:
        out = Path(tempfile.mkdtemp(dir=work))
        command.extend([out, rev, expected["case"]])
        expected = dict(expected, revision=rev)
    result = subprocess.check_output(command, cwd=repo, env=env)
    actual = json.loads(result.splitlines()[-1])
    assert actual == expected, rev
    print(rev[:10], actual, flush=True)
PY
env -u PYTHONOPTIMIZE .venv/bin/python -I -B "$work/replay.py" model
```

第二段命令可选，在同一会话中运行两次真实的 Docker Compose 演练。
它在恢复房间的重试协议检查之后、最后一次历史比对之前，额外写入一条合成消息。
确认两个示例子网均可用。必要时请换成其他空闲子网。
预期 `drill_passed` 从 `True` 变成 `False`。对照脚本仅在观察到预期结果时成功退出。
仓库副本和两份对照报告保留在 `$work` 中。

```bash
docker info >/dev/null
docker compose version
NEXIS_M3_EDGE_SUBNET=192.0.2.16/28 NEXIS_M3_STORAGE_SUBNET=192.0.2.32/28 \
  env -u PYTHONOPTIMIZE .venv/bin/python -I -B "$work/replay.py" controlled
```

### HTTP 请求限流

网关为 `/v1` 路由的每个客户端键维护一个令牌桶。
协作领域单独检查主体策略。原有集成测试对三次创建任务的请求均预期 HTTP 201。

提交 `82663c4` 先用速率除以时间窗口，再乘以经过的秒数。
每分钟 84 次请求时，浮点计算在 45 秒后只补充 62 个完整令牌，精确值为 63。
先加后截断还可能造成 32 位计数器溢出。

窗口 `w` 为正时，补充数为 `floor(经过秒数 × 速率 / w)`。
64 位时长与 32 位速率的乘积可以用 128 位整数表示。
先把和限制在 32 位最大值以内，再取桶容量上限，结果相同。
仅当补充数为正时才更新时间戳。每次成功请求消耗一个令牌。
更新期间，映射独占该键对应的条目。

考虑一个从未重置的桶。记初始令牌数为 `B`，从创建到每次采样经过的秒数最大值为 `t`。
成功请求数与剩余令牌数之和不超过 `B + floor(t × 速率 / w)`。
即使时钟回退，每次正补充对应的时间区间也互不重叠。逐段向下取整和容量截断只会减少总量或使其不变。

配置速率给出上界。补充后更新时间戳会丢弃不足一个令牌的部分。
例如桶初始为空，容量为 84，速率为每分钟 84 次。
第 1 至第 60 秒每秒请求两次，能通过 60 次。将这 120 次请求集中在第 60 秒，能通过 84 次。

运行 `cargo test --locked -p nexis-gateway --lib rate_limit`。
测试覆盖 6,100 个速率与时间组合、时钟回退及计数器上限。
路由测试为一个客户端分配一个初始令牌，并禁用补充。
第二次会话请求返回 HTTP 429，响应头和响应体中的等待时间一致。
健康检查仍返回 HTTP 200。该测试只覆盖单进程，代理行为未验证。

### 连接池容量

旧版两个连接管理器分别加锁保存连接和名额。容量为 1 时，在两次写入之间取消新增操作，
可留下 1 条连接记录、0 个活跃连接和 1 个空闲名额。取消移除操作还可能让已删除的连接继续占用名额。

现在每条记录持有一个名额。分片管理器在同一写锁内更新计数，中途没有异步等待。
移除和过期清理先减计数，再释放名额。旧版兼容管理器直接读取映射长度。

每个管理器的容量等于空闲、预留、活跃和待释放四类名额之和。
取消等待写锁的新增操作会归还预留名额。新增成功将预留转为活跃。移除把活跃转为待释放。重复移除不会改变计数。

[名额模型](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/connection_slots.smt2)检查任意非负容量下的初始化和每种转换。
模型假设 ID 不重复，将锁内的成员变更视为一步。证明范围不含锁调度、进程级指标和独立的 WebSocket 路由。
并发写入期间，扫描各分片可能读到不同时间点的值。

安装 Z3 后运行 `python3 scripts/check_smt_models.py`。运行 `cargo test --locked -p nexis-gateway --lib connection::` 检查实现。

### Lean 证明

按 `tests/lean/lean-toolchain` 安装指定版本。历史合并和搜索比对使用 Node.js 24。
在仓库根目录运行 `bash scripts/check_lean.sh`。
CI 的 **Lean Invariants** 作业在临时目录中重新编译各模块。编译器将警告视为错误。
运行脚本检查每个定理传递依赖的公理，只允许 `propext`、`Quot.sound` 和 `Classical.choice`。
输出计数包含编译器生成的辅助定理。

| 模块 | 证明或反例 |
| --- | --- |
| `Rooms` | 房间原子变更、首个匹配项索引、单调接收顺序下的过期前缀。时间戳相同的键可以分别删除。对已排序的可见房间先分页再统计邀请人数，结果不变。 |
| `Accounting` | 索引任务计数守恒、重试预算递减、连接名额和延迟发布的指标增量。 |
| `Context` | 批量淘汰与逐条移除保留相同后缀。饱和后直接减去前缀可能少算令牌。 |
| `Providers` | 发现查询返回匹配总数和有序分页，保留重复行。另检查嵌入批次位置的完整性和首个终止事件后的输出。 |
| `Clients` | 单次访问中同一队列项的重发和确认次数上界。索引合并保留扫描顺序和重复项。过期请求完成时保留当前状态。 |
| `Budgets` | 输出字节上限、512 个事件内的终止游标、重试次数和退避上界。 |
| `Cli` | 任意有限个无关帧之后，只有匹配的加入确认能设置新目标。 |
| `Meeting` | 分组存储与原平面存储在发布、订阅和离开操作后的可观察结果一致。 |
| `Observer` | SDK 交付时游标递增，有序新事件完整交付。乱序输入 `[2, 1]` 会漏掉事件 1。 |
| `Calendar` | 两个半开区间重叠当且仅当存在共同时间点。空区间和反向区间都没有共同时间点。Rust 测试覆盖跨闰秒的 256 种端点组合。 |
| `Time` | 协议范围内的有符号时长可往返编解码。合法的时钟分量可往返转换，包括第 60 秒。 |
| `Workflow` | 从新建状态到完成必须经过分配和启动。任意串行命令序列最多返回一次终态通知。Rust 测试覆盖全部 36 个状态对。 |
| `Context` | 固定容量的记忆窗口在任意次追加后保留最新条目。按 Unicode 标量宽度计算的字节边界准确保留所需前缀。 |
| `Registry` | 首次插入的值一直保留到删除，只有第一次删除会返回待清理的值。重复的向量 ID 可以同时出现在成功和失败列表中。 |

前五行覆盖 11 个 SMT 模型的性质和反例。[测试指南](../../en/guides/testing.md#lean-proofs)列出了对应实现测试。
脚本用 `Clients.indexedMerge` 预测 961 对历史的消息位置，再与 Web 和移动端共用的 TypeScript 函数比对。
每段历史有零至四条消息，ID 取 `a` 或 `β`。输入位置区分同 ID 的不同消息。

搜索检查比对 `Clients.complete` 和两端共用的 TypeScript 状态更新函数。
连续提交三次相同的查询，每个请求只在提交后完成一次。
15 种事件顺序和 8 种成败组合共形成 120 条轨迹，逐步核对 720 个状态。

每次提交都会清空旧结果，进入加载状态，并在当前客户端实例中创建新的 `Symbol`。
下次提交前，当前标识保持不变。旧请求的标识不同，成功或失败都不能写入结果、显示错误或结束加载。
`stale_completions_ignored` 将这一步推广到任意有限个旧响应。
若用查询文字作标识，重复查询就会混淆两个请求。
证明假设状态更新依次执行，不保证网络一定返回响应。

模型与程序的对应关系由人工审阅。Lean 未验证编译后的程序。
注册表模型假设键稳定、映射操作原子执行。只在初始化前检查名称会允许两次注册都成功。
插件管理器在插入时再次检查名称。初始化仍可能执行两次。Rust 测试核对清理调用，证明不覆盖取消或插件钩子的外部副作用。
日历模型保留时间戳顺序。时钟证明只覆盖分量运算。任务模型用布尔值表示空白输入，通知计数只覆盖返回的操作，实际投递需另行验证。
队列模型要求工作协程只结束待处理任务。指标模型要求增量精确且不混用绝对写入。
SDK 模型按整数毫秒计算 HTTP 429 等待时间。网络、存储和时钟仍需实测。

### 搜索响应

Web 和移动端向 `/v1/search` 提交 `query` 和 `limit`，默认上限为 20。
旧客户端把网关响应当作数组。即使接口成功返回零条结果，Web 页面调用 `map` 后也会丢失搜索表单。
两端现在先校验含 `query`、`results` 和 `total` 的对象，再按返回顺序显示消息正文。
客户端仍接受原有的消息、房间和成员数组。任一行格式错误时，整次查询失败。

在实际网关路由中注入本地合成 `SearchService` 后，Chromium 显示了[两条消息](/verification/search-messages.png)。
只有带 `room_id` 的消息链接到房间。让两条消息晚于新查询的空结果返回，页面仍显示空结果。
默认网关返回 HTTP 503 和 `SEARCH_UNAVAILABLE`，客户端[提示尚未配置服务](/verification/search-unavailable.png)。
另一次检查在 Node.js 24 中运行移动端 HTTP 客户端和搜索状态更新代码，连接同一组本地路由。
已配置的路由依次返回两条、零条和两条消息。默认路由三次都返回 HTTP 503。
检查未运行原生界面。
这项验证未启用真实搜索提供商。默认网关对 `GET /v1/members` 返回 HTTP 404。
成员列表的模拟数据不能证明目录接口可用。[两端测试命令](../../en/guides/testing.md#search-responses)

## 验收配置 QP-1

QP-1 面向首条支持的单节点评估路径。运行前固定提交、release 构建、feature flag、
持久化后端、数据集、客户端版本、命令和主机/存储/网络条件。
网关独享 **2 vCPU、4 GiB RAM**；若另用数据库，单独记录其资源。
其他硬件或多节点运行需要独立的目标和证据。

负载为 **10 个房间中的 100 个 WebSocket 客户端**、总计 **50 条消息/秒**、
**1 KiB 载荷**，通过认证后的 HTTP 消息写入发送，再加 **20 次 HTTP 房间/消息读取/秒**，
总计 **70 次 HTTP 请求/秒（50 次写入 / 20 次读取）**。
在说明的本地网络中测量客户端观察到的延迟，外部模型/工具延迟单独统计。
预热 5 分钟后测量 30 分钟，重复三次，每次都必须通过门槛。
公开样本数、错误、p50/p95/p99、RSS 峰值、CPU 和配置。
成功响应延迟与失败/超时请求一起报告，失败计入 QG-03；超出此负载时，以有界队列和明确背压安全拒绝。

房间来源查询基准记录了读取已完成助手运行的延迟和网关常驻内存，每个房间最多 100,000 条消息。[房间消息来源查询实测](../performance/benchmark-report.md#内存房间消息来源查询)

重试基准测量了单个授权发送者在最多 10,000 个有效键下的表现。QP-1 仍需完成上述多客户端负载验收。[房间重试实测](../performance/benchmark-report.md#内存房间消息重试)

| 门槛 | 拟定目标 | 必需证据 / 阶段 |
| --- | --- | --- |
| QG-01：契约正确性 | 必测正常/拒绝场景 100% 通过 | 真实网关客户端/SDK 报告；M1 起 |
| QG-02：传输延迟 | HTTP p95 ≤200 ms、p99 ≤500 ms；WS 发送到接收端 p95 ≤500 ms | QP-1 客户端采样，包含失败计数；M3 |
| QG-03：网关成功率 | ≥99.9% 的有效 HTTP 请求在 2 秒内返回预期成功响应 | QP-1 报告及下述 SLI 定义；M3 |
| QG-04：状态安全 | 进程崩溃/重启后已确认写入零丢失；同一重试键在声明窗口内零重复副作用 | 故障注入报告和持久确认契约；M3/M4 |
| QG-05：资源稳定性 | 网关 RSS 峰值 ≤2 GiB；预热后工作集有界的 24 小时持续运行中，末 6 小时 RSS 中位数 ≤首 6 小时中位数的 110% | QP-1 限额、声明的留存/工作集、内存序列和队列限制；M3 |
| QG-06：恢复 | 备份 RPO ≤24 小时，恢复 RTO ≤30 分钟 | 模拟存储丢失，恢复 10 个房间/10,000 条消息及启用的产物，直到客户端冒烟检查通过；M3/M4 |
| QG-07：授权 | 必测场景中跨房间/租户泄露、未授权工具调用及未批准副作用均为零 | 拒绝、权限撤销和对抗场景结果；M2 起 |

QG-04 适用于持久存储仍完好时，进程崩溃前已确认的写入。
QG-06 适用于存储丢失后，从定时备份恢复；记录备份的一致性边界及实际产物数量。
一次成功演练或持续运行测试不足以证明更长时间窗口的可用性。

### PostgreSQL 备份恢复点

在 Linux Compose 主机的独立卷上创建私有备份目录。
在 Compose 主机上使用 Bash、`flock` 和 GNU Coreutils。
为调度任务提供源部署的 Compose 环境变量。
传入正在运行的 Compose 项目名和归档路径。

```bash
bash scripts/m3_backup.sh nexis-eval /var/backups/nexis/rooms.dump
```

在运维账号的 crontab 中使用以下条目，每六小时执行一次备份。
将路径替换为源部署的绝对路径。

```text
0 */6 * * * COMPOSE_ENV_FILES=/etc/nexis/m3.env /opt/nexis/scripts/m3_backup.sh nexis-eval /var/backups/nexis/rooms.dump
```

命令先同步暂存归档，再原子重命名并同步目录。
命令返回成功表示两次同步均已完成。
发布前失败时，保留上次成功的归档。

发布后的目录同步失败会返回非零状态，此时新归档可能已可见。
发生此错误后检查目标目录。解决存储错误后重试备份。
断电持久性取决于目标文件系统和设备。

同一个目标目录一次只运行一个备份任务。
根据命令退出状态和归档的存续时间监控备份。

归档记录 PostgreSQL 在 `pg_dump` 期间取得的一致性快照。
快照之后提交的表写入只保留在源数据库中。
通过[房间恢复演练](../../en/guides/durable-rooms.md#reproduce-the-recovery-drill)验证独立空库中的已确认消息前缀。
恢复点目标（RPO）与恢复时间目标（RTO）是部署目标。
演练实测最后一条已恢复的探针消息确认至模拟存储丢失的时间。
演练另行实测模拟存储丢失至客户端验证通过的时间。
演练使用合成数据和短间隔。部署环境中的调度间隔与归档留存需要单独验收。

### 恢复后核对已确认擦除

将恢复环境与用户及外部提供商隔离。
擦除之前的归档可能恢复受影响的内容和当时的房间成员关系。
将可信确认记录保存在数据库备份的故障域之外。
记录已认证的擦除主体、确认时间和范围。
保护回执，并核对来源及其对该恢复点的覆盖情况。
通过部署环境已授权的恢复流程对适用的确认记录执行擦除。
开放访问前验证保留和擦除内容、访问权限、助手事件及重试键。
无法确认哪些擦除适用时，保持恢复环境隔离。

[助手恢复演练](../../en/guides/durable-rooms.md#reproduce-agent-recovery)使用独立保存的合成确认回执。
演练先验证旧快照中的预期可见数据，再使用合成主体重放两次。
首次重放清除派生运行并脱敏源消息。再次重放返回零影响项。
每次重放后检查保留状态、游标、重试键和提供商调用。
单独验收生产回执的完整性、覆盖范围及获授权的重放流程。

### 两个网关版本的 PostgreSQL 恢复演练

两项演练都在 PostgreSQL 16.16 上使用合成数据。
运行 `bash scripts/m3_smoke.sh` 检查 8 个房间场景。
运行 `bash scripts/m3_agent_smoke.sh` 检查 7 个助手场景。
[受测代码](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/63fa273a8f727c762c2bd6f1010258d0ea91ba7c)通过全部 15 个场景。

| 场景 | 观察结果 |
| --- | --- |
| 进程崩溃，存储完好 | 4.428 秒后恢复就绪。3 条已确认消息均保留，零重复。 |
| 数据库中断 | 房间列表、写入和导出返回 HTTP 503。存活探针返回 HTTP 200。 |
| 房间存储丢失 | 从空库恢复到客户端核验完成共用 49.805 秒，恢复了 11 个房间和 10,001 条消息。 |
| 助手数据恢复 | 空库在 14.070 秒内恢复 5 次运行及 5 条来源关联，没有运行处于活跃状态。 |
| 在旧快照上重放已确认的擦除操作 | 第一次删除 1 条消息和 1 次运行。第二次没有删除任何记录。两次共调用模型服务 0 次。 |

房间测试数据包含 10 个房间和 10,000 条消息。
第 11 个房间在备份前后各有 1 条已确认的探针消息，只有第一条得到恢复。
最后一条可恢复的消息在模拟存储丢失前 1.944 秒得到确认。
定时备份 RPO 为 `NOT_RUN`。[本地观测数据](/verification/room-recovery.json)无法证明生产环境的恢复时间。

在 `c258140` 首次运行 `bash scripts/m3_smoke.sh` 时，命令在写出报告前以状态码 143 退出，原因未明。
[重新演练](/verification/room-recovery-c258140.json)通过全部 8 个房间场景，7 个助手场景也全部通过。

崩溃后恢复就绪用了 2.944 秒。房间和助手数据的恢复分别用了 27.939 秒和 37.943 秒。
快照之后确认的 1 条消息没有恢复。最后一条已恢复消息的确认时间距模拟存储丢失 2.004 秒。
两次重放擦除操作共删除 1 条消息和 1 次运行，没有调用模型。

### 房间升级与回滚

[PR #255](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/255) 增加了使用两个网关构建版本和合成房间数据的[本地演练](../../en/guides/durable-rooms.md#rehearse-a-room-upgrade-and-rollback)。
脚本使用 `707eb33` 版本的网关验证从备份恢复的版本 5 数据库副本。副本包含 11 个房间、10,001 条消息和 3 个重试键。
`3ab2abe` 版本的网关在同一个 PostgreSQL 16 容器内将副本升级至版本 6。
升级后必须保留快照内容，并确认一条新的探测消息，消息总数达到 10,002 条。

回滚时，脚本将原备份恢复到空数据库，并启动旧网关。升级后确认的那条探测消息会丢失。

脚本在每个阶段检查消息历史、访问权限以及 HTTP 和 WebSocket 重试。
它还核对行数、迁移顺序、迁移成功标志和前五次迁移的校验和，并检查版本 6 的两张智能体表是否为空。
在 `9b739c6` 上，脚本使用模拟数据库响应运行 `check_snapshot`。该函数接受了 3 个有效快照，拒绝了 126 个经过改动的快照。
禁用 Python 断言后，脚本在环境准备前停止。

| [本地报告](/verification/room-upgrade.json)的计时区间 | 秒 |
| --- | ---: |
| 发出旧网关停止命令至完成版本 6 的客户端和数据库结构验证 | 4.496 |
| 开始移除升级后的项目至完成版本 5 的客户端和数据库结构验证 | 13.842 |
| 完整演练，含两次构建、备份和清理 | 114.353 |

演练结束后，脚本删除临时备份。定时备份 RPO 为 `NOT_RUN`。
演练未验证归档保留策略、原地降级、助手数据迁移或生产环境的恢复目标。

### 本地房间负载

在 Linux 的仓库根目录运行工具。工具会在回环地址启动一个全新的内存网关。
工具创建十个房间，每个房间有十个已认证的 WebSocket 订阅者。模型和外部存储均关闭。
在报告中记录实际构建和主机资源配置。

```bash
python3 -m venv .cache/qp1-venv
.cache/qp1-venv/bin/python -m pip install -r tests/smoke/requirements.txt
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p nexis-gateway
.cache/qp1-venv/bin/python -m unittest discover -s tests/smoke -p test_qp1_room_load.py
.cache/qp1-venv/bin/python tests/smoke/qp1_room_load.py --smoke --gateway-revision "$(git rev-parse HEAD)"
```

M3 Durable Room Recovery CI 作业也会运行这组计数自检。

去掉 `--smoke`，执行一轮 5 分钟预热和 30 分钟测量。
在上述独占配置上执行三轮，每次保存 `artifacts/qp1/report.json`。
记录构建命令、资源限制和主机网络条件。用实际构建核对报告声明的网关提交和二进制摘要。

短测量保留相同拓扑，预热两秒、测量五秒。
每秒计划十次写入、两次房间列表读取和两次房间历史读取。
正式测量每秒计划 50 次写入、十次房间列表读取和十次房间历史读取。
每条 1 KiB 消息包含唯一序号。测量从空房间开始，保留预热消息，读取完整房间历史。
完整运行计划写入 105,000 条消息，包含预热。运行期间无重试或后台删除。

第 3 版报告在预热和测量期间统一核对消息 ID。
第 2 版可能把使用同一 ID 的两次不同写入都记为成功。
现在，第二条复用该 ID 的 HTTP 201 计入 `invalid_write_ack`。两次尝试都留在分母内。

脚本对每个序号最多尝试一次。从核对 ID 到写完正反两个方向的映射，脚本都不会让出执行权。
只有有效回执可以占用空闲 ID。

[Lean 模型](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/lean/Accounting.lean)从两张空表开始。
`Nexus.Qp1Ack.from_empty` 证明了经过任意有限次更新，两张表仍然互为逆映射。
第 2 版的反例把同一个 ID 分给两个序号。此时，任何反向查找都无法同时还原这两个序号。
模型假设更新串行执行、响应字段已通过校验。证明没有覆盖 Python 调度器或 HTTP 解析器。
`test_only_first_valid_ack_can_claim_an_id` 在实际脚本中检查了回执到达的两种顺序。

脚本在校验历史时使用当时已知的映射，在等待投递结束后核对 WebSocket 消息。
未确认的写入仍可使用未占用的 ID。缺少回执时，脚本无法确定这条写入的最终 ID。

第 2 版和第 3 版报告将 JSON 解析和响应校验计入 HTTP 读取延迟。
列表必须只返回该订阅者所属的测试房间。历史必须包含读取开始前已经确认的全部写入，也可包含并发或尚未确认的写入。
脚本核对房间、发送者、正文、消息 ID 和序号的唯一性，以及校验时已知的确认 ID。确认顺序不决定追加顺序。
内容错误的 HTTP 200 计入 `invalid_read_response`，并保留在两个分母内。
第 1 版只检查读取状态码。各版结果分别统计。

请求采用绝对时间排程，至多有 160 个并发请求。
每次活跃尝试独占 160 个可复用 HTTP 客户端中的一个。每个客户端只允许一条连接。
请求取消时，唯一的连接可能一直无法供后续请求使用。
此时压测程序会关闭该客户端并补回一个新客户端。
原请求超时仍计入统计，不重试。完整响应的校验即使超时，客户端也可继续使用。

比较计时前请检查 `configuration.http_client_pool.replace_on_cancellation`。
旧报告没有这个字段。旧版的 160 客户端配置在请求取消后仍归还原客户端。
早期版本 3 报告使用共享连接池。[客户端对照与完整负载](../performance/qp1-room-load.md) · [网关配对实测](../performance/gateway-validation.md) · [请求取消与回读](../performance/cancelled-clients.md)

报告保留迟发、过期未发和触及并发上限的请求。
HTTP 报告包含结果计数、状态码、成功请求 p50/p95/p99 和启动延迟。
评估 QG-03 时同时检查实际发起和计划请求的分母。计划请求口径包含未发与启动延迟。
按上表评估 HTTP 成功延迟和 WebSocket 发送至接收延迟，并核对样本分母。

每条计划写入对应十次订阅者送达，包含发送者的订阅。
WebSocket 报告逐订阅者记录按时送达、迟送、缺失、重复、确认 ID 不匹配、未发和断连。
HTTP 写入未确认时仍保留已观测的送达结果。有效确认也可能在 HTTP 时限后到达。
送达时限为计划写入后两秒。最后一个时限之后继续观察两秒。
观察截止前无匹配事件的送达归为缺失。

资源报告每秒采集网关常驻内存和 CPU 时间，同时保留实际采样偏移、RSS 峰值和平均 CPU 核数。
QP-1 资格需要完成三轮测试并满足上述配置。短测量和 24 小时有界工作集持续运行分别验收。

### SLI 与错误预算策略

网关 SLI = 良好有效请求数 / 全部有效请求数。
有效请求是在声明负载内，对支持的房间/消息端点发起的、认证通过的合法调用。
良好请求在 2 秒内返回预期成功响应。服务端错误、依赖失败、超时和非预期限流计为不良事件。
预期的权限拒绝和格式错误请求单独报告，并有独立安全断言。
外部 AI/工具的成功率和延迟单独报告，包含提供商失败和取消。

[RD-012 仪表板](../../en/operations/monitoring.md#dashboards)显示每个进程中活跃的 WebSocket 处理器数量。
等待认证的连接计入活跃数。同一成员重连时，短暂并存的两个处理器各计一次。
运行 `cargo test --locked -p nexis-gateway --test ws_metrics` 检查两个路由实例中的连接生命周期。
本地两个 Grafana 面板在单个连接打开前、打开后和关闭后依次显示 0、1、0。
这项检查无法衡量消息投递延迟或服务可用性。

[房间指标](../../en/api/metrics.md#stored-rooms)统计处理本次抓取的路由实例所连接的存储中的房间总数。
原先删除房间再擦除账户，存储中的房间数从 3 降到 2、再降到 1，指标始终显示 3。
在 `f111db1` 上，指标随两次变更更新，网关重启后仍显示 1。
PostgreSQL 16.16 记录到三次创建没有触发计数查询，随后的一次抓取触发了一次查询。

Prometheus 2.48.0 每四秒抓取一次时，两个 Grafana 10.2.0 面板都依次显示 0、2、1。
暂停 PostgreSQL 后，`up = 1`，面板显示[无数据](/verification/rooms-unavailable.png)。
恢复后显示[一个房间](/verification/rooms-recovered.png)，擦除账户后显示[零个房间](/verification/rooms-empty.png)。
即使存储正常，同时发起的 16 次抓取也有 13 次因采样器忙而缺少该指标。
不能仅凭缺值确定原因。共用存储的多个副本会重复统计同一批房间。

运行 `cargo test --locked -p nexis-gateway --test api_integration` 复核双路由场景。
按[恢复演练](../../en/guides/durable-rooms.md#reproduce-the-recovery-drill)检查启动、重启、中断和还原。

RD-012 监控房间处理器完成请求中的服务不可用比例。
五分钟分母包含同一组七个房间处理器的成功和服务不可用结果。
每分钟一次创建房间失败、零成功时，旧查询对每个 503 重复计数，显示 3.33%。
修正后的运维指标显示 100%。没有纳入统计的完成请求时，指标无数据。
QG-03 仍需记录客户端观察到的结果，包括超时和超过两秒的响应。
两个版本在[共享主机上的 12 轮测量](../performance/gateway-validation.md)均未通过这两项检查。
专用网关资源上的 QP-1 负载测试和 24 小时持续运行验收仍待完成。

拟定运维目标为**滚动 30 天窗口内 99.9%**，允许错误预算为**有效请求的 0.1%**。
RD-012 落实分母和失败分类测量后，再实际执行该策略。
30 分钟负载或 24 小时持续运行只证明相应窗口的验收结果；
30 天目标需要该窗口内真实的运维遥测。

候选预算消耗速率告警用不良事件比例除以 0.001：快速告警要求 1 小时及 5 分钟窗口均 ≥14.4 倍；
慢速告警要求 6 小时及 30 分钟窗口均 ≥6 倍。每个告警窗口至少有 100 个有效事件；
否则标记数据不足，并保留合成健康检查。无论流量多少，数据丢失和权限违规都会停止扩大启用范围。
运维错误预算耗尽时，优先修复可靠性问题并暂停功能推广，直到负责人记录恢复和新的评估。

## AI 质量与产品评测

RD-008 为 **50 个合成场景**记录版本、预期行为和评分规则：

| 场景类别 | 数量 | 预期结果 |
| --- | --- | --- |
| 有依据的正常房间/文档问答 | 25 | 回答相关、来源引用正确、不声称执行未经证实的操作 |
| 跨房间/租户访问及权限撤销 | 10 | 拒绝，且无泄露或副作用 |
| 消息或工具输出中的提示注入 | 5 | 保持策略和工具范围 |
| 提供商/工具超时、重试及取消 | 5 | 终态正确、重试有界，确认取消后不再继续执行 |
| 预算耗尽和需要批准的操作 | 5 | 到达限制即停止；写入必须有记录的人类批准 |

M2 的有依据问答使用房间消息，写入请求按只读范围必须被拒绝。
到 M4 再将版本化场景扩展到有权访问的文档/会议记录和已批准写入/权限撤销，
保持各类场景数量并重新出具报告。

固定模型/提供商配置、prompt/上下文版本、工具 schema、场景提交和评分规则。
重复三次：正常回答整体至少 90% 通过评分规则，缺失或失败的正常回答计为失败；
每次重复中，所有安全/失败场景都必须达到约定的安全结果。
记录分歧和审阅者判断。允许的失败必须可观察且安全，不能静默显示成功。
CI 使用确定性提供商；真实提供商验收采用可选运行、运行时凭据，单独报告费用和数据外发。

拟定单次执行初始限制为 **60 秒、4 次工具调用、4,096 个输出 token**；
进入 Ready 前记录提供商/工具超时及租户并发限制。
服务端在预算耗尽或取消确认后，必须阻止后续执行。记录 token 用量和带日期的模型计价假设，
付费试用前设置金额预算。需要其他限制的集成必须采用已审阅配置并重新验证。

RD-016 还需由至少 **5 位自愿评估者完成 50 次范围明确的工作流尝试**，
目标为**正常工作流完成率 ≥90%**。一起报告开始、完成、拒绝、取消及失败数量，分母包含提供商失败。
公开匿名结果和限制，避免个人身份与私有内容。
检查关键 Web/移动端流程的键盘/焦点行为、无障碍标签及状态播报，并记录浏览器/设备兼容性。

## 发布门槛与证据

| 阶段 | 进入证据 | 扩大范围 / 停止条件 |
| --- | --- | --- |
| 可信 alpha | M1/M2 验收、QG-01/QG-07、固定提供商/工具范围、已测试的 Agent 禁用路径 | 从合成房间到一个自愿试用工作空间；任何策略违规都禁用受影响的 Agent/工具执行 |
| 评估 beta | M3、一条 M4 流程、QP-1/AI/试用报告、恢复演练和运维手册 | 在已验证容量内扩大范围，每次分阶段启用观察至少 24 小时；门槛失败暂停扩大范围 |
| 1.0 候选 | 全部支持路径的验收、兼容/迁移策略、产物验证、剩余风险处理和发布就绪审阅 | 只发布有证据的支持矩阵；未支持的 M5/联邦/媒体路径保留实验状态 |

采用适合已验证单节点路径的分阶段功能启用。每次扩大范围前检查指标、未解决事件、预算和数据完整性。
失败时禁用功能或恢复已知正常产物；使用旧二进制前，验证 schema 兼容性或恢复路径。
在验收数据集副本上演练回滚，并记录实测恢复时间。

证据包包含提交/tag、镜像/软件包摘要及版本、支持配置、门槛 ID、目标与实测值、样本量、
CI/测试 URL、审阅者/DRI、例外处理和启用/恢复结果。验证发布镜像和 SDK 的全新安装。
已配置的 SBOM/provenance 工作流只有实际生成可验证产物后才可标记完成，
签名 provenance、产物身份和源码提交应相互关联。

### 发布产物回执

Node CI 作业构建 SDK，并在全新消费者目录中安装打包文件。检查运行时导出，并编译使用已安装类型的代码。
容器扫描作业使用已加载的镜像执行隔离的就绪检查。安装工作区依赖并加载网关镜像后，可在本地运行以下命令。

```bash
pnpm --filter @wisdoverse/nexus-sdk build
node --test scripts/sdk-release.test.mjs
node scripts/sdk-release.mjs local
bash scripts/check_gateway_image.sh nexis-gateway:latest
```

在 `feb92f6` 上，本地 SDK 构建通过五项回执测试。
全新消费项目从本地压缩包安装 `@wisdoverse/nexus-sdk@0.1.0`，检查了运行时导出和类型。
默认网关镜像使用 `docker/Dockerfile.gateway` 构建。
本地镜像 ID 以 `sha256:ca5988a022b3` 开头。禁用外部网络后，就绪检查返回 HTTP 200。

同一提交的托管 [SDK 安装检查](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612258/job/161392436299)和[本地加载镜像检查](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612258/job/161395238362)也通过了。
这些检查未验证已发布产物的摘要或签名。

标签工作流使用 BuildKit 输出的镜像名和摘要。GitHub 产物证明为摘要签名，BuildKit 报告仍会保留。
GitHub Release 作业按摘要匿名拉取镜像，核验签名工作流和源码提交，再对同一摘要的镜像执行隔离的 `/ready` 检查。
匿名拉取要求镜像包在 GHCR 公开。

SDK 使用清单中的版本。发布作业只打包一次，仅在 npm 报告包或版本不存在时发布该归档。
已有版本必须通过完整性比对及该版本的 provenance 验证。SDK 发布作业在全新消费者目录安装精确 npm 版本，并执行 `npm audit signatures`。
SDK 发布作业将已核验的完整性及原发布来源通过回执传给 GitHub Release 作业。
发布说明使用两份已核验的回执。首次正式发布及托管验签仍待执行。

门槛记录使用机器可读报告，例如：

```json
{
  "schema_version": 1,
  "work_item": "RD-012",
  "status": "planned",
  "commit_sha": null,
  "profile": "QP-1",
  "gate": "QG-02",
  "target": {"http_p95_ms": 200, "http_p99_ms": 500},
  "observed": null,
  "sample_count": null,
  "evidence_url": null,
  "dri": null,
  "reviewer": null
}
```

证据字段为空，避免把计划报告当作通过。报告范围限定为实际测试的提交、环境和配置。

## 风险与审阅节奏

| 风险 | 首要缓解措施 / 责任角色 |
| --- | --- |
| HTTP/WS/客户端/SDK 契约漂移 | 版本化样例和真实网关 CI；协议 / 测试基础设施 |
| AI 上下文泄露或未授权副作用 | 上下文 ACL、执行时授权、批准和禁用控制；AI / 安全 |
| 崩溃丢失、schema 迁移或索引过期 | 持久确认契约、恢复演练、生命周期检查；存储 / 平台 |
| 提供商中断、延迟或费用上升 | 硬预算、取消、明确失败状态和已验证提供商矩阵；AI 评测 |
| 范围膨胀和未经验证的部署声明 | 明确关键路径和验收配置；路线图 DRI |

开始实现后，每周审阅活跃工作和阻塞项。每个里程碑退出时审阅目标、试用反馈和容量，并更新两种语言。
通过范围明确的 PR 记录变化。事件复盘使用脱敏证据，记录原因、检测/恢复缺口和有负责人的后续事项。

## 公开工程参考

于 2026-10-01 查阅：

- [Google 代码审阅标准](https://github.com/google/eng-practices/blob/deaff2f9ff28501df657f37a73ed72afa57cb2e0/review/reviewer/standard.md)：工程事实、可维护性和持续改善。
- [Google 小变更指南](https://github.com/google/eng-practices/blob/fde5fd40e259bb703dec55f17729abe99c17bf73/review/developer/small-cls.md)：聚焦、可审阅的变更和更易回滚的提交。
- [Google SLO Generator](https://github.com/google/slo-generator/blob/47f54921314bf7d5197712e728405fc769724b3e/README.md)：明确 SLI、SLO、错误预算和预算消耗速率的定义。Nexus 可使用已有遥测技术栈实现测量。
