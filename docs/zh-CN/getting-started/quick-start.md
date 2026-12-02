# 快速开始

本页使用与当前 GitHub 源码可用仓库一致的命令验证本地 Wisdoverse Nexus checkout。

## 前置要求

- Rust stable
- Node.js `24.x`
- pnpm `>=10.30.0`
- 如需容器化运行 gateway，安装 Docker 或 Docker Compose

## 克隆仓库

```bash
git clone https://github.com/Wisdoverse/Wisdoverse-Nexus.git
cd Wisdoverse-Nexus
```

## 方式一：从源码运行

```bash
cargo check --workspace
cargo run -p nexis-gateway
```

另开一个终端验证：

```bash
curl http://localhost:8080/health
# OK
```

gateway 同时提供：

- `GET /openapi.json`：OpenAPI 文档
- `GET /docs`：Swagger UI
- `GET /metrics`：Prometheus metrics

## 方式二：使用 Docker Compose

```bash
docker compose up -d
docker compose ps
curl http://localhost:8080/health
```

停止服务：

```bash
docker compose down
```

### 房间处理器监控

使用 `docker compose -f deploy/docker-compose.yml up -d` 启动开发监控栈。
该配置加载 `ops/observability/prometheus-alert-rules.yaml`。
导入仓库中的任一 Grafana 仪表盘，再选择该 Prometheus 实例作为数据源。
房间处理器不可用比例使用 `nexis_room_handler_unavailable_ratio` 记录规则。
分子为五分钟内的服务不可用结果，分母为同一组七个处理器的成功与服务不可用结果之和。
处理器覆盖创建、获取、列出和删除房间、邀请成员、列出消息和发送消息。
指标排除鉴权和参数错误、外层 HTTP 5xx 指标以及 AI 操作。
没有纳入统计的完成请求时，指标无数据。

比例超过 5% 并持续 10 分钟时，`NexisRoomHandlerHighUnavailableRatio` 触发。
每分钟一次创建房间 503、零成功时，修正后的比例为 100%。
旧查询重复统计两条错误事件，并将分母下限设为每秒一次，显示 3.33%。
客户端成功率和超时统计见 [QG-03](../guides/roadmap-execution.md#sli-与错误预算策略)。

应用 Compose 变更后，检查已加载规则。

```bash
curl -fsS http://localhost:9090/api/v1/rules
```

## 验证 Node Workspace

```bash
pnpm install --frozen-lockfile --ignore-scripts
pnpm --filter @wisdoverse/nexus-web build
pnpm --filter @wisdoverse/nexus-sdk build
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
```

## 本地构建文档

```bash
pnpm --dir docs docs:build
pnpm --dir docs docs:dev
```

开发服务器会输出本地 VitePress 访问地址。

## 下一步

- [开发指南](development-guide.md)
- [架构概览](../architecture/index.md)
- [贡献指南](../development/contributing.md)
