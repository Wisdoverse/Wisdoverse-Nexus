# A2A Protocol Design

The A2A protocol enables multi-agent collaboration with consistent message envelopes, task lifecycle states, and traceability.

Core goals:

- Reliable inter-agent communication.
- Support for handoff and fan-out/fan-in workflows.
- Observable execution with trace IDs and audit events.

## Local Rust contract

`nexis-a2a` owns the project's `a2a.v1` types. The existing `nexis_ai::a2a` path re-exports them.
Either import can build or read the same agent profiles, envelopes and handoff records.

The in-memory registry applies every specified filter before it counts or pages matches.
It reads the organization from `profile.identity.org` and the team from the second component of `agent://org/team/name`.
It compares capability names and IDs exactly. Results retain registration order and repeated registrations.
An offset beyond the last match returns an empty page with the full match count.

For an unfiltered query, the registry reads the total from its vector length and copies the requested slice.
For a filtered query, it counts each match once and copies only profiles on the page.
For the same matches, the arithmetic model proves both paths select the same rows for every representable offset and limit. [Arithmetic model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/a2a_discovery_page.smt2) · [Discovery benchmark](../performance/benchmark-report.md#in-memory-a2a-discovery)

M5 acceptance requires a pinned external A2A specification and a handoff verified against an independent implementation. [Roadmap](../roadmap.md)
