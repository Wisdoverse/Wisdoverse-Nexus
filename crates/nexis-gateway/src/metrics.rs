//! Prometheus metrics for Wisdoverse Nexus Gateway
//!
//! Exposes metrics for monitoring gateway performance and health.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use lazy_static::lazy_static;
use prometheus::{
    core::Collector, proto::MetricFamily, register_counter, register_counter_vec, register_gauge,
    register_gauge_vec, register_histogram, register_histogram_vec, Counter, CounterVec, Gauge,
    GaugeVec, Histogram, HistogramVec,
};

const ROOMS_ACTIVE_NAME: &str = "nexis_rooms_active";
const ROOMS_ACTIVE_HELP: &str = "Number of active rooms";

lazy_static! {
    // ============================================================================
    // Connection Metrics
    // ============================================================================

    /// Total number of active WebSocket connections
    pub static ref CONNECTIONS_ACTIVE: Gauge =
        register_gauge!("nexis_connections_active", "Number of active WebSocket connections").unwrap();

    /// Total number of connections ever established
    pub static ref CONNECTIONS_TOTAL: Counter =
        register_counter!("nexis_connections_total", "Total number of connections established").unwrap();

    /// Connection errors by type
    pub static ref CONNECTION_ERRORS: CounterVec =
        register_counter_vec!("nexis_connection_errors", "Connection errors by type", &["error_type"]).unwrap();

    // ============================================================================
    // Message Metrics
    // ============================================================================

    /// Total messages received
    pub static ref MESSAGES_RECEIVED: Counter =
        register_counter!("nexis_messages_received_total", "Total messages received").unwrap();

    /// Total messages sent
    pub static ref MESSAGES_SENT: Counter =
        register_counter!("nexis_messages_sent_total", "Total messages sent").unwrap();

    /// Message processing latency
    pub static ref MESSAGE_LATENCY: Histogram = register_histogram!(
        "nexis_message_latency_seconds",
        "Message processing latency in seconds",
        vec![0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
    ).unwrap();

    /// Messages by type
    pub static ref MESSAGES_BY_TYPE: CounterVec =
        register_counter_vec!("nexis_messages_by_type", "Messages by type", &["type"]).unwrap();

    /// Message size distribution
    pub static ref MESSAGE_SIZE: Histogram = register_histogram!(
        "nexis_message_size_bytes",
        "Message size in bytes",
        vec![64.0, 256.0, 1024.0, 4096.0, 16384.0, 65536.0, 262144.0]
    ).unwrap();

    // ============================================================================
    // AI Provider Metrics
    // ============================================================================

    pub static ref AGENT_RUNS_TOTAL: CounterVec =
        register_counter_vec!("nexis_agent_runs_total", "Terminal governed agent runs", &["status"]).unwrap();

    /// AI provider requests
    pub static ref AI_REQUESTS_TOTAL: CounterVec =
        register_counter_vec!("nexis_ai_requests_total", "Total AI provider requests", &["provider"]).unwrap();

    /// AI provider errors
    pub static ref AI_ERRORS: CounterVec =
        register_counter_vec!("nexis_ai_errors_total", "AI provider errors", &["provider", "error_type"]).unwrap();

    /// AI request latency
    pub static ref AI_LATENCY: HistogramVec = register_histogram_vec!(
        "nexis_ai_latency_seconds",
        "AI request latency in seconds",
        &["provider"],
        vec![0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0]
    ).unwrap();

    /// AI tokens used
    pub static ref AI_TOKENS_TOTAL: CounterVec =
        register_counter_vec!("nexis_ai_tokens_total", "Total AI tokens used", &["provider", "type"]).unwrap();

    // ============================================================================
    // Room Metrics
    // ============================================================================

    /// The process-wide room gauge that application code can set.
    ///
    /// The HTTP `/metrics` endpoint samples the repository for its router.
    pub static ref ROOMS_ACTIVE: Gauge =
        register_gauge!(ROOMS_ACTIVE_NAME, ROOMS_ACTIVE_HELP).unwrap();

    /// Total rooms created (business KPI)
    pub static ref ROOMS_CREATED_TOTAL: Counter =
        register_counter!("nexis_rooms_created_total", "Total number of rooms created").unwrap();

    /// Room members
    pub static ref ROOM_MEMBERS: GaugeVec =
        register_gauge_vec!("nexis_room_members", "Number of members per room", &["room_id"]).unwrap();

    /// Business operation throughput (events per operation)
    pub static ref OPERATION_THROUGHPUT_TOTAL: CounterVec =
        register_counter_vec!("nexis_operation_throughput_total", "Operation throughput by operation", &["operation"]).unwrap();

    /// Business operation latency
    pub static ref OPERATION_LATENCY: HistogramVec = register_histogram_vec!(
        "nexis_operation_latency_seconds",
        "Operation latency in seconds",
        &["operation"],
        vec![0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5]
    ).unwrap();

    /// Business operation errors
    pub static ref OPERATION_ERRORS_TOTAL: CounterVec =
        register_counter_vec!("nexis_operation_errors_total", "Operation errors by operation and type", &["operation", "error_type"]).unwrap();

    // ============================================================================
    // HTTP Metrics
    // ============================================================================

    /// HTTP requests by method and path
    pub static ref HTTP_REQUESTS_TOTAL: CounterVec =
        register_counter_vec!("nexis_http_requests_total", "Total HTTP requests", &["method", "path"]).unwrap();

    /// HTTP request latency
    pub static ref HTTP_LATENCY: HistogramVec = register_histogram_vec!(
        "nexis_http_latency_seconds",
        "HTTP request latency in seconds",
        &["method", "path"],
        vec![0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0]
    ).unwrap();

    /// HTTP response status codes
    pub static ref HTTP_RESPONSES: CounterVec =
        register_counter_vec!("nexis_http_responses_total", "HTTP responses by status code", &["method", "path", "status"]).unwrap();

    // ============================================================================
    // System Metrics
    // ============================================================================

    /// Build info
    pub static ref BUILD_INFO: GaugeVec =
        register_gauge_vec!("nexis_build_info", "Build information", &["version", "commit"]).unwrap();

    // ============================================================================
    // Connection Pool Metrics
    // ============================================================================

    /// Active connections in sharded pool
    pub static ref POOL_CONNECTIONS_ACTIVE: Gauge =
        register_gauge!("nexis_pool_connections_active", "Active connections in sharded pool").unwrap();

    /// Peak connections in sharded pool
    pub static ref POOL_CONNECTIONS_PEAK: Gauge =
        register_gauge!("nexis_pool_connections_peak", "Peak connections in sharded pool").unwrap();

    /// Total connections created
    pub static ref POOL_CONNECTIONS_TOTAL: Counter =
        register_counter!("nexis_pool_connections_total", "Total connections ever created in pool").unwrap();

    /// Messages sent via broadcast
    pub static ref POOL_MESSAGES_SENT: Counter =
        register_counter!("nexis_pool_messages_sent_total", "Messages sent via pool broadcast").unwrap();

    /// Messages dropped
    pub static ref POOL_MESSAGES_DROPPED: Counter =
        register_counter!("nexis_pool_messages_dropped_total", "Messages dropped in pool broadcast").unwrap();
}

pub(crate) fn record_operation_success(operation: &str, start: Instant) {
    OPERATION_THROUGHPUT_TOTAL
        .with_label_values(&[operation])
        .inc();
    OPERATION_LATENCY
        .with_label_values(&[operation])
        .observe(start.elapsed().as_secs_f64());
}

pub(crate) fn record_operation_error(operation: &str, error_type: &str, start: Instant) {
    OPERATION_ERRORS_TOTAL
        .with_label_values(&[operation, error_type])
        .inc();
    OPERATION_LATENCY
        .with_label_values(&[operation])
        .observe(start.elapsed().as_secs_f64());
}

/// Initialize metrics with build info
pub fn init_metrics() {
    // Set build info
    BUILD_INFO
        .with_label_values(&[
            env!("CARGO_PKG_VERSION"),
            option_env!("GIT_COMMIT_SHA").unwrap_or("unknown"),
        ])
        .set(1.0);
}

/// Export the process-wide metrics in Prometheus format.
///
/// This includes `ROOMS_ACTIVE` if registered.
/// The HTTP `/metrics` endpoint samples the repository for its router.
pub fn export() -> String {
    encode_metrics(&gather_metrics())
}

pub(crate) fn export_with_room_count(room_count: Option<usize>) -> String {
    let mut metric_families = gather_metrics();
    metric_families.retain(|family| family.name() != ROOMS_ACTIVE_NAME);
    if let Some(count) = room_count {
        let gauge = Gauge::new(ROOMS_ACTIVE_NAME, ROOMS_ACTIVE_HELP).unwrap();
        gauge.set(count as f64);
        metric_families.extend(gauge.collect());
    }
    encode_metrics(&metric_families)
}

fn gather_metrics() -> Vec<MetricFamily> {
    lazy_static::initialize(&CONNECTIONS_TOTAL);
    lazy_static::initialize(&CONNECTIONS_ACTIVE);
    prometheus::gather()
}

fn encode_metrics(metric_families: &[MetricFamily]) -> String {
    use prometheus::Encoder;

    let encoder = prometheus::TextEncoder::new();
    let mut buffer = Vec::new();
    encoder.encode(metric_families, &mut buffer).unwrap();
    String::from_utf8(buffer).unwrap()
}

// ============================================================================
// Connection Pool Metrics Helpers
// ============================================================================

/// Record a new connection in the pool
pub fn record_pool_connection_added(count: usize) {
    POOL_CONNECTIONS_ACTIVE.set(count as f64);
    POOL_CONNECTIONS_TOTAL.inc();
}

/// Record a connection removed from the pool
pub fn record_pool_connection_removed(count: usize) {
    POOL_CONNECTIONS_ACTIVE.set(count as f64);
}

/// Update peak connections if current is higher
pub fn record_pool_peak_if_higher(current: usize) {
    static PEAK_TRACKER: AtomicUsize = AtomicUsize::new(0);

    let previous_peak = PEAK_TRACKER.fetch_max(current, Ordering::Relaxed);
    if current > previous_peak {
        // Winning deltas can publish in any order without lowering the gauge.
        POOL_CONNECTIONS_PEAK.add((current - previous_peak) as f64);
    }
}

static ACTIVE_POOL_ENTRIES: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn track_pool_entry_added() {
    let count = ACTIVE_POOL_ENTRIES.fetch_add(1, Ordering::Relaxed) + 1;
    POOL_CONNECTIONS_ACTIVE.inc();
    record_pool_peak_if_higher(count);
}

pub(crate) fn track_pool_entry_dropped() {
    ACTIVE_POOL_ENTRIES.fetch_sub(1, Ordering::Relaxed);
    POOL_CONNECTIONS_ACTIVE.dec();
}

/// Record a message sent via broadcast
pub fn record_pool_message_sent() {
    POOL_MESSAGES_SENT.inc();
}

/// Record a message dropped
pub fn record_pool_message_dropped() {
    POOL_MESSAGES_DROPPED.inc();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_can_be_exported() {
        // Increment some counters
        MESSAGES_RECEIVED.inc();
        CONNECTIONS_TOTAL.inc();
        ROOMS_CREATED_TOTAL.inc();
        OPERATION_THROUGHPUT_TOTAL
            .with_label_values(&["create_room"])
            .inc();

        // Export should not panic
        let exported = export();
        assert!(exported.contains("nexis_messages_received_total"));
        assert!(exported.contains("nexis_connections_total"));
        assert!(exported.contains("nexis_rooms_created_total"));
        assert!(exported.contains("nexis_operation_throughput_total"));
    }
}
