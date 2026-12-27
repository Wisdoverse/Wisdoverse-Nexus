# M1 implementation and acceptance evidence

Status as of 2026-10-01: **implementation and automated checks passed; merged at `dc40ae6bb53f9ad7b88b91122113c24ecbc88646`; maintainer acceptance ownership remains to be recorded** in [PR #110](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/110).
Scope: RD-001–RD-004 / QG-01. The supported profile is one gateway process,
default features, single tenant, and in-memory room/message state.

## Initial revision and public evidence

| Evidence field | Recorded value |
| --- | --- |
| Base revision | `e47f55bd70d413098fc6de9ed19fe285232b980e` |
| Tested PR head | `e98e9c1c4d769dcc2a142d36b89ff239e2332815` |
| CI checkout recorded by live runner | `9d1e8a4a52352b3b01f3b565fd991b74976f59df` (GitHub-generated PR merge revision) |
| CI | [36851322165](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/36851322165): passed, including live gateway and browser paths |
| Security | [36851322042](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/36851322042): passed |
| Coverage | [CI coverage job](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/36851322165/job/110334386732): 67.50% workspace lines (9,052/13,410), above the 60% floor; [coverage workflow](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/36851322090) also passed |
| Benchmark | [36851322075](https://github.com/Wisdoverse/Wisdoverse-Nexus/actions/runs/36851322075): passed existing benchmark job |
| Contract artifact | `m1-live-gateway-contracts`, ID `11156225724`, in the linked CI run; retained for 30 days |
| Human DRI / acceptance reviewer | Assignment and acceptance remain to be recorded by the maintainer |

## Review completion and architecture gates

The follow-up integrates dependency commit `d915f56d38205dce16230d153b45e9bbda724b5a`
from [PR #111](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/111), preserving
both changelog sets and using checkout v7 in all M1 CI jobs. The final review
revision and its public workflow links are recorded in PR #110; the table above
preserves the initial implementation's historical evidence.

Review corrections require production JWT configuration before binding a
listener, restore and validate mobile saved sessions before protected navigation,
and enforce frontend public APIs/layer direction. Mobile session and Web room
state live in entities; navigation contracts live in shared. The architecture
gate checks 98 frontend modules and four gateway domain modules, with four
positive/negative checker cases. Its static scope does not prove full architecture
or independent service deployment.

The single-instance deployment gate verifies Helm lint/render, existing Secret
and image digest references, non-root execution, resource budgets and all three
health probes. Missing Secret names, multiple replicas and HPA must be rejected.
`Recreate` upgrades preserve the one-process scope but lose in-memory state and
have downtime. Isolated process tests verify rejected missing/blank production
keys and HTTP health probes with HTTPS redirect; a server test verifies that
graceful HTTP shutdown waits for an accepted response. Cluster operation,
WebSocket draining and durable recovery remain unqualified.

Local follow-up checks passed: 391 Rust tests including documentation tests
(one stress test remains ignored), strict workspace/all-target Clippy, 14 mobile
tests and typecheck, 56 Web tests and build, SDK build, 21 live-gateway scenario
groups, architecture/deployment checks and the VitePress build. Fresh public CI
for each runtime revision remains required and is linked from the PR. The live
runner records its checkout and working-tree diff digest; a successful earlier
revision does not qualify later behavior changes.

The head revision identifies the proposed changes; the runner records the
actual checkout tested by GitHub. Later documentation commits do not change
this historical evidence. A behavior change requires a fresh report for its
own revision. Workspace coverage and benchmark success do not demonstrate the
planned 80% changed-line target or the QP-1 load/soak and operational objectives.

## Client session state

Web and mobile share the session fields, partial updates and the one-minute refresh threshold.
Web also stores roles, permissions and the latest activity time.
Mobile keeps its own storage queue and validates saved sessions before it restores the account.

The Web store writes the current selection and session to one storage area.
It removes the previous copy after the write.
Previously, changing the selection copied the old setting over the new one.
For example, switching from session storage to local storage left `rememberMe` set to `false`.
The next reload then ignored that local copy.

The Web tests enumerate all 16 sequences of four storage selections.
They check the stored fields after each selection and recreate the store before logout.
These tests assume successful storage operations in a single tab.
Run `pnpm --filter @wisdoverse/nexus-web exec vitest run src/features/auth/__tests__/authStore.test.ts`.

## Client message recovery

Web starts with the saved messages in the room details response.
After WebSocket admission, Web requests history again to recover messages
sent before the subscription started. A late details response can still
provide the room name but cannot replace a successful history refresh.
If the socket is unavailable, the initial details still provide history.
An earlier room list request can finish while room details load. Only the
current detail request can cause the page to report a missing room.

Opening a room starts a new visit, even after returning to the same room.
Leaving ends the visit. An automatic WebSocket reconnect keeps the visit and
the Web retry queue. A write already sent to the gateway can still commit.
The next history read can recover it.

Only the latest history request in the current visit can update messages
or report a failure. Each request stores a fresh `Symbol()` before it starts.
Another refresh, room change or disconnect replaces that symbol. A completion
checks identity before it updates the store, with no await between those steps.
The store never reuses an earlier symbol. A numeric counter loses
this guarantee because JavaScript rounds both 2⁵³ and 2⁵³ + 1 to 2⁵³.

Each send and queued retry checks its original visit before updating the
store. A previous retry loop stops before the next write.

Two reconnects can process the same Web queue while a send is pending.
Suppose one loop waits for A and another confirms B. The first loop used
to send B again when A finished.

Each loop now checks and marks the same queue entry before its first
await. Only the loop that marked it can start a request. Failure removes
the mark and permits another attempt with the original retry key. Success
removes the entry from the queue and keeps the mark while any loop holds
the entry. These steps preserve at most one outstanding replay per entry
and prevent a new replay after confirmation. The argument assumes one
Web store and stable entry identity. A store-wide integer sequence gives
each new local message a distinct retry key even if two sends share a clock
reading and random suffix. This guarantee covers one loaded Web module.
Across tabs and reloads, keys still rely on the clock and random suffix.
The gateway handles retries after a lost response.

The store records the result before notifying subscribers. A subscriber
exception can interrupt a loop. It cannot turn a confirmed write into a
failed send or prevent a later loop from retrying a failed write.

The [queue model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/web_queue_retry.smt2)
checks the initial state and each replay, failure and confirmation for one
entry. It also recovers the old counterexample when confirmation clears the
mark. It does not model server commits or promise eventual delivery.

The Web message input owns its draft. Enter during text composition leaves
the draft in place. Enter after composition and the Send button both trim
the text and clear a nonblank draft before dispatch. A refresh or a late
acknowledgement leaves the next draft intact. Navigation resets the input.

The shared tests in `packages/client-core/tests/history.ts` check both stores.
For each of 225 pairs of lists with up to three rows and two possible IDs,
they compare two refreshes with a direct list scan. Another 72 cases vary
the completion order of three requests, their results and whether the user
stays, returns or disconnects. Four more cases let a stale request settle
before another fetch begins. The Web tests also force retry key collisions
in the old generator and throw from a subscriber after direct and queued
sends succeed or fail.

### CLI room recovery

The gateway and the Rust CLI share the WebSocket frames in `nexis_protocol::websocket`.
The gateway keeps its original public exports.
The CLI can select a target only after a matching `room_joined` response.
Changing the target first clears it. Leaving another room preserves the target.
A failed switch therefore cannot direct the next message to the previous room.

The M1 command now builds the CLI and checks a fifth client against the gateway.
The test switches between two synthetic rooms and attempts a failed join.
It compares the exact saved messages after rejection, departure and re-entry.
The historical results below predate this additional scenario.

## Work-package traceability

The IDs and responsibilities follow the [execution standard](roadmap-execution.md).

| Work item | Implemented outcome | Executable evidence |
| --- | --- | --- |
| RD-001: protocol/gateway contracts | Verified external JWT session, room membership/administration, shared HTTP/WS contracts and served OpenAPI schemas; rejected and expired credentials and unsupported tenant scope | HTTP/WS negative cases and served-schema assertions in `tests/smoke/m1_gateway.py` |
| RD-002: client/SDK workflow | Web, mobile, TypeScript and Python authenticate, create/list a room, send/receive and recover history through the same gateway | `apps/web/smoke/collaboration.test.ts`, `apps/mobile/smoke/collaboration.test.ts`, `sdk/typescript/tests/live_gateway.cjs`, Python SDK checks in the live runner |
| RD-003: message safety/recovery | Stable sender/message/reply references, ordered writes/history, scoped one-hour retry deduplication, conflict responses and reconnect recovery | Concurrent HTTP and WS retry/ack/history cases; application tests for membership, failed writes, ledger capacity/expiry and cross-room replies |
| RD-004: live CI | Fresh-checkout isolated gateway, synthetic credentials/data, bounded waits, cleanup and sanitized retained results | `scripts/m1_smoke.sh`, `M1 Live Gateway Contracts` CI job, JSON summary and logs |

## Initial observed results and profile

Local qualification used Linux x86_64, Rust 1.98.1, Node 24.19.0,
pnpm 10.30.3 and Python 3.12.14. The live runner builds a locked development
binary and starts an ephemeral loopback gateway with synthetic users/rooms.
CI uses the repository toolchain version, Rust 1.99.0, with Node 24, Python
3.12 and tracked dependency locks. The local results above record the
historical Rust 1.98.1 qualification.

| Check | Observed result | Interpretation |
| --- | --- | --- |
| Real gateway | 21/21 scenario groups passed locally and in public CI | Four clients; expiry/access denials; concurrent retries; actual SDK reconnect; acknowledgements and ordered history |
| Browser user paths | 2/2 Chromium tests passed in public CI | Accepted/rejected token login and room-list rendering; synthetic HTTP fixtures |
| Web | 56 unit tests and production build passed | Client/store regression and compilation checks |
| Mobile | 6 unit tests and typecheck passed | Adapter/store checks; native-device UI is outside this result |
| Rust | Workspace tests, strict all-target Clippy and formatting passed | Gateway failure/concurrency regressions included; experimental multi-tenant/persistence feature combination compiles |
| SDK/docs | TypeScript SDK and VitePress builds passed | Published contracts/examples and internal links remain buildable |
| Expo | Online compatibility gate passed in public CI | Local proxy blocked online metadata; offline metadata was not counted as a pass |

The local combined preview of M1 with [dependency PR #111](https://github.com/Wisdoverse/Wisdoverse-Nexus/pull/111)
(head `98c8ff6172ba58bdb90db6dde1b5172300e7da52`) passed the same 21 live groups,
56 Web tests and mobile typecheck. Its recorded local merge revision is
`ad0b1a98bee51e43f101bae429011c1fbf569ebd`; this is local integration evidence,
separate from the public per-PR checks.

## Reproduce and retain evidence

Use the [fresh-checkout setup](core-collaboration.md#m1-acceptance), then:

```bash
NEXIS_SMOKE_PYTHON=<prepared-python> bash scripts/m1_smoke.sh
cargo fmt --all -- --check
cargo check --locked --workspace
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
pnpm --filter @wisdoverse/nexus-web exec vitest run
pnpm --filter @wisdoverse/nexus-web build
pnpm --filter @wisdoverse/nexus-mobile typecheck
pnpm --filter @wisdoverse/nexus-mobile test
pnpm --dir docs docs:build
```

For browser checks, use the [testing guide](testing.md#web-browser-paths).
`artifacts/m1/summary.json` records the actual checkout, working-tree fingerprint,
configuration, sample count and each result. Download the linked run's artifact
before its 30-day retention expires; retain the original ZIP/summary and checksum
with release evidence when acceptance or publication is recorded. Synthetic
credentials and private deployment addresses must remain absent from public logs.

## Limits and remaining acceptance

History recovery lasts for the current gateway process; restarting clears the
store. Retry keys last 60 minutes, up to 10,000 active keys, and do not survive
restart. Multi-tenant core routes fail closed with 503; tenant-scoped tokens are
rejected in the supported single-tenant mode. Broader tenancy, durable recovery,
load/soak and rollout qualification belong to later milestone evidence.

[ADR-008](../architecture/adr/008-fsd-ddd-cloud-native-services.md) requires FSD,
DDD and cloud-native service evolution. These tests do not certify every import
boundary, independent service deployment, native-device UX or production scaling.
Before marking M1 complete, record the responsible human reviewer and acceptance
against the pinned evidence, then merge and apply the relevant release gates.
M2–M5 remain planned.
