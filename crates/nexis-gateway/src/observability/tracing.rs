//! Distributed tracing integration with OpenTelemetry
//!
//! This module provides OpenTelemetry (OTLP) integration for distributed tracing,
//! enabling end-to-end request tracing across services.
//!
//! # Feature Flag
//!
//! This module is only available when the `otel` feature is enabled.
//!
//! # Configuration
//!
//! Environment variables:
//! - `NEXIS_OTEL_EXPORTER`: Exporter type (`otlp`, `stdout`, or `none`)
//! - `NEXIS_OTEL_EXPORT_ENDPOINT`: OTLP collector endpoint (e.g., `http://localhost:4317`)
//! - `OTEL_SERVICE_NAME`: Service name for spans (default: `nexis-gateway`)
//!
//! # Span Creation and Propagation
//!
//! Use `tracing` macros to create spans:
//!
//! ```rust,ignore
//! #[tracing::instrument(
//!     name = "gateway.handle_request",
//!     skip(request),
//!     fields(
//!         request_id = %request.id,
//!         method = %request.method,
//!         path = %request.path
//!     )
//! )]
//! async fn handle_request(request: Request) -> Response {
//!     // Your handler code
//! }
//! ```

use anyhow::{anyhow, Result};
use opentelemetry::trace::TracerProvider;
use opentelemetry_sdk::{trace::SdkTracerProvider, Resource};
use std::sync::Mutex;
use tracing_log::{AsLog, LogTracer};

use super::logging::{format_layer, init_logging_with_config, LoggingConfig};
use opentelemetry_otlp::{
    tonic_types::transport::ClientTlsConfig, WithExportConfig, WithTonicConfig,
};
use tracing_subscriber::{filter::filter_fn, layer::SubscriberExt, EnvFilter, Layer};

/// Tracing exporter configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExporterType {
    /// Export to OTLP collector (e.g., Jaeger, Tempo, or other OTLP receivers)
    Otlp,
    /// Print traces to stdout (useful for debugging)
    Stdout,
    /// No export (tracing disabled)
    None,
}

impl std::str::FromStr for ExporterType {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "otlp" => Ok(Self::Otlp),
            "stdout" => Ok(Self::Stdout),
            "none" => Ok(Self::None),
            other => Err(format!(
                "invalid exporter '{}', expected: otlp, stdout, or none",
                other
            )),
        }
    }
}

/// Configuration for distributed tracing.
#[derive(Debug, Clone)]
pub struct TracingConfig {
    /// Type of exporter to use.
    pub exporter: ExporterType,
    /// OTLP collector endpoint (only used when exporter is `Otlp`).
    pub endpoint: Option<String>,
    /// Service name for spans.
    pub service_name: String,
}

impl Default for TracingConfig {
    fn default() -> Self {
        Self {
            exporter: ExporterType::Stdout,
            endpoint: None,
            service_name: "nexis-gateway".to_string(),
        }
    }
}

impl TracingConfig {
    /// Create configuration from environment variables.
    ///
    /// # Environment Variables
    ///
    /// - `NEXIS_OTEL_EXPORTER`: Exporter type (`otlp`, `stdout`, `none`). Defaults to `stdout` for missing or unknown values.
    /// - `NEXIS_OTEL_EXPORT_ENDPOINT`: OTLP endpoint (required if exporter is `otlp`)
    /// - `OTEL_SERVICE_NAME`: Service name, default: `nexis-gateway`
    pub fn from_env() -> Result<Self> {
        let exporter = std::env::var("NEXIS_OTEL_EXPORTER")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(ExporterType::Stdout);

        let endpoint = std::env::var("NEXIS_OTEL_EXPORT_ENDPOINT").ok();

        // Validate that OTLP has an endpoint
        if exporter == ExporterType::Otlp
            && endpoint
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        {
            return Err(anyhow!(
                "NEXIS_OTEL_EXPORTER=otlp requires NEXIS_OTEL_EXPORT_ENDPOINT to be set"
            ));
        }

        let service_name =
            std::env::var("OTEL_SERVICE_NAME").unwrap_or_else(|_| "nexis-gateway".to_string());

        Ok(Self {
            exporter,
            endpoint,
            service_name,
        })
    }
}

/// Initialize distributed tracing with the given configuration.
///
/// This sets up OpenTelemetry tracing with the configured exporter.
///
/// # Errors
///
/// Returns an error if:
/// - The OTLP exporter fails to initialize
/// - The global subscriber is already set
///
/// # Example
///
/// ```rust,no_run
/// use nexis_gateway::observability::tracing::{init_tracing_with_config, TracingConfig, ExporterType};
///
/// let config = TracingConfig {
///     exporter: ExporterType::Otlp,
///     endpoint: Some("http://localhost:4317".to_string()),
///     service_name: "nexis-gateway".to_string(),
/// };
///
/// init_tracing_with_config(config).expect("Failed to initialize tracing");
/// ```
pub fn init_tracing_with_config(config: TracingConfig) -> Result<()> {
    match config.exporter {
        ExporterType::Otlp => init_otlp(
            config.endpoint.as_deref(),
            config.service_name,
            Some(LoggingConfig::from_env()),
        ),
        ExporterType::Stdout => {
            tracing::info!(target: "observability.tracing", exporter = "stdout", "Structured logging handles stdout tracing");
            Ok(())
        }
        ExporterType::None => {
            tracing::info!(target: "observability.tracing", exporter = "none", "Distributed tracing disabled");
            Ok(())
        }
    }
}

pub(super) fn init_combined() -> Result<()> {
    let config = TracingConfig::from_env()?;
    let logging = LoggingConfig::from_env();
    if config.exporter == ExporterType::Otlp {
        init_otlp(
            config.endpoint.as_deref(),
            config.service_name,
            Some(logging),
        )
    } else {
        init_logging_with_config(logging)
    }
}

pub(crate) fn init_otlp(
    endpoint: Option<&str>,
    service_name: String,
    logging: Option<LoggingConfig>,
) -> Result<()> {
    let endpoint = endpoint
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow!("OTLP exporter requires an endpoint"))?;
    let endpoint =
        reqwest::Url::parse(endpoint).map_err(|_| anyhow!("invalid OTLP gRPC endpoint"))?;
    if !matches!(endpoint.scheme(), "http" | "https") || !endpoint.has_host() {
        return Err(anyhow!(
            "OTLP gRPC endpoint requires an absolute HTTP or HTTPS URL"
        ));
    }
    tokio::runtime::Handle::try_current()
        .map_err(|_| anyhow!("OTLP gRPC initialization requires a Tokio runtime"))?;
    let mut exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(endpoint.as_str());
    if endpoint.scheme() == "https" {
        exporter = exporter.with_tls_config(ClientTlsConfig::new().with_native_roots());
    }
    let exporter = exporter.build()?;
    let provider = SdkTracerProvider::builder()
        .with_resource(Resource::builder().with_service_name(service_name).build())
        .with_batch_exporter(exporter)
        .build();
    let telemetry = tracing_opentelemetry::layer()
        .with_tracer(provider.tracer("nexis-gateway"))
        // The gateway request span uses the matched route. Tower spans include the raw URI.
        .with_filter(filter_fn(|metadata| {
            !metadata.target().starts_with("tower_http::trace")
        }));
    let env_filter = logging.as_ref().map(|config| EnvFilter::new(&config.level));
    let fmt_layer = logging.as_ref().map(format_layer);

    let subscriber = tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt_layer)
        .with(telemetry);
    let mut active = PROVIDER.lock().expect("OTel provider lock poisoned");
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| anyhow!("failed to initialize tracing subscriber: {error}"))?;
    *active = Some(provider.clone());
    drop(active);
    opentelemetry::global::set_tracer_provider(provider);

    if logging.is_some() {
        // Keep any logger already installed by the embedding application.
        let _ = LogTracer::builder()
            .with_max_level(tracing::level_filters::LevelFilter::current().as_log())
            .init();
    }
    tracing::info!(target: "observability.tracing", exporter = "otlp", "OpenTelemetry tracing initialized");
    Ok(())
}

static PROVIDER: Mutex<Option<SdkTracerProvider>> = Mutex::new(None);

/// Initialize distributed tracing with environment-based configuration.
///
/// This is the main entry point for tracing initialization.
/// Configuration is read from environment variables.
///
/// # Environment Variables
///
/// See [`TracingConfig::from_env`] for supported environment variables.
///
/// # Errors
///
/// Returns an error if configuration is invalid or initialization fails.
///
/// # Example
///
/// ```rust,no_run
/// // Set via environment:
/// // NEXIS_OTEL_EXPORTER=otlp
/// // NEXIS_OTEL_EXPORT_ENDPOINT=http://localhost:4317
///
/// use nexis_gateway::observability::tracing::init_tracing;
///
/// init_tracing().expect("Failed to initialize tracing");
/// ```
pub fn init_tracing() -> Result<()> {
    let config = TracingConfig::from_env()?;
    init_tracing_with_config(config)
}

/// Shutdown the OpenTelemetry tracer gracefully.
///
/// Call this during application shutdown to ensure all pending spans
/// are flushed to the exporter. Use a blocking thread when the current
/// Tokio runtime must continue to drive the gRPC client.
///
/// # Example
///
/// ```rust,no_run
/// use nexis_gateway::observability::tracing::shutdown_tracing;
///
/// // During shutdown:
/// shutdown_tracing();
/// ```
pub fn shutdown_tracing() {
    let provider = PROVIDER.lock().expect("OTel provider lock poisoned").take();
    if let Some(provider) = provider {
        if let Err(error) = provider.shutdown() {
            tracing::warn!(%error, "OpenTelemetry tracer shutdown failed");
        }
    }
}

/// Create a tracing span with request ID for correlation.
///
/// This is a convenience function for creating spans that include
/// a request ID for log correlation.
///
/// # Example
///
/// ```rust,ignore
/// use nexis_gateway::observability::tracing::request_span;
/// use uuid::Uuid;
///
/// let request_id = Uuid::new_v4().to_string();
/// let span = request_span(&request_id, "handle_http_request");
/// let _enter = span.enter();
/// // Your code here
/// ```
pub fn request_span(request_id: &str, name: &'static str) -> tracing::Span {
    tracing::info_span!(
        "gateway.request",
        request_id = %request_id,
        otel.name = %name
    )
}

/// Create a tracing span for HTTP requests with standard fields.
///
/// # Example
///
/// ```rust,ignore
/// use nexis_gateway::observability::tracing::http_request_span;
///
/// let span = http_request_span("req-123", "GET", "/api/users");
/// let _enter = span.enter();
/// // Your handler code here
/// ```
pub fn http_request_span(request_id: &str, method: &str, path: &str) -> tracing::Span {
    tracing::info_span!(
        "http.request",
        request_id = %request_id,
        http.method = %method,
        http.route = %path,
        otel.name = %"http.request"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn exporter_type_parsing() {
        assert_eq!(ExporterType::from_str("otlp").unwrap(), ExporterType::Otlp);
        assert_eq!(ExporterType::from_str("OTLP").unwrap(), ExporterType::Otlp);
        assert_eq!(
            ExporterType::from_str("stdout").unwrap(),
            ExporterType::Stdout
        );
        assert_eq!(
            ExporterType::from_str("STDOUT").unwrap(),
            ExporterType::Stdout
        );
        assert_eq!(ExporterType::from_str("none").unwrap(), ExporterType::None);
        assert_eq!(ExporterType::from_str("NONE").unwrap(), ExporterType::None);
        assert!(ExporterType::from_str("invalid").is_err());
    }

    #[test]
    fn tracing_config_defaults() {
        let config = TracingConfig::default();
        assert_eq!(config.exporter, ExporterType::Stdout);
        assert_eq!(config.service_name, "nexis-gateway");
        assert!(config.endpoint.is_none());
    }

    #[test]
    fn shutdown_is_safe() {
        // Should not panic even if never initialized
        shutdown_tracing();
    }

    #[test]
    #[allow(deprecated)]
    fn legacy_shutdown_is_safe() {
        crate::tracing::shutdown();
    }
}
