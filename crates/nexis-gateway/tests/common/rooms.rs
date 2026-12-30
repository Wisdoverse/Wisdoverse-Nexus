use axum::{
    body::Body,
    http::{header, Request},
};

use crate::http::request;
#[cfg(not(feature = "multi-tenant"))]
use {
    crate::http::{json_body, send},
    axum::Router,
    serde_json::{json, Value},
};

pub fn json_request(method: &str, path: &str, auth: &str, body: impl Into<Body>) -> Request<Body> {
    request(method, path, auth)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap()
}

#[cfg(not(feature = "multi-tenant"))]
pub async fn create_room(app: &Router, auth: &str, name: &str, topic: &str) -> String {
    let request = json_request(
        "POST",
        "/v1/rooms",
        auth,
        json!({"name": name, "topic": topic}).to_string(),
    );
    let payload = json_body(send(app, request, 201).await).await;
    payload["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .expect("room id should exist")
        .to_string()
}

#[cfg(not(feature = "multi-tenant"))]
pub async fn send_message(
    app: &Router,
    auth: &str,
    room_id: &str,
    sender: &str,
    text: &str,
    status: u16,
) {
    let request = json_request(
        "POST",
        "/v1/messages",
        auth,
        json!({"roomId": room_id, "sender": sender, "text": text}).to_string(),
    );
    send(app, request, status).await;
}

#[cfg(not(feature = "multi-tenant"))]
pub async fn get_room(app: &Router, auth: &str, room_id: &str) -> Value {
    let request = request("GET", &format!("/v1/rooms/{room_id}"), auth)
        .body(Body::empty())
        .unwrap();
    json_body(send(app, request, 200).await).await
}
