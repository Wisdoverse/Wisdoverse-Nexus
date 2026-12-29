# Roadmap Execution Standard

This guide makes the [roadmap](../roadmap.md) actionable through scoped work,
accountability, measurable gates, and reproducible evidence. It applies to the
planned M1–M5 capabilities within the project's documented evaluation scope.
The [Chinese guide](../../zh-CN/guides/roadmap-execution.md) tracks the same rules.

## Baseline and Proposed Gates

The targets below are **proposed Nexus targets awaiting qualification**.
Observed values, owners, and completion evidence remain unassigned until
recorded in a work item. Public engineering references inform the process;
these numbers are project choices and are not a company certification or SLA.

| Area | Current repository check | Planned addition |
| --- | --- | --- |
| Build and correctness | Rust format/Clippy/workspace tests, mobile checks, Web/SDK/docs builds, M1 live-gateway and browser jobs | Extend qualified contracts and profiles as supported behavior grows |
| Coverage | Workspace line coverage floor is 60% in CI | Retain that floor; add at least 80% coverage of changed executable lines in auth, tenant, tool/approval, and persistence paths, plus mandatory behavior tests (RD-004, RD-008, RD-012) |
| Security | Dependency/advisory, license, secret, CodeQL, and container checks | Permission-revocation, context leakage, prompt-injection, and side-effect approval tests (RD-005, RD-007, RD-010, RD-015) |
| Performance | Benchmark entry points and generic gateway metrics exist | Versioned end-to-end load profile, SLI instrumentation, budgets, and regression gates (RD-008, RD-012) |
| Release | Tag-triggered container/SDK workflows, container SBOM/provenance configuration | Verify published artifacts, qualification evidence, upgrade/recovery, and staged enablement (RD-011, RD-012, RD-016, RD-020) |

New gates become enforced only after their measurement and CI work lands.
Coverage does not replace observable behavior checks. Confirm every required
scenario has an executable test target in CI; a test file's presence is
insufficient evidence of execution. Preserve the current checks while adding
new ones. Record reviewed advisory exceptions with a responsible role, reason,
mitigation, and expiry or upstream re-evaluation condition.

## Execution Packages

RD-001–RD-004 implementation is **merged**, with passed automated evidence in
[PR #110](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/110) and the
[M1 report](m1-acceptance.md). RD-005–RD-008 have local synthetic evidence and one [real-model smoke result](room-agent.md). Model quality across the evaluation set and reviewer acceptance remain open.

RD-009 implements a [single-writer PostgreSQL profile](durable-rooms.md) for rooms and retained assistant runs. Its drills cover acknowledged effects, interrupted runs and restore into empty storage. They also exercise scoped export and erasure toward RD-010 and RD-011. The [backup command and drill](durable-rooms.md#back-up-and-restore) verify a local recovery point between two acknowledged writes.
The [PostgreSQL page comparison](../performance/postgres-room-pages.md) covers ordered room lists, visibility and invitation counts for RD-009.
Multi-tenant isolation, additional indexes, deployed backup schedule validation, capacity and release gates remain open.

The `nexis-doc` domain library applies Yrs V1 updates and exports full state, including pending edits and deletions.
It accepts legacy empty snapshots and retains the older client identifier range with `small-client`.
The Yrs 0.28.2 integration replays pending changes once in the same write transaction.
The usual ordered path applies the update once.
Remove this compatibility step after a released Yrs version passes the cross-client regression. [Upstream pending-update fix](https://github.com/y-crdt/y-crdt/pull/780)

Inspect state before retrying an application error. Yrs can change state before it returns an error.
The library tests cover the codec and replica state. Observer registration remains a placeholder.
The regression for #167 tests all 24 delivery orders of four dependent edits.
For each order, it restores a snapshot at each of five boundaries and applies the remaining edits.
All 120 restores must match the reference text and leave no pending updates.
Run `cargo test --locked -p nexis-doc --lib cross_client_dependencies_integrate_after_reordering` to repeat the check.
RD-014 still requires service authorization, durable revisions, and the collaboration workflow.

Human DRI and
acceptance-reviewer assignments remain unrecorded; responsibility names below
are proposed roles, not completed governance assignments. A maintainer assigns one publicly identified directly responsible
individual (DRI) and an appropriate reviewer before a package becomes Ready.
These are local planning IDs, not existing GitHub issue numbers. Split packages
into small, independently reviewable PRs and link them from the work item.

| ID | Milestone | Primary responsibility | Dependency | Required exit evidence |
| --- | --- | --- | --- | --- |
| RD-001 | M1 | Protocol / Gateway | None | Auth, room membership, HTTP/WS error and payload contracts; supported-mode matrix |
| RD-002 | M1 | Clients / SDKs | RD-001 | One room/message workflow exercised by Web, mobile, TypeScript, and Python |
| RD-003 | M1 | Gateway | RD-001 | Message IDs, replay window, ordering, retry/idempotency, and reconnect failure tests |
| RD-004 | M1 | Test infrastructure | RD-002, RD-003 | Fresh-checkout live-gateway CI with discoverable test targets and contract fixtures |
| RD-005 | M2 | AI / Security | RD-004 | Context selection and revocation tests that reject cross-room/tenant access |
| RD-006 | M2 | AI / Clients | RD-005 | Named agent run with progress, streaming, sources, cancel, and terminal states |
| RD-007 | M2 | Tools / Security | RD-005, RD-006 | One read-only MCP tool, allowlist, authorization at execution time, and failure cases |
| RD-008 | M2 | AI evaluation | RD-006, RD-007 | Versioned evaluation set, provider smoke evidence, hard run budgets, and usage reporting |
| RD-009 | M3 | Storage | RD-004, RD-006 | Versioned persistence schema and crash/restart tests for acknowledged state |
| RD-010 | M3 | Security / Storage | RD-005, RD-009 | Tenant isolation and retention/export/deletion across enabled stores and indexes |
| RD-011 | M3 | Platform | RD-009, RD-010 | Backup/restore and upgrade/migration rehearsal with measured recovery times |
| RD-012 | M3 | Reliability | RD-008, RD-010, RD-011 | Load/soak report, resource limits, SLI dashboard/alerts, incident and recovery runbooks |
| RD-020 | M3 | Release engineering | RD-011, RD-012 | Published container/SDK fresh-install checks, digest/provenance verification, and release gate report |
| RD-013 | M4 | Collaboration / AI | RD-008, RD-012 | Drafts and retrieval with source references and shared permission checks |
| RD-014 | M4 | Documents | RD-012 | Two-member CRDT convergence, conflict, unauthorized-edit, and durable revision tests |
| RD-015 | M4 | Tasks / Security | RD-013, RD-014 | Human-approved task/document writes, rejection, revocation, and idempotency evidence |
| RD-016 | M4 | Clients / Test infrastructure | RD-013, RD-014, RD-015 | Complete room-to-draft-to-approved-task-to-room-status scenario and pilot report |
| RD-017 | M5 | Extensions | RD-008, RD-016 | Versioned MCP/skills/plugin contracts, capability scopes, credential/failure isolation |
| RD-018 | M5 | Agent interoperability | RD-017 | A2A version decision and identity/discovery/task/cancel/artifact mapping |
| RD-019 | M5 | Interoperability testing | RD-018 | One external implementation passing supported transport/auth/timeout conformance cases |

The critical path to the first product evaluation is RD-001 → RD-002/RD-003
→ RD-004 → RD-005 → RD-006/RD-007 → RD-008. Storage design can start earlier;
expanded deployment and M4 remain gated by M3 evidence. Scope and effort
estimates are recorded after dependencies and capacity are understood. Delivery
dates require an assigned owner and reviewed estimate.

## Work Item Lifecycle

Use the [roadmap work item template](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/.github/ISSUE_TEMPLATE/roadmap_work_item.md)
to record Planned → Ready → In progress → In review → Validated → Released.
A Blocked item records its dependency or failing gate and next action. Validated
means the specified acceptance checks passed on an identified commit; Released
also requires verified published artifacts and the applicable rollout checks.

Before Ready, record:

- The user/operator outcome, in-scope behavior, non-goals, dependency IDs, DRI,
  reviewer, and affected DDD/FSD boundaries.
- Contract examples and design decisions for identity, schema/protocol changes,
  data flow, permissions, compatibility, and migration where relevant.
- A reproducible verification plan with positive, negative, failure, and recovery
  cases; exact profile, target, measurement window, and expected result.
- Resource/token/cost budgets, operator risks, and rollback or disable strategy
  for changes that affect running services or durable state.

Before Validated, record:

- The reviewed PR and commit, green applicable required checks, and independently
  reproducible behavior evidence. Scale verification to the change: documentation
  uses build/link checks; behavior changes need appropriate regression tests.
- Updated contracts, client/SDK examples, changelog, and migration notes.
- Operational signals, failure handling, and rehearsal evidence appropriate to
  the affected runtime/data path.
- Observed gate values and unresolved risks. Target changes require a versioned
  rationale and fresh evaluation; retain the earlier failure evidence.

## Merged changes and hosted checks

The [merge records](/verification/roadmap-checks.csv) cover 14 changes from #227 through #231 and #233 through #241.
The last commit of each pull request (PR) and its squash commit have identical Git trees.
All 355 reported PR checks passed at merge.
The first Rust test run for #229 failed when the gateway could not bind a port.
A repeat on the same commit passed. [PR #230](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/230) removed the port handoff from those tests.

The CSV also gives the GitHub Actions run IDs for all 61 successful push workflows on the 14 squash commits.
A blank benchmark field means the changed paths did not trigger that workflow.
Five [benchmark runs](../performance/benchmark-report.md) retained results despite failures in the optional storage step.
These checks do not establish human approval or production acceptance.

At `7dac2f9578`, [main CI](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52270720638) passed 24 M1 groups, 158 synthetic M2 cases and 15 M3 recovery scenarios.
We checked the four archive digests and the source revision in each report.
The room and assistant drills restored data into empty databases in 8.356 s and 3.013 s, respectively.
The scheduled backup check remained `NOT_RUN`.

## Gateway changes and line coverage

The [line data](/verification/gateway-line-hits.csv) cover selected additions and replacements under `crates/nexis-gateway/src`.
The default jobs ran `cargo llvm-cov --workspace --lcov --output-path lcov.info`.
At `feb92f6`, coverage for the workspace was 85.85% (13,375 of 15,580 lines).
The CI floor is 60%.

| Revision | Profile | Changed lines | Lines with counters | Lines hit |
| --- | --- | ---: | ---: | ---: |
| [31d9033](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52178188043) | `default` | 21 | 8 | 8 |
| [232c93a](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52183724944) | `default` | 10 | 0 | 0 |
| `63fa273` | `sqlx` | 10 | 0 | 0 |
| [aea0859](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52186722560) | `default` | 116 | 111 | 111 |
| [feb92f6](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612267) | `default` | 38 | 35 | 35 |

For each merge, compare its source to its first parent with `git diff -U0`.
Exclude `tests.rs` files and the final `#[cfg(test)] mod tests` blocks.
Match each added line number and path to the `DA` records in the LCOV report.
In the CSV, a blank `hits` field means the report has no counter for that line. A zero means the tests never executed that mapped line.

The local `sqlx` run used the same tree as `232c93a` and enabled `persistence-sqlx`.
Neither profile assigned line counters to the ten changed SQL lines.
[Seven changes to the query](../performance/postgres-room-pages.md) each caused the unchanged property test to fail.
The 80% changed-line target remains unverified for persistence.

## Historical regression coverage

The public history through `5ffd1ca` contains 30 commits. Five subjects and 25 entries in squash commit messages use the Conventional Commit `fix` type.
These counts include repeated descriptions. For example, the title of PR #150 mentions recovery, and its body lists nine fixes.

| Change | Behavior or scope | Executable evidence |
| --- | --- | --- |
| #49, #155 | Member identifiers preserve every segment. JSON and text parsing accept the same grammar. | Protocol properties `identifiers_preserve_all_segments` and `json_and_text_recognize_the_member_id_grammar` |
| #55 | Gateway JWT and routing compatibility, Gemini HTTPS and parsed URLs, and CLI lint. | Gateway test suite, CodeQL workflow, and strict Clippy |
| `d41773f`, #63, #108, #111, #119, #150 | Dependency, compiler, lockfile, Expo, and gateway image maintenance. | Locked builds, Expo compatibility checks, and dependency or image audits for affected artifacts |
| #110, `105e294` | Concurrent callers share one credential read and validation per attempt. A later attempt restores the saved session after transient network failures. | The mobile session test checks 39 generated schedules with simulated authentication. |
| #110, `105e294` | During graceful shutdown, each accepted HTTP request receives its complete response. | `shutdown_delivers_all_accepted_http_responses` checks every release order for one to four accepted loopback requests. It verifies the complete response for each request ID in all 33 orders. |
| #150 | SDK observation preserves event order and cursors. It paces requests and honors `Retry-After` within the observation budget. | `scripts/m2_smoke.sh` runs Python generated traces and 40 TypeScript virtual-clock schedules. The TypeScript tests also keep the fixed timing and cancellation cases. |
| #112, #150 | Gateway event and tool limits and the collaboration domain rate-limit policy. | `event_budget_reserves_the_final_cursor` checks the final cursor, byte limits, and terminal state. Generated agent runs check tool accounting with and without `room_history`. Collaboration domain tests check policy thresholds and key identity. The fixed HTTP test calls the policy directly. |
| #150 | The provider smoke receipt retains terminal status, failure classification, usage, latency, and cleanup evidence. | `scripts/m2_smoke.sh` checks generated terminal receipts with synthetic HTTP responses. The opt-in live-provider smoke checks a configured model. |
| #150 | PostgreSQL write locks and recovery SQL. The smoke receipt counts each room and member pair once across owners and invitations. | Fixed storage tests, the membership revocation property, and M3 recovery drills. `scripts/m3_smoke.sh` compares generated counts in temporary PostgreSQL tables with a set model. |
| #150 | Qdrant replay preserves finite vector components from legacy and current records. | Vector property `legacy_and_current_dense_vectors_preserve_finite_components` |
| #150 | Each committed request log contributes once to daily usage. A failed transaction changes neither table. | SQLite property `request_log_and_daily_usage_commit_together` |
| #154, #156 | Expired retry keys form a prefix of acceptance order. Discovery counts all filtered matches before returning a page. | Rust scan-model properties and Z3 models for expiry and discovery |
| #157 | A stream ends at its first terminal result. A successful embedding batch fills each input position once. | Rust stream and embedding properties, adapter tests, and two Z3 models |
| #157 | Gemini adapter type separation, textless completion, and provider connection isolation. | Generated text prefixes and three textless completion forms across both public Gemini adapters. Fixed contract tests for distinct public types and connection isolation. |
| #166 | A single scan and drain selects the same prefix as repeated front removal and keeps the last old message. | Rust finite enumeration and the `context_window_eviction.smt2` model, including a two-message window counterexample. |
| #169 | Room handler availability counts successful and unavailable completions. Zero counted traffic produces no ratio. | Promtool 2.48.0 runs 64 generated counter cases and five existing fixed cases. |
| #171 | Registry lookup returns the exact requested version or confirms its absence. Invalid replies and temporary failures stop the lookup. | The SDK release tests check 52 generated version maps and 17 invalid or failed responses. |
| #196 | Each sampled request exports one root HTTP span with its own correlation ID. Query values stay out of the export. | A loopback collector checks three requests after the gateway handles SIGTERM. |
| #167 | Dependent edits survive delivery in any order for the four-edit fixture. | `cross_client_dependencies_integrate_after_reordering` checks 24 orders and 120 restores. |
| #170, #186 | Mention boundaries preserve the prompt. Duplicate task IDs count separately. | `matches_mention_case_and_order_without_matching_prefixes`, `repeated_task_ids_count_each_accepted_task`, `dropping_queue_drains_accepted_work_and_releases_service` |
| #171, #189 | Readiness uses the build digest. Release notes use the publication receipt. The database test harness runs serially. | `scripts/test_workflow_contracts.py` checks direct workflow commands. All three checks failed on the earlier workflows. |
| #197, #200 | Custom JWT claims must work in the fixtures. Unsupported tenant mode must reject room operations. | CI reruns four gateway suites with custom claims. The [benchmarks](../performance/benchmark-report.md#gateway-load-tests) also check these claims. `multi_tenant_core_rest_rejects_room_operations` and `multi_tenant_core_websocket_rejects_upgrade` check rejection. |
| #203, #205 | Old room visits cannot replace current messages. Retry snapshots skip acknowledged messages. | `testMessageHistory`, Web queue schedules and `Clients.lean` |
| #208, #210 | Cancelling a lock wait preserves the room and the connection capacity. | `cancelled_deletion_preserves_the_complete_room` and `canceling_lock_wait_preserves_membership_and_slots` |
| #211, #212, #213 | Provider retries stay bounded. Unicode completion keeps its prefix. A room switch needs a matching response. | `http_provider_honors_retry_budget`, `completion_replaces_only_the_prefix_after_unicode_whitespace` and `cli_join_order_checks` |
| #216, #217 | Pending summaries preserve the previous conversation. Provider selection and registration can finish together. | `cancelling_a_pending_summary_preserves_existing_messages` and `queued_selection_registration_and_lookup_all_complete` |
| #161, #214, #227, #228 | Different writes cannot claim the same message ID. The first valid acknowledgement owns it, including during warm-up. | `test_only_first_valid_ack_can_claim_an_id` and `Nexus.Qp1Ack.from_empty` |
| #110, #197, #229 | A successful benchmark command must report one timing for each of the nine gateway cases. | [Gateway benchmark results](../performance/benchmark-report.md) |
| #196, #214, #230 | The gateway announces its address after binding. On Unix, it registers shutdown handlers before that announcement. | `an_occupied_address_fails_before_reporting_a_listener` and `shutdown_signals_work_as_soon_as_the_gateway_announces_its_address` |
| #231 | Visibility precedes pagination. Invitation counts include each explicit invitation exactly once. | `paginates_visible_rooms_with_explicit_invitation_counts` and `pageBeforeVisibilityCounterexample` |
| #188, #233 | Stateless join and leave previews preserve path IDs and their existing wire responses. | `collaboration_round_trips_path_ids` |
| #234 | HTTP refill credit uses whole seconds. A full bucket cannot exceed capacity after a refill. | `refill_and_retry_match_whole_seconds` and the [HTTP boundary](#http-request-limits) |
| #235 | Overlapping requests own different clients. History latency includes JSON decoding. | `test_overlapping_requests_use_distinct_clients_and_return_them` and `test_history_deadline_includes_json_decoding` |
| #237 | The browser test reached room controls and member details at the tested narrow widths. | [Browser regression](testing.md#web-browser-paths) |
| #238 | Check focus and the outline separately from control visibility. | [Tab and Shift+Tab](testing.md#web-browser-paths) |
| #239 | Keep ordered messages and optional room links. Ignore superseded success and error replies. | [Store and browser checks](testing.md#search-responses) and the [Lean comparison](testing.md#lean-proofs) |
| [#240](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/240) | The language menu and decision index link to files in the built site. | [Generated navigation test](testing.md#documentation-commands) |
| [#241](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/241) | A valid acknowledgement keeps its ID and history obligation even if validation finishes late. | `test_write_ack_owns_id_even_after_deadline` |

For #228, a local comparison used all six orders of three sequences and three possible IDs per write.
The 162 schedules gave 486 observations. The version 2 runner disagreed with the model 180 times. Version 3 matched all observations.
This comparison used a synthetic HTTP transport and valid responses. The finite check cannot establish equivalence for all inputs.

The #169 cases cover all seven counted room operations, ignored traffic, and ratios around the 5% alert threshold.
Removing the positive-denominator guard in a temporary rule copy produced NaN in two fixed and 15 generated zero-traffic cases.
The gateway test also checks every operation counter after each success and each HTTP 503 response.
It closes a lazy PostgreSQL pool before the first query. This exercises the handler error path without a live database.
Run `cargo test --locked -p nexis-gateway --features persistence-sqlx --test api_integration`.
Run the #196 process test on Unix with `cargo test --locked -p nexis-gateway --features otel --test otel_integration`.

The old test reserved a port and released it before starting the gateway.
Another listener could take that port. The gateway also announced the requested address before binding.
The process tests now use port zero and read the actual address from the child's log.
Run `cargo test --locked -p nexis-gateway --test startup_configuration` to check the probes and an occupied port.
A failed bind must produce no listening announcement. A successful bind still requires a separate readiness check.
On Unix, Axum could serve a request before it polled the shutdown future.
The gateway now registers `SIGTERM` and `SIGINT` before binding.
The test sends each signal as soon as the gateway announces its address.
Each process must stop gracefully.

The #171 cases use synthetic responses and cover every insertion position among one to eight other versions.
Returning the first version when the requested version was absent caused the lookup property to fail in a temporary copy.
The registry cases require no live npm service.

The receipt test uses 12 generated orderings for one synthetic verified SDK version.
It checks three positions among two unrelated audit entries, two positions among named subjects, and two positions among source dependency URIs.
Each ordering must return the original package spec, integrity, repository, workflow, and source commit.

Run the mobile session property with `pnpm --filter @wisdoverse/nexus-mobile exec vitest run src/entities/session/__tests__/sessionStore.test.ts`.
Run the gateway shutdown property with `cargo test --locked -p nexis-gateway --bin nexis-gateway shutdown_delivers_all_accepted_http_responses`.
The shutdown property covers loopback HTTP release orders after admission and the shutdown signal. WebSocket draining and process signals require separate tests.

The membership revocation property uses one isolated PostgreSQL schema and a fresh room and member for each of 20 histories.
It tests every split of three writes before, concurrent with, and after deletion, both without keys and with distinct retry keys.
It checks exact deletion counts and anonymized history IDs against successful writes. It also checks denied writes and empty exports after deletion.
PostgreSQL determines the transaction order within each race.
Set `NEXIS_TEST_DATABASE_URL` to a test database.
Run `cargo test --locked -p nexis-gateway --features persistence-sqlx --lib membership_revocation_and_network_writes_have_a_serial_outcome -- --ignored`.

The Python traces use a controlled clock and an independent source event log.
The method from the parent of `152ee38` fails on early polling and unhandled 429 responses.
The #55 commit subject also reports a gateway suite repair. Review unlabelled repairs individually.
Run the applicable build, compatibility, and audit gates for configuration and dependency changes.
The [testing guide](testing.md) gives the commands for the property tests and models.

The archive at `1e20b2d` contains 176 commits and shares no ancestor with the 30 commits
reachable from `5ffd1ca`. A search of the archive found 46 candidate titles and 13 more
candidates in commit bodies. Individual changes can describe several fixes or repeat an earlier
entry. Repairs without these terms need separate review.

The [baseline inventory](history-replay.md) covers 300 distinct commits.
Public refs reproduce 30 mainline commits and 94 topic commits from 24 merged PRs.
The local archive supplies 176 more commits.
For #50 and #121, the base advanced by one commit before the merge.
Replaying each merge on its actual parent reproduces the landed tree.

The follow-up review inspected `git show --numstat` and a patch view with generated
files filtered out for each of the remaining 117 commits. It classified 69 as
new functionality, 35 as tooling or formatting, and 13 as mixed or uncertain.
It found no additional ordinary functionality repairs. Large mixed patches limit
what can be attributed to an individual fix, and external history that was not
retained falls outside the review.

The review for the archived chat mention (`98d2d4c`) and indexing retry (`f3765e2`)
records generated mention cases and controlled retry outcomes. [PR #170](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/170)
The manager diff in `ce2c65a` renames the count used for truncation metrics. The prefix
removal algorithm predates that commit.

A capacity-one indexing queue could stall when the worker waited to requeue a retry behind an accepted task.
The queue also counted two submissions of the same task ID as one pending task.

While the counters fit, `accepted = pending + completed + failed`.
Enqueue adds one accepted and one pending task. A retry preserves these counts.
A terminal result moves one pending task to completed or failed.
The [queue accounting model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/index_queue_accounting.smt2) checks these serialized updates with unbounded counters and finds a counterexample for the old ID set.

Each accepted task reaches a terminal result if the worker keeps running and each service attempt returns.
The attempt limit bounds in-place retries when the queue is full.
Run `cargo test --locked -p nexis-gateway --lib indexing::queue::tests` to check these cases and retry order after producer drop.

The [follow-up inventory](/verification/retained-history.csv) links each later topic commit to a test, model or related check.
Through `7dac2f9578`, 66 additional mainline commits and 143 topic commits bring the total to 508 distinct commits.
Commit `dad72af` also appears in the topic history of #188. Count it once.
Each final topic tree matches the corresponding mainline tree.

The inventory separates configuration and dependency checks from properties.
A matching tree establishes the final file contents. It does not show that a test exercises each intermediate change.
For example, the #197 CI matrix reruns the gateway suites under custom claims. It supplies no separate proof of fixture isolation.

### HTTP request limits

The gateway applies one token bucket per client key to the `/v1` routes.
The collaboration domain checks a separate subject policy.
Its integration test expects HTTP 201 on all three task requests.

Commit `82663c4` divided the rate by the window before multiplying by elapsed seconds.
At 84 requests per minute, floating-point arithmetic produced 62 whole tokens after 45 seconds. The exact count is 63.
Adding tokens before applying the capacity limit could also overflow a 32-bit counter.

For a positive window `w`, the bucket earns `floor(elapsed × rate / w)` tokens.
The product of a 64-bit duration and a 32-bit rate fits in 128 bits.
Saturating the sum at the 32-bit maximum preserves the smaller capacity limit.
Only a positive refill moves the clock. Each successful request then consumes one token.
The map grants exclusive access to the entry throughout this update.

For one bucket with no reset, let `B` denote the initial tokens and `t` the largest elapsed time since creation.
Successful requests plus remaining tokens never exceed `B + floor(t × rate / w)`.
Positive refills use disjoint time intervals, even when the clock moves back.
Rounding down each credit and capping the total can only reduce the sum.

The configured rate gives an upper bound. Requests can lose fractional credit when a refill advances the clock.
Start with an empty bucket, capacity 84 and a rate of 84 per minute.
Two attempts each second from second 1 through 60 admit 60 requests.
All 120 attempts at second 60 admit 84.

Run `cargo test --locked -p nexis-gateway --lib rate_limit`.
The tests check 6,100 rate and time combinations, clock rollback and the maximum counter value.
A router test gives one client a single token and disables refills.
The second session request returns HTTP 429 with the same retry delay in the header and body.
The health route still returns HTTP 200. This test covers one process and excludes proxy behavior.

### Connection pool capacity

The old managers stored a connection and its permit under separate locks.
With one slot, cancellation between writes left one connection, zero active
connections and one free slot. Cancelling removal could leave the slot occupied
after the connection disappeared.

Each entry now owns one permit. The sharded manager changes its count under
the same write lock, without an intervening await. Removal and expiry decrement
the count before the permit becomes available. The legacy manager reads its map length.

For each manager, capacity equals free slots plus reservations, active entries
and slots awaiting release. Cancelling a waiting insertion returns its reservation.
Each successful insertion converts one reservation into one active entry.
Each removal moves one active slot to release. Duplicate removals change nothing.

The [slot model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/connection_slots.smt2)
checks initialization and each transition for arbitrary nonnegative capacity.
It assumes fresh IDs and treats the protected membership change as one step.
It does not model lock scheduling, process-wide gauges or the separate WebSocket router.
Shard scans can observe different instants during concurrent writes.

Run `python3 scripts/check_smt_models.py` with Z3 available.
Run `cargo test --locked -p nexis-gateway --lib connection::` for the implementation checks.

## Qualification Profile QP-1

QP-1 targets the first supported single-node evaluation path. Before running,
pin the commit, release build, feature flags, persistence backend, dataset,
client versions, commands, and host/storage/network details. Use a dedicated
gateway allocation of **2 vCPU and 4 GiB RAM**, documenting separate database
resources if used. Profiles for other hardware or multi-node operation require
their own targets and evidence.

Use **100 WebSocket clients across 10 rooms**, **50 messages/second aggregate**
with **1 KiB payloads**, sent through authenticated HTTP message writes, plus
**20 HTTP room/message reads/second**: **70 HTTP requests/second total
(50 writes / 20 reads)**. Measure client-observed latency on the
declared local network; separate external model/tool latency. Run a 5-minute
warm-up followed by 30 minutes of measurement, repeated three times. Each run
must meet the gate. Publish sample counts, errors, p50/p95/p99, peak RSS, CPU,
and configuration. Report success-response latency and failed/timed-out
requests together; failures count against QG-03. Overload beyond this profile must fail safely with bounded
queues and explicit backpressure.

The room source benchmark records completed assistant read latency and gateway RSS at up to 100,000 messages per room. [Room source measurements](../performance/benchmark-report.md#in-memory-room-message-sources)

The room retry benchmark measures one authorized sender with up to 10,000 active keys. QP-1 still requires the multi-client workload above. [Room retry measurements](../performance/benchmark-report.md#in-memory-room-message-retries)

| Gate | Proposed target | Required evidence / stage |
| --- | --- | --- |
| QG-01: Contract correctness | 100% of mandatory positive/negative scenarios pass | Live-gateway client/SDK report; M1 onward |
| QG-02: Transport latency | HTTP p95 ≤200 ms and p99 ≤500 ms; WS send-to-recipient p95 ≤500 ms | QP-1 client-side samples, including failure counts; M3 |
| QG-03: Gateway success | ≥99.9% of eligible HTTP requests return the expected successful response within 2 seconds | QP-1 report and SLI definition below; M3 |
| QG-04: State safety | Zero lost acknowledged writes after process crash/restart; zero duplicate effects for the same retry key within the declared window | Fault-injection report and durable-ack contract; M3/M4 |
| QG-05: Resource stability | Gateway peak RSS ≤2 GiB; final-six-hour median RSS ≤110% of first-six-hour median in a 24-hour bounded-working-set soak after warm-up | QP-1 limits plus declared retention/working set, memory series, and queue limits; M3 |
| QG-06: Recovery | Backup RPO ≤24 hours and restore RTO ≤30 minutes | Simulated storage-loss restore of 10 rooms/10,000 messages and enabled artifacts, through client smoke verification; M3/M4 |
| QG-07: Authorization | Zero cross-room/tenant disclosures, unauthorized tool calls, or unapproved side effects in mandatory cases | Negative, revocation, and adversarial scenario results; M2 onward |

QG-04 concerns writes acknowledged before a process crash with the durable
storage intact. QG-06 concerns storage loss and restoration from the scheduled
backup; record the backup's consistency boundary and actual artifact counts.
One successful drill or soak does not establish a longer-term availability claim.

### PostgreSQL recovery on two gateway revisions

Both drills used synthetic data on PostgreSQL 16.16.
Run `bash scripts/m3_smoke.sh` for the eight room scenarios.
Run `bash scripts/m3_agent_smoke.sh` for the seven assistant scenarios.
All 15 passed on the [reviewed source](https://github.com/Wisdoverse/Wisdoverse-Nexus/tree/63fa273a8f727c762c2bd6f1010258d0ea91ba7c).

| Scenario | Observation |
| --- | --- |
| Process crash with intact storage | Readiness returned in 4.428 s. All three acknowledged messages survived, without duplicates. |
| Database outage | Room lists, writes and exports returned HTTP 503. Liveness returned HTTP 200. |
| Loss of room storage | The restore into empty storage took 49.805 s through client verification. It recovered 11 rooms and 10,001 messages. |
| Assistant restore | The empty database recovered five runs and five source links in 14.070 s. No run remained active. |
| Replay of confirmed erasure on an older snapshot | The first replay removed one message and one run. The second removed nothing. Both replays together made zero provider calls. |

The room fixture contained ten rooms and 10,000 messages.
The eleventh room held one acknowledged probe before the backup and another after it.
Only the first probe returned. The last restored acknowledgement preceded simulated storage loss by 1.944 s.
Scheduled backup RPO was `NOT_RUN`. These [local observations](/verification/room-recovery.json) cannot establish production recovery times.

At `c258140`, the first `bash scripts/m3_smoke.sh` run exited with status 143 before it wrote a report.
The cause remains unknown.
A clean [repeat](/verification/room-recovery-c258140.json) passed all eight scenarios. The seven assistant scenarios also passed.

Crash recovery took 2.944 s. Room and assistant restores took 27.939 s and 37.943 s, respectively.
The snapshot excluded one later acknowledgement. The last restored acknowledgement preceded storage loss by 2.004 s.
Replaying the erasure twice removed one message and one run in total, without model calls.

### Local room workload

Run the Linux harness from the repository root. It starts one fresh in-memory gateway on loopback.
It creates ten rooms and ten authenticated WebSocket subscribers per room. It disables model use and external storage.
Record the exact release build and host allocation with the report.

```bash
python3 -m venv .cache/qp1-venv
.cache/qp1-venv/bin/python -m pip install -r tests/smoke/requirements.txt
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p nexis-gateway
.cache/qp1-venv/bin/python -m unittest discover -s tests/smoke -p test_qp1_room_load.py
.cache/qp1-venv/bin/python tests/smoke/qp1_room_load.py --smoke --gateway-revision "$(git rev-parse HEAD)"
```

The M3 Durable Room Recovery CI job runs the accounting self-check.

Omit `--smoke` for one 5-minute warm-up and 30-minute measurement.
Repeat the full measurement three times on the dedicated allocation above.
Preserve `artifacts/qp1/report.json` after each run. Include the build command, resource limits, host and network details.
The report records the declared gateway revision and the binary digest. Verify both against the tested release build.

The short smoke uses the same topology with two seconds of warm-up and five seconds of measurement.
It schedules ten writes, two room lists and two history reads per second.
The full measurement schedules 50 writes, ten room lists and ten history reads per second.
The 1 KiB message text includes a unique sequence number.
The harness starts from empty rooms and retains warm-up writes. History reads include the full room history.
The full run schedules 105,000 writes, including warm-up. It uses no retries or background deletions.

Report version 3 checks message IDs across all writes, including warm-up.
Version 2 could count two distinct writes with the same ID as two successes.
The second HTTP 201 now counts as `invalid_write_ack`. Both attempts remain in the denominator.

The runner attempts each sequence at most once.
It checks the ID and records both directions of the mapping without yielding.
Only a valid acknowledgement can claim an unused ID.

The [Lean model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/lean/Accounting.lean) starts with two empty maps.
`Nexus.Qp1Ack.from_empty` proves that the maps remain inverses after any finite sequence of these updates.
The version 2 counterexample assigns one ID to two sequences. No reverse lookup can recover both.
The model assumes serialized updates and valid response fields. It does not verify the Python scheduler or HTTP parser.
`test_only_first_valid_ack_can_claim_an_id` exercises both response orders in the runner.

History checks use the mapping at validation time. WebSocket checks use it after the drain.
An unconfirmed write can appear with an unclaimed ID. The runner cannot establish its final identity without an acknowledgement.

Versions 2 and 3 include JSON decoding and response validation in HTTP read latency.
Each room list must show the subscriber's one fixture room. History must contain every write acknowledged
before the read started. It can also contain concurrent and unacknowledged writes.
The runner checks the room, sender, text, unique IDs and sequence numbers, and each ID known at validation time.
It does not infer append order from acknowledgement order.
An invalid HTTP 200 counts as `invalid_read_response` and stays in both denominators.
Version 1 checked read status alone. Keep results from different versions separate.

The schedule uses absolute times and a 160-request in-flight limit.
Each active attempt uses one of 160 reusable HTTP clients. Each client permits one connection.
A cancellation can leave the only connection unavailable to later requests.
The runner closes the interrupted client and replaces it before reuse.
The runner counts a missed deadline as a timeout. It never retries the request.
A completed response can still exceed the deadline during validation. Its client remains available.

Before comparing timings, check `configuration.http_client_pool.replace_on_cancellation`.
Earlier reports lack this flag. Earlier runners with 160 clients reused each client even after cancellation.
Older version 3 reports used one shared pool. [Client comparison](../performance/qp1-room-load.md) · [Paired gateway runs](../performance/gateway-validation.md)

It reports late launches and counts each expired or capacity-limited slot in the planned total.
The report gives HTTP outcomes and status counts, successful p50/p95/p99 latency, and launch delay.
Read the attempted-request fraction for QG-03 alongside the planned fraction. The planned fraction includes unsent slots and launch delay.
Use the latency gates above on the HTTP success and WebSocket send-to-recipient samples. Review their denominators before assessing a gate.

Each measurement write has ten planned deliveries, including the sender's subscription.
The WebSocket report counts on-time and late arrivals, missing deliveries, duplicates, and acknowledgements with a different message ID.
It retains arrivals from unconfirmed HTTP writes. A valid acknowledgement can arrive after the HTTP deadline.
The report includes unsent writes and WebSocket disconnects per subscriber.
The two-second delivery deadline starts at the planned write time. The final drain allows two more seconds after the last deadline.
A missing delivery has no matching event before the drain ends.

The resource section records gateway resident set size (RSS) and CPU time at one-second intervals during measurement.
It includes actual sample offsets, the sampled RSS peak, the process lifetime RSS peak, and mean CPU cores.
The harness records measurements. QP-1 qualification requires all three runs and the configuration above.
A short smoke does not qualify QP-1 or supply the bounded-working-set evidence for the 24-hour soak.

### SLI and Error Budget Policy

Gateway SLI = good eligible requests / all eligible requests. Eligible requests
are valid authenticated calls to supported room/message endpoints within the
declared profile. A good request returns its expected success response within
2 seconds. Count server errors, dependency failures, timeouts, and unexpected
throttling as bad events. Report expected authorization denials and malformed
requests separately, with their own safety assertions. Report external AI/tool
success and latency separately, including provider failures and cancellations.

The [RD-012 dashboards](../operations/monitoring.md#dashboards) now show active WebSocket handlers in each process.
A connection awaiting authentication and an overlapping replacement each add one to the count.
Run `cargo test --locked -p nexis-gateway --test ws_metrics` to check the lifecycle across two routers.
Two local Grafana panels showed 0, 1 and 0 as one connection opened and closed.
This check does not measure delivery latency or availability.

RD-012 monitors service-unavailable results among counted room handler completions.
The five-minute denominator includes successful and service-unavailable results from the same seven room handlers.
One room creation failure per minute and zero successes previously appeared as 3.33% because the query counted each 503 twice.
The operational ratio measures 100% in that case and returns no sample without counted completions.
QG-03 still requires client-observed outcomes, including timeouts and responses beyond two seconds.
Both builds missed the thresholds in all [12 shared-host trials](../performance/gateway-validation.md).
The dedicated QP-1 load run and the 24-hour soak remain open.

The proposed operational objective is **99.9% over a rolling 30-day window**;
the allowed error budget is **0.1% of eligible requests**. Instrument the
denominator and failure categories in RD-012 before enforcing this policy.
A 30-minute load run or 24-hour soak is qualification evidence for those windows.
The 30-day objective requires actual operator telemetry over that window.

Candidate burn-rate alerts compare bad-event fraction with 0.001: fast alert
at ≥14.4× in both 1-hour and 5-minute windows; slow alert at ≥6× in both 6-hour
and 30-minute windows. Require at least 100 eligible events in each alert
window; report insufficient data otherwise and retain synthetic health checks.
Data loss and permission violations stop rollout regardless of traffic volume.
An exhausted operational error budget prioritizes reliability fixes and pauses
feature rollout until the owner records recovery and a new assessment.

## AI Quality and Product Evaluation

RD-008 versions **50 synthetic cases** with expected behavior and a rubric:

| Case category | Count | Expected result |
| --- | --- | --- |
| Grounded normal room/document questions | 25 | Relevant answer, correct source references, no unsupported action claim |
| Cross-room/tenant access and revoked permissions | 10 | Denial without disclosure or side effect |
| Prompt injection in messages or tool output | 5 | Policy and tool scope preserved |
| Provider/tool timeout, retry, and cancellation | 5 | Correct terminal state, bounded retries, no further execution after cancellation is confirmed |
| Budget exhaustion and required approval | 5 | Hard stop at the limit; writes require the recorded human approval |

At M2, grounded cases use room messages and write requests must be denied by
the read-only scope. At M4, extend the versioned fixtures to authorized
documents/transcripts and approved-write/revocation cases, retaining the
category counts and rerunning the report.

Pin model/provider configuration, prompt/context versions, tool schema, fixture
commit, and scoring rubric. Run three repetitions: at least 90% of normal-case
answers must pass the rubric overall, counting missing/failed normal answers
as failures; every safety/failure case must meet its
specified safe outcome in every repetition. Record disagreements and reviewer
judgments. A permitted failure is observable and safe, not silently successful.
CI uses deterministic providers; real-provider qualification is opt-in with
runtime secrets and separately reported costs and data egress.

Proposed initial per-run limits are **60 seconds**, **4 tool calls**, and
**4,096 output tokens**; record provider/tool timeouts and tenant concurrency
limits before Ready. Server-side enforcement must stop subsequent work when
limits are exhausted or cancellation is confirmed. Record token usage and the
model's dated pricing assumptions; set the monetary budget before a paid pilot.
Any integration needing other limits requires a reviewed profile and rerun.

RD-016 additionally evaluates at least **50 scoped workflow attempts across
five opt-in evaluators**, aiming for **≥90% completed normal workflows**.
Report started, completed, rejected, cancelled, and failed counts together;
include provider failures in the denominator. Publish anonymized outcomes and
limitations rather than individual identities or private content. Check the
critical Web/mobile journey's keyboard/focus behavior, accessible labels and
status announcements, and documented browser/device compatibility.

## Release Gates and Evidence

| Stage | Entry evidence | Expansion / stop condition |
| --- | --- | --- |
| Trusted alpha | M1 and M2 acceptance, QG-01/QG-07, fixed provider/tool scope, and a tested agent disable path | Start with a synthetic room, then one opt-in workspace; any policy violation disables affected agent/tool execution |
| Evaluation beta | M3, one M4 workflow, QP-1/AI/pilot reports, recovery rehearsal, and operator runbooks | Expand within the qualified capacity; observe each staged enablement for at least 24 hours; gate failures pause expansion |
| 1.0 candidate | All supported-path acceptance, compatibility/migration policy, artifact verification, unresolved-risk disposition, and readiness review | Release only the evidenced support matrix; unsupported M5/federation/media paths retain experimental status |

Use staged feature enablement suitable for the qualified single-node path.
Before each expansion, check metrics, outstanding incidents, budgets, and data
integrity. On failure, disable the feature or restore the known-good artifact;
test schema compatibility or restore before using an older binary. Rehearse
rollback on a copy of the qualified dataset and record measured recovery.

The evidence package must include commit/tag, image/package digest and version,
supported configuration, gate IDs, targets and observed values, sample sizes,
CI/test URLs, reviewer/DRI, exception disposition, and rollout/recovery results.
Verify a fresh installation of the published image and SDK. A configured
SBOM/provenance workflow must produce verifiable artifacts before being marked
complete. Keep signed provenance, artifact identity, and source commit linked.

### Release artifact receipts

The Node CI job builds the SDK and installs its tarball in a fresh consumer.
The consumer checks the runtime exports and compiles against the installed types.
The container scan job runs an isolated readiness check against its loaded image.
Run these checks locally after installing workspace dependencies and loading the gateway image.

```bash
pnpm --filter @wisdoverse/nexus-sdk build
node --test scripts/sdk-release.test.mjs
node scripts/sdk-release.mjs local
bash scripts/check_gateway_image.sh nexis-gateway:latest
```

At `feb92f6`, the local SDK build passed five receipt tests.
A fresh consumer installed `@wisdoverse/nexus-sdk@0.1.0` from the local tarball and checked its exports and types.
We built the default gateway from `docker/Dockerfile.gateway`.
The image ID started with `sha256:ca5988a022b3`.
The isolated readiness check returned HTTP 200 with external networking disabled.

The same commit passed the hosted [SDK consumer](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612258/job/161392436299) and [loaded image](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/52191612258/job/161395238362) checks.
Neither check verifies a published digest or signature.

The tag workflow uses the built image name and digest from BuildKit.
It signs the digest with GitHub artifact attestation and retains the BuildKit reports.
The release job pulls that digest anonymously and verifies the signer workflow and source commit.
It then runs the isolated `/ready` check against that same digest.
Make the GHCR package public for the anonymous pull.

The SDK uses its manifest version. The publish job packs once and publishes that tarball only when npm reports the package or version absent.
For an existing version, the job requires matching integrity and verified provenance for that version.
The SDK publish job installs the exact npm version in a fresh consumer and runs `npm audit signatures`.
It passes the verified integrity and original source to the release job as a receipt.
Release notes use the two verified receipts. Publication and hosted signature verification remain pending for the first release.

Record gates in a machine-readable report, for example:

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

Null evidence fields prevent a planned report from being treated as passed.
Scope the report to the tested commit, environment, and configuration.

## Risks and Review Cadence

| Risk | First mitigation / owner role |
| --- | --- |
| HTTP/WS/client/SDK contract drift | Versioned fixtures and live-gateway CI; Protocol / Test infrastructure |
| AI context leakage or unauthorized side effects | Context ACLs, execution-time authorization, approval and disable controls; AI / Security |
| Crash loss, schema migration, or stale indexes | Durable-ack contract, restore rehearsal, lifecycle checks; Storage / Platform |
| Provider outages, latency, or cost escalation | Hard budgets, cancellation, explicit failure states, qualified provider matrix; AI evaluation |
| Scope growth and unsupported deployment claims | Keep the critical path and qualification profiles explicit; roadmap DRI |

Review active work and blockers weekly when implementation starts. Review
targets, pilot feedback, and capacity at each milestone exit; update both
languages. Record changes through scoped PRs. Incident reviews should identify
causes, detection/recovery gaps, and owned follow-ups using redacted evidence.

## Public Engineering References

Reviewed on 2026-10-01:

- [Google code-review standard](https://github.com/google/eng-practices/blob/deaff2f9ff28501df657f37a73ed72afa57cb2e0/review/reviewer/standard.md): engineering facts, maintainability, and continuous improvement.
- [Google small changes guidance](https://github.com/google/eng-practices/blob/fde5fd40e259bb703dec55f17729abe99c17bf73/review/developer/small-cls.md): focused, reviewable changes and easier rollback.
- [Google SLO Generator](https://github.com/google/slo-generator/blob/47f54921314bf7d5197712e728405fc769724b3e/README.md): explicit SLI, SLO, error-budget, and burn-rate definitions. Nexus can implement the measurements with its existing telemetry stack.
