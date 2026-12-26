#[path = "common/http.rs"]
mod http;
#[path = "common/rooms.rs"]
mod rooms;

use axum::{body::Body, http::Request};
use http::{auth_header, send};
use nexis_gateway::build_routes;
use rooms::{create_room, get_room, json_request, send_message};

#[tokio::test]
async fn room_api_records_all_successful_completions() {
    let app = build_routes();
    let auth = auth_header("integration-user");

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

    let room_id = create_room(&app, &auth, "integration-room", "api").await;
    send_message(
        &app,
        &auth,
        &room_id,
        "integration-user",
        "integration message",
        201,
    )
    .await;

    let room_snapshot = get_room(&app, &auth, &room_id).await;
    assert_eq!(
        room_snapshot["messages"].as_array().map(|v| v.len()),
        Some(1)
    );
    assert_eq!(room_snapshot["messages"][0]["text"], "integration message");

    for (method, path, body, expected) in [
        ("GET", "/v1/rooms".to_string(), "", 200),
        ("GET", format!("/v1/rooms/{room_id}/messages"), "", 200),
        (
            "POST",
            format!("/v1/rooms/{room_id}/invite"),
            r#"{"memberId":"invited-user"}"#,
            200,
        ),
        ("DELETE", format!("/v1/rooms/{room_id}"), "", 204),
    ] {
        send(&app, json_request(method, &path, &auth, body), expected).await;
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
    let request = Request::builder()
        .uri("/metrics")
        .body(Body::empty())
        .unwrap();
    let response = send(app, request, 200).await;
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("metrics body");
    String::from_utf8(bytes.to_vec()).expect("metrics text")
}
