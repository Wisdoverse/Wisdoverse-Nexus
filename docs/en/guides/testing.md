# Testing Guide

This guide documents the tests and checks that exist in the source-available
repository. Treat it as the source of truth for local verification before a pull
request.

## Test Layers

| Layer | Paths | Purpose |
| --- | --- | --- |
| Rust unit tests | `crates/*/src/**` | Module-level behavior |
| Rust integration tests | `crates/*/tests/**` | Gateway, protocol, and cross-crate behavior |
| Rust benchmarks | `crates/*/benches/**` | Performance investigation, not merge gates |
| Mobile tests | `apps/mobile/src/**/__tests__/**` | Store and app behavior covered by Vitest |
| Web unit tests | `apps/web/src/**/__tests__/**` | Stores and WebSocket client behavior |
| Live gateway | `tests/smoke/`, app smoke suites, SDK live tests | Real HTTP/WS contracts, negative cases, reconnect and retry behavior |
| Browser paths | `apps/web/e2e/tests/**` | Chromium sign-in, room lists and narrow layouts with synthetic HTTP fixtures |
| Web build | `apps/web` | TypeScript and Vite production build |
| Architecture checks | `scripts/check_architecture.mjs`, `scripts/check_architecture.test.mjs` | Static FSD import direction/public API checks and gateway domain dependency checks |
| Solver checks | `tests/models/*.smt2` | Expected invariant and counterexample verdicts for selected models |
| Deployment profile | `scripts/check_m1_deployment.py` | Render-only Helm/Kubernetes controls, external Secret/image references and rejected unsafe M1 configurations |
| SDK build | `sdk/typescript` | TypeScript SDK compilation |
| Documentation | `docs`, `scripts/docs-navigation.test.mjs` | Markdown links and navigation targets in the built site |

## Full Local Gate

`cargo test --locked -p nexis-ai -p nexis-mcp` runs the Rust provider contracts against local HTTP servers with synthetic credentials. These tests cover streaming termination, malformed replies, request counts, and embedding dimensions and indices. The room assistant's live-model evaluation has a separate entry point. [Provider contracts](../design/provider-system-design.md) · [Room assistant evaluation](room-agent.md)

Run this for broad changes:

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo check --locked --workspace
cargo test --locked --workspace
pnpm install --frozen-lockfile --ignore-scripts
pnpm test:architecture
pnpm check:architecture
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
pnpm --filter @wisdoverse/nexus-web exec vitest run
pnpm --filter @wisdoverse/nexus-web build
pnpm --filter @wisdoverse/nexus-sdk build
pnpm --dir docs docs:build
node --test scripts/docs-navigation.test.mjs
```

## Rust Commands

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo check --locked --workspace
cargo test --locked --workspace
```

The Linux/Docker deployment gate installs `PyYAML==6.0.3` and runs
`python3 scripts/check_m1_deployment.py`. It uses a digest-pinned Helm tool
container with no container network and synthetic references. It validates
single-instance/Recreate upgrades, image digest and Secret injection, probes,
non-root execution and resource budgets. Missing Secrets, multiple replicas
and HPA must fail chart rendering. This gate creates no cluster resources and
does not qualify cluster runtime, persistence or scaling. Isolated gateway tests
also verify production configuration, HTTP health probes with HTTPS redirect,
and draining an accepted HTTP response at shutdown.

Focused examples:

```bash
cargo test -p nexis-gateway --test api_integration
cargo test -p nexis-gateway --test boundary_conditions
cargo test -p nexis-protocol
```

The gateway integration tests build requests against `build_routes()` and use
the gateway JWT configuration. Keep examples aligned with the current `/v1/*` route contract.

### Provider and collaboration regression tests

Run the OpenAI, Anthropic and Gemini adapter contracts against a local test server.

```bash
cargo test --locked -p nexis-mcp --test stream_contract
```

The tests check the request path, headers, and JSON body with default and explicit model settings.
They check exact HTTP error statuses and the error message or raw response body.
The OpenAI and Anthropic streams must return two ordered text chunks, one
`Done` and then end. Malformed Anthropic error events must retain their
decoding diagnostics, including the expected length for empty arrays.

For #157, both public Gemini adapters receive responses with multipart text,
no candidates or an empty list. Each adapter must use the requested or
default model and return the expected text and finish reason or a decoding error.

Run the offline checks from the repository root.

```bash
cargo test --locked -p nexis-ai -p nexis-doc -p nexis-calendar -p nexis-task -p nexis-meeting
cargo test --locked -p nexis-gateway --lib router::tests
cargo test --locked -p nexis-gateway --test boundary_conditions --test ws_integration_test
cargo test --locked -p nexis-gateway --features multi-tenant --tests
```

| Behavior | Pass criteria |
| --- | --- |
| OpenAI completion | The registry selects OpenAI and sends the expected bearer header to the local mock. The provider decodes content, model, and finish reason. |
| Document collaboration | A replica reads the revised CRDT content. The saved document retains its version. The sync provider returns the latest bytes and length for each document. |
| Calendar conflicts | Partial overlaps report the exact interval. The test for four weekly occurrences finds a conflict only in the third occurrence. |
| Task workflow | A task keeps its assignee when it completes. Resuming a blocked task clears its block reason and produces no side effects. |
| Meeting media | The video payload remains available until the publisher leaves. The subscriber stays in the room. Routing excludes the sender across mixed subscriptions. |
| Gateway HTTP with default features | The health check returns 200. The gateway returns 400 for a blank room name and 404 for a message to an unknown room. A room read includes the message sent to that room. Ten concurrent authenticated room creates return 201 with ten distinct IDs. |
| Gateway WebSocket with default features | The gateway requires authentication for room operations, acknowledges authenticated heartbeats, and rejects malformed messages. This protocol supersedes the legacy text echo. |
| M1 with `multi-tenant` enabled | The session check returns 200. The gateway rejects M1 room and message requests with 503 and JSON code `UNSUPPORTED_MODE`. It rejects room creation before it validates the room name. A WebSocket upgrade returns 503 with a plain text response. |
| Optional tenant checks | The tests extract the tenant from claims, accept same-tenant access, and reject cross-tenant access with the expected error text. |

CI reruns the gateway API, boundary, WebSocket and small stress tests with a custom JWT issuer and audience.
The [gateway benchmarks](../performance/benchmark-report.md#gateway-load-tests) use the same claims.

In single-tenant mode, keep `api_integration` in its own test process. It checks seven room
operation counters before and after the first successful requests.
The API and boundary tests share request builders in `tests/common`.
The search boundary cases check both `GET` with `q` and `POST` with `query`.
They compare response bodies for successful, blank and rejected queries,
an unavailable service, and errors from the embedding and vector providers.
The live M1 test compares message fields across the HTTP acknowledgement,
room details and history, including a WebSocket reply.

Run `cargo test --locked -p nexis-gateway --test collaboration_integration`
to check the six collaboration routes that changed in #55. The tests send
one-byte, ordinary and 128-byte IDs through the router. Each response must
use the ID in the path, even when the body names another resource.

The `ws_integration_test` target checks delivery to two humans and to
a human and an AI. It also checks room membership and connection replacement.
In single-tenant mode, the loopback join test requires an error for a missing room. It then
creates two rooms over HTTP and checks both WebSocket confirmation IDs.

### PostgreSQL storage contracts

Set `NEXIS_TEST_DATABASE_URL` to a disposable PostgreSQL 16 database.
Use a database role that can create schemas and terminate its own sessions.
Run the storage contracts from the repository root.

```bash
cargo test --locked -p nexis-gateway --features persistence-sqlx --lib db::tests:: -- --ignored --test-threads=1
```

The test schemas share a database-wide advisory lock for room writes.
Run one test at a time to prevent lock contention between tests.
Concurrency checks within each test still run.

### Workflow contracts

Install `PyYAML==6.0.3`. Run `python3 scripts/test_workflow_contracts.py` from the repository root.
The tests read workflow inputs and direct commands without executing those commands.
They check that the PostgreSQL job runs the shared database tests serially (#189).
They also check that readiness uses the build image digest and release notes reuse the SDK receipt (#171).
Publication and live readiness still require release evidence.

### Live OpenAI provider checks

Set an approved `OPENAI_API_KEY` in your local environment. Set
`OPENAI_DEFAULT_MODEL` if you need to select a different Chat Completions model.

```bash
env -u OPENAI_API_BASE cargo test --locked -p nexis-ai --test integration_openai -- --ignored
```

These two tests call OpenAI. The completion test checks for `Hello` and the selected model or one of its snapshots.
The streaming test checks for the digits `1` and `5` and requires a final `StreamChunk::Done`.

## Invariant Checks

Install Z3 4.15.4. Add its `z3` command to `PATH`. Run these checks from the
repository root.

```bash
python3 scripts/check_smt_models.py
cargo test --locked -p nexis-billing request_log_and_daily_usage_commit_together
```

The Rust Test job runs both checks. Record each model's ordered verdicts in
`tests/models/expected.txt`. A verdict of `unsat` rules out a violation under the
model's assumptions. A verdict of `sat` identifies an expected counterexample.
The results apply only to the encoded assumptions and properties.

The context window model for #166 relates cumulative token release to the
reference loop's saturating subtraction. For nonnegative token weights the
model proves prefix equivalence and the token total after removal and append.
Two 3-token messages can exceed a 4-token window because truncation keeps
the last old message. Subtracting a prefix worth `usize::MAX` from a saturated
total would also hide a retained token. The manager recounts the suffix
in this case. Rust tests check the implementation against repeated removal.

A room context uses one deterministic ID for lookup, append and deletion.
The manager derives this ID from the exact room name on every call.
Previously, deletion removed an entry by the UUID text but creation had
indexed it by the room name. The next append could return `NotFound`.
A single context map removes the stale reference. Directly created contexts
keep their independent version 4 IDs, even with room metadata.
The argument assumes distinct generated IDs.

Summarization borrows the old prefix until the provider returns.
Cancelling that wait leaves the stored messages intact. A successful response
replaces only the selected prefix. An explicit provider failure still truncates
the old history and returns `SummarizationFailed`.
The manager holds its write lock while the summary is pending.
Run `cargo test --locked -p nexis-context --features metrics` to check the lifecycle and fallback counters.

The in-memory room repository keeps metadata, invitations, history and
retry records under one lock. A writer can wait before taking the lock.
After acquisition, it completes the mutation without another suspension.
Cancelling a waiting delete therefore leaves all four unchanged.
An HTTP disconnect can leave the gateway's deletion task running.
Large in-memory exports hold the read lock while copying records,
so writes to other rooms can wait.
The `cancelled_deletion_preserves_the_complete_room` test also checks
the subsequent retry and a completed deletion.

The `room_lifecycle.smt2` model follows one room and a message with its
retry key. Every invitation and message requires a live room.
Each retained key requires its message. The model checks the empty state
and preservation across operations. It finds a counterexample when deletion
stops between metadata and history removal. This proof assumes atomic
mutations in one repository. It excludes process failure, PostgreSQL and
the separate assistant cleanup.

The billing property test uses a temporary SQLite database. It checks the
request log and daily usage totals after each generated write or database
rejection. The implementation and its database behavior have separate test
evidence from the solver models.

### Lean proofs

Install the Lean version in `tests/lean/lean-toolchain`. Use Node.js 24 for the history and search comparisons.
Run the following command from the repository root.

```bash
bash scripts/check_lean.sh
```

The **Lean Invariants** job builds each [proof module](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/main/tests/lean) in a temporary directory.
The compiler treats warnings as errors.
The runner checks each theorem's transitive dependencies against `propext`, `Quot.sound` and `Classical.choice`.
The compiler also generates helper theorems. The runner includes them in its counts.

The first five rows cover the 11 SMT models, including their counterexamples.
The Lean proofs also cover lists and traces of arbitrary finite length where indicated.

| Module | What Lean checks | Evidence from the implementation |
| --- | --- | --- |
| `Rooms` | Atomic room changes, first-match indexing, monotone expiry with tied timestamps and [counts after pagination](../performance/postgres-room-pages.md) | `cancelled_deletion_preserves_the_complete_room`, `retries_and_room_history_match_scan_model`, `paginates_visible_rooms_with_explicit_invitation_counts` |
| `Accounting` | Queue conservation, decreasing retry budget, connection permits, delayed gauge additions and [one-to-one message IDs](roadmap-execution.md#local-room-workload) | `repeated_task_ids_count_each_accepted_task`, `pool_metrics_follow_entries_across_managers`, `test_only_first_valid_ack_can_claim_an_id` |
| `Context` | Prefix eviction equals repeated removal. Saturated totals require a recount. A recent selection retains the requested suffix. | `truncation_matches_repeated_front_removal`, `summary_replaces_only_the_selected_prefix` |
| `Providers` | Discovery returns the total and ordered page of matching rows, including duplicates. Unique valid indices fill all slots. Output stops after the first terminal event. | `query_matches_reference`, `decode_matches_index_lookup`, `first_terminal_item_preserves_the_delta_prefix_and_discards_the_tail` |
| `Clients` | One queue entry per visit has at most one outstanding replay or observed confirmation. Indexed history merge equals ordered scanning. Stale completions preserve the current state. | Shared history and search tests, plus Web retry tests |
| `Budgets` | An active run keeps a terminal cursor within 512 events. Retry counts and backoff obey their bounds. | `event_budget_reserves_the_final_cursor`, `http_provider_honors_retry_budget` |
| `Cli` | A new destination requires a matching join response after any finite sequence of unrelated frames. | M1 room command and response order tests |
| `Meeting` | Grouped and flat media stores preserve the same observations across publish, subscribe and leave operations. | Meeting router tests for publication, subscription and departure |
| `Observer` | The SDK cursor increases on delivery. Ordered fresh batches arrive in full. HTTP 429 waits respect their respective budgets. | TypeScript and Python agent observation suites |
| `Calendar` | Two half-open ranges overlap exactly when they share a time. Empty and reversed ranges share no time. | `overlap_matches_half_open_membership_for_all_endpoint_orders` checks 256 combinations across a leap second. |
| `Time` | Signed durations round-trip within the wire limits. Legal clock components round-trip through second 60. | `duration_wire_range_is_inclusive` and `clock_preserves_the_last_nanosecond_of_a_leap_second` |
| `Workflow` | Completion from Created requires assignment and start. A sequential command trace returns at most one terminal notification. | `state_machine_matches_every_status_pair_and_notification` checks all 36 pairs. `blank_block_reason_leaves_task_unchanged` checks the rejected command. |
| `Context` | A fixed-size memory window keeps the latest entries after any number of pushes. A byte boundary computed from scalar widths retains exactly the requested prefix. | `push_retains_the_suffix_of_each_input_prefix` and `snippet_keeps_the_first_500_unicode_scalars` |
| `Registry` | The first insertion wins until removal. Only the first removal returns a value for teardown. A repeated vector ID can appear in both result lists. | `concurrent_registration_keeps_one_winner`, `removal_calls_teardown_once_per_registration`, `first_registration_wins_until_its_key_is_removed` and `delete_batch_matches_ordered_removal_from_a_set` |

The runner uses `Clients.indexedMerge` to predict message positions for 961 pairs of histories.
It compares the predictions with the TypeScript function that Web and mobile share.
Each history contains zero to four messages with IDs from `a` and `β`.
The original position distinguishes messages with the same ID.

The search check compares `Clients.complete` with the shared TypeScript state update.
It submits the same text three times. Each request finishes once, after submission.
The 15 event orders and eight success or failure assignments give 120 traces and 720 state checks.
A new submission clears previous hits and starts loading.
Only the latest request can publish hits, publish an error or finish loading.

Each store creates a fresh symbol for every submission.
Until the next submission, the current symbol stays fixed.
An older completion fails the identity check and cannot change the state.
`stale_completions_ignored` extends this step to any finite sequence of older replies.
Using the query as the identity fails when the user repeats it.
The model assumes sequential state updates. It does not prove that the network will deliver a reply.

Reviewers also compare the models with the source manually.
Lean does not verify the Rust, TypeScript or Python binaries.
The calendar uses timestamp order. The clock proof covers arithmetic on components.
The workflow models blank input as a Boolean and counts returned effects. Delivery requires a separate check.
The registry model assumes atomic map operations and stable keys. It shows why checking a name before initialization alone lets two registrations succeed.
The plugin manager also checks the name when inserting. Initialization can run twice.
The Rust tests check teardown calls. The proofs do not cover cancellation or external effects of plugin hooks.

For example, the queue proof assumes that a worker completes only pending work.
The gauge proof assumes exact additions and excludes absolute writes.
The observer uses whole milliseconds. An input sequence of `[2, 1]` can drop event 1.
The live tests check transport, persistence and timing separately.

## Node Workspace Commands

```bash
pnpm install --frozen-lockfile --ignore-scripts
pnpm --filter @wisdoverse/nexus-web exec vitest run
pnpm --filter @wisdoverse/nexus-web build
pnpm --filter @wisdoverse/nexus-sdk build
```

The architecture checker inspects relative TypeScript imports in Web/mobile
source modules and transport/storage/runtime dependencies in gateway domain
modules. It excludes tests and declaration files. It is a static boundary check,
not proof of complete FSD/DDD compliance or runtime behavior. CI runs both the
checker behavior tests and the repository check in its Node job.

## Mobile Commands

The mobile app is Expo-managed. Dependency upgrades must pass Expo compatibility
checks.

```bash
pnpm --filter @wisdoverse/nexus-mobile exec expo install --check
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
```

## Live gateway contracts

Follow the [M1 setup](core-collaboration.md#m1-acceptance) and run:

```bash
NEXIS_SMOKE_PYTHON=<prepared-python> bash scripts/m1_smoke.sh
```

The script builds a locked gateway and SDK and launches an isolated process.
The runner exercises actual Web/mobile adapters and both SDKs with synthetic
credentials, validates served OpenAPI responses, and checks access, expiry,
retry deduplication and recovery. Retain `artifacts/m1/summary.json` and sanitized
logs with the tested revision. The [M1 report](m1-acceptance.md) separates these
results from broader deployment, coverage and performance targets.

The M1 runner also connects the CLI to a synthetic WebSocket peer on loopback.
The peer sends an unrelated room confirmation and a message in both orders
before it accepts or rejects the requested join.
The test requires exactly one send to the accepted room and zero sends after rejection.
Both outcomes must then join the recovery room.

### Smoke artifact regression test

Run this test from the repository root.

```bash
python3 -m unittest discover -s tests/smoke -p 'test_smoke_support.py'
```

The M1 job runs this test with synthetic subprocesses before the live checks.
Each Python runner removes its previous summary and logs at startup.
The M1 client tests select the collaboration scenario. M2 selects the agent scenario.
A timeout stops the client process group on Linux and records the failure in the current log.
If a build fails before the Python runner starts, disregard the previous reports.

## Search responses

Web and mobile post `query` and `limit` to `/v1/search`. The default limit is 20.
The [initial Web client](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/82663c4/apps/web/src/features/search/searchStore.ts) expected an array.
The gateway returns `query`, `results` and `total` in an object.
The old Web list tried to call `map` on that object. Even a successful empty response removed the search form.

Both clients validate the response before displaying it.
They keep the result order and show each message's `content` as its title.
Web links a message to its room only when `room_id` is present.
The clients also accept the earlier arrays of messages, rooms and members.
A malformed row fails the response. HTTP 503 with `SEARCH_UNAVAILABLE` means the service is not configured.

Run both clients' search tests from the repository root.

```bash
pnpm --filter @wisdoverse/nexus-web exec vitest run src/features/search
pnpm --filter @wisdoverse/nexus-mobile exec vitest run src/features/search
```

The browser check used the gateway router with a local synthetic `SearchService` and the default gateway.

| Chromium observation | Result |
| --- | --- |
| `build_routes_with_search` returned two messages | [One room link and one unlinked message](/verification/search-messages.png) |
| The earlier two-hit response arrived after a newer empty response | The empty result stayed visible |
| The default gateway returned HTTP 503 | [Service unavailable](/verification/search-unavailable.png) |

A separate Node.js 24 check used the mobile HTTP client and search store against both local routers.
The configured route returned two messages, zero messages and two messages on successive requests.
The default route returned HTTP 503 each time. This check did not run the native interface.

These checks do not enable a search provider. The default gateway returned HTTP 404 for `GET /v1/members`.
The member fixtures below do not establish a live directory contract.

## Web browser paths

Run these commands from the repository root.

```bash
npm ci --ignore-scripts --prefix apps/web/e2e
(cd apps/web/e2e && npx playwright install --with-deps chromium)
(cd apps/web/e2e && npx playwright test)
```

Playwright starts the Web development server.
Three Chromium tests use synthetic HTTP fixtures for sign-in, rejected tokens, room lists and member details.
The separate gateway suite checks real requests.
If browser or Expo metadata downloads fail, record the restriction.
Link to the public CI result.
Offline metadata alone cannot verify compatibility.

Check keyboard focus separately from the visible area of each control.
After you open the room form, press Tab to reach Room name.
Press Shift+Tab to return to Create Room.
The narrow test checks the focused element and its outline on both steps.
For a manual check, repeat the steps with forced colors and inspect Logout in the dark top bar.
Use the session fixture with a user to show Logout.

| Keyboard focus at 390 × 844 | Before | After |
| --- | --- | --- |
| Room name | [Hidden outline](/verification/focus-name-before.png) | [Browser outline](/verification/focus-name-after.png) |
| Logout | [Border only](/verification/focus-logout-before.png) | [Separate outline](/verification/focus-logout-after.png) |

At 390 CSS pixels, the old 240-pixel navigation left only 150 pixels for the page.
The room name input had a viewport intersection ratio of 0.734.
Require full visibility for the navigation links, Logout, the input and both form buttons.
Check all four member cells at widths of 320, 390, 768 and 769 pixels.
Use a long email address to test both sides of the layout change.

| Chromium at 390 × 844 | Before | After |
| --- | --- | --- |
| Create a room | [Clipped form](/verification/web-rooms-390-before.png) | [Visible controls](/verification/web-rooms-390-after.png) |
| View members | [Clipped table](/verification/web-members-390-before.png) | [Four columns](/verification/web-members-390-after.png) |

For changes to shared list styles, compare Rooms, Members and Search at desktop and narrow widths.
Use the same fixtures for loading, empty, populated and error states.

For this extra manual check, copy the successful login case in `apps/web/e2e/tests/auth-and-rooms.spec.ts`.
Use Playwright's `page.route` to supply the following JSON responses in both builds.

| Request | Populated response |
| --- | --- |
| `GET /api/v1/rooms` | `{"rooms":[{"id":"room-1","name":"Review room","topic":"Design"}],"total":1}` |
| `GET /api/v1/members` | `[{"id":"member-1","name":"Example","email":"reader@example.com","role":"member"}]` |
| `POST /api/v1/search` | `[{"type":"room","title":"Review room","id":"room-1"}]` |

Keep the request pending to capture the loading state.
Return `{"rooms":[],"total":0}` for empty Rooms and `[]` for empty Members or Search.
Return HTTP 503 for each error state.
Return HTTP 201 and `{"id":"room-1","name":"Review room"}` for `POST /api/v1/rooms`.
Search for `Review` to trigger the search request.

Check room creation, retry, the invitation dialog and search results.
Wait for transitions to finish before comparing screenshots, computed styles and the accessibility tree.

## Documentation Commands

```bash
pnpm --dir docs docs:build
node --test scripts/docs-navigation.test.mjs
```

Keep VitePress dead link checks enabled for Markdown.
The navigation test checks links in the generated HTML, including the language menu and sidebar.
It checks file targets. It does not check page fragments or external services.

The English and Chinese sites have different paths and coverage.
The language menu opens the selected home page.
For the same topic, use the translation link at the start of the [roadmap](../roadmap.md) or [execution guide](roadmap-execution.md).

## Authentication configuration

Set a nonblank `JWT_SECRET` for production (`NEXIS_ENV=production`); the gateway
fails startup when it is missing or blank. Development can generate an
ephemeral secret, which cannot validate externally issued tokens unless the
matching secret is configured. Keep secrets out of source, logs, and test
artifacts; use synthetic credentials for local and CI verification.

Mobile startup restores a saved token only after validating it through
`/auth/session`. A rejected token is removed; a network failure leaves the
session available for retry. The loading gate prevents protected screens from
appearing before restoration finishes, and logout cannot be overwritten by a
late restoration response.

## Audits

```bash
pnpm audit --audit-level moderate
npm --prefix apps/mobile audit --audit-level=moderate
npm --prefix docs audit --audit-level=moderate
npm --prefix apps/web/e2e audit --audit-level=moderate
```

Rust advisory checks require `cargo-audit`:

```bash
cargo audit
```

## Benchmarks

Benchmarks are for investigation and capacity planning. Include hardware,
commit SHA, and exact commands when sharing results.

```bash
NEXIS_RATE_LIMIT_RPM=20000 cargo bench --locked --workspace
cargo bench --locked -p nexis-gateway --bench websocket_connections
NEXIS_RATE_LIMIT_RPM=20000 cargo bench --locked -p nexis-gateway --bench message_throughput
cargo bench --locked -p nexis-gateway --bench routing
```

## Pull Request Evidence

Include the commands you ran and the result in the PR description. If a command
is skipped, explain why it was not relevant to the change.
