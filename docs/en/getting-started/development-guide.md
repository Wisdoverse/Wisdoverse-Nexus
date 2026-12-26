# Development Guide

This guide sets up a local development environment that matches the GitHub CI
model for the source-available repository.

## Prerequisites

- Rust 1.99.0 with `rustfmt` and `clippy` (repository toolchain)
- Node.js `24.x`
- pnpm `>=10.30.0`
- Docker or Docker Compose when testing containerized services

```bash
rustup toolchain install 1.99.0 --profile minimal --component rustfmt --component clippy
corepack enable
```

The repository's `rust-toolchain.toml` automatically selects Rust 1.99.0,
including in CI. Compiler upgrades require separate qualification.

## Clone and Install

```bash
git clone https://github.com/Wisdoverse/Wisdoverse-Nexus.git
cd Wisdoverse-Nexus

pnpm install --frozen-lockfile --ignore-scripts
cargo check --workspace
```

## Common Commands

### Rust workspace

The PostgreSQL gateway exposes SQLx 0.9 pool types. Billing exposes rusqlite 0.41 connection and error types.
If your Rust application names these types, use the same dependency versions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
cargo run -p nexis-gateway
cargo run -p nexis-cli -- --help
```

#### HTTP room commands

Set `NEXIS_SERVER` to the intended gateway and supply an externally issued
member token to the CLI process through `NEXIS_CLI_TOKEN`. Use a short-lived
evaluation token. Keep it out of command history. The `--server` flag overrides
the environment URL. A configured token requires HTTPS except on `localhost`,
`127.0.0.1` or `[::1]`. Authenticated requests do not follow redirects.

```bash
nexis-cli create-room planning
nexis-cli send-message "$ROOM_ID" "$MEMBER_ID" "Review the agenda"
```

Use the returned room ID and the member ID from your session.
The sender must match `GET /v1/auth/session`. Without the token, HTTP commands
retain their anonymous behavior and the gateway rejects protected requests.

In interactive mode, run `login <member_id>` before creating or joining a room.
A failed or incomplete room change clears the destination. A token login,
a switch of member or `logout` clears the previous session and room list.
The first login on a legacy server without a token keeps the selected room.
Login can read the process token again. Exit the process and unset the variable to stop using it.
With a token, `@ai` displays a local preview. Review the text and use `send`
to share it under your identity.

Search accepts UUID room filters. The gateway's `room_` identifiers have no
defined mapping to search UUIDs. The CLI rejects unsupported filters before
sending the query. This includes interactive search in such a room.

#### Interactive CLI completion

Run `cargo run -p nexis-cli` without arguments.
Press Tab to complete the text after the last whitespace character before the cursor.
Completion keeps the preceding text, including nonbreaking and ideographic spaces.
Use an ordinary space between `@ai` and a prompt.

#### Direct AI provider commands

Set `OPENAI_API_KEY` for `openai`. Set `ANTHROPIC_API_KEY` for `anthropic`.
This applies to `test-provider`, `agent run`, and interactive `@ai`.
If the key is missing, blank, or invalid UTF-8, the CLI reports the variable name and stops the command.
Set `NEXIS_AI_PROVIDER` to select the provider for interactive `@ai`. The default is `openai`.

#### WebSocket room commands

Use `nexis-cli ws` with `--url`, `--token` and `--room`.
For the default local gateway, set `--url ws://127.0.0.1:8080/ws`.
Use a temporary evaluation token. Other local processes can see command arguments.

The client waits for the gateway to confirm the initial room.
Use `/join <room>` to change the destination. Earlier subscriptions remain active.
Use `/leave <room>` to stop receiving its messages.
If a join fails or you leave the selected room, join a room before sending again.
Each command waits up to ten seconds for its reply.
A timeout can leave the result unknown. Check room history before repeating a send.
Use `/quit` to exit.

#### Rust protocol member IDs

`nexis_protocol::MemberId` accepts the type names `human`, `ai`, `agent`, and `system`.
In `nexis:human:team:alice`, the identifier is `team:alice`. Text parsing and JSON decoding preserve the entire nonempty identifier, including whitespace.
If a stored protocol message has an invalid sender, recover the correct member ID from its issuer before decoding it.
The gateway treats the JWT subject as an opaque member ID.

#### Rust timestamp migration

In Rust 0.2, replace `chrono::DateTime<Utc>` in Nexus models with `nexis_protocol::UtcTimestamp`.
Use `UtcTimestamp::now_utc()` for the current time. Use `text.parse::<UtcTimestamp>()` for stored timestamps.
Use `timestamp::ClockTime` from `nexis_protocol` for calendar working hours. Use `time::Date` for report dates and `time::Duration` for intervals.

Use `UtcTimestamp::try_from(value)` to convert a `time::OffsetDateTime` to UTC.
Use `time::OffsetDateTime::try_from(timestamp)` when a database adapter needs a POSIX instant.
The latter conversion returns an error for a leap second. Keep the UTC timestamp when a record contains one.

JSON timestamps use `Z` and preserve fractional seconds. Billing and vector records retain the explicit `+00:00` suffix.
For example, `2017-01-01T00:59:60.250+01:00` serializes as `2016-12-31T23:59:60.250Z`.
Existing PostgreSQL timestamp columns retain microsecond precision. This type migration requires no database rewrite.

#### Gateway regression checks

Legacy chat detects configured mentions such as `@ai` and `@assistant` as case-insensitive whitespace-delimited tokens.
Prompt extraction removes all matching mentions and preserves the case, punctuation, and internal whitespace of the remaining text.
The [M2 named room assistant](../guides/room-agent.md) uses explicit agent runs.

The background indexing queue registers a task before dispatch and retries embedding failures within the configured attempt limit.
Its offline tests check dispatch order, retry counts, terminal results, and pending counts.

```bash
cargo test --locked -p nexis-gateway --lib -- ai::domain::tests indexing::queue::tests
```

### Web app

```bash
pnpm --filter @wisdoverse/nexus-web dev
pnpm --filter @wisdoverse/nexus-web build
```

### Mobile app

The mobile app is managed by Expo. Keep dependencies aligned with the active
Expo SDK instead of blindly taking registry-latest versions.

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
```

### Shared client core

Edit the shared room assistant, WebSocket state machine, message types and session access factory in `packages/client-core`.
Keep the WebSocket URL, network listeners and session access instance in each app.
Run the Web and mobile tests after a change.

This change removes the mobile session refresh and biometric helpers because they had no callers.
The Web refresh tests still cover the Web helper.

The count compares physical TypeScript lines with `5870d3e` in the changed realtime and session files and the two removed helpers.
Production source fell from 723 to 406 lines. Related test files grew from 151 to 243 lines.
The combined count fell from 874 to 649.

The mobile npm lockfile supports standalone installation from a repository checkout.
Run `npm ci` in `apps/mobile` to verify that path.
Run the following command to verify native bundling from the workspace.

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo export --platform android
```

### SDKs and documentation

```bash
pnpm --filter @wisdoverse/nexus-sdk build
pnpm --dir docs docs:build
```

## Architecture requirements

The [repository instructions](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/AGENTS.md)
and [ADR-008](../architecture/adr/008-fsd-ddd-cloud-native-services.md) require:

- FSD for Web/mobile: downward imports through slice public APIs; domain state
  in entities, user actions in features, and reusable transport/config/UI in shared.
- DDD for backends: framework-free domains, application use cases, and explicit
  infrastructure/interface adapters with bounded-context contracts.
- Cloud-native microservices: service-owned data, independent artifacts,
  versioned API/event contracts, bounded failure handling, non-root containers,
  injected secrets, probes/resource limits, graceful shutdown, telemetry and
  evidenced rollout/recovery/rollback.

Record implementation gaps and migration scope in the PR. M1 currently qualifies
one single-tenant, in-memory process; these requirements guide service evolution.

## Local Docker

The root `docker-compose.yml` starts the gateway and mounts a data volume.
M1 room/message state uses in-memory storage: a volume does not establish
restart durability. Persistence/recovery acceptance belongs to M3.

```bash
docker compose up -d
docker compose ps
curl http://localhost:8080/health
```

Development infrastructure lives under `deploy/`:

```bash
docker compose -f deploy/docker-compose.yml up -d
```

## Repository Map

| Path | Description |
| --- | --- |
| `crates/nexis-protocol` | Shared protocol and identity primitives |
| `crates/nexis-gateway` | HTTP/WebSocket gateway |
| `crates/nexis-ai` | AI provider and MCP integration |
| `crates/nexis-context` | Context management |
| `crates/nexis-plugin` | Plugin runtime model |
| `crates/nexis-meeting`, `nexis-doc`, `nexis-task`, `nexis-calendar` | Collaboration domains |
| `apps/web` | React + Vite app |
| `apps/mobile` | Expo / React Native app |
| `sdk/typescript`, `sdk/python` | Client SDKs |
| `docs` | VitePress documentation site |
| `deploy` | Compose, Helm, Prometheus, and Grafana assets |

## Troubleshooting

### `cc` linker not found

Install a system C toolchain:

```bash
# Debian / Ubuntu
sudo apt install build-essential

# macOS
xcode-select --install
```

### Expo dependency mismatch

Run the compatibility check and install the versions Expo recommends:

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
```

### Port 8080 already in use

Stop the conflicting process or override the service port in your local compose
configuration before starting the gateway.

## Next Steps

- [Contributing](../development/contributing.md)
- [Architecture overview](../architecture.md)
- [API reference](../api/reference.md)
