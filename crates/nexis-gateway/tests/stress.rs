#![cfg(not(feature = "multi-tenant"))]

use std::collections::HashSet;
use std::time::{Duration, Instant};

use futures::future::join_all;
use nexis_gateway::{auth::JwtConfig, router::build_routes};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use tokio::{net::TcpListener, time::timeout};

const SENDER: &str = "stress-member";

async fn post(request: RequestBuilder, token: &str, body: Value) -> String {
    let response = request.bearer_auth(token).json(&body).send().await.unwrap();
    let status = response.status();
    let bytes = response.bytes().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{bytes:?}");
    let payload: Value = serde_json::from_slice(&bytes).unwrap();
    for (field, value) in body.as_object().unwrap() {
        if field != "topic" {
            assert_eq!(&payload[field], value, "field {field}");
        }
    }
    let id = payload["id"].as_str().expect("response ID");
    assert!(!id.is_empty(), "empty response ID");
    id.to_owned()
}

fn room_body(name: &str) -> Value {
    json!({"name": name, "topic": "stress"})
}

enum Workload {
    Rooms,
    Messages,
}

async fn run(workload: Workload, workers: usize, requests: usize) -> f64 {
    let client = &Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let rooms = &format!("http://{addr}/v1/rooms");
    let messages = &format!("http://{addr}/v1/messages");
    let token = &JwtConfig::cached().generate_token(SENDER, "human").unwrap();
    let load = async {
        let room_id = match workload {
            Workload::Rooms => None,
            Workload::Messages => {
                Some(post(client.post(rooms), token, room_body("stress-room")).await)
            }
        };
        let room_id = room_id.as_deref();
        let started = Instant::now();
        let batch = (0..workers).map(|worker| async move {
            let mut ids = Vec::with_capacity(requests);
            for index in 0..requests {
                let (url, body) = if let Some(room_id) = room_id {
                    let text = format!("msg-{worker}-{index}");
                    (
                        messages,
                        json!({"roomId": room_id, "sender": SENDER, "text": text}),
                    )
                } else {
                    (rooms, room_body(&format!("stress-room-{worker}-{index}")))
                };
                ids.push(post(client.post(url), token, body).await);
            }
            ids
        });
        let ids = join_all(batch).await;
        let elapsed = started.elapsed();
        let total = workers * requests;
        let unique: HashSet<_> = ids.into_iter().flatten().collect();
        assert_eq!(unique.len(), total);
        total as f64 / elapsed.as_secs_f64()
    };
    tokio::select! {
        result = axum::serve(listener, build_routes()) => panic!("gateway server stopped: {result:?}"),
        result = timeout(Duration::from_secs(30), load) => result.expect("stress workload timed out"),
    }
}

#[tokio::test]
async fn concurrent_room_and_message_requests_succeed() {
    run(Workload::Rooms, 2, 2).await;
    run(Workload::Messages, 2, 2).await;
}

fn check_rate(rate: f64, minimum: f64, unit: &str) {
    assert!(rate > minimum, "{rate:.2} {unit}/s must exceed {minimum}");
    println!("{rate:.2} {unit}/s");
}

#[tokio::test]
#[ignore = "requires NEXIS_RATE_LIMIT_RPM=20000"]
async fn high_concurrency_connections() {
    check_rate(run(Workload::Rooms, 500, 20).await, 500.0, "rooms");
}

#[tokio::test]
#[ignore = "requires NEXIS_RATE_LIMIT_RPM=20000"]
async fn message_throughput_under_load() {
    check_rate(run(Workload::Messages, 200, 50).await, 1_000.0, "messages");
}
