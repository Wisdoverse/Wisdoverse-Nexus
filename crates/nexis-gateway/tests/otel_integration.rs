#![cfg(feature = "otel")]

use std::time::Duration;

use nexis_gateway::observability::tracing::{self as telemetry, ExporterType, TracingConfig};
use opentelemetry_proto::tonic::{
    collector::trace::v1::{
        trace_service_server::{TraceService, TraceServiceServer},
        ExportTraceServiceRequest, ExportTraceServiceResponse,
    },
    common::v1::{any_value::Value, KeyValue},
};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{Request, Response, Status};

struct Collector(mpsc::UnboundedSender<ExportTraceServiceRequest>);

#[tonic::async_trait]
impl TraceService for Collector {
    async fn export(
        &self,
        request: Request<ExportTraceServiceRequest>,
    ) -> Result<Response<ExportTraceServiceResponse>, Status> {
        self.0
            .send(request.into_inner())
            .map_err(|_| Status::unavailable("test receiver closed"))?;
        Ok(Response::new(ExportTraceServiceResponse::default()))
    }
}

async fn collector(
    mut server: tonic::transport::Server,
    scheme: &str,
) -> (String, mpsc::UnboundedReceiver<ExportTraceServiceRequest>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        server
            .add_service(TraceServiceServer::new(Collector(tx)))
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (format!("{scheme}://{address}"), rx)
}

fn has_attribute(attributes: &[KeyValue], key: &str, value: &str) -> bool {
    attributes.iter().any(|attribute| {
        attribute.key == key
            && matches!(
                attribute.value.as_ref().and_then(|value| value.value.as_ref()),
                Some(Value::StringValue(actual)) if actual == value
            )
    })
}

struct ExistingLogger(std::sync::atomic::AtomicBool);

impl log::Log for ExistingLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.target() == "synthetic-logger"
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            self.0.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn flush(&self) {}
}

#[tokio::test]
#[allow(deprecated)]
async fn exports_tracing_and_global_spans_with_an_existing_logger() {
    use opentelemetry::trace::{Span, Tracer};
    use std::sync::atomic::{AtomicBool, Ordering};

    static LOGGER: ExistingLogger = ExistingLogger(AtomicBool::new(false));
    log::set_logger(&LOGGER).unwrap();
    log::set_max_level(log::LevelFilter::Info);

    let (endpoint, mut trace) = collector(tonic::transport::Server::builder(), "http").await;
    telemetry::init_tracing_with_config(TracingConfig::default()).unwrap();
    telemetry::init_tracing_with_config(TracingConfig {
        exporter: ExporterType::None,
        ..TracingConfig::default()
    })
    .unwrap();
    telemetry::init_tracing_with_config(TracingConfig {
        exporter: ExporterType::Otlp,
        endpoint: Some(endpoint.clone()),
        service_name: "synthetic-gateway-facade".into(),
    })
    .unwrap();
    let error = nexis_gateway::tracing::init_otel(&endpoint).unwrap_err();
    assert!(error
        .to_string()
        .contains("failed to initialize tracing subscriber"));
    log::info!(target: "synthetic-logger", "embedding logger still active");
    assert!(LOGGER.0.load(Ordering::Relaxed));
    assert_eq!(log::max_level(), log::LevelFilter::Info);

    let span = telemetry::request_span("synthetic-request", "synthetic.operation");
    span.in_scope(|| tracing::info!("synthetic event"));
    drop(span);
    opentelemetry::global::tracer("synthetic-global")
        .start("synthetic.global")
        .end();

    tokio::task::spawn_blocking(|| {
        nexis_gateway::tracing::shutdown();
        nexis_gateway::observability::shutdown();
    })
    .await
    .unwrap();

    let request = timeout(Duration::from_secs(5), trace.recv())
        .await
        .expect("collector timed out")
        .unwrap();
    let mut spans = request
        .resource_spans
        .iter()
        .filter(|batch| {
            batch.resource.as_ref().is_some_and(|resource| {
                has_attribute(
                    &resource.attributes,
                    "service.name",
                    "synthetic-gateway-facade",
                )
            })
        })
        .flat_map(|batch| &batch.scope_spans)
        .flat_map(|scope| &scope.spans);
    assert!(
        spans.clone().any(|span| span.name == "synthetic.operation"
            && has_attribute(&span.attributes, "request_id", "synthetic-request")),
        "{request:?}"
    );
    assert!(
        spans.any(|span| span.name == "synthetic.global"),
        "{request:?}"
    );
}

#[cfg(unix)]
fn gateway() -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_nexis-gateway"));
    command
        .kill_on_drop(true)
        .env("TOKIO_WORKER_THREADS", "2")
        .env("NEXIS_ENV", "development")
        .env("NEXIS_ROOM_STORAGE", "memory")
        .env("NEXIS_DEFAULT_PROVIDER", "mock")
        .env("NEXIS_LOG_FORMAT", "json")
        .env("NEXIS_LOG_SPANS", "true")
        .env("NEXIS_LOG_LEVEL", "nexis_gateway=info,tower_http=debug")
        .env("NEXIS_OTEL_EXPORTER", "otlp")
        .env_remove("NEXIS_OTEL_EXPORT_ENDPOINT")
        .env_remove("OTEL_EXPORTER_OTLP_HEADERS")
        .env_remove("OTEL_EXPORTER_OTLP_TRACES_HEADERS")
        .env_remove("SSL_CERT_FILE")
        .env_remove("SSL_CERT_DIR")
        .env("OTEL_TRACES_SAMPLER", "always_on")
        .env("OTEL_BSP_MAX_EXPORT_BATCH_SIZE", "512")
        .env("OTEL_BSP_SCHEDULE_DELAY", "60000")
        .env("OTEL_SERVICE_NAME", "synthetic-gateway-process");
    command
}

#[cfg(unix)]
async fn request_and_stop(
    mut command: tokio::process::Command,
    endpoint: &str,
    correlation_ids: &[&str],
    trace: &mut mpsc::UnboundedReceiver<ExportTraceServiceRequest>,
) -> String {
    use std::process::Stdio;

    let reservation = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = reservation.local_addr().unwrap();
    drop(reservation);

    let child = command
        .env("NEXIS_OTEL_EXPORT_ENDPOINT", endpoint)
        .env("NEXIS_BIND_ADDR", address.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    timeout(Duration::from_secs(10), async {
        for (index, &correlation_id) in correlation_ids.iter().enumerate() {
            let response = loop {
                let request = client
                    .get(format!(
                        "http://{address}/health?input=synthetic-query-value"
                    ))
                    .header("x-correlation-id", correlation_id);
                match request.send().await {
                    Ok(response) => break response,
                    Err(error) if index == 0 && error.is_connect() => {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    Err(error) => panic!("request {correlation_id} failed: {error}"),
                }
            };
            assert!(response.status().is_success(), "{correlation_id}");
            assert_eq!(response.headers()["x-correlation-id"], correlation_id);
            assert_eq!(response.text().await.unwrap(), "OK", "{correlation_id}");
        }
    })
    .await
    .expect("gateway did not start");
    assert!(matches!(
        trace.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));

    let signal = tokio::process::Command::new("kill")
        .args(["-TERM", &child.id().unwrap().to_string()])
        .status()
        .await
        .unwrap();
    assert!(signal.success());
    let output = timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .expect("gateway did not stop")
        .unwrap();
    assert!(output.status.success());
    let logs = String::from_utf8_lossy(&output.stdout);
    let mut records = logs
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    assert!(
        records.clone().any(|log| {
            log["level"] == "DEBUG"
                && log["target"]
                    .as_str()
                    .is_some_and(|target| target.starts_with("tower_http::trace"))
        }),
        "{logs}"
    );
    assert!(
        records.any(|log| log["fields"]["message"] == "Server stopped"),
        "{logs}"
    );

    logs.into_owned()
}

#[cfg(unix)]
#[tokio::test]
async fn gateway_flushes_http_trace_on_sigterm() {
    let (endpoint, mut trace) = collector(tonic::transport::Server::builder(), "http").await;
    let correlation_ids: [String; 3] =
        std::array::from_fn(|index| format!("synthetic-http-request-{index}"));
    let ids = correlation_ids.each_ref().map(String::as_str);
    let logs = request_and_stop(gateway(), &endpoint, &ids, &mut trace).await;
    assert!(
        !logs.contains("OpenTelemetry tracer shutdown failed"),
        "{logs}"
    );

    let mut exports = vec![timeout(Duration::from_secs(5), trace.recv())
        .await
        .expect("collector timed out")
        .unwrap()];
    while let Ok(export) = trace.try_recv() {
        exports.push(export);
    }
    assert!(!format!("{exports:?}").contains("synthetic-query-value"));

    let spans: Vec<_> = exports
        .iter()
        .flat_map(|export| &export.resource_spans)
        .filter(|batch| {
            batch.resource.as_ref().is_some_and(|resource| {
                has_attribute(
                    &resource.attributes,
                    "service.name",
                    "synthetic-gateway-process",
                )
            })
        })
        .flat_map(|batch| &batch.scope_spans)
        .flat_map(|scope| &scope.spans)
        .filter(|span| span.name == "gateway.http.request")
        .collect();
    assert_eq!(spans.len(), ids.len(), "{exports:?}");
    for id in ids {
        assert_eq!(
            spans
                .iter()
                .filter(|span| span.parent_span_id.is_empty()
                    && has_attribute(&span.attributes, "method", "GET")
                    && has_attribute(&span.attributes, "path", "/health")
                    && has_attribute(&span.attributes, "correlation_id", id))
                .count(),
            1,
            "{id}: {exports:?}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn gateway_validates_https_collector_certificate() {
    use tonic::transport::{Identity, Server, ServerTlsConfig};

    // Generate the short-lived loopback certificate and key in memory.
    let output = tokio::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=127.0.0.1",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-keyout",
            "/dev/stdout",
            "-out",
            "/dev/stdout",
        ])
        .output()
        .await
        .expect("OpenSSL must be installed for loopback TLS verification");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let pem = String::from_utf8(output.stdout).unwrap();
    let cert_start = pem.find("-----BEGIN CERTIFICATE-----").unwrap();
    let (key, cert) = pem.split_at(cert_start);
    let server = Server::builder()
        .tls_config(ServerTlsConfig::new().identity(Identity::from_pem(cert, key)))
        .unwrap();
    let (endpoint, mut trace) = collector(server, "https").await;

    let ids = ["synthetic-http-request"];
    let untrusted = request_and_stop(gateway(), &endpoint, &ids, &mut trace).await;
    assert!(
        matches!(trace.try_recv(), Err(mpsc::error::TryRecvError::Empty)),
        "{untrusted}"
    );

    let directory = tempfile::tempdir().unwrap();
    let bundle = directory.path().join("loopback.crt");
    std::fs::write(&bundle, cert).unwrap();
    let mut trusted = gateway();
    trusted.env("SSL_CERT_FILE", bundle);
    let logs = request_and_stop(trusted, &endpoint, &ids, &mut trace).await;
    assert!(
        !logs.contains("OpenTelemetry tracer shutdown failed"),
        "{logs}"
    );
    let request = timeout(Duration::from_secs(5), trace.recv())
        .await
        .expect("trusted HTTPS collector timed out")
        .unwrap();
    assert!(request.resource_spans.iter().any(|batch| {
        batch
            .scope_spans
            .iter()
            .flat_map(|scope| &scope.spans)
            .any(|span| span.name == "gateway.http.request")
    }));
}

#[cfg(unix)]
#[tokio::test]
async fn gateway_validates_otlp_endpoint_before_binding() {
    for (endpoint, expected) in [
        (None, "NEXIS_OTEL_EXPORT_ENDPOINT"),
        (
            Some("http://collector.example:bad"),
            "invalid OTLP gRPC endpoint",
        ),
        (
            Some("https://collector.example:99999"),
            "invalid OTLP gRPC endpoint",
        ),
        (Some("http://[::1]:4317"), "invalid socket address syntax"),
    ] {
        let mut command = gateway();
        command.env("NEXIS_BIND_ADDR", "invalid-test-bind-address");
        if let Some(endpoint) = endpoint {
            command.env("NEXIS_OTEL_EXPORT_ENDPOINT", endpoint);
        }
        let output = timeout(Duration::from_secs(5), command.output())
            .await
            .expect("invalid configuration did not stop the gateway")
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{endpoint:?}: {error}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn gateway_keeps_stdout_logging_with_an_unknown_exporter() {
    let (_, mut trace) = collector(tonic::transport::Server::builder(), "http").await;
    let mut command = gateway();
    command.env("NEXIS_OTEL_EXPORTER", "synthetic-unknown-exporter");
    request_and_stop(
        command,
        "invalid-unused-endpoint",
        &["synthetic-http-request"],
        &mut trace,
    )
    .await;
    assert!(matches!(
        trace.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
}
