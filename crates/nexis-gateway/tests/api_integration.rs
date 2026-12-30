#![cfg(not(feature = "multi-tenant"))]

#[path = "common/http.rs"]
mod http;
#[path = "common/rooms.rs"]
mod rooms;

use axum::{body::Body, http::Request};
use http::{auth_header, send};
use nexis_gateway::{build_routes, export_metrics, metrics::ROOMS_ACTIVE};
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
    assert_active_rooms(&app, 0).await;
    ROOMS_ACTIVE.set(99.0);

    let room_id = create_room(&app, &auth, "integration-room", "api").await;
    assert_counters(&app, 1, 0).await;
    let other_app = build_routes();
    tokio::join!(
        assert_active_rooms(&app, 1),
        assert_active_rooms(&other_app, 0)
    );
    assert!(export_metrics()
        .lines()
        .any(|line| line == "nexis_rooms_active 99"));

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
    assert_active_rooms(&app, 0).await;
    #[cfg(feature = "persistence-sqlx")]
    assert_room_storage_unavailability(&app, &auth).await;

    create_room(&app, &auth, "erased-room-1", "api").await;
    create_room(&app, &auth, "erased-room-2", "api").await;
    let other_auth = auth_header("other-user");
    let retained_room = create_room(&app, &other_auth, "retained-room", "api").await;
    assert_active_rooms(&app, 3).await;

    let request = json_request("DELETE", "/v1/members/me", &auth, r#"{"confirm":true}"#);
    let response = http::json_body(send(&app, request, 200).await).await;
    assert_eq!(response["deleted_items"]["rooms_created"], 2);
    assert_active_rooms(&app, 1).await;
    get_room(&app, &other_auth, &retained_room).await;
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

async fn scrape_metrics(app: &axum::Router) -> String {
    let request = Request::builder()
        .uri("/metrics")
        .body(Body::empty())
        .unwrap();
    let response = send(app, request, 200).await;
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("metrics body");
    String::from_utf8(bytes.to_vec()).expect("UTF-8 metrics body")
}

async fn assert_active_rooms(app: &axum::Router, count: usize) {
    let payload = scrape_metrics(app).await;
    let lines: Vec<_> = payload
        .lines()
        .filter(|line| {
            let line = line.strip_prefix("# TYPE ").unwrap_or(line);
            line.split([' ', '\t', '{']).next() == Some("nexis_rooms_active")
        })
        .collect();
    let expected = format!("nexis_rooms_active {count}");
    assert_eq!(
        lines,
        ["# TYPE nexis_rooms_active gauge", expected.as_str()]
    );
}

async fn assert_counters(app: &axum::Router, successes: usize, failures: usize) {
    let payload = scrape_metrics(app).await;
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
