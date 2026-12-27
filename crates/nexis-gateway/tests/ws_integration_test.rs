//! WebSocket Integration Tests for Wisdoverse Nexus Gateway
//!
//! Tests the complete WebSocket flow: connection → authentication → message routing.
//! Covers:
//! - Connection & Authentication
//! - Message Routing (rooms, broadcast, @ai mentions)
//! - Connection Management (reconnect, cleanup)

use axum::extract::ws::Message;
use futures::{SinkExt, StreamExt};
use nexis_gateway::auth::JwtConfig;
use nexis_gateway::connection::{ServerMessage, WebSocketState};
use nexis_gateway::router::build_routes;
use nexis_gateway::router::ws_router::RouterState;
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::time::{sleep, timeout};
use tokio::{net::TcpListener, sync::mpsc};
use tokio_tungstenite::{tungstenite::Message as WsMessage, MaybeTlsStream, WebSocketStream};

/// Helper to generate a test JWT token
fn generate_test_token(member_id: &str, member_type: &str) -> String {
    JwtConfig::cached()
        .generate_token(member_id, member_type)
        .expect("Failed to generate test token")
}

/// Helper to create auth message
fn auth_message(token: &str) -> String {
    json!({
        "type": "auth",
        "token": format!("Bearer {}", token)
    })
    .to_string()
}

fn join_room_message(room_id: &str) -> String {
    json!({
        "type": "join_room",
        "room_id": room_id
    })
    .to_string()
}

/// Test WebSocket client wrapper
struct TestClient {
    ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
}

impl TestClient {
    async fn start() -> (Self, tokio::task::JoinHandle<()>) {
        let (addr, handle) = start_test_server().await;
        (Self::connect(addr).await, handle)
    }

    async fn authenticate(&mut self, token: &str) -> Option<ServerMessage> {
        self.send(&auth_message(token)).await;
        self.recv_message().await
    }

    /// Connect to WebSocket endpoint
    async fn connect(addr: SocketAddr) -> Self {
        let url = format!("ws://{}/ws", addr);
        let (ws, _) = tokio_tungstenite::connect_async(&url)
            .await
            .expect("Failed to connect to WebSocket");
        Self { ws }
    }

    /// Send a text message
    async fn send(&mut self, text: &str) {
        self.ws
            .send(WsMessage::Text(text.into()))
            .await
            .expect("Failed to send message");
    }

    /// Receive a text message (with timeout)
    async fn recv(&mut self) -> Option<String> {
        loop {
            match timeout(Duration::from_secs(5), self.ws.next()).await {
                Ok(Some(Ok(WsMessage::Text(text)))) => return Some(text.to_string()),
                Ok(Some(Ok(WsMessage::Close(_)))) => return None,
                Ok(Some(Ok(WsMessage::Ping(_)))) | Ok(Some(Ok(WsMessage::Pong(_)))) => continue,
                Ok(Some(Ok(_))) => continue, // Skip other non-text messages
                Ok(Some(Err(_))) | Ok(None) => return None,
                Err(_) => return None, // Timeout
            }
        }
    }

    /// Receive and parse as ServerMessage
    async fn recv_message(&mut self) -> Option<ServerMessage> {
        self.recv()
            .await
            .as_ref()
            .and_then(|text| serde_json::from_str(text).ok())
    }

    /// Close the connection
    async fn close(mut self) {
        let _ = self.ws.close(None).await;
    }
}

/// Start a test server and return its address
async fn start_test_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let app = build_routes();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind");
    let addr = listener.local_addr().expect("Failed to get address");

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("Server failed");
    });

    // Give server time to start
    sleep(Duration::from_millis(50)).await;

    (addr, handle)
}

// =============================================================================
// Connection & Authentication Tests
// =============================================================================

#[cfg(feature = "multi-tenant")]
#[tokio::test]
async fn multi_tenant_core_websocket_rejects_upgrade() {
    let (addr, handle) = start_test_server().await;
    let result = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await;
    handle.abort();

    let Err(tokio_tungstenite::tungstenite::Error::Http(response)) = result else {
        panic!("Expected an HTTP rejection, got {result:?}");
    };
    assert_eq!(
        response.status(),
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        response.headers()["content-type"],
        "text/plain; charset=utf-8"
    );
}

#[tokio::test]
async fn ws_connection_established_successfully() {
    let (client, _handle) = TestClient::start().await;

    // Connection should remain open (no immediate close)
    sleep(Duration::from_millis(100)).await;

    client.close().await;
}

#[tokio::test]
async fn ws_auth_with_valid_token_returns_success() {
    let (mut client, _handle) = TestClient::start().await;

    let token = generate_test_token("alice", "human");
    let response = client.authenticate(&token).await;

    match response {
        Some(ServerMessage::AuthSuccess {
            member_id,
            member_type,
        }) => {
            assert_eq!(member_id, "alice");
            assert_eq!(member_type, "human");
        }
        other => panic!("Expected AuthSuccess, got {:?}", other),
    }

    client.close().await;
}

#[tokio::test]
async fn ws_auth_with_invalid_token_returns_error() {
    let (mut client, _handle) = TestClient::start().await;

    let response = client.authenticate("invalid_token").await;

    match response {
        Some(ServerMessage::AuthError { code, .. }) => {
            assert_eq!(code, Some("AUTH_FAILED".to_string()));
        }
        other => panic!("Expected AuthError, got {:?}", other),
    }

    client.close().await;
}

#[tokio::test]
async fn ws_auth_with_expired_token_returns_error() {
    let (mut client, _handle) = TestClient::start().await;

    // Create an expired token (exp in the past)
    let config = JwtConfig::cached();
    let now = time::OffsetDateTime::now_utc().unix_timestamp() as usize;
    let claims = nexis_gateway::auth::Claims {
        sub: "expired_user".to_string(),
        exp: now - 3600, // Expired 1 hour ago
        iat: now - 7200,
        iss: config.issuer.clone(),
        aud: config.audience.clone(),
        member_type: "human".to_string(),
        #[cfg(feature = "multi-tenant")]
        tenant_id: None,
    };
    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &config.encoding_key,
    )
    .expect("encode token");

    let response = client.authenticate(&token).await;

    match response {
        Some(ServerMessage::AuthError { code, .. }) => {
            assert_eq!(code, Some("TOKEN_EXPIRED".to_string()));
        }
        other => panic!("Expected AuthError with TOKEN_EXPIRED, got {:?}", other),
    }

    client.close().await;
}

#[tokio::test]
async fn ws_message_before_auth_returns_auth_required() {
    let (mut client, _handle) = TestClient::start().await;

    // Try to send a non-auth message first
    client.send(&join_room_message("room_1")).await;

    let response = client.recv_message().await;

    match response {
        Some(ServerMessage::AuthRequired { .. }) => {}
        other => panic!("Expected AuthRequired, got {:?}", other),
    }

    client.close().await;
}

// =============================================================================
// Message Routing Tests
// =============================================================================

#[tokio::test]
async fn ws_join_room_returns_confirmation() {
    let (addr, handle) = start_test_server().await;
    let mut client = TestClient::connect(addr).await;
    let token = generate_test_token("alice", "human");
    assert!(matches!(
        client.authenticate(&token).await,
        Some(ServerMessage::AuthSuccess { .. })
    ));

    client.send(&join_room_message("room_1")).await;
    assert!(matches!(
        client.recv_message().await,
        Some(ServerMessage::Error { code: Some(code), .. }) if code == "NOT_FOUND"
    ));

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    for name in ["Alpha", "Beta"] {
        let response = http
            .post(format!("http://{addr}/v1/rooms"))
            .bearer_auth(&token)
            .json(&json!({ "name": name }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        let room = response.json::<serde_json::Value>().await.unwrap();
        let id = room["id"].as_str().unwrap();
        client.send(&join_room_message(id)).await;
        match client.recv_message().await {
            Some(ServerMessage::RoomJoined { room_id }) => assert_eq!(room_id, id),
            other => panic!("Expected confirmation for {name}, got {other:?}"),
        }
    }

    client.close().await;
    handle.abort();
}

#[tokio::test]
async fn ws_heartbeat_returns_ack() {
    let (mut client, _handle) = TestClient::start().await;

    // Authenticate first
    let token = generate_test_token("alice", "human");
    let _ = client.authenticate(&token).await;

    // Send heartbeat
    let heartbeat = json!({
        "type": "heartbeat",
        "timestamp": 1234567890
    })
    .to_string();
    client.send(&heartbeat).await;

    let response = client.recv_message().await;

    match response {
        Some(ServerMessage::HeartbeatAck { timestamp }) => {
            assert_eq!(timestamp, Some(1234567890));
        }
        other => panic!("Expected HeartbeatAck, got {:?}", other),
    }

    client.close().await;
}

#[tokio::test]
async fn ws_already_authenticated_error() {
    let (mut client, _handle) = TestClient::start().await;

    // Authenticate first
    let token = generate_test_token("alice", "human");
    let _ = client.authenticate(&token).await;

    // Try to authenticate again
    let response = client.authenticate(&token).await;

    match response {
        Some(ServerMessage::Error { code, .. }) => {
            assert_eq!(code, Some("ALREADY_AUTHENTICATED".to_string()));
        }
        other => panic!("Expected Error ALREADY_AUTHENTICATED, got {:?}", other),
    }

    client.close().await;
}

#[tokio::test]
async fn ws_invalid_message_format_returns_error() {
    let (mut client, _handle) = TestClient::start().await;

    // Authenticate first
    let token = generate_test_token("alice", "human");
    let _ = client.authenticate(&token).await;

    // Send invalid JSON
    client.send("not valid json").await;

    let response = client.recv_message().await;

    match response {
        Some(ServerMessage::Error { message, .. }) => {
            assert!(message.contains("Invalid message format") || message.contains("parse"));
        }
        other => panic!("Expected Error for invalid message, got {:?}", other),
    }

    client.close().await;
}

// =============================================================================
// In-memory connection and room tests
// =============================================================================

#[tokio::test]
async fn websocket_state_routes_messages_and_tracks_connection_lifecycle() {
    for bob_type in ["human", "ai"] {
        let state = WebSocketState::new();
        let hello = Message::Text("hello".into());
        let broadcast = Message::Text("broadcast".into());
        assert_eq!(state.connection_count().await, 0);
        assert!(!state.send_to_user("unknown", hello.clone()).await);

        let (alice_tx, mut alice_rx) = mpsc::channel(16);
        state
            .add_connection("alice".into(), "human".into(), alice_tx)
            .await;
        assert_eq!(state.connection_count().await, 1);
        assert!(state.send_to_user("alice", hello.clone()).await);
        assert_eq!(alice_rx.try_recv().unwrap(), hello);
        assert!(!state.send_to_user("unknown", hello).await);

        let (bob_tx, mut bob_rx) = mpsc::channel(16);
        state
            .add_connection("bob".into(), bob_type.into(), bob_tx)
            .await;
        assert_eq!(state.connection_count().await, 2);

        state.broadcast(broadcast.clone()).await;
        for rx in [&mut alice_rx, &mut bob_rx] {
            assert_eq!(rx.try_recv().unwrap(), broadcast, "Bob is {bob_type}");
        }

        drop(alice_rx);
        drop(bob_rx);
        assert_eq!(state.connection_count().await, 2);
        state.remove_connection("alice").await;
        assert_eq!(state.connection_count().await, 1);
        state.remove_connection("bob").await;
        assert_eq!(state.connection_count().await, 0);
    }

    let state = WebSocketState::new();
    let (original_tx, mut original_rx) = mpsc::channel(16);
    state
        .add_connection("alice".into(), "human".into(), original_tx)
        .await;
    assert_eq!(state.connection_count().await, 1);

    let (replacement_tx, mut replacement_rx) = mpsc::channel(16);
    state
        .add_connection("alice".into(), "human".into(), replacement_tx)
        .await;
    assert_eq!(state.connection_count().await, 1);
    assert!(matches!(original_rx.try_recv(), Ok(Message::Close(_))));

    let (closed_tx, _) = mpsc::channel(16);
    state
        .add_connection("alice".into(), "human".into(), closed_tx)
        .await;
    assert!(matches!(replacement_rx.try_recv(), Ok(Message::Close(_))));
    assert!(
        !state
            .send_to_user("alice", Message::Text("closed".into()))
            .await
    );
    assert_eq!(state.connection_count().await, 1);
    state.remove_connection("alice").await;
    assert_eq!(state.connection_count().await, 0);
    state.remove_connection("unknown").await;
    assert_eq!(state.connection_count().await, 0);
}

#[tokio::test]
async fn router_delivers_to_each_room_recipient_except_the_sender() {
    let router = RouterState::new();
    let [alice, bob, charlie] = ["alice", "bob", "charlie"].map(str::to_owned);
    let room = String::from("room_1");
    let mut receivers = Vec::new();
    for member in [&alice, &bob, &charlie] {
        let (tx, rx) = mpsc::channel(16);
        router.register_connection(member.clone(), tx).await;
        assert!(router.join_room(member, &room).await);
        receivers.push(rx);
        assert_eq!(router.room_member_count(&room).await, receivers.len());
        for payload in ["hello room", "hello"] {
            assert_eq!(
                router.broadcast_to_room(&room, &alice, payload).await,
                receivers.len() - 1
            );
            assert_eq!(
                receivers[0].try_recv(),
                Err(mpsc::error::TryRecvError::Empty)
            );
            for rx in &mut receivers[1..] {
                assert_eq!(rx.try_recv().unwrap(), Message::Text(payload.into()));
            }
        }
    }
}

#[tokio::test]
async fn router_sends_direct_messages_and_rejects_unknown_members() {
    let router = RouterState::new();
    let (tx, mut rx) = mpsc::channel(16);
    let alice = String::from("alice");
    router.register_connection(alice.clone(), tx).await;
    assert_eq!(router.connection_count().await, 1);

    assert!(router.send_to_member(&alice, "direct message").await);
    assert_eq!(
        rx.try_recv().unwrap(),
        Message::Text("direct message".into())
    );
    assert!(
        !router
            .send_to_member(&String::from("unknown"), "message")
            .await
    );

    router.unregister_connection(&alice).await;
    assert_eq!(router.connection_count().await, 0);
}

#[tokio::test]
async fn router_leaves_and_unregisters_room_members() {
    let router = RouterState::new();
    let [alice, bob] = ["alice", "bob"].map(str::to_owned);
    let [first, second, third] = ["room_1", "room_2", "room_3"].map(str::to_owned);
    let (tx, _) = mpsc::channel(16);
    router.register_connection(alice.clone(), tx).await;

    assert!(router.join_room(&alice, &first).await);
    assert_eq!(router.room_member_count(&first).await, 1);
    assert_eq!(router.member_rooms(&alice).await, ["room_1"]);
    assert!(router.leave_room(&alice, &first).await);
    assert_eq!(router.room_member_count(&first).await, 0);

    for room in [&first, &second, &third] {
        router.join_room(&alice, room).await;
    }
    let mut rooms = router.member_rooms(&alice).await;
    rooms.sort();
    assert_eq!(rooms, ["room_1", "room_2", "room_3"]);
    router.join_room(&alice, &first).await;
    assert_eq!(router.room_member_count(&first).await, 1);

    router.leave_room(&alice, &second).await;
    let mut rooms = router.member_rooms(&alice).await;
    rooms.sort();
    assert_eq!(rooms, ["room_1", "room_3"]);
    assert_eq!(router.room_count().await, 2);

    router.unregister_connection(&alice).await;
    assert_eq!(router.room_count().await, 0);
    assert_eq!(router.connection_count().await, 0);

    for member in [&alice, &bob] {
        let (tx, _) = mpsc::channel(16);
        router.register_connection(member.clone(), tx).await;
        router.join_room(member, &first).await;
    }
    assert_eq!(router.room_count().await, 1);
    for member in [&alice, &bob] {
        router.leave_room(member, &first).await;
    }
    assert_eq!(router.room_count().await, 0);
}

// =============================================================================
// AI Mention Tests
// =============================================================================

#[test]
fn ai_detect_mention() {
    use nexis_gateway::handlers::ai::AiHandler;

    assert!(AiHandler::detect_ai_mention("@ai hello").is_some());
    assert!(AiHandler::detect_ai_mention("@AI what's up").is_some());
    assert!(AiHandler::detect_ai_mention("Hey @assistant help").is_some());
    assert!(AiHandler::detect_ai_mention("hello @ai").is_some());

    // Should NOT match (word boundary)
    assert!(AiHandler::detect_ai_mention("@airplane is flying").is_none());
    assert!(AiHandler::detect_ai_mention("@aid is needed").is_none());

    // No mention
    assert!(AiHandler::detect_ai_mention("hello world").is_none());
    assert!(AiHandler::detect_ai_mention("email@test.com").is_none());
}

#[test]
fn ai_extract_prompt_preserves_case() {
    use nexis_gateway::handlers::ai::AiHandler;

    // Basic extraction
    assert_eq!(AiHandler::extract_prompt("@ai hello"), "hello");

    // Preserve case (P1 fix)
    assert_eq!(AiHandler::extract_prompt("@AI what's up"), "what's up");
    assert!(AiHandler::extract_prompt("Hey @assistant help me").contains("Hey"));
    assert!(AiHandler::extract_prompt("Hello World @ai How Are You?").contains("Hello World"));

    // Should not remove @airplane (word boundary)
    let result = AiHandler::extract_prompt("@airplane is cool @ai but this is removed");
    assert!(result.contains("@airplane"));
    // Note: @ai (standalone) should be removed, @airplane should be preserved
}
