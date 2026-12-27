//! Nexus Gateway - Control Plane Entry Point
//!
//! This is the main entry point for the Nexus Control Plane gateway.

use axum::http::header::{HeaderName, ACCEPT, AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Router;
use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::TraceLayer;

use nexis_gateway::{init_metrics, observability, router};

#[derive(Debug)]
struct GatewaySecurityConfig {
    https_redirect_enabled: bool,
    hsts_enabled: bool,
    csp_policy: String,
}

fn env_flag(name: &str, default: bool) -> bool {
    std::env::var(name)
        .ok()
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(default)
}

fn security_config() -> &'static GatewaySecurityConfig {
    static CONFIG: OnceLock<GatewaySecurityConfig> = OnceLock::new();
    CONFIG.get_or_init(|| GatewaySecurityConfig {
        https_redirect_enabled: env_flag("NEXIS_HTTPS_REDIRECT_ENABLED", false),
        hsts_enabled: env_flag("NEXIS_HSTS_ENABLED", true),
        csp_policy: std::env::var("NEXIS_CSP_POLICY").unwrap_or_else(|_| {
            "default-src 'self'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'; object-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self' https: wss:".to_string()
        }),
    })
}

fn configured_origins() -> Vec<HeaderValue> {
    let raw = std::env::var("NEXIS_CORS_ALLOW_ORIGINS")
        .unwrap_or_else(|_| "http://localhost:5173,http://127.0.0.1:5173".to_string());

    raw.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .filter_map(|origin| match HeaderValue::from_str(origin) {
            Ok(value) => Some(value),
            Err(_) => {
                tracing::warn!("Skipping invalid CORS origin '{}'", origin);
                None
            }
        })
        .collect()
}

fn build_cors_layer() -> CorsLayer {
    let mut cors = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            AUTHORIZATION,
            CONTENT_TYPE,
            ACCEPT,
            HeaderName::from_static("x-correlation-id"),
        ])
        .expose_headers([axum::http::header::HeaderName::from_static(
            "x-correlation-id",
        )])
        .max_age(Duration::from_secs(3600));

    let origins = configured_origins();
    if origins.iter().any(|value| value.as_bytes() == b"*") {
        cors = cors.allow_origin(Any);
    } else if !origins.is_empty() {
        cors = cors.allow_origin(AllowOrigin::list(origins));
    } else {
        tracing::warn!("No valid CORS origins found; defaulting to localhost dev origins");
        cors = cors.allow_origin(AllowOrigin::list([
            HeaderValue::from_static("http://localhost:5173"),
            HeaderValue::from_static("http://127.0.0.1:5173"),
        ]));
    }

    if env_flag("NEXIS_CORS_ALLOW_CREDENTIALS", true) {
        cors = cors.allow_credentials(true);
    }

    cors
}

fn is_https(request: &Request<axum::body::Body>) -> bool {
    if request
        .headers()
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .is_some_and(|proto| proto.eq_ignore_ascii_case("https"))
    {
        return true;
    }

    request
        .uri()
        .scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https"))
}

async fn enforce_https_middleware(request: Request<axum::body::Body>, next: Next) -> Response {
    let config = security_config();
    // Local container/Kubernetes health probes do not traverse TLS ingress.
    if matches!(request.uri().path(), "/health" | "/ready")
        || !config.https_redirect_enabled
        || is_https(&request)
    {
        return next.run(request).await;
    }

    let Some(host) = request
        .headers()
        .get(HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return (StatusCode::BAD_REQUEST, "missing host header").into_response();
    };

    let location = format!("https://{}{}", host, request.uri());
    Redirect::permanent(&location).into_response()
}

async fn security_headers_middleware(request: Request<axum::body::Body>, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let config = security_config();

    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "referrer-policy",
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );

    if let Ok(value) = HeaderValue::from_str(&config.csp_policy) {
        headers.insert("content-security-policy", value);
    } else {
        tracing::warn!("Invalid NEXIS_CSP_POLICY value. CSP header skipped.");
    }

    if config.hsts_enabled {
        headers.insert(
            "strict-transport-security",
            HeaderValue::from_static("max-age=31536000; includeSubDomains; preload"),
        );
    }

    response
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    observability::init().map_err(|error| anyhow::anyhow!("{error}"))?;
    let result = run().await;
    #[cfg(feature = "otel")]
    tokio::task::spawn_blocking(observability::shutdown).await?;
    result
}

async fn run() -> anyhow::Result<()> {
    // Fail before reporting readiness or accepting requests with an unusable key.
    nexis_gateway::auth::JwtConfig::try_cached()?;

    tracing::info!("Starting Nexus Gateway v{}", env!("CARGO_PKG_VERSION"));
    init_metrics();

    // Build router
    let app = Router::new()
        .merge(router::try_build_runtime_routes().await?)
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(middleware::from_fn(enforce_https_middleware))
        .layer(build_cors_layer())
        .layer(TraceLayer::new_for_http());

    // Start server
    let addr: SocketAddr = std::env::var("NEXIS_BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".into())
        .parse()?;

    // Axum can serve a request before it polls the shutdown future.
    #[cfg(unix)]
    let (mut terminate, mut interrupt) = {
        use tokio::signal::unix::{signal, SignalKind};

        (
            signal(SignalKind::terminate())?,
            signal(SignalKind::interrupt())?,
        )
    };

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Listening on {}", listener.local_addr()?);

    let shutdown = async move {
        #[cfg(unix)]
        tokio::select! {
            _ = interrupt.recv() => tracing::info!("Received Ctrl+C"),
            _ = terminate.recv() => tracing::info!("Received SIGTERM"),
        }

        #[cfg(not(unix))]
        {
            tokio::signal::ctrl_c()
                .await
                .expect("failed to install Ctrl+C handler");
            tracing::info!("Received Ctrl+C");
        }

        tracing::info!("Shutdown signal received, stopping gracefully...");
    };

    serve(listener, app, shutdown).await?;

    tracing::info!("Server stopped");
    Ok(())
}

async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shutdown_delivers_all_accepted_http_responses() {
        use axum::extract::Path;
        use std::collections::BTreeMap;
        use tokio::sync::{mpsc, oneshot};

        let mut schedules = Vec::new();
        let mut orders = vec![vec![]];
        for id in 0..4 {
            orders = orders
                .iter()
                .flat_map(|order| {
                    (0..=order.len()).map(move |position| {
                        let mut next = order.clone();
                        next.insert(position, id);
                        next
                    })
                })
                .collect();
            schedules.extend(orders.iter().cloned());
        }

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for order in schedules {
            let batch_size = order.len();
            tokio::time::timeout(Duration::from_secs(5), async {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let (started_tx, mut started_rx) = mpsc::channel(batch_size);
                let app = Router::new().route(
                    "/slow/{id}",
                    axum::routing::get(move |Path(id): Path<usize>| {
                        let started = started_tx.clone();
                        async move {
                            let (release_tx, release_rx) = oneshot::channel();
                            started.send((id, release_tx)).await.unwrap();
                            release_rx.await.unwrap();
                            format!("accepted response {id}")
                        }
                    }),
                );
                let (shutdown_tx, shutdown_rx) = oneshot::channel();
                let (observed_tx, observed_rx) = oneshot::channel();
                let server = tokio::spawn(serve(listener, app, async {
                    shutdown_rx.await.unwrap();
                    observed_tx.send(()).unwrap();
                }));
                let mut requests: BTreeMap<_, _> = (0..batch_size)
                    .map(|id| {
                        let request = client.get(format!("http://{addr}/slow/{id}"));
                        let response = tokio::spawn(async move {
                            let response = request.send().await.unwrap();
                            assert_eq!(response.status(), reqwest::StatusCode::OK);
                            response.text().await.unwrap()
                        });
                        (id, response)
                    })
                    .collect();

                let mut releases = BTreeMap::new();
                for _ in 0..batch_size {
                    let (id, release) = started_rx.recv().await.unwrap();
                    assert!(
                        releases.insert(id, release).is_none(),
                        "request {id} was accepted twice"
                    );
                }
                shutdown_tx.send(()).unwrap();
                observed_rx.await.unwrap();

                for id in &order {
                    assert!(
                        !server.is_finished(),
                        "shutdown dropped pending response {id}"
                    );
                    releases.remove(id).unwrap().send(()).unwrap();
                    let body = requests.remove(id).unwrap().await.unwrap();
                    assert_eq!(body, format!("accepted response {id}"), "order {order:?}");
                }
                server.await.unwrap().unwrap();
            })
            .await
            .unwrap_or_else(|_| panic!("shutdown did not finish for release order {order:?}"));
        }
    }
}
