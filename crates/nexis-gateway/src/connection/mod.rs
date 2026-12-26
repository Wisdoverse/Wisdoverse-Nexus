//! Connection management for Wisdoverse Nexus Gateway
//!
//! Manages WebSocket connections, message broadcasting, and connection pooling.
//! Integrates with the server module for real-time communication.

mod auth;
mod pool;
pub mod ws;

pub use pool::{BroadcastMessage, Connection, ConnectionId, PoolStats, ShardedConnectionManager};

pub use auth::{
    create_auth_timeout_message, parse_client_message, serialize_server_message,
    AuthenticatedSession, ClientMessage, ConnectionState, MessageResult, ServerMessage,
    WebSocketAuthenticator, AUTH_TIMEOUT, AUTH_TIMEOUT_SECS,
};

pub use ws::{
    websocket_routes, websocket_upgrade_with_state, WebSocketQuery, WebSocketSender, WebSocketState,
};

// Legacy exports for backward compatibility
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, OwnedSemaphorePermit, RwLock, Semaphore};
use uuid::Uuid;

/// Connection ID type (legacy)
pub type ConnectionIdLegacy = Uuid;

/// A connected client (legacy)
#[derive(Debug, Clone)]
pub struct ConnectionLegacy {
    pub id: ConnectionIdLegacy,
    pub member_id: String,
    pub room_id: Option<String>,
    pub connected_at: time::OffsetDateTime,
}

/// Connection manager (legacy - use ShardedConnectionManager for high performance)
pub struct ConnectionManager {
    connections: RwLock<HashMap<ConnectionIdLegacy, OwnedSemaphorePermit>>,
    connection_slots: Arc<Semaphore>,
    message_tx: broadcast::Sender<String>,
}

impl ConnectionManager {
    /// Create a new connection manager
    pub fn new() -> Self {
        Self::with_max_connections(10_000)
    }

    /// Create a new connection manager with an explicit max connection count.
    pub fn with_max_connections(max_connections: usize) -> Self {
        let (message_tx, _) = broadcast::channel(1000);
        Self {
            connections: RwLock::new(HashMap::new()),
            connection_slots: Arc::new(Semaphore::new(max_connections)),
            message_tx,
        }
    }

    /// Try to add a new connection, returning None when the pool is saturated.
    pub async fn try_add_connection(&self, _member_id: String) -> Option<ConnectionIdLegacy> {
        let permit = self.connection_slots.clone().try_acquire_owned().ok()?;
        let id = Uuid::new_v4();
        self.connections.write().await.insert(id, permit);
        tracing::info!("Connection {} added", id);
        Some(id)
    }

    /// Add a new connection
    pub async fn add_connection(&self, member_id: String) -> ConnectionIdLegacy {
        self.try_add_connection(member_id)
            .await
            .expect("connection pool saturated")
    }

    /// Remove a connection
    pub async fn remove_connection(&self, id: ConnectionIdLegacy) {
        let removed = self.connections.write().await.remove(&id).is_some();
        if removed {
            tracing::info!("Connection {} removed", id);
        }
    }

    /// Get connection count
    pub async fn connection_count(&self) -> usize {
        self.connections.read().await.len()
    }

    /// Get message sender
    pub fn message_sender(&self) -> broadcast::Sender<String> {
        self.message_tx.clone()
    }

    /// Broadcast a message to all connections
    pub async fn broadcast(&self, message: String) {
        let _ = self.message_tx.send(message);
    }
}

impl Default for ConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn connection_manager_tracks_and_reuses_slots() {
        for capacity in [0, 1, 2] {
            let manager = ConnectionManager::with_max_connections(capacity);
            assert_eq!(manager.connection_count().await, 0);

            let mut ids = Vec::new();
            for i in 0..capacity {
                ids.push(
                    manager
                        .try_add_connection(format!("user_{i}"))
                        .await
                        .unwrap(),
                );
            }
            assert_eq!(manager.connection_count().await, capacity);
            assert!(manager
                .try_add_connection("overflow".to_string())
                .await
                .is_none());
            assert_eq!(manager.connection_count().await, capacity);
            if capacity == 0 {
                continue;
            }

            while let Some(id) = ids.pop() {
                manager.remove_connection(id).await;
                manager.remove_connection(id).await;
                assert_eq!(manager.connection_count().await, ids.len());
            }

            let replacement = manager.add_connection("replacement".to_string()).await;
            manager.remove_connection(replacement).await;
            assert_eq!(manager.connection_slots.available_permits(), capacity);
        }
    }
}
