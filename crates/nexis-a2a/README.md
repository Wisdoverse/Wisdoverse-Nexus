# nexis-a2a

Agent-to-Agent (A2A) protocol primitives for Wisdoverse Nexus.

## Scope

- Agent identity and capability models
- Discovery filters and in-memory registry
- Communication envelopes and payloads
- Collaboration task and handoff types
- Shared crate error/result types

## Rust imports and discovery

Use `nexis_a2a` directly or import the same types through `nexis_ai::a2a`.
Both paths use the project's `a2a.v1` types and JSON representations.

The in-memory registry returns profiles in registration order, including repeated entries.
Organization matches `profile.identity.org`. Team matches the second component of `agent://org/team/name`.
Capability matches either its ID or its name. All specified filters must match.
`total` counts every match before applying the offset and limit.

Run `cargo test --locked -p nexis-a2a` from the repository root.

## Status

This crate implements local protocol types and in-memory discovery. External A2A interoperability remains a roadmap acceptance item.
