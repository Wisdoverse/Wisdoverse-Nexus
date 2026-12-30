# Changelog

All notable public changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Wisdoverse Nexus is pre-1.0, so breaking changes may still ship in minor
versions. Breaking changes must be called out in release notes.

## [Unreleased]

### Added

- Added an optional [PostgreSQL room upgrade rehearsal](docs/en/guides/durable-rooms.md#rehearse-a-room-upgrade-and-rollback)
  for schema 5 to 6 and rollback from the original backup.

- Extended the PostgreSQL assistant recovery drill to verify confirmed erasures
  after restoring an older backup. See the [recovery guide](docs/en/guides/durable-rooms.md#reconcile-confirmed-erasures).

- Added an atomic PostgreSQL backup command for the single-writer Compose profile.
  The recovery drill verifies the saved prefix of acknowledged writes after simulated storage loss.
  See [back up and restore](docs/en/guides/durable-rooms.md#back-up-and-restore).

- The optional PostgreSQL room assistant preserves acknowledged runs, answers,
  usage and event cursors across restarts. An interrupted run ends with
  `AGENT_INTERRUPTED` and its original retry key. Member export and erasure now
  include retained assistant results.

- Added a single-tenant PostgreSQL room storage profile for Compose. Room membership,
  ordered history and message retry keys survive gateway restarts. The gateway
  checks the database at startup and exposes dependency readiness at `/ready`.

- Explicit room assistant runs with scoped context/read-only MCP tools, bounded
  OpenAI-compatible streaming, provider usage, idempotent invocation and cancellation.
  Web/mobile and both SDKs observe the shared run; synthetic live-gateway qualification
  is separate from real-provider and human pilot acceptance.

- Added static FSD/DDD boundary checks with behavior tests and CI enforcement for
  covered Web/mobile and gateway domain modules.
- Verified JWT session and room history endpoints, creator/member permission checks,
  stable retry keys and shared HTTP/WebSocket message acknowledgements.
- Real-gateway CI acceptance for both SDKs and Web/mobile adapters, with synthetic
  credentials, OpenAPI response validation and retained scenario evidence.

- Documented the M1 collaboration guide covering externally issued JWT
  sessions, HTTP and WebSocket message flows, reconnect recovery, and linked
  real-gateway acceptance evidence.

### Changed

- The job summary now compares [gateway timings](docs/en/performance/benchmark-report.md#gateway-load-tests)
  with the median for each case across five main-branch runs.
  It flags slow cases for review without failing the job.

- The PostgreSQL gateway now counts invitations only for the rooms on the requested page.
  The visible total and room order stay the same. See the [page measurements](docs/en/performance/postgres-room-pages.md).

- The Web room view reuses unchanged message rows when a new message arrives.
  See the [browser measurements](docs/en/performance/benchmark-report.md#receiving-messages-in-a-web-room).

- Leaving a meeting now removes all media for that participant in one lookup.
  Other participants keep their tracks and subscriptions.
  See the [meeting measurements](docs/en/performance/benchmark-report.md#meeting-departures).

- The in-memory gateway checks room ownership and invitations under one read lock.
  See the [access measurements](docs/en/performance/benchmark-report.md#checking-access-with-one-read-lock).

- Web displays the history in the room details response and checks for
  missed messages after joining. This saves one full history download per visit.

- Web and mobile now match saved messages by ID during reconnect.
  Large rooms recover faster while pending messages keep their order.
  See the [reconnect measurements](docs/en/performance/benchmark-report.md#client-reconnect).

- Cargo now discovers the collaboration and provider regression checks.
  The testing guide documents the separate opt-in OpenAI checks.
- In-memory room authorization and listings look up invited members directly.
  Invitations and member erasure use the same per-room membership sets.
- Context window truncation removes the oldest message prefix in one pass.
- Legacy chat mentions copy only the recent messages selected for the prompt.
  [Mention measurements](docs/en/performance/benchmark-report.md#legacy-chat-mentions)

- The context manager tracks token totals as messages arrive. Large conversations
  avoid repeated scans. [Context measurements](docs/en/performance/benchmark-report.md#filling-a-context-window)
- GitHub release notes record the signed gateway digest and the verified npm SDK version, integrity, and source.
- In-memory rooms now use a per-room index to resolve explicit assistant sources and reply targets. Long room histories retain their original ordering.
- In-memory room message writes remove expired retry keys in acceptance order.
  Active keys keep their original message ID and 60-minute deadline on replay.
- The Rust workspace moves to 0.2.0. Public UTC timestamps use `nexis_protocol::UtcTimestamp`.
  Calendar clock values use `ClockTime`. Both preserve leap seconds in existing JSON records.
  See the [Rust timestamp migration guide](docs/en/getting-started/development-guide.md#rust-timestamp-migration).
- HTTP metrics now group requests by route template. Update dashboards that select individual room paths.
- Custom Rust room repositories must distinguish committed messages from replays and propagate storage errors.
  See the [embedded caller migration](docs/en/guides/durable-rooms.md#migrate-an-embedded-rust-caller).
- Updated Expo 55, Web tooling and Rust dependencies. Both gateway images require the Bookworm security fix for zlib.
- Rust applications that name the gateway's PostgreSQL pool or billing's SQLite types must align their SQLx and rusqlite versions. See the [development guide](docs/en/getting-started/development-guide.md#rust-workspace).

- Redesigned the English and Chinese READMEs with badges, component icons, a client diagram, and linked development guides.
  The gateway image now includes curl for the documented Compose health check.

- Updated the repository toolchain and builder images to stable Rust 1.99.0 and integrated Cargo minor and patch updates.
  Updated Web React to 19.3 and Vite to 8.3.2 with matching lockfiles and GitHub Actions pins.
  Both runtime images install the current Bookworm PCRE2 security patch.

- Shortened the root agent instructions and linked task-specific development and
  writing guides. The writing guide applies an ASD-STE100-based project profile;
  simple bounded tasks use Luna when available.

- CI pins the qualified Rust 1.98.1 compiler instead of floating `stable`; compiler
  upgrades require a fresh qualification before changing the strict lint baseline.

- M1 Kubernetes/Helm profiles now use one instance and Recreate upgrades, inject
  JWT keys through an existing Secret, support image digests, and include startup
  probes. Helm rejects unqualified multi-replica or autoscaling configurations.
- Gateway HTTP shutdown drains accepted requests; local health probes remain
  reachable when HTTPS redirect is enabled. Cluster runtime, durable restart and
  WebSocket drain qualification remain future deployment gates.
- Production gateway startup now requires a nonblank `JWT_SECRET`. Mobile session
  restoration validates saved tokens before entering protected routes and keeps
  retryable sessions on network failures.
- Moved mobile session and Web room state into entities, moved mobile navigation
  types into shared, and removed frontend cross-slice and reverse-layer imports.
- Codified FSD for Web/mobile, DDD for backends, and cloud-native microservice
  requirements in AGENTS.md and ADR-008; developer docs distinguish the current
  M1 in-memory preview from qualified service/deployment targets.
- Updated bilingual roadmap tracking and M1 evidence with pinned successful CI
  revisions, browser checks, reproduction commands and remaining review gates.

- Aligned Web/mobile and SDK collaboration contracts; reconnect restores subscriptions
  and HTTP history recovers gaps in the documented in-memory support window.
- Consolidated pending compatible Rust, Web, SDK, docs, Playwright, Docker Rust
  builder and GitHub Actions updates on the current main baseline; preserved
  Expo 55 / React Native 0.83 constraints and newer existing dependency versions.
- Synchronized pnpm and tracked npm lockfiles, raised PostCSS override floors,
  and resolved React type and Expo DOM peer requirements. Docker builders use
  Bookworm to match the runtime; locked builds and health-check dependencies
  prevent unreviewed resolution and missing runtime probes.

- Reworked the English and Chinese roadmaps using a source-linked comparison
  of related collaboration/AI projects. Priorities now connect a governed
  human/AI room pilot, tenant reliability, document/task workflows, and
  versioned external-agent interoperability to the project vision.
- Added bilingual roadmap execution standards and a public work-item template:
  scoped packages, responsibility/dependency tracking, proposed quality and
  SLO targets, AI evaluation, release/recovery gates, and evidence requirements.
- Updated the Python SDK README and usage example for the M1 member session,
  room, message, and WebSocket APIs.
- **Breaking migration:** remove the fictional email/password `login` and
  `register` flows, `RegisterData`, and their email-oriented user and
  refresh-token models from integrations. Obtain an HS256 JWT from your own
  identity system and pass it to `authenticate(token)`. There is no login,
  registration, token issuance, or refresh endpoint in M1. Update room and
  message field access to the M1 `topic`, `text`, and `sender` model fields;
  the validated JWT subject determines the sender.
- Aligned the English and Chinese roadmaps around the implemented baseline,
  prioritized milestones, acceptance criteria, and evidence required before 1.0.
- Public examples now use local gateway URLs or reserved example domains in
  place of organization-specific service URLs and internal-looking hostnames.
- Contribution guides and issue/PR templates now describe privacy review and
  redaction requirements for public examples, logs, screenshots, and configuration.
- Aligned Expo 55 dependencies with the SDK compatibility recommendations,
  including React Native `0.83.10`, and refreshed the pnpm and npm lockfiles
  to resolve dependency audit findings.
- Updated the TypeScript SDK and apps to `axios` `^1.20.0`, and the SDK to
  `ws` `^8.22.0`. Consumers upgrading from the initial release also receive
  axios 1.16's behavior changes: the fetch
  adapter enforces `maxBodyLength` / `maxContentLength` (previously
  ignored), the proxy adapter preserves the original `Host` header,
  URL-encoded credentials in basic-auth are decoded before being sent,
  and `parseProtocol` is stricter about malformed schemes. Review your
  request size limits and proxy assumptions if you set them explicitly.

### Fixed

- The six Rust [streaming adapters](docs/en/design/provider-system-design.md#streaming-generation) now use `sseer` to decode server-sent events.
  They omit request URLs from HTTP transport errors.

- The workspace and mobile lockfiles now resolve the Expo tools' `minimatch` dependency to 11.0.25.

- `GET /metrics` now counts [stored rooms](docs/en/api/metrics.md#stored-rooms) on each scrape.
  The count reflects deletions, member erasure and restarts. The gateway omits the gauge when the count is unavailable.

- Both [gateway dashboards](docs/en/operations/monitoring.md#dashboards) now show live WebSocket handlers, including connections that await authentication.
  The gateway reports zero on startup. The active count falls when the handler exits.

- The workspace and mobile lockfiles now resolve the Expo tools' `node-forge` dependency to 1.5.0.

- The documentation language menu opens the selected language's home page.
  The architecture sidebar links to the list of decision records.

- Web form controls show keyboard focus again. The dark top bar uses a light outline around the active control.

- On narrow Web screens, navigation now appears above the page.
  Room controls and member details stay visible. Long names and search results wrap within the list.

- Web and mobile [search](docs/en/guides/testing.md#search-responses) now read message results from a configured gateway.
  Only the latest search can update the results. Both clients report when the gateway has no search service.

- The QP-1 runner gives each active request one HTTP client with a single connection.
  The runner replaces that client if the task or its deadline cancels the request.
  A deadline still counts as a timeout. The runner does not retry the request.
  Check the [pool settings](docs/en/guides/roadmap-execution.md) and httpcore version before comparing measurements.

- The HTTP rate limiter now counts whole tokens with integer arithmetic.
  It rounds down after multiplication and caps refills without overflowing.
  [HTTP request limits](docs/en/guides/roadmap-execution.md#http-request-limits)

- The gateway logs its listening address after a successful bind.
  When the configured port is zero, the log now shows the port assigned by the operating system.
  On Unix, the gateway registers both shutdown signals before it starts listening.

- Gateway benchmarks now authenticate HTTP writes and WebSocket connections.
  CI requires all nine gateway results. Cargo can run both [stress tests](tests/stress/README.md).

- The QP-1 workload runner rejects a message ID that another write already claimed.
  [Report version 3](docs/en/guides/roadmap-execution.md#local-room-workload) keeps failed attempts in the success-rate denominator.

- Two plugins registering the same name concurrently can no longer replace one
  another. The manager calls teardown on unload and on an initialized plugin
  that loses the registration race.

- Billing log entries keep up to 500 Unicode scalar values from a prompt.
  A multibyte character at byte 500 no longer causes a panic.

- Calendar events with empty or reversed time ranges no longer cause false conflicts.
  Events that meet at a boundary still do not overlap.

- Sharded pool metrics now count active connections across managers in the process.
  Dropping a manager releases its contributions, and the peak gauge stays nondecreasing.

- The Web session store keeps the current “remember me” selection after a reload.
  Changing the selection no longer restores the previous storage setting.

- The CLI reports a missing or unusable OpenAI or Anthropic API key before
  sending a provider request. This applies to `test-provider`, `agent run`,
  and interactive `@ai`.

- Token totals saturate at the platform maximum. The context manager skips
  utilization samples when reserved tokens leave zero capacity.
- A deleted room context can receive messages again. Cancelling a pending
  summary preserves its original messages.

- The interactive WebSocket CLI now waits for room acknowledgements and sends
  messages in the gateway format. Leaving the selected room or failing to
  switch rooms clears the send destination.
  See [WebSocket room commands](docs/en/getting-started/development-guide.md#websocket-room-commands).

- CLI tab completion now handles Unicode spaces without terminating the session.

- Registering an AI provider while changing and reading the default provider
  can no longer deadlock the registry.

- The CLI accepts `NEXIS_CLI_TOKEN` for HTTP room commands. It checks sender
  identity and reads gateway invite confirmations. Failed room changes clear
  the send destination. Unsupported search filters now fail locally.
  See [HTTP room commands](docs/en/getting-started/development-guide.md#http-room-commands).

- The Rust HTTP JSON provider keeps its retry delay from wrapping or
  panicking after 32 retries. Embeddings still retry HTTP 429.

- Cancelling an operation on either gateway connection manager no longer
  leaves an uncounted connection or an occupied slot without a connection.

- Web keeps the draft in the message input. Typing skips the saved message
  list, and Enter can confirm text in an input method without sending it.

- Web skips messages that another reconnect has already confirmed.
  Failed sends keep their original retry key.
  Messages sent at the same instant get distinct keys within one tab.
  A failing subscriber no longer requeues a confirmed send or blocks a retry.

- Web and mobile ignore late history and send results after you leave a room.
  Only the latest history request can update the room during a visit.
  Web stops sending the previous room's queue when you switch rooms.

- In-memory room deletion removes the room, messages, invitations and
  retry records together. Cancelling a repository operation before it
  acquires the write lock keeps all four intact.

- The gateway's optional `otel` feature exports traces over OTLP/gRPC and flushes pending spans after HTTP shutdown.

- Preserve document content when applying or exporting Yrs V1 updates in `nexis-doc`.
  Full snapshots retain pending edits and deletions, and clones have independent state.
- The context crate's `metrics` feature records truncation when no summarizer is configured.
- Remove multiple configured AI mentions from the same prompt while preserving the original text between mentions.
- Register background indexing tasks before dispatch so fast completion clears the pending count.
- Finish background indexing retries when the queue is full. Count repeated task IDs as separate submissions.
  Drain accepted work when the queue is dropped.
- Count successful completions for all seven room handlers. Show their service-unavailable
  ratio in both Grafana dashboards and load its alert in the development Compose profile.
- Rust streaming adapters now end after the first completion or error and stop reading when the caller drops the stream.
  Streaming generation requests require the final provider URL. They do not follow redirects or reconnect to repeat the POST.
- OpenAI embedding responses now validate the number of vectors, their indices and their widths before returning results.
  Batch vectors follow input order. Known v3 models receive a requested nondefault width.
- The `test-provider` CLI command accepts `-p` or `--provider` together with `--prompt`.
- A2A discovery now applies the requested team to both the page and its total count.
  The `nexis-a2a` crate builds independently in the workspace. Existing `nexis_ai::a2a` imports use the same Rust types.
- Rust protocol messages now reject malformed member IDs during JSON decoding. For example, `nexis:human` lacks an identifier.
  Valid IDs retain the full identifier, including embedded colons. See the [migration guidance](docs/en/getting-started/development-guide.md#rust-protocol-member-ids).
- SQLite billing commits each request log and its daily usage update together.
- Qdrant reads preserve dense vector values from both legacy and current server responses. Existing documents can be read and written back at their original dimension.
- Poll room assistant runs once per second by default. The Web, mobile, and SDK
  observers honor gateway rate limits within their local observation budget.

### Security

- Updated the Web, mobile and TypeScript SDK Axios requirement to `^1.22.0`.
  Workspace locks also update `serde_json`, `parse5`, and both `semver` major versions in use.

- Updated locked `ws` copies to the patched 7.5.14 and 8.23.0 floors.
  The TypeScript SDK now requires `ws` ^8.23.0. [Upstream advisory](https://github.com/websockets/ws/security/advisories/GHSA-37g9-w4hg-h9qr)
- Updated locked Terser copies to 5.51.3. [Upstream advisory](https://github.com/advisories/GHSA-6jpm-p5cq-9q44)
- Updated vulnerable Rust dependencies and replaced yanked locked versions.
- Documented a scoped maintenance-only exception for the transitive `smallstr`
  advisory `RUSTSEC-2026-0215`: `yrs` still requires it and no patched version
  exists. Revisit the exception when upstream migrates; vulnerability checks
  remain enabled.

## [0.1.0] - 2026-04-29

### Added

- Initial public GitHub baseline for Wisdoverse Nexus.
- Rust workspace, gateway, protocol, AI, context, memory, plugin, skills, and
  collaboration domain crates.
- React web app, Expo mobile app, TypeScript SDK, Python SDK, VitePress docs,
  and Docker/Helm deployment assets.
- GitHub issue templates, PR template, CI, release, security, and Dependabot
  configuration.

### Changed

- Public project identity updated to Wisdoverse Nexus.
- README, contribution guide, and documentation navigation revised for GitHub
  source-available collaboration.
- Documentation now favors English as the source of truth, with Chinese pages
  kept as companion material where maintained.
- VitePress documentation build now uses strict internal link validation.
- Release workflow now publishes the gateway image and TypeScript SDK only.
- Dependency update policy and automation were refreshed for the current
  workspace layout.

### Fixed

- Removed unverifiable customer, certification, pricing, and capacity claims
  from public documentation.
- Replaced stale module references with the current `nexis-*` crate layout.
- Clarified that benchmark pages describe methodology and commands, not
  guaranteed capacity.
- Clarified that security pages are project-maintained posture notes, not
  third-party audit or compliance attestations.

### Security

- Security reporting now uses GitHub private security advisories.
- CI security checks were updated for dependency and secret scanning coverage.

## Version Links

[Unreleased]: https://github.com/Wisdoverse/Wisdoverse-Nexus/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Wisdoverse/Wisdoverse-Nexus/releases/tag/v0.1.0
