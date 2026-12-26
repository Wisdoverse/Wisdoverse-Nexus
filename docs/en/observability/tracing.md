# Distributed tracing with OpenTelemetry

Wisdoverse Nexus Gateway supports the OpenTelemetry Protocol (OTLP) over gRPC.
The default build uses structured logging. Enable the `otel` Cargo feature to export traces.

## Enable OTLP export

Start an OTLP/gRPC receiver on port 4317. Use HTTPS for a remote receiver.
The gateway checks the certificate against the system trust store and verifies the receiver hostname.
Run the gateway with the feature and receiver endpoint:

```bash
NEXIS_OTEL_EXPORTER=otlp \
NEXIS_OTEL_EXPORT_ENDPOINT=http://localhost:4317 \
cargo run --locked -p nexis-gateway --features otel
```

| Variable | Description | Default |
|----------|-------------|---------|
| `NEXIS_OTEL_EXPORTER` | Select `otlp`, `stdout`, or `none`. An unknown value uses `stdout`. All settings keep structured logging. | `stdout` |
| `NEXIS_OTEL_EXPORT_ENDPOINT` | Set an absolute `http://` or `https://` endpoint for the OTLP/gRPC receiver. The `otlp` setting requires this variable. | — |
| `OTEL_SERVICE_NAME` | Set the service name on exported traces. | `nexis-gateway` |
| `NEXIS_LOG_LEVEL` | Set the log and trace filter. The gateway uses `RUST_LOG` when this variable is unset. | `nexis_gateway=info,tower_http=info` |
| `NEXIS_LOG_FORMAT` | Select `json` or `text`. | `json` |
| `NEXIS_LOG_SPANS` | Include span lists in JSON logs. | `true` |

The gateway exports HTTP request spans with the request method, matched route, and correlation ID.
Tower HTTP debug spans stay in local logs. The gateway excludes those spans from OTLP export because they contain raw request URLs.

## Collectors

### Jaeger

```bash
# Run Jaeger with OTLP enabled
docker run -d --name jaeger \
  -p 16686:16686 \
  -p 4317:4317 \
  -p 4318:4318 \
  jaegertracing/all-in-one:latest

# Configure Wisdoverse Nexus
export NEXIS_OTEL_EXPORT_ENDPOINT=http://localhost:4317
```

### Grafana Tempo

```bash
# Tempo listens on port 4317 for OTLP gRPC
export NEXIS_OTEL_EXPORT_ENDPOINT=http://tempo:4317
```

### OpenTelemetry Collector

```yaml
# otel-collector-config.yaml
receivers:
  otlp:
    protocols:
      grpc:
        endpoint: 0.0.0.0:4317

exporters:
  debug:

service:
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [debug]
```

## Graceful shutdown

On SIGTERM or Ctrl+C, the gateway drains accepted HTTP requests and flushes pending spans.
If you embed the gateway library, initialize it with `observability::init()`.
After your application drains requests, call `observability::shutdown()` on a blocking thread while the Tokio runtime is active.

## Troubleshooting

1. Confirm that the gateway build enables the `otel` feature.
2. Check that the exporter is `otlp`.
3. Check that the receiver listens for OTLP/gRPC, typically on port 4317.
4. Check that the log filter enables the request span's `nexis_gateway` target at `info`.
