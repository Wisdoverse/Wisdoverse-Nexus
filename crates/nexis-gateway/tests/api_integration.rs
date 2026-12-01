use axum::body::Body;
use axum::http::{Request, StatusCode};
use nexis_gateway::build_routes;
use serde_json::Value;
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "test_secret_for_integration_tests";

fn auth_header() -> String {
    let now = time::OffsetDateTime::now_utc().unix_timestamp() as usize;
    let claims = nexis_gateway::auth::Claims {
        sub: "integration-user".to_string(),
        exp: now + 3600,
        iat: now,
        iss: "nexis".to_string(),
        aud: "nexis".to_string(),
        member_type: "human".to_string(),
        #[cfg(feature = "multi-tenant")]
        tenant_id: None,
    };
    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(TEST_JWT_SECRET.as_bytes()),
    )
    .expect("encode test token");
    format!("Bearer {token}")
}

#[tokio::test]
async fn room_api_records_all_successful_completions() {
    // Set JWT_SECRET for this test
    std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);

    let app = build_routes();
    let auth = auth_header();

    let operations = [
        "create_room",
        "delete_room",
        "get_room",
        "invite_member",
        "list_messages",
        "list_rooms",
        "send_message",
    ];
    let payload = metrics_payload(&app).await;
    for operation in operations {
        assert!(payload.lines().any(|line| line
            == format!("nexis_operation_throughput_total{{operation=\"{operation}\"}} 0")));
        assert!(payload.lines().any(|line| line
            == format!("nexis_operation_errors_total{{error_type=\"unavailable\",operation=\"{operation}\"}} 0")));
    }

    let create_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/rooms")
                .header("content-type", "application/json")
                .header("authorization", auth.clone())
                .body(Body::from(
                    serde_json::json!({
                        "name": "integration-room",
                        "topic": "api",
                    })
                    .to_string(),
                ))
                .expect("create room request should build"),
        )
        .await
        .expect("create room response");

    assert_eq!(create_response.status(), StatusCode::CREATED);

    let room_payload: Value = serde_json::from_slice(
        &axum::body::to_bytes(create_response.into_body(), usize::MAX)
            .await
            .expect("create room body"),
    )
    .expect("create room payload should parse");
    let room_id = room_payload["id"]
        .as_str()
        .expect("room id should exist")
        .to_string();

    let send_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/messages")
                .header("content-type", "application/json")
                .header("authorization", auth.clone())
                .body(Body::from(
                    serde_json::json!({
                        "roomId": room_id,
                        "sender": "integration-user",
                        "text": "integration message",
                    })
                    .to_string(),
                ))
                .expect("send message request should build"),
        )
        .await
        .expect("send message response");

    assert_eq!(send_response.status(), StatusCode::CREATED);

    let get_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/v1/rooms/{room_id}"))
                .header("authorization", &auth)
                .body(Body::empty())
                .expect("get room request should build"),
        )
        .await
        .expect("get room response");

    assert_eq!(get_response.status(), StatusCode::OK);

    let room_snapshot: Value = serde_json::from_slice(
        &axum::body::to_bytes(get_response.into_body(), usize::MAX)
            .await
            .expect("get room body"),
    )
    .expect("room snapshot should parse");
    assert_eq!(
        room_snapshot["messages"].as_array().map(|v| v.len()),
        Some(1)
    );
    assert_eq!(room_snapshot["messages"][0]["text"], "integration message");

    for (method, path, body, expected) in [
        ("GET", "/v1/rooms".to_string(), "", StatusCode::OK),
        (
            "GET",
            format!("/v1/rooms/{room_id}/messages"),
            "",
            StatusCode::OK,
        ),
        (
            "POST",
            format!("/v1/rooms/{room_id}/invite"),
            r#"{"memberId":"invited-user"}"#,
            StatusCode::OK,
        ),
        (
            "DELETE",
            format!("/v1/rooms/{room_id}"),
            "",
            StatusCode::NO_CONTENT,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .expect("room request should build"),
            )
            .await
            .expect("room response");
        assert_eq!(response.status(), expected);
    }

    let payload = metrics_payload(&app).await;
    for operation in operations {
        assert!(
            payload.lines().any(|line| line
                == format!("nexis_operation_throughput_total{{operation=\"{operation}\"}} 1")),
            "missing success for {operation}"
        );
    }
}

async fn metrics_payload(app: &axum::Router) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .expect("metrics request should build"),
        )
        .await
        .expect("metrics response");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("metrics body");
    String::from_utf8(bytes.to_vec()).expect("metrics text")
}
