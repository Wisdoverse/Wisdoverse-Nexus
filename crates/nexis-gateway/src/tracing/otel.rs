//! OpenTelemetry integration for distributed tracing
//!
//! Enable with `OTEL_ENABLED=true` environment variable.

use crate::observability::tracing::{self as telemetry, TracingConfig};
use std::env;

/// Initialize OpenTelemetry tracing
///
/// # Arguments
/// * `endpoint` - OTLP collector endpoint (e.g., "http://localhost:4317")
///
/// # Errors
/// Returns an error if initialization fails. Call from an active Tokio runtime.
pub fn init_otel(endpoint: &str) -> Result<(), Box<dyn std::error::Error>> {
    let service_name =
        env::var("OTEL_SERVICE_NAME").unwrap_or_else(|_| TracingConfig::default().service_name);
    telemetry::init_otlp(Some(endpoint), service_name, None)?;
    Ok(())
}

/// Initialize OpenTelemetry from environment variables
///
/// Uses:
/// - `OTEL_EXPORTER_OTLP_ENDPOINT`: Collector endpoint (default: http://localhost:4317)
/// - `OTEL_SERVICE_NAME`: Service name (default: nexis-gateway)
pub fn init_from_env() -> Result<(), Box<dyn std::error::Error>> {
    if env::var("OTEL_ENABLED").is_err() {
        tracing::debug!("OpenTelemetry not enabled (set OTEL_ENABLED to enable)");
        return Ok(());
    }

    let endpoint = env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
        .unwrap_or_else(|_| "http://localhost:4317".to_string());

    init_otel(&endpoint)
}

/// Shutdown OpenTelemetry tracer
///
/// Call this on a blocking thread before the Tokio runtime exits.
pub fn shutdown() {
    telemetry::shutdown_tracing();
}
