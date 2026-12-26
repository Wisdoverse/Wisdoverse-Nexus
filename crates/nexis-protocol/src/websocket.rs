//! JSON frames for gateway room connections.

use serde::{Deserialize, Serialize};

/// Client-to-server WebSocket messages
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Authentication message (must be the first message after connection)
    Auth {
        /// JWT token (format: "Bearer xxx")
        token: String,
    },
    /// Heartbeat/ping message
    Heartbeat {
        /// Optional timestamp
        #[serde(default)]
        timestamp: Option<i64>,
    },
    /// Join a room
    JoinRoom {
        /// Room ID to join
        room_id: String,
    },
    /// Leave a room
    LeaveRoom {
        /// Room ID to leave
        room_id: String,
    },
    /// Send a message to a room
    SendMessage {
        /// Target room ID
        room_id: String,
        /// Message content
        content: String,
        /// Optional reply-to message ID
        #[serde(default)]
        reply_to: Option<String>,
        /// Stable client retry key, retained for one hour in the gateway process.
        #[serde(default)]
        client_message_id: Option<String>,
    },
}

/// Server-to-client WebSocket messages
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Authentication successful
    AuthSuccess {
        /// Authenticated member ID
        member_id: String,
        /// Member type (human/ai)
        member_type: String,
    },
    /// Authentication failed
    AuthError {
        /// Error message
        message: String,
        /// Error code
        #[serde(default)]
        code: Option<String>,
    },
    /// Authentication required (sent when non-auth message received before auth)
    AuthRequired {
        /// Message explaining auth is required
        message: String,
    },
    /// Heartbeat response
    HeartbeatAck {
        /// Echoed timestamp
        #[serde(default)]
        timestamp: Option<i64>,
    },
    /// Room joined successfully
    RoomJoined {
        /// Room ID
        room_id: String,
    },
    /// Room left successfully
    RoomLeft {
        /// Room ID
        room_id: String,
    },
    /// A write or retry was accepted with this stable message identity.
    MessageAccepted {
        /// Room containing the accepted message.
        room_id: String,
        /// Stable server message identifier.
        message_id: String,
        /// The client's retry key, when provided.
        client_message_id: Option<String>,
    },
    /// New message in room
    NewMessage {
        /// Room ID
        room_id: String,
        /// Message ID
        message_id: String,
        /// Sender member ID
        sender_id: String,
        /// Message content
        content: String,
        /// Reply-to message ID
        #[serde(default)]
        reply_to: Option<String>,
        /// Timestamp
        timestamp: i64,
    },
    /// Error message
    Error {
        /// Error message
        message: String,
        /// Error code
        #[serde(default)]
        code: Option<String>,
    },
}
