# Monitoring

This page documents the monitoring surface that exists in the source-available
repository. Treat metric names and file paths here as the source of truth for
Prometheus, Grafana, and alert rule work.

## Endpoints

The gateway exposes Prometheus metrics from the same HTTP service as the API:

```bash
curl http://localhost:8080/metrics
```

The liveness endpoint is:

```bash
curl http://localhost:8080/health
```

## Prometheus Configuration

The repository includes a local scrape configuration at `deploy/prometheus.yml`:

```yaml
scrape_configs:
  - job_name: "nexis-gateway"
    metrics_path: "/metrics"
    static_configs:
      - targets: ["nexis-gateway:8080"]
```

For Kubernetes, create a `ServiceMonitor` or equivalent scrape job that points to
the gateway service on port `8080` and path `/metrics`.

## Gateway Metrics

Metrics are registered in `crates/nexis-gateway/src/metrics.rs`.

| Area | Metrics |
| --- | --- |
| Build | `nexis_build_info` |
| HTTP | `nexis_http_requests_total`, `nexis_http_responses_total`, `nexis_http_latency_seconds` |
| WebSocket connections | `nexis_connections_active`, `nexis_connections_total`, `nexis_connection_errors` |
| Connection pool | `nexis_pool_connections_active`, `nexis_pool_connections_peak`, `nexis_pool_connections_total` |
| Pool broadcasts | `nexis_pool_messages_sent_total`, `nexis_pool_messages_dropped_total` |
| Messages | `nexis_messages_received_total`, `nexis_messages_sent_total`, `nexis_messages_by_type`, `nexis_message_latency_seconds`, `nexis_message_size_bytes` |
| Rooms | `nexis_rooms_active`, `nexis_rooms_created_total`, `nexis_room_members` |
| Operations | `nexis_operation_throughput_total`, `nexis_operation_errors_total`, `nexis_operation_latency_seconds` |
| AI providers | `nexis_ai_requests_total`, `nexis_ai_errors_total`, `nexis_ai_latency_seconds`, `nexis_ai_tokens_total` |

Do not document database, cache, or user-count metrics as available until they
are registered in code.

## Dashboards

Dashboard files currently live in:

- `deploy/grafana/dashboards/nexis-overview.json`
- `ops/observability/grafana-dashboard-gateway.json`

Panel 1 on each dashboard uses an instant query for active WebSocket handlers.
The separate pool chart in the overview tracks entries in the sharded pool.

A local check used one memory gateway, Prometheus 2.48.0, Grafana 10.2.0 and Chromium.
With one authenticated socket, both panels showed no data on `d6d4b1c`.
Both now show 0 before connection, 1 during the session and 0 after closure.
Compare the overview [before](/verification/ws-handler-before.png) and [after](/verification/ws-handler-after.png).
The [connection check](./troubleshooting.md#websocket-connection-check) describes the steps.

### Stored rooms

Both **Active Rooms** panels use an instant query for [`nexis_rooms_active`](../api/metrics.md#stored-rooms).
The local Prometheus configuration scrapes every 15 seconds.
A panel can show the previous count until the next scrape and dashboard refresh.
When a successful scrape omits the gauge, Prometheus marks the series stale.
Treat missing data as an unknown count. Only a zero sample indicates an empty repository.

If gateway replicas share a PostgreSQL room table, each counts the same rooms.
Select one target to avoid counting rooms twice.

If `GET /metrics` returns HTTP 200 without the gauge, check for overlapping scrapes and storage errors.
Each PostgreSQL repository instance admits one local sampling task at a time.
An overlapping scrape can omit the gauge while that task is busy.

When tracing SQL, look for `SELECT COUNT(*) FROM rooms` during a scrape.
The gateway waits up to two seconds for the sample.
The gateway caps `statement_timeout` at one second for the count and preserves stricter limits.
Database cleanup can continue after the gateway stops waiting.

## Alert Rules

The maintained alert rule entrypoint is
`ops/observability/prometheus-alert-rules.yaml`. It currently covers:

- room handler unavailability above 5% for 10 minutes
- high operation p95 latency

Run a syntax check before changing rules:

```bash
promtool check rules ops/observability/prometheus-alert-rules.yaml
```

If `promtool` is not installed, note that in the pull request and verify the
PromQL manually against a local Prometheus instance.

## Useful Queries

```text
rate(nexis_http_responses_total{status=~"5.."}[5m])
```

```text
histogram_quantile(
  0.95,
  sum(rate(nexis_http_latency_seconds_bucket[5m])) by (le, method, path)
)
```

Use `nexis_connections_active` for [live WebSocket handlers](../api/metrics.md#websocket-handlers).
Use `nexis_pool_connections_active` for sharded pool entries.

### Room handler unavailability

Query the recording rule `nexis_room_handler_unavailable_ratio`.
It divides the five-minute rate of unavailable completions by the combined rates of successful and unavailable completions.
Both terms cover `create_room`, `delete_room`, `get_room`, `invite_member`, `list_messages`, `list_rooms`, and `send_message`.

One `unavailable` result per minute from `create_room` with no other counted completions gives 100%.
Without counted completions, the rule returns no sample.
`list_messages` records success before it serializes the response. A client can still time out.
[QG-03](../guides/roadmap-execution.md#sli-and-error-budget-policy) requires the client to verify the expected response within two seconds.

## Operating Notes

- Set alert thresholds from observed baseline data, not from documentation
  examples.
- Keep dashboards and alert rules in source control.
- Avoid secrets in Alertmanager examples, screenshots, and exported dashboards.
- Include commit SHA, image tag, and environment label in incident notes.
