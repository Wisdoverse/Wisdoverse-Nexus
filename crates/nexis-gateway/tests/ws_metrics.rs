#![cfg(not(feature = "multi-tenant"))]

use std::{net::SocketAddr, time::Duration};

use nexis_gateway::connection::ServerMessage;
use reqwest::Client;
use tokio::time::{sleep, Instant};

#[path = "common/ws.rs"]
pub mod ws;

use ws::{generate_test_token, start_test_server, TestClient};

async fn assert_connections(http: &Client, addr: SocketAddr, active: u32, total: u32) {
    let endpoint = format!("http://{addr}/metrics");
    let names = ["nexis_connections_active", "nexis_connections_total"];
    let samples = [
        format!("{} {active}", names[0]),
        format!("{} {total}", names[1]),
    ];
    let expected = samples.each_ref().map(|sample| Some(sample.as_str()));
    let deadline = Instant::now() + Duration::from_secs(3);

    loop {
        let body = http
            .get(&endpoint)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .text()
            .await
            .unwrap();
        let actual = names.map(|name| {
            body.lines()
                .find(|line| line.split_ascii_whitespace().next() == Some(name))
        });
        if actual == expected {
            return;
        }
        if Instant::now() >= deadline {
            assert_eq!(actual, expected, "WebSocket samples at {endpoint}");
        }
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn websocket_metrics_follow_upgraded_handlers_across_apps() {
    let (first_addr, first_server) = start_test_server().await;
    let (second_addr, second_server) = start_test_server().await;
    let http = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();

    assert_connections(&http, first_addr, 0, 0).await;

    let mut first = TestClient::connect(first_addr).await;
    assert_connections(&http, second_addr, 1, 1).await;
    assert!(matches!(
        first
            .authenticate(&generate_test_token("alice", "human"))
            .await,
        Some(ServerMessage::AuthSuccess { .. })
    ));
    assert_connections(&http, first_addr, 1, 1).await;

    let token = generate_test_token("bob", "human");
    let mut second = TestClient::connect(second_addr).await;
    assert!(matches!(
        second.authenticate(&token).await,
        Some(ServerMessage::AuthSuccess { .. })
    ));
    assert_connections(&http, first_addr, 2, 2).await;

    first.close().await;
    assert_connections(&http, second_addr, 1, 2).await;

    let mut replacement = TestClient::connect(second_addr).await;
    assert_connections(&http, first_addr, 2, 3).await;
    assert!(matches!(
        replacement.authenticate(&token).await,
        Some(ServerMessage::AuthSuccess { .. })
    ));
    second.close().await;
    assert_connections(&http, first_addr, 1, 3).await;

    let mut rejected = TestClient::connect(first_addr).await;
    assert!(matches!(
        rejected.authenticate("invalid_token").await,
        Some(ServerMessage::AuthError { code: Some(code), .. }) if code == "AUTH_FAILED"
    ));
    rejected.close().await;
    assert_connections(&http, second_addr, 1, 4).await;

    replacement.close().await;
    assert_connections(&http, first_addr, 0, 4).await;

    first_server.abort();
    second_server.abort();
}
