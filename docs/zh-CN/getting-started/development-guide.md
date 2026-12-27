# 开发指南

本指南用于搭建与 GitHub CI 模型一致的本地开发环境。

仓库架构约束要求前端采用 FSD、后端采用 DDD，并按云原生微服务原则设计服务和部署。当前 M1 网关仍是单进程、单租户、内存存储的预览模式；这些约束描述开发和演进要求，不表示微服务拆分或持久化已验收。详见[根目录 AGENTS.md](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/AGENTS.md)和[架构 ADR 008](../../en/architecture/adr/008-fsd-ddd-cloud-native-services.md)。

## 环境要求

- Rust 1.99.0，并安装 `rustfmt` 和 `clippy`（仓库工具链）
- Node.js `24.x`
- pnpm `>=10.30.0`
- Docker 或 Docker Compose，用于测试容器化服务

```bash
rustup toolchain install 1.99.0 --profile minimal --component rustfmt --component clippy
corepack enable
```

仓库的 `rust-toolchain.toml` 会自动选择 Rust 1.99.0，CI 也固定使用此版本。编译器升级需要单独验收。

## 克隆与安装

```bash
git clone https://github.com/Wisdoverse/Wisdoverse-Nexus.git
cd Wisdoverse-Nexus

pnpm install --frozen-lockfile --ignore-scripts
cargo check --workspace
```

## 常用命令

### Rust workspace

网关的 PostgreSQL 连接池使用 SQLx 0.9 的类型。计费接口使用 rusqlite 0.41 的连接和错误类型。
如果 Rust 应用显式引用这些类型，请同步更新依赖版本。

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
cargo run -p nexis-gateway
cargo run -p nexis-cli -- --help
```

#### HTTP 房间命令

用 `NEXIS_SERVER` 指定目标网关，通过进程环境变量 `NEXIS_CLI_TOKEN` 提供外部签发的成员令牌。
评估时使用短期令牌，避免将令牌写入命令历史。`--server` 优先于环境变量指定的地址。
配置令牌后，除 `localhost`、`127.0.0.1` 和 `[::1]` 外均须使用 HTTPS。带令牌的请求不会跟随重定向。

```bash
nexis-cli create-room planning
nexis-cli send-message "$ROOM_ID" "$MEMBER_ID" "Review the agenda"
```

使用创建命令返回的房间 ID 和会话中的成员 ID。发送者必须匹配 `GET /v1/auth/session` 的返回值。
未配置令牌时，HTTP 命令仍按匿名方式调用，网关会拒绝受保护的请求。

在交互模式中先用 `login <member_id>` 登录，再创建或加入房间。房间切换失败或参数不完整时会清空发送目标。
使用令牌登录、切换成员或执行 `logout` 都会清除原会话和已知房间列表。
未配置令牌的旧版服务首次登录会保留已选房间。再次登录仍可读取进程令牌。
要停止使用该令牌，请退出程序并清除环境变量。配置令牌后，`@ai` 仅在本地展示预览。
审核内容后可用 `send` 以自己的身份分享。

搜索接口只接受 UUID 房间筛选条件。网关的 `room_` 标识符尚无对应的搜索 UUID 映射。
CLI 会在发出查询前拒绝不支持的条件，包括在这类房间中进行的交互式搜索。

#### 命令行交互补全

运行 `cargo run -p nexis-cli` 进入交互模式。
按 Tab 补全光标前最后一个空白字符之后的文本。
补全会保留前面的文字、不换行空格和全角空格。
`@ai` 与提示词之间仍需使用普通空格。

#### 直连 AI 提供商的命令

使用 `openai` 时设置 `OPENAI_API_KEY`。使用 `anthropic` 时设置 `ANTHROPIC_API_KEY`。
这适用于 `test-provider`、`agent run` 和交互模式下的 `@ai`。
如果密钥缺失、为空白或并非有效的 UTF-8，CLI 会报告变量名并结束当前命令。
用 `NEXIS_AI_PROVIDER` 为交互模式下的 `@ai` 选择提供商。默认值为 `openai`。

#### WebSocket 房间命令

运行 `nexis-cli ws`，指定 `--url`、`--token` 和 `--room`。
使用默认本地网关时，设置 `--url ws://127.0.0.1:8080/ws`。
请使用临时评估令牌。其他本地进程可能看到命令行参数。

客户端会等待网关确认初始房间。
用 `/join <房间>` 切换发送目标，之前的订阅仍然有效。
用 `/leave <房间>` 停止接收该房间的消息。
加入失败或离开当前房间后，请先加入房间再发送。
每条命令最多等待十秒。若发生超时，发送结果可能未知。请先核对消息历史再决定是否重发。
用 `/quit` 退出。

#### Rust 协议成员 ID

`nexis_protocol::MemberId` 支持 `human`、`ai`、`agent` 和 `system` 四种类型。
`nexis:human:team:alice` 的标识符是 `team:alice`。文本解析和 JSON 解码都会保留完整的非空标识符，包括空白。
如果历史协议消息的发送者 ID 无效，请从签发方核实正确的成员 ID 后再解码。
网关直接使用 JWT 的主体字符串作为成员 ID。

#### Rust 0.2 时间类型

Nexus 模型中的 `chrono::DateTime<Utc>` 改为 `nexis_protocol::UtcTimestamp`。
用 `UtcTimestamp::now_utc()` 取得当前时间，用 `text.parse::<UtcTimestamp>()` 读取历史时间戳。
日历工作时段使用 `nexis_protocol::timestamp::ClockTime`，报告日期使用 `time::Date`，时长使用 `time::Duration`。

用 `UtcTimestamp::try_from(value)` 将 `time::OffsetDateTime` 转为 UTC。
数据库适配器需要 POSIX 时间时，可用 `time::OffsetDateTime::try_from(timestamp)` 转换。
该转换遇到闰秒会返回错误。含闰秒的历史记录应保留原 UTC 时间值。

JSON 时间戳沿用 `Z` 和原有小数精度，计费与向量记录沿用 `+00:00`。
例如，`2017-01-01T00:59:60.250+01:00` 序列化为 `2016-12-31T23:59:60.250Z`。
已有 PostgreSQL 时间列保留微秒精度，本次类型迁移无需重写数据库。

#### 网关回归检查

旧版聊天按空白分隔的词识别配置的提及词，例如 `@ai` 和 `@assistant`。检测时忽略大小写。
提取提示词时会移除全部匹配的提及，并保留其余文本的大小写、标点和内部空白。
[M2 命名房间助手](../guides/room-agent.md) 使用显式的助手运行请求。

后台索引队列在派发前登记任务。嵌入失败后，队列在配置的尝试次数上限内重试。
离线测试检查派发顺序、重试次数、最终结果和待处理数量。

```bash
cargo test --locked -p nexis-gateway --lib -- ai::domain::tests indexing::queue::tests
```

#### 提供方与协作回归检查

在仓库根目录运行离线检查。

```bash
cargo test --locked -p nexis-ai -p nexis-doc -p nexis-calendar -p nexis-task -p nexis-meeting
cargo test --locked -p nexis-gateway --lib router::tests
cargo test --locked -p nexis-gateway --test boundary_conditions --test ws_integration_test
cargo test --locked -p nexis-gateway --features multi-tenant --lib auth::
cargo test --locked -p nexis-gateway --features multi-tenant --lib --test ws_integration_test multi_tenant_core
```

本地模拟服务检查默认 OpenAI 提供方的 Bearer 请求头和响应字段。
文档测试检查副本内容、版本和最新同步数据。日历测试核对精确的重叠时段和冲突所在周次。
任务测试检查完成状态，以及恢复阻塞任务时清除原因且无副作用。
会议测试检查发布者离开后清理媒体、保留订阅者，以及不同订阅类型下的路由结果。

使用默认特性时，网关测试检查健康状态、发送后的消息读取，以及十个并发认证请求均返回 HTTP 201 和不同的房间 ID。
WebSocket 使用认证协议取代旧的文本回显。测试检查认证前拒绝房间操作、认证后的心跳应答和无效消息。
启用 `multi-tenant` 后，M1 房间 HTTP 操作返回 503，JSON 错误代码为 `UNSUPPORTED_MODE`。
WebSocket 升级请求也返回 503，响应为纯文本。
租户认证测试检查租户提取、同租户放行、跨租户拒绝和对应错误文本。

CI 用自定义 JWT 签发者和受众重跑网关 API、边界、WebSocket 和小规模压力测试。
[网关基准](../performance/benchmark-report.md#网关负载测试)使用相同的声明。

#### PostgreSQL 存储契约测试

将 `NEXIS_TEST_DATABASE_URL` 指向可丢弃的 PostgreSQL 16 数据库。
使用可创建模式并终止自身会话的数据库角色。
在仓库根目录运行存储契约测试。

```bash
cargo test --locked -p nexis-gateway --features persistence-sqlx --lib db::tests:: -- --ignored --test-threads=1
```

各测试模式共用数据库级的房间写入咨询锁。
逐项运行测试，避免测试之间争用该锁。
每项测试内部的并发检查仍会运行。

#### 工作流契约

安装 `PyYAML==6.0.3`。在仓库根目录运行 `python3 scripts/test_workflow_contracts.py`。
测试读取工作流参数和直接调用的命令，检查共用数据库的测试是否串行运行（#189）。
测试也检查就绪探测是否使用构建产出的镜像摘要，发布说明是否复用 SDK 回执（#171）。
这些检查不会执行工作流中的命令。实际发布和在线就绪状态仍需单独验收。

#### OpenAI 实时检查

在本地环境中设置获准使用的 `OPENAI_API_KEY`。
如需选择其他 Chat Completions 模型，请设置 `OPENAI_DEFAULT_MODEL`。

```bash
env -u OPENAI_API_BASE cargo test --locked -p nexis-ai --test integration_openai -- --ignored
```

这两项测试会调用 OpenAI。普通响应须包含 `Hello` 并报告所选模型或其快照。
流式测试检查数字 `1` 和 `5`，并要求最后收到 `StreamChunk::Done`。

### Web 应用

```bash
pnpm --filter @wisdoverse/nexus-web dev
pnpm --filter @wisdoverse/nexus-web build
```

### Mobile 应用

Mobile 应用由 Expo 管理。依赖升级时优先对齐当前 Expo SDK，而不是直接追 registry latest。

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
```

### 共享客户端核心

在 `packages/client-core` 修改共享房间助手、WebSocket 状态机、消息类型和会话访问工厂。
各应用管理自己的 WebSocket 地址、网络监听器和会话访问实例。
修改后分别运行 Web 和移动端测试。

移除了无调用者的移动端会话刷新和生物识别辅助模块。Web 的会话刷新辅助模块仍有测试覆盖。

以 `5870d3e` 为基线，统计本次改动的实时通信、会话和两份已移除辅助模块的 TypeScript 物理行数。
生产源码从 723 行降至 406 行。相关测试从 151 行增至 243 行。
合计从 874 行降至 649 行。

移动端的 npm 锁文件支持在仓库检出目录中单独安装。
在 `apps/mobile` 运行 `npm ci` 验证该安装路径。
在工作区运行以下命令，验证原生应用打包。

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo export --platform android
```

### SDK 与文档

```bash
pnpm --filter @wisdoverse/nexus-sdk build
pnpm --dir docs docs:build
```

## 本地 Docker

根目录 `docker-compose.yml` 用于启动本地 gateway。Compose 挂载数据卷不代表 M1 房间和消息已经持久化：M1 当前使用单进程内存存储，进程重启后数据会丢失。持久化能力计划在 M3 验收。

```bash
docker compose up -d
docker compose ps
curl http://localhost:8080/health
```

`deploy/` 下包含开发基础设施：

```bash
docker compose -f deploy/docker-compose.yml up -d
```

## 仓库地图

| 路径 | 说明 |
| --- | --- |
| `crates/nexis-protocol` | 协议和身份基础类型 |
| `crates/nexis-gateway` | HTTP/WebSocket 网关 |
| `crates/nexis-ai` | AI provider 与 MCP 集成 |
| `crates/nexis-context` | 上下文管理 |
| `crates/nexis-plugin` | 插件运行模型 |
| `crates/nexis-meeting`, `nexis-doc`, `nexis-task`, `nexis-calendar` | 协作域模块 |
| `apps/web` | React + Vite 应用 |
| `apps/mobile` | Expo / React Native 应用 |
| `sdk/typescript`, `sdk/python` | 客户端 SDK |
| `docs` | VitePress 文档站 |
| `deploy` | Compose、Helm、Prometheus、Grafana 资源 |

## 常见问题

### `cc` linker not found

安装系统 C 工具链：

```bash
# Debian / Ubuntu
sudo apt install build-essential

# macOS
xcode-select --install
```

### Expo 依赖不匹配

运行兼容检查，并安装 Expo 推荐版本：

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
```

### 8080 端口被占用

停止冲突进程，或在本地 compose 配置中覆盖端口后再启动 gateway。

## 下一步

- [贡献指南](../development/contributing.md)
- [架构概览](../architecture/index.md)
- [路线图](../roadmap.md)

## 导出 OpenTelemetry 追踪

默认构建使用结构化日志。启用 `otel` Cargo 特性后，网关可以通过 OTLP/gRPC 导出追踪。
如果 `NEXIS_OTEL_EXPORTER` 的值无法识别，网关会使用默认的标准输出日志。
远程接收器请使用 HTTPS。网关使用系统信任库校验证书。网关也会校验接收器的主机名。
以下命令使用本机 4317 端口：

```bash
NEXIS_OTEL_EXPORTER=otlp \
NEXIS_OTEL_EXPORT_ENDPOINT=http://localhost:4317 \
cargo run --locked -p nexis-gateway --features otel
```

用 `OTEL_SERVICE_NAME` 设置服务名。默认值为 `nexis-gateway`。
网关会导出 HTTP 方法、匹配的路由和关联 ID。
网关接收 SIGTERM 或 Ctrl+C 后，会先等待已接收的 HTTP 请求完成，再刷新待导出的追踪。
