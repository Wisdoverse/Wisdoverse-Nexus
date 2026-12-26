#[path = "common/http.rs"]
mod http;
#[path = "common/rooms.rs"]
mod rooms;

use std::collections::HashSet;

use http::auth_header;
use nexis_gateway::build_routes;
use rooms::{create_room, get_room, send_message};

const SUBJECT: &str = "boundary-user";
const TOPIC: &str = "boundary-tests";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_room_creates_return_distinct_ids() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let requests = (0..10)
        .map(|index| {
            let (app, auth) = (app.clone(), auth.clone());
            tokio::spawn(async move {
                create_room(&app, &auth, &format!("boundary-room-{index}"), TOPIC).await
            })
        })
        .collect::<Vec<_>>();

    let mut ids = HashSet::new();
    for request in requests {
        assert!(ids.insert(request.await.expect("room creation task")));
    }
    assert_eq!(ids.len(), 10);
}

#[tokio::test]
async fn rejects_oversized_messages() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    let oversized_text = "x".repeat(32 * 1024 + 1);
    send_message(&app, &auth, &room_id, SUBJECT, &oversized_text, 400).await;
}

#[tokio::test]
async fn supports_concurrent_message_writes() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    let workers = (0..64usize)
        .map(|idx| {
            let (app, auth, room_id) = (app.clone(), auth.clone(), room_id.clone());
            tokio::spawn(async move {
                send_message(
                    &app,
                    &auth,
                    &room_id,
                    &format!("sender-{idx}"),
                    &format!("msg-{idx}"),
                    201,
                )
                .await;
            })
        })
        .collect::<Vec<_>>();

    for worker in workers {
        worker.await.expect("worker should join");
    }

    let room_payload = get_room(&app, &auth, &room_id).await;
    assert_eq!(
        room_payload["messages"].as_array().map(|v| v.len()),
        Some(64)
    );
}

#[tokio::test]
async fn recovers_after_bad_request_and_accepts_next_message() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    send_message(&app, &auth, &room_id, SUBJECT, "", 400).await;
    send_message(&app, &auth, &room_id, SUBJECT, "after-error", 201).await;
}
