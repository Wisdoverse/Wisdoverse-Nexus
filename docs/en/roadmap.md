# Roadmap

Wisdoverse Nexus is a pre-1.0 engineering preview for development, evaluation,
and non-production environments. This public roadmap describes engineering
priorities and acceptance criteria. It does not commit to delivery dates or
stable compatibility.

English is the source of truth; the [Chinese roadmap](../zh-CN/roadmap.md)
tracks the same priorities and milestone status.

## Product Goal

The [vision](design/nexis-vision-design.md) brings human and AI members into
one collaboration model spanning rooms, documents, meetings, and workflows.
The first supported product journey is a team discussing work in a room,
asking an identifiable agent for help, reviewing its evidence, and approving
the resulting document and tasks. Shared identity, context, permissions, and
audit trails must follow that journey across domains.

The Rust gateway, protocol crates, Web/mobile clients, and SDKs are the
foundation for this journey. Prioritize a small, verifiable workflow before
expanding the number of providers, collaboration domains, or deployment modes.

## Related Projects and Planning Decisions

Reviewed on **2026-10-01** using the projects' official READMEs, linked to the
reviewed revisions below. This is a documentation comparison; compatibility
and performance require separate validation. Licenses vary by project and
component; these references do not select dependencies for Nexus.

| Project / source | Documented overlap | Decision for Nexus |
| --- | --- | --- |
| [Mattermost](https://github.com/mattermost/mattermost/blob/95fc4743df54efd8bbaba148c0e8542d8158c7c1/README.md) | Self-hosted team chat, workflow automation, calls, AI integration, and extension APIs | Make the room/client workflow and deployment reproducible; keep extension contracts explicit (M1, M3, M5) |
| [Zulip](https://github.com/zulip/zulip/blob/a89b9036d989e6b7a89e7bbeb3f8639cde95ece0/README.md) | Topic-based threading for live and asynchronous team conversations | Preserve conversation scope and source-message references so agent results remain understandable after reconnect (M1, M2) |
| [Open WebUI](https://github.com/open-webui/open-webui/blob/3572e01a71c2809bf482771ff2809fb6c6778f91/README.md) | Shared human/AI channels, local and OpenAI-compatible models, access control, MCP/tools, and RAG | Treat the shared AI room as a baseline to validate; focus Nexus on a Rust collaboration foundation and governed work across domains (M2, M4) |
| [AppFlowy](https://github.com/AppFlowy-IO/AppFlowy/blob/bbe886fcdd5295ff49aaeec883181c67ca89ec29/README.md) | AI workspace, documents/project data, self-hosting, and Rust-based building blocks | Connect discussion to durable, reviewable documents and tasks with consistent permissions (M3, M4) |
| [Dify](https://github.com/langgenius/dify/blob/7b0660b45b127a44b6467533ec6a8cd949586770/README.md) | Model providers, agent/tool workflows, RAG pipelines, APIs, and observability | Start with one provider/tool path and measure its failures, latency, and usage; defer a general visual workflow builder (M2, M5) |
| [A2A](https://github.com/a2aproject/A2A/blob/28097dbcd29103a97959384b6485fa799dd794ec/README.md) (protocol reference) | Agent discovery and interoperability for long-running tasks | Validate an adapter against a named protocol version and an external implementation before claiming compatibility (M5) |

This leads to the implementation order: collaboration contracts, a governed
human/AI room pilot, durable tenant operation, a document/task workflow, then
external-agent interoperability. M2 moves AI collaboration into the first
product evaluation cycle; M3 gates broader deployment, and M4 validates the
cross-domain product goal.

## Current Baseline

"Implemented" means code exists in the repository. "Configured" means a
workflow or deployment asset exists. Neither status establishes that a release
has passed its acceptance checks.

| Area | Current state | Remaining validation |
| --- | --- | --- |
| Gateway | M1 covers authenticated rooms, messages, retries and reconnect over HTTP and WebSocket. [PostgreSQL drills](guides/roadmap-execution.md#postgresql-recovery-on-two-gateway-revisions) cover process and storage loss | Verify backup schedules and upgrade recovery in the target deployment |
| Architecture | Web and mobile have FSD layers. Gateway application services implement room and agent use cases | Preserve data ownership and verify delivery across each new service boundary |
| AI and collaboration domains | Human/AI/agent member types, provider/MCP/context surfaces, and document/task domain modules exist | Verify shared permissions and a complete room-to-agent-to-artifact workflow; A2A primitives remain experimental |
| Clients and SDKs | Four clients exercise M1 against a live gateway. Web and mobile [search](guides/testing.md#search-responses) handle a synthetic service and an unconfigured gateway | Verify member management, search with a real provider and native-device journeys |
| CI | M1, synthetic M2 and M3 recovery checks run alongside Rust, client, build and security checks | Collect fixed-revision evidence for real providers and published artifacts |
| Release and deployment | Configured container/TypeScript SDK release workflow and Compose/Helm assets | Verify published artifacts, persistence, upgrade, and recovery behavior |

See [Architecture](architecture.md), [Testing](guides/testing.md), and
[Release Process](guides/release-process.md) for the supporting repository
surfaces and verification commands.

## Prioritized Milestones

M1 implementation is **merged** in PR #110. M2 passed the synthetic suite and one local real-model smoke. Broader model quality and reviewer acceptance remain open. The [single-tenant PostgreSQL profile](guides/durable-rooms.md) supports recovery of room messages and acknowledged assistant runs. M3 remains **in progress**. M4 and M5 remain **planned**.

See the [room agent guide](guides/room-agent.md). Mark a milestone complete only when its
acceptance checks have passed and the evidence is linked from its public issue
or pull request. Priority indicates order, not a release date. M1 precedes M2;
M3 must pass before expanding deployment scope, and M4 requires M2 and M3.
M5 follows a validated M4 workflow.

## Execution and Quality Gates

The [execution standard](guides/roadmap-execution.md) decomposes M1–M5 into
20 work packages (RD-001–RD-020). RD-001–RD-004 are merged. RD-005–RD-008 have synthetic tests and one local real-model result.

RD-009 implements room and assistant run recovery for a single PostgreSQL writer. RD-010 and RD-011 have scoped room and assistant checks.
RD-012 has a [paired load report](performance/gateway-validation.md) on shared hardware. RD-020 has [local installation checks](guides/roadmap-execution.md#release-artifact-receipts).

Assign owners before marking work ready. Publish dates only after reviewing the estimates.

Proposed qualification targets include a fixed single-node load profile,
HTTP p95 ≤200 ms, a 99.9% gateway success objective, explicit error budgets,
crash/restore checks, and a 50-case AI evaluation set. Every target must be
reported with its sample count, environment, observed value, and tested commit.
CI requires 60% workspace line coverage. The guide sets separate targets for changed lines.

The pinned [M1 revision](guides/m1-acceptance.md) passed the live gateway gate.
Both builds missed the latency and success targets on shared hardware.
Dedicated load and soak tests, operational checks and [persistence line coverage](guides/roadmap-execution.md#gateway-changes-and-line-coverage) remain open.

Trusted alpha, evaluation beta, and 1.0 candidate gates require progressively
stronger artifact, recovery, pilot, and operational evidence. Use the
roadmap work item template to track blockers and outcomes. Authorize every
agent action; require human approval for writes and external side effects.

### Results and remaining gates

The source snapshot at `7dac2f9578` contains **56,862 lines** across 13 extensions.
It exceeds the original baseline by 3,336 lines. The target of 26,763 lines remains open.
The [source comparison](performance/source-size.md) separates test paths and bounds the effect of deleting repeated text.

| Source snapshot | Lines | Files |
| --- | ---: | ---: |
| Original baseline `5ffd1ca` | 53,526 | 410 |
| Before the first refactor `acf2de3` | 55,227 | 427 |
| First refactor `3ca257c` | 55,125 | 408 |
| Before the workload changes `973ad4513` | 56,353 | 421 |
| Latest measured source `7dac2f9578` | 56,862 | 432 |

Count tracked text files, including tests, comments and blank lines.
Run this command from a Git clone that contains the specified commit.

```sh
revision=7dac2f9578
git grep -I -c -e '^' "$revision" -- '*.rs' '*.ts' '*.tsx' '*.js' '*.jsx' '*.mjs' \
  '*.py' '*.sh' '*.sql' '*.proto' '*.css' '*.html' '*.vue' |
  awk -F: '{lines += $NF} END {print lines, NR}'
```

Add `'*.cjs' '*.smt2'` before the pipe to count 57,571 lines in 446 files.
Include `'*.lean'` as well to count 59,612 lines in 461 files.
With all 16 extensions, `5ffd1ca` has 53,777 lines in 417 files.

PR #171 recorded 55,187 source lines in the same inventory. Its separate
client comparison found a 42.1% reduction, from 1,443 to 835 lines, in changed
production TS and TSX files. That comparison covers `apps/web/src`,
`apps/mobile/src`, and `packages/client-core` and excludes `tests` and `__tests__`.
[Earlier client results](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/171)

- With `--invitations 128`, the [PostgreSQL page query](performance/postgres-room-pages.md) was 219.58× faster for the owner's first room.
  The corresponding HTTP request was 13.25× faster. Both numbers are medians of six paired ratios.
  With `--invitations 1` and a page of 1,000 rooms, the median HTTP ratio was 0.94× (0.41–6.65).
  Both fixtures added one reader invitation in the first room and another in the last.
- In a synthetic room with 100,000 messages, the benchmark timed an authenticated
  read of an assistant run citing the last 20 messages. The median paired p50
  speedup was 103.22×. The ratio from pooled p50 values was 99.69×.
- Evicting 2,048 of 3,840 one-token messages showed a 3,402.57× median paired p50
  speedup. The control ranges for zero and one eviction included parity.
  [Benchmark report](performance/benchmark-report.md)
- A local in-memory benchmark on a shared host measured last-member authorization
  with 32,768 invitees. The median of six speedup ratios from paired batch
  means was 1,328.96×. Each batch made 8,192 calls. The timing ranges
  overlapped for small rooms and for the creator fast path.
  The 100× end-to-end target remains unverified.
  [Room membership samples](/benchmarks/room-membership.csv)
- Reconnecting with 65,536 saved messages gave median paired ratios of 129.98× on Web and 124.55× on mobile.
  The test excludes rendering. At 32,768 messages, the ratios were 46.20× and 41.50×.
  [Reconnect samples](/benchmarks/client-reconnect-scale.csv)
- Removing 32,768 publishers with three tracks each gave an 811.41× departure ratio and 44.91× including setup.
  Repeated chat mentions at 32,768 messages gave 681.85×, falling to 57.59× with setup and the first request.
  [Workloads and controls](performance/benchmark-report.md)
- Z3 returned 21 `unsat` and 11 `sat` verdicts across 11 models.
  Thirteen Lean modules contain 157 named theorems, including 13 private helpers.
  The checker compares 961 history pairs against the shared TypeScript merge.
  It also checks 720 search states across 120 schedules with three requests per schedule.
  The proofs cover the stated models. They do not establish binary equivalence.
  [Proof scope](guides/testing.md#lean-proofs)
- The [history review](guides/history-replay.md) covers 508 distinct retained commits through `7dac2f9578`. Public Git refs reproduce 332 of them.
  Thirteen earlier mixed changes have uncertain attribution. Unpreserved history and unmodeled behavior remain outside the review.
  [Regression evidence](guides/roadmap-execution.md#historical-regression-coverage)

[Main CI](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52270720638) at `7dac2f9578` passed 417 Rust workspace tests and ignored nine.
A separate PostgreSQL job passed one API test and 13 storage tests.
The Web and mobile suites passed 218 and 175 tests, respectively. All three Chromium tests passed.
[Contract and recovery results](guides/roadmap-execution.md#merged-changes-and-hosted-checks) cover M1, synthetic M2 and 15 M3 scenarios.

[PR #223](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/223) records the earlier checks for `973ad4513`.
Earlier local Web runs hit test or worker startup timeouts. A repeat passed all 204 tests with the original limits.

#### Room workflow on a shared host

Each [earlier round](/benchmarks/room-workflow.csv) with [test builds](/benchmarks/room-workflow-final.csv) had one complete pair out of six.
The release runs below use Rust 1.99.0 and `cargo build --locked --release -p nexis-gateway`.
Successive pairs alternate the order of the original baseline `5ffd1ca` and the candidate.
Each trial uses ten rooms with ten subscribers each, two seconds of warmup and five seconds of measurement.

A complete trial requires 70 timely HTTP responses and 500 timely deliveries without duplicates or invalid messages.
The deadline is two seconds from the scheduled time.
Only a round with six complete pairs receives ratios.
Each cell gives the median of baseline latency divided by candidate latency, followed by the range.
A value below 1 means the candidate was slower.

| Round | Candidate SHA-256 prefix | Trials recorded | Complete pairs | HTTP p50 | HTTP p95 | Delivery p95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| first | `ed39dcd77bbe` | 12 | 2/6 | — | — | — |
| repeat | `ed39dcd77bbe` | 12 | 6/6 | 1.34× (0.43–2.04) | 1.83× (0.41–2.89) | 1.77× (0.49–2.59) |
| stack | `e356623e6c01` | 7 | 2/6 | — | — | — |
| stack-repeat | `e356623e6c01` | 12 | 6/6 | 1.27× (0.53–2.59) | 1.36× (0.30–2.55) | 1.16× (0.35–2.46) |
| final | `42c5e46e7b57` | 12 | 0/6 | — | — | — |

The first four rounds used intermediate builds. A full disk interrupted `stack` after seven recorded trials.
The earlier `final` sample predates the plugin and billing changes. Its gateway crate and lockfile match `973ad4513`.
In that round, neither build completed all scheduled requests and deliveries. None of the six pairs qualified for comparison.
Of 420 scheduled HTTP requests per build, 93 baseline requests and 32 candidate requests met the deadline.
The [release samples](/benchmarks/gateway-release.csv) include failed trials and full binary digests.
These measurements establish neither a 100× end-to-end speedup nor QP-1 qualification.

The [version 3 comparison](performance/gateway-validation.md) used the same exclusive clients for `5ffd1cae` and `feb92f6b`.
We ran six short pairs and six pairs of 30-minute measurements.
In short runs, the median paired HTTP p95 ratio was 1.13× (0.59–1.70).
In full runs, the median change in timely scheduled HTTP responses was -3.04 percentage points (range -19.06 to +10.94).
The candidate met the latency thresholds in 0/6 runs and the attempted-request threshold in 0/6 runs.
These measurements used a shared host. The 24-hour soak remains open.

The [cancellation study](performance/cancelled-clients.md) kept the gateway fixed for another six pairs.
Each runner made 960 post-run `/ready` probes through its client pool.
The original clients recorded 511 pool timeouts. With replacement after cancellation, the count fell to zero.
The median change in timely scheduled HTTP responses was +3.29 percentage points. Timely full history checks fell from 70,784 to 38,525.
None of the 12 runs passed either QG-02 or QG-03.

The M1 multi-tenant regression test uses a synthetic token and first checks
that the session GET returns HTTP 200. Nine inputs cover seven REST operations.
Room creation cases include requests with and without `tenant_id` and a request with a blank room name.
All nine requests return HTTP 503 and `UNSUPPORTED_MODE`. The WebSocket upgrade returns HTTP 503.

The CLI WebSocket change passed 22 M1 groups and 158 M2 checks.
Two local M2 attempts reached the 45-second client limit, first on mobile and then on Web.
A repeat with the Node.js compilation cache passed with the same limit and gateway binary.
PR #221 passed 24 M1 groups and 158 M2 checks, including authenticated CLI requests and join response ordering.

Regression coverage for PR #150 exercises 40 generated TypeScript observer schedules and two fixed schedules, plus six supported tool runs. The collaboration tests cover subject keys and thresholds in the domain.
A separate [HTTP limit test](guides/roadmap-execution.md#http-request-limits) checks the gateway response and retry delay after a client uses its initial token.
[Historical change](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/150)

The remaining gates include a human pilot with at least five
volunteers and 50 scoped workflow attempts. Qualification Profile QP-1 requires a pinned revision,
three 30-minute trials and a 24-hour soak with an exclusive 2 vCPU and 4 GiB
gateway allocation. The public release gate requires signature verification of
the published artifacts. [Execution standard](guides/roadmap-execution.md) ·
[Testing guide](guides/testing.md)

## Milestone Acceptance

### M1 / P0: Core Collaboration Workflow

Implementation, successful public CI and reproducible acceptance evidence are
linked in the [M1 report](guides/m1-acceptance.md) and
[PR #110](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/110). M1 implementation is **merged** at `dc40ae6bb53f9ad7b88b91122113c24ecbc88646`. Maintainer acceptance ownership remains to be recorded; merge does not establish production release qualification.

Align the gateway, API documentation, Web/mobile clients, and both SDKs around
the supported authentication, room, message, and WebSocket contracts.

Acceptance criteria:

- Document and test the supported authentication flow, including rejected and
  expired credentials, room membership, and denied room/tenant access in the
  documented single-tenant or multi-tenant mode.
- Demonstrate room creation/listing and message send/receive against a running
  gateway using synthetic data; verify WebSocket authentication and reconnect.
- Check client and SDK request/response shapes against gateway routes and the
  served OpenAPI document.
- Specify stable member/message identifiers, conversation or reply references,
  and reconnect/history behavior so humans and agents can reference the same
  work. Verify retries and reconnects do not duplicate accepted messages or
  silently lose acknowledged messages within the supported recovery window.
- Run client/SDK smoke checks against a running gateway in CI. Mock-only tests
  and successful builds do not satisfy this milestone.

### M2 / P0: Governed Human/AI Room Pilot

Validate the core AI-native experience after M1 with one named agent, one
OpenAI-compatible provider configuration, and one read-only MCP tool. Publish
the supported provider configuration, including whether it is local or hosted.
Keep the pilot within the existing trusted, non-production evaluation scope.

Acceptance criteria:

- A human explicitly invokes an agent in a shared room; its identity, progress,
  streamed answer, source-message references, and failure/cancel state are
  visible. Both SDKs can observe the same result through documented contracts.
- Assemble context from the invoking member's authorized room data; reject
  access to other rooms/tenants and test permission revocation. Treat room
  content and tool results as untrusted inputs that cannot expand permissions.
- Restrict the read-only tool to an explicit allowlist and permission scope;
  test denied calls, provider/tool failures, timeouts, and cancellation.
- Record a trace linking the request, context sources, tool call, and answer,
  with latency, token usage, and configured budget limits. Redact credentials
  and private content in public evidence; disclose data sent to the provider.
- Run deterministic synthetic scenarios against a real gateway in CI and
  document an opt-in real-provider smoke check using runtime-injected secrets.
  Publish pass/fail expectations for answers and permission failures; mock
  coverage alone does not establish provider interoperability.

### M3 / P1: Persistence and Tenant Reliability

Validate one documented storage/deployment path before broadening evaluation
to more teams or deployment modes. Carry M1/M2 identity and policy decisions
through restart, recovery, and retained data.

Acceptance criteria:

- Show that room/message data survives a gateway restart with the documented
  persistent storage configuration.
- Verify that HTTP and WebSocket workflows observe consistent room/message
  state.
- Test tenant access boundaries, including rejected cross-tenant requests, with
  the documented feature flags and storage configuration. Apply the same
  checks to agent context, search, and enabled stored artifacts.
- Verify retention, data export/deletion, backup/restore, and failure recovery
  paths, including enabled context/memory/search stores. Retain useful audit
  records without retaining deleted content or credentials.
- Reproduce startup, upgrade/migration, and rollback or restore from the
  documented Compose deployment path; identify supported limits and the
  differences from experimental Helm or multi-node deployments.
- Publish reproducible benchmark methods and measured results with environment
  details and limitations. Set workload and resource/latency targets before
  measuring the end-to-end room/agent path; report failures as well as throughput.

### M4 / P2: Discussion to Documents and Tasks

Demonstrate one complete cross-domain workflow: a synthetic room conversation
or supplied meeting transcript becomes an agent-authored draft, a human reviews
it, and approved tasks return their status to the room.

Acceptance criteria:

- Preserve source-message/transcript references, document revisions, task
  ownership, and workflow status under the same identity and permission model.
- Require human approval before an agent writes shared documents, creates or
  assigns tasks, or performs other external side effects. Test rejection,
  revoked permission, retry/idempotency, and the resulting audit record.
- Verify two-member document edits converge through the documented CRDT sync
  path and survive restart; test conflicts and unauthorized edits.
- Retrieve only authorized room/document context, include source references
  in answers, and verify deletion or permission changes remove stale access.
- Run the discussion-to-draft-to-approved-task-to-room-status scenario against
  the gateway in CI with synthetic data. Document manual transcript input;
  real-time meeting recording remains a separate future capability.

### M5 / P3: Extensions and External-Agent Interoperability

Extend a working collaboration journey through versioned MCP/skills/plugin
contracts and one A2A adapter. Keep external frameworks behind adapters so
Nexus domain rules remain in its DDD application/domain layers.

Acceptance criteria:

- Publish supported extension versions, capability/permission scopes, and
  compatibility tests; isolate credentials and failures between integrations.
- Map external agent discovery, identity, task status, cancellation, and result
  artifacts to Nexus members and room/task references.
- Pin the evaluated A2A specification version and verify a complete handoff
  with one external implementation, including authentication and timeout cases.
- State supported transports and limitations; repository primitives or naming
  alone do not establish protocol conformance.

## Ongoing Maintenance

- Keep `main` reproducible from a fresh checkout and retain Rust, mobile, Web,
  SDK, and documentation checks.
- Keep dependency audit, secret scanning, and private security reporting active.
- Preserve DDD/FSD boundaries and document breaking changes and migrations.
- Keep English and Chinese roadmap priorities and status aligned.
- Track each milestone with its dependencies, scoped work items, and linked
  acceptance evidence. Revisit priorities using reproducible pilot feedback.

## Experimental Areas

These areas exist in the repository but should be treated as evolving surfaces:

- AI provider and MCP integration
- Plugin and skills runtime
- Meeting, document, task, and calendar collaboration domains
- Federation and A2A design work
- Vector search and memory integrations

Broad feature expansion is deferred until the corresponding milestone gates
pass: full meeting audio/video, a general visual workflow builder, autonomous
multi-agent orchestration, cross-instance federation, a public plugin
marketplace, and commercial billing. Existing modules remain experimental
unless their supported workflow has its own evidence.

## Before 1.0

Before a stable release, maintainers should record evidence for:

- Completion of M1–M3 and one M4 workflow with linked end-to-end evidence.
- A documented supported provider/tool matrix and agent permission, approval,
  context, usage-limit, and audit behavior.
- Explicit scope and conformance evidence for any shipped M5 integrations;
  unevaluated extensions remain experimental.
- A stable HTTP/WebSocket and SDK compatibility policy, including deprecation
  timelines and migration guidance.
- Clearly marked experimental crates, endpoints, and integrations.
- A repeatable release workflow with verified container and SDK artifacts.
- Documented deployment requirements, persistence, backup/restore, and upgrades.
- Client and SDK examples validated against the gateway in CI.
- The applicable execution-standard gate reports, named owners/reviewers,
  capacity/support matrix, error-budget policy, and rehearsed rollout/recovery.

The existing release workflow and deployment documentation are a baseline;
successful release and recovery checks are still required.

## Community Feedback

Use GitHub for public planning:

- [Discussions](https://github.com/Wisdoverse/Wisdoverse-Nexus/discussions) for proposals and design questions
- [Issues](https://github.com/Wisdoverse/Wisdoverse-Nexus/issues) for bugs and scoped work items

Use synthetic or redacted examples in public proposals, logs, screenshots, and
benchmark results. Remove personal information, customer/tenant identifiers,
private infrastructure addresses, and credentials before posting. Each scoped
milestone issue should include acceptance criteria and verification evidence.

Security issues must use the private advisory flow in
[SECURITY.md](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/SECURITY.md).
