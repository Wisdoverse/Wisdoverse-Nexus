# Metrics API

## `GET /metrics`

Returns Prometheus text format metrics from the gateway process.

```bash
curl http://localhost:8080/metrics
```

The endpoint is implemented by `crates/nexis-gateway` and is registered beside
`GET /health`.

## Registered Metric Families

| Family | Purpose |
| --- | --- |
| `nexis_build_info` | Gateway package version and commit label |
| `nexis_http_requests_total` | HTTP request count by method and path |
| `nexis_http_responses_total` | HTTP response count by method, path, and status |
| `nexis_http_latency_seconds` | HTTP request latency histogram |
| `nexis_connections_active` | Live WebSocket handlers after the `/ws` upgrade |
| `nexis_connections_total` | All `/ws` handler starts since process startup |
| `nexis_connection_errors` | Connection errors by type |
| `nexis_pool_connections_active` | Active sharded-pool connections |
| `nexis_pool_connections_peak` | Peak sharded-pool connection count since start |
| `nexis_pool_connections_total` | Total sharded-pool connections created |
| `nexis_pool_messages_sent_total` | Broadcast messages sent through the pool |
| `nexis_pool_messages_dropped_total` | Broadcast messages dropped by the pool |
| `nexis_messages_received_total` | Messages received |
| `nexis_messages_sent_total` | Messages sent |
| `nexis_messages_by_type` | Messages grouped by type |
| `nexis_message_latency_seconds` | Message processing latency histogram |
| `nexis_message_size_bytes` | Message size histogram |
| `nexis_rooms_active` | Stored rooms at scrape time |
| `nexis_rooms_created_total` | Rooms created since start |
| `nexis_room_members` | Member count by room |
| `nexis_operation_throughput_total` | Domain operation throughput |
| `nexis_operation_errors_total` | Domain operation errors |
| `nexis_operation_latency_seconds` | Domain operation latency histogram |
| `nexis_ai_requests_total` | AI provider request count |
| `nexis_ai_errors_total` | AI provider errors |
| `nexis_ai_latency_seconds` | AI provider latency histogram |
| `nexis_ai_tokens_total` | AI provider token usage |

## Stored rooms

Each scrape samples the room repository for the router that handles `GET /metrics`.
The `nexis_rooms_active` gauge counts every stored room regardless of connections, membership or recent activity.
The `nexis_rooms_created_total` counter tracks room creations since process startup.

A zero sample means the repository was empty.
If the count is unavailable, the gateway returns HTTP 200 with the other metrics and omits the room gauge.
See [room monitoring](../operations/monitoring.md#stored-rooms) for timeout and dashboard behavior.

Rust callers can still set the process gauge `metrics::ROOMS_ACTIVE`.
The gateway no longer updates it on room creation.
`export_metrics()` reads the process registry and includes the gauge if registered.
The HTTP endpoint ignores that process gauge.

## WebSocket handlers

Each gateway process starts both connection metrics at zero. A restart resets both.
The gauge includes handlers awaiting authentication. A failed first message still counts toward the total.
Rejected HTTP upgrades start no handlers.

Each handler takes one guard on entry. The guard adds one to both metrics.
When the handler returns or its task drops the guard, the active count falls by one.
Between updates, the active count equals starts minus guard releases.
A scrape can sample the two values at different stages of an update.

A replacement can overlap the previous handler for the same member.
Neither metric counts authenticated users.
The sharded pool has [separate metrics](#sharded-connection-pools).

## Sharded connection pools

The pool connection metrics cover all sharded pool managers in one gateway
process. Each live pool entry contributes one to the active gauge. Removal,
cleanup, and manager drop release that contribution. The peak gauge records the
highest combined active count. The total counter records successful admissions,
including replacement if a generated connection ID collides.

The legacy manager and the WebSocket router maintain separate counts.
Use the absolute-count helpers only when no sharded manager reports to these gauges.
Scrapes during pool operations can sample the metrics at different points in an update.

Previously, two managers with one entry each could publish an active count of
one. Dropping a manager could leave its last published count behind. A delayed
peak update could overwrite a higher value. Pool entries now own their active
contributions, and peak updates add only positive increments.

The [gauge model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/pool_gauges.smt2)
checks exact integer arithmetic. A recorded peak equals the displayed peak plus outstanding increments.
When all updates finish, the displayed values match the active count and peak.
This assumes every update completes and every count fits in both `usize` and the exact integer range of `f64`.
Run `cargo test --locked -p nexis-gateway --test pool_metrics` to check the exported values.

## Dashboards and Alerts

The HTTP metrics use route templates for the path label, such as `/v1/rooms/{id}`.
The gateway groups unmatched paths under `<unmatched>`.
Update dashboards that select individual resource paths to use the route template.

Use the operations guide for Prometheus, Grafana, and alert rule setup:

- [Monitoring](../operations/monitoring.md)
- [Troubleshooting](../operations/troubleshooting.md)
