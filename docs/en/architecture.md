# Architecture Overview

Wisdoverse Nexus is a Rust-first collaboration platform organized as a
monorepo. The public architecture is intentionally described from the repository
state, not from future product plans.

## Required architecture

[AGENTS.md](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/AGENTS.md)
and [ADR-008](architecture/adr/008-fsd-ddd-cloud-native-services.md) require FSD
for Web/mobile, DDD for backend domains, and cloud-native microservices for
service/deployment evolution. Services own their data and expose versioned
contracts; service artifacts, operation, recovery and rollout must be verified.
The diagram below describes the current gateway and domain modules. M1 qualifies
one process with in-memory state; distributed operation is a separate acceptance scope.

## System Shape

```text
Client apps and SDKs
  apps/web
  apps/mobile
  sdk/typescript
  sdk/python
        |
        v
Gateway
  crates/nexis-gateway
  HTTP routes
  WebSocket endpoint
  metrics
  OpenAPI document
        |
        v
Domain crates
  nexis-protocol
  nexis-ai
  nexis-context
  nexis-plugin
  nexis-meeting
  nexis-doc
  nexis-task
  nexis-calendar
  nexis-memory
  nexis-skills
```

Vite uses `apps/web/index.html` as the Web app entry point.
The page loads `apps/web/src/main.tsx` to mount the app router.

Cargo builds the gateway binary from `crates/nexis-gateway/src/main.rs`.
The gateway library declares its modules in `crates/nexis-gateway/src/lib.rs`.
The gateway library's `src/agent_runs/interfaces.rs` module defines the room
Model Context Protocol (MCP) route.

## Core Areas

| Area | Current repository paths | Responsibility |
| --- | --- | --- |
| Gateway | `crates/nexis-gateway` | HTTP routing, WebSocket upgrade, metrics, middleware, API docs |
| Protocol | `crates/nexis-protocol` | Shared identity, message, permission, and tenant primitives |
| AI integration | `crates/nexis-ai`, `crates/nexis-mcp` | Provider and MCP integration surfaces |
| Agent-to-agent (A2A) | `crates/nexis-a2a` | Shared agent, message and task types, plus in-memory discovery. `nexis_ai::a2a` re-exports this crate. |
| Context and memory | `crates/nexis-context`, `crates/nexis-memory`, `crates/nexis-vector` | Context windows, memory structures, vector integration boundaries |
| Collaboration domains | `crates/nexis-meeting`, `crates/nexis-doc`, `crates/nexis-task`, `crates/nexis-calendar` | Meeting, document, task, and calendar domain modules |
| Plugin and skills | `crates/nexis-plugin`, `crates/nexis-skills` | Extensibility and skill execution model |
| Apps | `apps/web`, `apps/mobile` | Web and mobile clients |
| SDKs | `sdk/typescript`, `sdk/python` | Client integration packages |
| Deployment | `docker-compose.yml`, `deploy/`, `docker/` | Local gateway stack and deployment assets |

The standalone default builds of `nexis-calendar`, `nexis-doc`, and `nexis-memory` omit Tokio and Tracing. The `nexis-memory` feature `sqlx` includes them through SQLx.

## Gateway Surface

The gateway currently exposes:

| Endpoint | Purpose |
| --- | --- |
| `GET /health` | Basic liveness response |
| `GET /metrics` | Prometheus metrics |
| `GET /openapi.json` | Gateway OpenAPI document |
| `GET /docs` | Swagger UI for the OpenAPI document |
| `GET /ws` | WebSocket upgrade endpoint |
| `GET /v1/auth/session` | Verify an externally issued JWT session |
| `POST /v1/rooms` | Create a room |
| `GET /v1/rooms` | List rooms |
| `GET /v1/rooms/:id` | Read room state |
| `GET /v1/rooms/:id/messages` | Read ordered message history |
| `POST /v1/rooms/:id/invite` | Creator-authorized invitation |
| `DELETE /v1/rooms/:id` | Delete a room |
| `POST /v1/messages` | Send a message |
| `GET/POST /v1/search` | Search messages when search service is configured |

The gateway exposes meeting, document, task, and calendar preview endpoints
under `/v1/collaboration/*`. The HTTP interface handles authentication, API
version checks, and path parameters. It passes request fields to application
functions, which validate the input and return preview results. The interface
maps each result to an HTTP response. Joining and leaving a meeting both
preview the participant details without changing membership.
The four collaboration domain crates remain available to workspace members.

## WebSocket Authentication

The preferred WebSocket authentication pattern is first-message authentication.
Legacy query-token authentication is still accepted by the gateway with a
deprecation warning. New clients should avoid putting tokens in URLs because URLs
can be logged by infrastructure.

## Local Deployment Model

The root `docker-compose.yml` starts the gateway with a data volume. M1 rooms
and messages remain in memory; a mounted volume does not demonstrate durability.

```bash
docker compose up -d
curl http://localhost:8080/health
```

For single-instance room persistence, use the [PostgreSQL room profile](guides/durable-rooms.md).
The gateway owns migrations, room write transactions, and dependency readiness.

The development compose file under `deploy/docker-compose.yml` adds PostgreSQL,
Redis, Prometheus, and Grafana for local integration work:

```bash
docker compose -f deploy/docker-compose.yml up -d
```

## Production Guidance

The project remains an engineering preview. Before expanding deployment scope,
qualify M3 storage, tenant, recovery and operational gates. Deployment work must
implement the architecture requirements and environment-specific controls:

- TLS termination and HSTS at the edge
- Secret injection through a secrets manager
- Explicit CORS origins
- Database backups and restore testing
- Metrics, logs, and alerting retention
- CPU, memory, and file descriptor limits
- Load tests in the target environment

See [Deployment](operations/deployment.md), [Monitoring](operations/monitoring.md),
and [Security Overview](architecture/security/overview.md).

## Architecture Decisions

Significant design decisions are tracked in [ADRs](architecture/adr/README.md).
