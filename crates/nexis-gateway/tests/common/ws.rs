use std::{net::SocketAddr, time::Duration};

use futures::{SinkExt, StreamExt};
use nexis_gateway::{auth::JwtConfig, connection::ServerMessage, router::build_routes};
use serde_json::json;
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

pub fn generate_test_token(member_id: &str, member_type: &str) -> String {
    JwtConfig::cached()
        .generate_token(member_id, member_type)
        .expect("Failed to generate test token")
}

pub fn auth_message(token: &str) -> String {
    json!({"type": "auth", "token": format!("Bearer {token}")}).to_string()
}

pub struct TestClient {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

impl TestClient {
    pub async fn start() -> (Self, JoinHandle<()>) {
        let (addr, handle) = start_test_server().await;
        (Self::connect(addr).await, handle)
    }

    pub async fn authenticate(&mut self, token: &str) -> Option<ServerMessage> {
        self.send(&auth_message(token)).await;
        self.recv_message().await
    }

    pub async fn connect(addr: SocketAddr) -> Self {
        let (ws, _) = connect_async(format!("ws://{addr}/ws"))
            .await
            .expect("Failed to connect to WebSocket");
        Self { ws }
    }

    pub async fn send(&mut self, text: &str) {
        self.ws
            .send(Message::Text(text.into()))
            .await
            .expect("Failed to send message");
    }

    pub async fn recv_message(&mut self) -> Option<ServerMessage> {
        loop {
            match timeout(Duration::from_secs(5), self.ws.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => return serde_json::from_str(&text).ok(),
                Ok(Some(Ok(Message::Close(_)))) => return None,
                Ok(Some(Ok(_))) => {}
                _ => return None,
            }
        }
    }

    pub async fn close(mut self) {
        let _ = self.ws.close(None).await;
    }
}

pub async fn start_test_server() -> (SocketAddr, JoinHandle<()>) {
    let app = build_routes();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind");
    let addr = listener.local_addr().expect("Failed to get address");
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("Server failed");
    });
    (addr, handle)
}
