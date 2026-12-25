//! Message routing for Nexus Gateway

pub mod ws_router;

use axum::{
    extract::ws::WebSocketUpgrade,
    extract::{MatchedPath, Query, State},
    http::{HeaderValue, Request, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Instant;
use tracing::Instrument;
use uuid::Uuid;

#[cfg(feature = "persistence-sqlx")]
use crate::agent_runs::postgres::SqlxAgentRunRepository;
use crate::agent_runs::{infrastructure::configured_provider, AgentApplication};
use crate::connection::WebSocketState;
use crate::metrics::{
    export as export_metrics, HTTP_LATENCY, HTTP_REQUESTS_TOTAL, HTTP_RESPONSES,
    OPERATION_ERRORS_TOTAL,
};
use crate::privacy::{PrivacyApplication, PrivacyInterfaceState};
use crate::rooms::{RoomApplication, RoomInterfaceState};
use crate::search::{SearchApplication, SearchInterfaceState, SearchService};

#[derive(Clone)]
pub(crate) struct AppState {
    rooms: RoomApplication,
    agents: AgentApplication,
    privacy: PrivacyApplication,
    search_application: Option<SearchApplication>,
    ws_state: WebSocketState,
    #[cfg(feature = "persistence-sqlx")]
    durable_runs: Option<Arc<SqlxAgentRunRepository>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::try_new(RoomApplication::default()).expect("invalid agent provider configuration")
    }
}

impl AppState {
    fn try_new(rooms: RoomApplication) -> Result<Self, crate::agent_runs::domain::RunError> {
        let agents = AgentApplication::new(rooms.clone(), configured_provider()?);
        Ok(Self::with_agents(rooms, agents))
    }

    fn with_agents(rooms: RoomApplication, agents: AgentApplication) -> Self {
        Self {
            privacy: PrivacyApplication::with_agents(rooms.clone(), agents.clone()),
            agents,
            ws_state: WebSocketState::default().with_rooms(rooms.clone()),
            rooms,
            search_application: None,
            #[cfg(feature = "persistence-sqlx")]
            durable_runs: None,
        }
    }
}

impl AppState {
    #[allow(dead_code)]
    pub fn ws_state(&self) -> &WebSocketState {
        &self.ws_state
    }
    fn with_search_service(mut self, service: Arc<dyn SearchService>) -> Self {
        self.search_application = Some(SearchApplication::new(service));
        self
    }
}

#[async_trait::async_trait]
impl RoomInterfaceState for AppState {
    fn rooms(&self) -> &RoomApplication {
        &self.rooms
    }

    async fn delete_room_data(&self, id: &str) -> Result<(), crate::rooms::RoomCommandError> {
        self.privacy.delete_room_data(id).await
    }
}

impl crate::agent_runs::AgentInterfaceState for AppState {
    fn agents(&self) -> &crate::agent_runs::AgentApplication {
        &self.agents
    }
}

impl SearchInterfaceState for AppState {
    fn search_application(&self) -> Option<&SearchApplication> {
        self.search_application.as_ref()
    }
}

impl PrivacyInterfaceState for AppState {
    fn privacy(&self) -> &PrivacyApplication {
        &self.privacy
    }
}

type SharedState = AppState;
const OPENAPI_JSON: &str = include_str!("openapi.json");

fn v1_routes() -> Router<AppState> {
    Router::new()
        .route("/v1/auth/session", get(crate::auth::session))
        .merge(crate::rooms::routes())
        .merge(crate::agent_runs::routes())
        .merge(crate::search::routes())
        .merge(crate::privacy::routes())
        .merge(crate::collaboration::routes())
}

/// Build an in-memory router for embedded use and tests.
pub fn build_routes() -> Router {
    try_build_routes().expect("invalid gateway configuration")
}

/// Build an in-memory router without reading room storage configuration.
pub fn try_build_routes() -> Result<Router, crate::agent_runs::domain::RunError> {
    AppState::try_new(RoomApplication::default()).map(routes_with_state)
}

/// Build the configured gateway. Open PostgreSQL and apply migrations before serving.
pub async fn try_build_runtime_routes() -> anyhow::Result<Router> {
    match std::env::var("NEXIS_ROOM_STORAGE") {
        Err(std::env::VarError::NotPresent) => Ok(try_build_routes()?),
        Ok(mode) if mode == "memory" => Ok(try_build_routes()?),
        Ok(mode) if mode == "postgres" => postgres_routes().await,
        _ => anyhow::bail!("NEXIS_ROOM_STORAGE must be memory or postgres"),
    }
}

#[cfg(not(feature = "persistence-sqlx"))]
async fn postgres_routes() -> anyhow::Result<Router> {
    anyhow::bail!("NEXIS_ROOM_STORAGE=postgres requires the persistence-sqlx feature")
}

#[cfg(feature = "persistence-sqlx")]
async fn postgres_routes() -> anyhow::Result<Router> {
    anyhow::ensure!(
        !cfg!(feature = "multi-tenant"),
        "PostgreSQL room storage requires the single-tenant gateway"
    );
    let url = std::env::var("NEXIS_DATABASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!("NEXIS_DATABASE_URL is required for PostgreSQL room storage")
        })?;
    anyhow::ensure!(
        url.starts_with("postgres://") || url.starts_with("postgresql://"),
        "NEXIS_DATABASE_URL must use the postgres or postgresql scheme"
    );
    anyhow::ensure!(
        std::env::var("JWT_SECRET").is_ok_and(|value| !value.trim().is_empty()),
        "JWT_SECRET is required for PostgreSQL room storage"
    );
    anyhow::ensure!(
        std::env::var_os("NEXIS_ENCRYPTION_KEY").is_none(),
        "NEXIS_ENCRYPTION_KEY is unsupported with PostgreSQL room storage"
    );
    anyhow::ensure!(
        match std::env::var("NEXIS_ENCRYPTION_ENABLED") {
            Err(std::env::VarError::NotPresent) => true,
            Ok(value) => matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            ),
            Err(std::env::VarError::NotUnicode(_)) => false,
        },
        "NEXIS_ENCRYPTION_ENABLED must be disabled with PostgreSQL room storage"
    );

    let pool = crate::db::init_pool(&url)
        .await
        .map_err(|_| anyhow::anyhow!("could not connect to PostgreSQL room storage"))?;
    crate::db::initialize_schema(&pool)
        .await
        .map_err(|_| anyhow::anyhow!("could not migrate PostgreSQL room storage"))?;
    let rooms = RoomApplication::new(Arc::new(crate::rooms::SqlxRoomRepository::new(
        pool.clone(),
    )));
    let provider = configured_provider()?;
    let runs = Arc::new(if provider.is_some() {
        SqlxAgentRunRepository::start(pool).await?
    } else {
        SqlxAgentRunRepository::observer(pool)
    });
    let agents = AgentApplication::with_repository(rooms.clone(), provider, runs.clone());
    agents.recover_interrupted().await?;
    agents.start_maintenance();
    let mut state = AppState::with_agents(rooms, agents);
    state.durable_runs = Some(runs);
    Ok(routes_with_state(state))
}

/// Build an in-memory router with an explicitly supplied search service.
pub fn build_routes_with_search(search_service: Arc<dyn SearchService>) -> Router {
    routes_with_state(AppState::default().with_search_service(search_service))
}

fn routes_with_state(state: AppState) -> Router {
    let rate_limiter = Arc::new(crate::rate_limit::RateLimiter::from_env());

    Router::new()
        .route("/health", get(health_check))
        .route("/ready", get(readiness_check))
        .route("/metrics", get(metrics_handler))
        .route("/openapi.json", get(openapi_json))
        .route("/docs", get(swagger_ui))
        .route("/ws", get(websocket_handler))
        .merge(v1_routes().layer(middleware::from_fn_with_state(
            rate_limiter,
            crate::rate_limit::rate_limit_middleware,
        )))
        .layer(middleware::from_fn(correlation_id_middleware))
        .with_state(state)
}

/// Health check endpoint
async fn health_check() -> &'static str {
    "OK"
}

async fn readiness_check(
    #[cfg(feature = "persistence-sqlx")] State(state): State<SharedState>,
) -> StatusCode {
    #[cfg(feature = "persistence-sqlx")]
    if let Some(runs) = state.durable_runs {
        if !matches!(
            tokio::time::timeout(std::time::Duration::from_secs(2), runs.ready()).await,
            Ok(Ok(_))
        ) {
            return StatusCode::SERVICE_UNAVAILABLE;
        }
    }
    StatusCode::OK
}

async fn metrics_handler() -> impl IntoResponse {
    (
        StatusCode::OK,
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        export_metrics(),
    )
}

async fn openapi_json() -> impl IntoResponse {
    (
        StatusCode::OK,
        [("content-type", "application/json; charset=utf-8")],
        OPENAPI_JSON,
    )
}

async fn swagger_ui() -> impl IntoResponse {
    const SWAGGER_HTML: &str = r##"<!doctype html>
<html>
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Wisdoverse Nexus Gateway API Docs</title>
    <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css" />
  </head>
  <body>
    <div id="swagger-ui"></div>
    <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
    <script>
      window.ui = SwaggerUIBundle({
        url: "/openapi.json",
        dom_id: "#swagger-ui",
        deepLinking: true,
        docExpansion: "list"
      });
    </script>
  </body>
</html>
"##;

    Html(SWAGGER_HTML)
}

async fn correlation_id_middleware(request: Request<axum::body::Body>, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let method = match method.as_str() {
        standard @ ("GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
        | "CONNECT" | "TRACE") => standard,
        _ => "OTHER",
    };
    let matched = request.extensions().get::<MatchedPath>().cloned();
    let path = matched.as_ref().map_or("<unmatched>", MatchedPath::as_str);

    let correlation_id = request
        .headers()
        .get("x-correlation-id")
        .and_then(|v| v.to_str().ok())
        .map_or_else(|| Uuid::new_v4().to_string(), ToString::to_string);

    let span = tracing::info_span!(
        "gateway.http.request",
        correlation_id = %correlation_id,
        method = %method,
        path = %path
    );
    let mut response = next.run(request).instrument(span).await;
    response.headers_mut().insert(
        "x-correlation-id",
        HeaderValue::from_str(&correlation_id)
            .unwrap_or_else(|_| HeaderValue::from_static("invalid-correlation-id")),
    );

    let status = response.status().as_u16().to_string();
    HTTP_REQUESTS_TOTAL.with_label_values(&[method, path]).inc();
    HTTP_RESPONSES
        .with_label_values(&[method, path, &status])
        .inc();
    HTTP_LATENCY
        .with_label_values(&[method, path])
        .observe(started.elapsed().as_secs_f64());

    if response.status().is_server_error() {
        OPERATION_ERRORS_TOTAL
            .with_label_values(&["http_request", "5xx"])
            .inc();
    }

    response
}
/// Query parameters for WebSocket connection (deprecated, use first-message auth instead)
#[derive(Debug, Clone, Deserialize)]
struct WebSocketAuthQuery {
    /// JWT token (deprecated: prefer first-message authentication)
    #[serde(default)]
    token: Option<String>,
}

/// WebSocket handler
async fn websocket_handler(
    State(state): State<SharedState>,
    ws: WebSocketUpgrade,
    Query(query): Query<WebSocketAuthQuery>,
) -> Response {
    // Use the new ws module's upgrade handler
    let ws_state = state.ws_state.clone();

    // Check for deprecated token in query parameter
    let legacy_token = query.token;
    if legacy_token.is_some() {
        tracing::warn!(
            "DEPRECATION WARNING: WebSocket auth via query parameter is deprecated. Use first-message auth instead."
        );
    }

    // Use new ws module for upgrade
    crate::connection::ws::websocket_upgrade_with_state(
        ws,
        Query(crate::connection::ws::WebSocketQuery {
            token: legacy_token,
        }),
        ws_state,
    )
    .await
}

/// Handle WebSocket connection
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::{json, Value};
    use tower::ServiceExt;

    use crate::metrics::{OPERATION_THROUGHPUT_TOTAL, ROOMS_CREATED_TOTAL};

    #[tokio::test]
    async fn health_check_returns_ok() {
        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn http_metrics_use_route_templates_and_a_fixed_fallback() {
        let app = build_routes();
        for (method, path) in [
            ("GET", "/v1/rooms/metric-room-first?key=metric-query-value"),
            ("GET", "/v1/rooms/metric-room-second"),
            ("GET", "/metric-unknown-first"),
            ("METRIC-UNKNOWN", "/metric-unknown-second"),
        ] {
            app.clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
        }
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let metrics = std::str::from_utf8(&body).unwrap();
        for family in [
            "nexis_http_requests_total{",
            "nexis_http_responses_total{",
            "nexis_http_latency_seconds_count{",
        ] {
            for path in ["/v1/rooms/{id}", "<unmatched>"] {
                assert!(metrics.lines().any(|line| {
                    line.starts_with(family) && line.contains(&format!("path=\"{path}\""))
                }));
            }
            assert!(metrics
                .lines()
                .any(|line| { line.starts_with(family) && line.contains("method=\"OTHER\"") }));
        }
        for raw in [
            "metric-room-",
            "metric-unknown-",
            "metric-query-value",
            "METRIC-UNKNOWN",
        ] {
            assert!(!metrics.contains(raw));
        }
    }

    #[tokio::test]
    async fn openapi_endpoint_returns_json() {
        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/openapi.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(content_type.starts_with("application/json"));

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["openapi"], "3.0.3");
    }

    #[tokio::test]
    async fn openapi_contract_matches_gateway_routes() {
        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/openapi.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        let paths = payload["paths"].as_object().unwrap();

        let expected_paths = [
            "/health",
            "/ready",
            "/metrics",
            "/openapi.json",
            "/docs",
            "/ws",
            "/v1/auth/session",
            "/v1/rooms/{id}/messages",
            "/v1/rooms",
            "/v1/rooms/{id}",
            "/v1/rooms/{id}/invite",
            "/v1/messages",
            "/v1/search",
            "/v1/members/me/export",
            "/v1/members/me",
            "/v1/collaboration/meetings/rooms",
            "/v1/collaboration/meetings/rooms/{room_id}/join",
            "/v1/collaboration/meetings/rooms/{room_id}/leave",
            "/v1/collaboration/documents",
            "/v1/collaboration/documents/{document_id}/sync",
            "/v1/collaboration/documents/{document_id}/content",
            "/v1/collaboration/tasks",
            "/v1/collaboration/tasks/{task_id}/assign",
            "/v1/collaboration/tasks/{task_id}/complete",
            "/v1/collaboration/calendar/events",
            "/v1/collaboration/calendar/conflicts",
        ];

        for path in expected_paths {
            assert!(paths.contains_key(path), "missing OpenAPI path {path}");
        }

        let expected_methods = [
            ("/v1/auth/session", "get"),
            ("/v1/rooms/{id}/messages", "get"),
            ("/v1/rooms", "get"),
            ("/v1/rooms", "post"),
            ("/v1/rooms/{id}", "get"),
            ("/v1/rooms/{id}", "delete"),
            ("/v1/rooms/{id}/invite", "post"),
            ("/v1/messages", "post"),
            ("/v1/search", "get"),
            ("/v1/search", "post"),
            ("/v1/members/me/export", "get"),
            ("/v1/members/me", "delete"),
            ("/v1/collaboration/meetings/rooms", "post"),
            ("/v1/collaboration/meetings/rooms/{room_id}/join", "post"),
            ("/v1/collaboration/meetings/rooms/{room_id}/leave", "post"),
            ("/v1/collaboration/documents", "post"),
            ("/v1/collaboration/documents/{document_id}/sync", "post"),
            ("/v1/collaboration/documents/{document_id}/content", "get"),
            ("/v1/collaboration/tasks", "post"),
            ("/v1/collaboration/tasks/{task_id}/assign", "post"),
            ("/v1/collaboration/tasks/{task_id}/complete", "post"),
            ("/v1/collaboration/calendar/events", "post"),
            ("/v1/collaboration/calendar/conflicts", "post"),
        ];

        for (path, method) in expected_methods {
            let path_item = paths[path].as_object().unwrap();
            assert!(
                path_item.contains_key(method),
                "missing OpenAPI method {method} for {path}"
            );
        }

        let stale_paths = [
            "/collaboration/meetings",
            "/collaboration/meetings/{id}/join",
            "/collaboration/meetings/{id}/leave",
            "/collaboration/documents/{id}",
            "/collaboration/tasks/{id}/assign",
            "/collaboration/tasks/{id}/complete",
            "/collaboration/calendar/conflicts",
        ];

        for path in stale_paths {
            assert!(
                !paths.contains_key(path),
                "stale unversioned OpenAPI path {path}"
            );
        }
    }

    #[tokio::test]
    async fn docs_endpoint_returns_swagger_html() {
        let app = build_routes();
        let response = app
            .oneshot(Request::builder().uri("/docs").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(html.contains("SwaggerUIBundle"));
        assert!(html.contains("/openapi.json"));
    }

    #[tokio::test]
    async fn metrics_endpoint_returns_prometheus_payload() {
        ROOMS_CREATED_TOTAL.inc();
        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload = String::from_utf8(body.to_vec()).unwrap();
        assert!(payload.contains("nexis_rooms_created_total"));
    }

    #[tokio::test]
    async fn response_contains_correlation_id_header() {
        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().contains_key("x-correlation-id"));
    }

    #[tokio::test]
    async fn create_room_returns_201_and_room_identity() {
        use crate::auth::JwtConfig;
        let token = JwtConfig::test_token("test-user");
        let before_rooms_created = ROOMS_CREATED_TOTAL.get();
        let before_throughput = OPERATION_THROUGHPUT_TOTAL
            .with_label_values(&["create_room"])
            .get();

        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/rooms")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::from(
                        json!({
                            "name": "general",
                            "topic": "team"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["name"], "general");
        assert!(payload["id"].as_str().unwrap().starts_with("room_"));
        assert!(ROOMS_CREATED_TOTAL.get() > before_rooms_created);
        assert!(
            OPERATION_THROUGHPUT_TOTAL
                .with_label_values(&["create_room"])
                .get()
                > before_throughput
        );
    }

    #[tokio::test]
    async fn create_room_validation_error_records_metric() {
        use crate::auth::JwtConfig;
        let token = JwtConfig::test_token("test-user");
        let before_errors = OPERATION_ERRORS_TOTAL
            .with_label_values(&["create_room", "validation"])
            .get();

        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/rooms")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::from(
                        json!({
                            "name": "   "
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            OPERATION_ERRORS_TOTAL
                .with_label_values(&["create_room", "validation"])
                .get()
                > before_errors
        );
    }

    #[tokio::test]
    async fn send_message_returns_404_for_unknown_room() {
        use crate::auth::JwtConfig;
        let token = JwtConfig::test_token("test-user");

        let app = build_routes();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/messages")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::from(
                        json!({
                            "roomId": "room_missing",
                            "sender": "alice",
                            "text": "hello"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn get_room_returns_messages_after_send() {
        use crate::auth::JwtConfig;
        let token = JwtConfig::test_token("test-user");

        let app = build_routes();

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/rooms")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::from(
                        json!({
                            "name": "general"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_response.status(), StatusCode::CREATED);
        let create_body = axum::body::to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let create_payload: Value = serde_json::from_slice(&create_body).unwrap();
        let room_id = create_payload["id"].as_str().unwrap().to_string();

        let send_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/messages")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::from(
                        json!({
                            "roomId": room_id.clone(),
                            "sender": "alice",
                            "text": "hello"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(send_response.status(), StatusCode::CREATED);

        let get_response = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/v1/rooms/{}", room_id.clone()))
                    .header("authorization", format!("Bearer {}", token))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_response.status(), StatusCode::OK);
        let get_body = axum::body::to_bytes(get_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let get_payload: Value = serde_json::from_slice(&get_body).unwrap();
        assert_eq!(get_payload["id"], room_id);
        assert_eq!(get_payload["messages"].as_array().unwrap().len(), 1);
        assert_eq!(get_payload["messages"][0]["text"], "hello");
    }

    #[cfg(feature = "multi-tenant")]
    #[tokio::test]
    async fn multi_tenant_core_rest_rejects_room_operations() {
        let app = build_routes();
        let config = crate::auth::JwtConfig::new("test-secret", "test".into(), "test".into());
        let token = config
            .generate_token_with_tenant("test-user", "human", Some("tenant_example"))
            .unwrap();
        let session = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/auth/session")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(session.status(), StatusCode::OK);

        let operations = [
            ("GET", "/v1/rooms", ""),
            ("POST", "/v1/rooms", r#"{"name":"general"}"#),
            (
                "POST",
                "/v1/rooms",
                r#"{"name":"tenant-room","tenant_id":"tenant_example"}"#,
            ),
            ("GET", "/v1/rooms/room_example", ""),
            ("DELETE", "/v1/rooms/room_example", ""),
            (
                "POST",
                "/v1/rooms/room_example/invite",
                r#"{"memberId":"invited-user"}"#,
            ),
            ("GET", "/v1/rooms/room_example/messages", ""),
            (
                "POST",
                "/v1/messages",
                r#"{"roomId":"room_example","text":"hello"}"#,
            ),
        ];

        for (method, path, body) in operations {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header("content-type", "application/json")
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(
                response.status(),
                StatusCode::SERVICE_UNAVAILABLE,
                "{method} {path}"
            );
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let payload: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(payload["code"], "UNSUPPORTED_MODE", "{method} {path}");
        }
    }
}
