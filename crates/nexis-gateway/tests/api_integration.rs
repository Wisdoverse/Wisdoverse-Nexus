#[path = "common/http.rs"]
mod http;
#[path = "common/rooms.rs"]
mod rooms;

use axum::{body::Body, http::Request};
use http::{auth_header, send};
use nexis_gateway::build_routes;
use rooms::{create_room, get_room, json_request, send_message};

const OPERATIONS: [(&str, &str, &str, &str); 7] = [
    (
        "create_room",
        "POST",
        "/v1/rooms",
        r#"{"name":"synthetic-room"}"#,
    ),
    (
        "send_message",
        "POST",
        "/v1/messages",
        r#"{"roomId":"synthetic-room","text":"synthetic message"}"#,
    ),
    ("get_room", "GET", "/v1/rooms/synthetic-room", ""),
    ("list_rooms", "GET", "/v1/rooms", ""),
    (
        "list_messages",
        "GET",
        "/v1/rooms/synthetic-room/messages",
        "",
    ),
    (
        "invite_member",
        "POST",
        "/v1/rooms/synthetic-room/invite",
        r#"{"memberId":"synthetic-member"}"#,
    ),
    ("delete_room", "DELETE", "/v1/rooms/synthetic-room", ""),
];

#[tokio::test]
async fn room_api_counts_each_completion_once() {
    let app = build_routes();
    let auth = auth_header("integration-user");

    assert_counters(&app, 0, 0).await;

    let room_id = create_room(&app, &auth, "integration-room", "api").await;
    assert_counters(&app, 1, 0).await;
    send_message(
        &app,
        &auth,
        &room_id,
        "integration-user",
        "integration message",
        201,
    )
    .await;
    assert_counters(&app, 2, 0).await;

    let room_snapshot = get_room(&app, &auth, &room_id).await;
    assert_eq!(
        room_snapshot["messages"].as_array().map(|v| v.len()),
        Some(1)
    );
    assert_eq!(room_snapshot["messages"][0]["text"], "integration message");

    assert_counters(&app, 3, 0).await;

    for (index, (method, path, body, expected)) in [
        ("GET", "/v1/rooms".to_string(), "", 200),
        ("GET", format!("/v1/rooms/{room_id}/messages"), "", 200),
        (
            "POST",
            format!("/v1/rooms/{room_id}/invite"),
            r#"{"memberId":"invited-user"}"#,
            200,
        ),
        ("DELETE", format!("/v1/rooms/{room_id}"), "", 204),
    ]
    .into_iter()
    .enumerate()
    {
        send(&app, json_request(method, &path, &auth, body), expected).await;
        assert_counters(&app, index + 4, 0).await;
    }
    #[cfg(feature = "persistence-sqlx")]
    assert_room_storage_unavailability(&app, &auth).await;
}

#[cfg(feature = "persistence-sqlx")]
async fn assert_room_storage_unavailability(metrics_app: &axum::Router, auth: &str) {
    use std::sync::Arc;

    use nexis_gateway::rooms::{self, RoomApplication, RoomInterfaceState, SqlxRoomRepository};
    use sqlx::postgres::PgPoolOptions;

    #[derive(Clone)]
    struct State(RoomApplication);

    impl RoomInterfaceState for State {
        fn rooms(&self) -> &RoomApplication {
            &self.0
        }
    }

    let pool = PgPoolOptions::new().connect_lazy_with(Default::default());
    pool.close().await;
    let app = rooms::routes().with_state(State(RoomApplication::new(Arc::new(
        SqlxRoomRepository::new(pool),
    ))));

    for (step, (failed, method, path, body)) in OPERATIONS.into_iter().enumerate() {
        let response = send(&app, json_request(method, path, auth, body), 503).await;
        assert_eq!(
            http::json_body(response).await["code"],
            "SERVICE_UNAVAILABLE",
            "{failed}"
        );

        assert_counters(metrics_app, OPERATIONS.len(), step + 1).await;
    }
}

async fn assert_counters(app: &axum::Router, successes: usize, failures: usize) {
    let request = Request::builder()
        .uri("/metrics")
        .body(Body::empty())
        .unwrap();
    let response = send(app, request, 200).await;
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("metrics body");
    let payload = std::str::from_utf8(&bytes).unwrap();
    for (index, (operation, ..)) in OPERATIONS.iter().enumerate() {
        let success = u8::from(index < successes);
        let unavailable = u8::from(index < failures);
        for expected in [
            format!("nexis_operation_throughput_total{{operation=\"{operation}\"}} {success}"),
            format!("nexis_operation_errors_total{{error_type=\"unavailable\",operation=\"{operation}\"}} {unavailable}"),
        ] {
            assert!(payload.lines().any(|line| line == expected), "expected {expected}");
        }
    }
}
