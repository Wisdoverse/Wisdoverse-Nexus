use axum::{
    body::{to_bytes, Body},
    http::{header, request::Builder, Request},
    response::Response,
    Router,
};
use nexis_gateway::auth::JwtConfig;
use serde_json::Value;
use tower::ServiceExt;

pub fn auth_header(subject: &str) -> String {
    let token = JwtConfig::cached()
        .generate_token(subject, "human")
        .expect("encode test token");
    format!("Bearer {token}")
}

pub fn request(method: &str, path: &str, auth: &str) -> Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, auth)
}

pub async fn send(app: &Router, request: Request<Body>, status: u16) -> Response {
    let (method, path) = (request.method().clone(), request.uri().clone());
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), status, "{method} {path}");
    response
}

pub async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
