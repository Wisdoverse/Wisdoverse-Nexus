//! Wisdoverse Nexus protocol types and validation logic.
//!
//! This crate implements:
//! - NIP-001: member identity (`MemberId`)
//! - NIP-002: message envelope (`Message`)
//! - Permission actions and checks used by protocol-level authorization.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberType {
    Human,
    Ai,
    Agent,
    System,
}

impl MemberType {
    pub fn as_str(&self) -> &str {
        match self {
            MemberType::Human => "human",
            MemberType::Ai => "ai",
            MemberType::Agent => "agent",
            MemberType::System => "system",
        }
    }
}

impl std::fmt::Display for MemberType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemberId(#[serde(deserialize_with = "MemberId::deserialize_validated")] String);

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MemberIdError {
    #[error("invalid prefix: expected 'nexis:'")]
    InvalidPrefix,
    #[error("unknown member type: {0}")]
    InvalidType(String),
    #[error("invalid identifier: cannot be empty")]
    InvalidIdentifier,
}

impl MemberId {
    pub fn new(member_type: MemberType, identifier: &str) -> Result<Self, MemberIdError> {
        if identifier.is_empty() {
            return Err(MemberIdError::InvalidIdentifier);
        }
        Ok(Self(format!("nexis:{}:{}", member_type, identifier)))
    }

    pub fn member_type(&self) -> MemberType {
        self.parts().0
    }

    pub fn identifier(&self) -> &str {
        self.parts().1
    }

    fn parts(&self) -> (MemberType, &str) {
        Self::parse_parts(&self.0).expect("MemberId construction enforces its format")
    }

    fn parse_parts(value: &str) -> Result<(MemberType, &str), MemberIdError> {
        let rest = value
            .strip_prefix("nexis:")
            .ok_or(MemberIdError::InvalidPrefix)?;
        let (kind, identifier) = rest
            .split_once(':')
            .ok_or(MemberIdError::InvalidIdentifier)?;
        let member_type = match kind {
            "human" => MemberType::Human,
            "ai" => MemberType::Ai,
            "agent" => MemberType::Agent,
            "system" => MemberType::System,
            _ => return Err(MemberIdError::InvalidType(kind.to_string())),
        };
        if identifier.is_empty() {
            return Err(MemberIdError::InvalidIdentifier);
        }
        Ok((member_type, identifier))
    }

    fn deserialize_validated<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<String, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse_parts(&value).map_err(serde::de::Error::custom)?;
        Ok(value)
    }
}

impl std::str::FromStr for MemberId {
    type Err = MemberIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_parts(s)?;
        Ok(Self(s.to_string()))
    }
}

impl std::fmt::Display for MemberId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Read,
    Write,
    Invoke,
    Admin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    #[serde(rename = "rooms")]
    pub allowed_rooms: Vec<String>,
    pub actions: Vec<Action>,
}

impl Permissions {
    pub fn new(allowed_rooms: Vec<String>, actions: Vec<Action>) -> Self {
        Self {
            allowed_rooms,
            actions,
        }
    }

    pub fn can(&self, action: Action) -> bool {
        // Admin action implies all other actions
        if self.actions.contains(&Action::Admin) {
            return true;
        }
        self.actions.contains(&action)
    }

    pub fn can_access_room(&self, room_id: &str) -> bool {
        self.allowed_rooms.iter().any(|r| r == "*" || r == room_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MessageContent {
    Text {
        text: String,
    },
    Markdown {
        markdown: String,
    },
    Data {
        data: serde_json::Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
    },
    Media {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt_text: Option<String>,
    },
    Code {
        code: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    Tool {
        tool_name: String,
        input: serde_json::Value,
    },
    ToolCall {
        #[serde(rename = "toolCallId")]
        tool_call_id: String,
        name: String,
        arguments: serde_json::Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(rename = "protocolVersion")]
    pub protocol_version: String,
    pub id: String,
    #[serde(rename = "roomId")]
    pub room_id: String,
    pub sender: MemberId,
    pub content: MessageContent,
    pub metadata: Option<serde_json::Value>,
    #[serde(rename = "replyTo", skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: UtcTimestamp,
    #[serde(rename = "updatedAt", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<UtcTimestamp>,
}

pub const PROTOCOL_VERSION: &str = "1.0.0";

impl Message {
    pub fn new(
        id: String,
        room_id: String,
        sender: MemberId,
        content: MessageContent,
        created_at: UtcTimestamp,
    ) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION.to_string(),
            id,
            room_id,
            sender,
            content,
            metadata: None,
            reply_to: None,
            created_at,
            updated_at: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() {
            return Err("message id cannot be empty".to_string());
        }
        if self.room_id.is_empty() {
            return Err("room id cannot be empty".to_string());
        }
        Ok(())
    }
}

// ============================================================
// Protocol-level messages for WebSocket communication
// ============================================================

/// Protocol-level control messages for connection lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProtocolMessage {
    /// Connection request (client -> server)
    Connect {
        /// Protocol version
        version: String,
        /// Optional authentication token
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    /// Connection acknowledgment (server -> client)
    Connected {
        /// Server protocol version
        version: String,
        /// Assigned connection ID
        connection_id: String,
    },
    /// Regular message (bidirectional)
    Message {
        /// Message envelope
        #[serde(flatten)]
        envelope: MessageEnvelope,
    },
    /// Disconnection notice (bidirectional)
    Disconnect {
        /// Reason for disconnection
        reason: DisconnectReason,
        /// Optional message
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// Error message (server -> client)
    Error {
        /// Error code
        code: String,
        /// Error message
        message: String,
        /// Whether the connection should be closed
        fatal: bool,
    },
}

/// Message envelope for protocol messages
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageEnvelope {
    /// Message ID
    pub id: String,
    /// Room ID
    #[serde(rename = "roomId")]
    pub room_id: String,
    /// Sender member ID
    pub sender: MemberId,
    /// Message content
    pub content: MessageContent,
    /// Timestamp
    #[serde(rename = "createdAt")]
    pub created_at: UtcTimestamp,
}

impl MessageEnvelope {
    /// Create a new message envelope
    pub fn new(id: String, room_id: String, sender: MemberId, content: MessageContent) -> Self {
        Self {
            id,
            room_id,
            sender,
            content,
            created_at: UtcTimestamp::now_utc(),
        }
    }
}

/// Reason for disconnection
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// Client initiated disconnect
    ClientClose,
    /// Server initiated disconnect
    ServerClose,
    /// Authentication timeout
    AuthTimeout,
    /// Protocol error
    ProtocolError,
    /// Server shutdown
    ServerShutdown,
    /// Connection timeout
    Timeout,
    /// Rate limit exceeded
    RateLimitExceeded,
}

/// Protocol-level error codes
pub mod error_codes {
    /// Invalid message format
    pub const INVALID_MESSAGE: &str = "INVALID_MESSAGE";
    /// Authentication required
    pub const AUTH_REQUIRED: &str = "AUTH_REQUIRED";
    /// Authentication failed
    pub const AUTH_FAILED: &str = "AUTH_FAILED";
    /// Authentication timeout
    pub const AUTH_TIMEOUT: &str = "AUTH_TIMEOUT";
    /// Token expired
    pub const TOKEN_EXPIRED: &str = "TOKEN_EXPIRED";
    /// Invalid room ID
    pub const INVALID_ROOM: &str = "INVALID_ROOM";
    /// Permission denied
    pub const PERMISSION_DENIED: &str = "PERMISSION_DENIED";
    /// Rate limit exceeded
    pub const RATE_LIMIT: &str = "RATE_LIMIT";
    /// Internal server error
    pub const INTERNAL_ERROR: &str = "INTERNAL_ERROR";
}

// Domain extensions (migrated from nexis-core)
pub mod context;
pub mod identity;
pub mod message;
pub mod permission;
pub mod timestamp;
pub mod websocket;
pub use timestamp::UtcTimestamp;

#[cfg(feature = "multi-tenant")]
pub mod tenant;

// Re-export domain types at crate root
pub use context::ContextSnapshot;
pub use identity::{AgentId, Identity, UserId, UserRole};
pub use message::MessageBuilder;
pub use permission::PermissionChecker;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;
    use time::macros::datetime;

    use super::{
        Action, MemberId, MemberIdError, MemberType, Message, MessageContent, MessageEnvelope,
        Permissions, ProtocolMessage, UtcTimestamp,
    };

    proptest! {
        #[test]
        fn identifiers_preserve_all_segments(
            kind in prop::sample::select(vec![
                MemberType::Human, MemberType::Ai, MemberType::Agent, MemberType::System,
            ]),
            segments in prop::collection::vec(any::<String>(), 2..6),
        ) {
            let suffix = segments.join(":");
            let wire = format!("nexis:{kind}:{suffix}");
            let member: MemberId = wire.parse().unwrap();
            prop_assert_eq!(member.identifier(), suffix.as_str());
            prop_assert_eq!(member.member_type(), kind.clone());
            prop_assert_eq!(&member.to_string(), &wire);
            prop_assert_eq!(MemberId::new(kind, &suffix).unwrap(), member.clone());

            let encoded = serde_json::to_string(&member).unwrap();
            prop_assert_eq!(&encoded, &serde_json::to_string(&wire).unwrap());
            prop_assert_eq!(serde_json::from_str::<MemberId>(&encoded).unwrap(), member.clone());
            prop_assert_eq!(serde_json::from_reader::<_, MemberId>(encoded.as_bytes()).unwrap(), member.clone());
            prop_assert_eq!(serde_json::from_value::<MemberId>(json!(wire)).unwrap(), member);
        }

        #[test]
        fn json_and_text_recognize_the_member_id_grammar(
            prefix in prop::sample::select(vec!["nexis:", "other:", ""]),
            kind in prop::sample::select(vec!["human", "ai", "agent", "system", "", "unknown"]),
            colon in any::<bool>(),
            suffix in prop_oneof![Just(String::new()), any::<String>()],
        ) {
            let wire = format!("{prefix}{kind}{}{suffix}", if colon { ":" } else { "" });
            let expected = ["nexis:human:", "nexis:ai:", "nexis:agent:", "nexis:system:"]
                .iter()
                .any(|start| wire.strip_prefix(start).is_some_and(|id| !id.is_empty()));
            let encoded = serde_json::to_string(&wire).unwrap();
            prop_assert_eq!(wire.parse::<MemberId>().is_ok(), expected);
            prop_assert_eq!(serde_json::from_str::<MemberId>(&encoded).is_ok(), expected);
            prop_assert_eq!(serde_json::from_reader::<_, MemberId>(encoded.as_bytes()).is_ok(), expected);
            prop_assert_eq!(serde_json::from_value::<MemberId>(json!(wire)).is_ok(), expected);
        }
    }

    #[test]
    fn member_id_preserves_public_errors() {
        for (input, error) in [
            (
                "other:human:alice@example.com",
                MemberIdError::InvalidPrefix,
            ),
            ("nexis:human", MemberIdError::InvalidIdentifier),
            ("nexis:robot", MemberIdError::InvalidIdentifier),
            (
                "nexis:robot:",
                MemberIdError::InvalidType("robot".to_string()),
            ),
            (
                "nexis:robot:alice",
                MemberIdError::InvalidType("robot".to_string()),
            ),
            ("nexis::alice", MemberIdError::InvalidType(String::new())),
            ("nexis:agent:", MemberIdError::InvalidIdentifier),
        ] {
            assert_eq!(input.parse::<MemberId>(), Err(error.clone()));
            let json_error = serde_json::from_value::<MemberId>(json!(input)).unwrap_err();
            assert_eq!(json_error.to_string(), error.to_string());
        }
        assert_eq!(
            MemberId::new(MemberType::System, ""),
            Err(MemberIdError::InvalidIdentifier)
        );
    }

    #[test]
    fn member_id_decodes_escaped_identifier_bytes() {
        let member: MemberId =
            serde_json::from_str(r#""nexis:system: \t\n\u0000雪:team/alice@example.com ""#)
                .unwrap();
        assert_eq!(member.identifier(), " \t\n\0雪:team/alice@example.com ");
        assert_eq!(member.member_type(), MemberType::System);
    }

    #[test]
    fn nested_messages_reject_an_invalid_sender() {
        fn rejects_invalid_sender<T: serde::de::DeserializeOwned>(mut wire: serde_json::Value) {
            assert!(serde_json::from_value::<T>(wire.clone()).is_ok());
            for sender in [json!("nexis:human"), serde_json::Value::Null] {
                wire["sender"] = sender;
                assert!(serde_json::from_value::<T>(wire.clone()).is_err());
            }
        }

        let envelope = json!({
            "id": "msg_1",
            "roomId": "room_1",
            "sender": "nexis:human:team:alice",
            "content": { "type": "text", "text": "hello" },
            "createdAt": "2026-02-14T12:00:00Z",
        });
        let mut message = envelope.clone();
        message["protocolVersion"] = json!(super::PROTOCOL_VERSION);
        let mut protocol = envelope.clone();
        protocol["type"] = json!("message");

        rejects_invalid_sender::<MessageEnvelope>(envelope);
        rejects_invalid_sender::<Message>(message);
        rejects_invalid_sender::<ProtocolMessage>(protocol);
    }

    #[test]
    fn message_serializes_to_nip_002_shape() {
        let sender = "nexis:agent:openai/gpt-4".parse::<MemberId>().unwrap();
        let message = Message {
            protocol_version: super::PROTOCOL_VERSION.to_string(),
            id: "msg_abc123".to_string(),
            room_id: "room_xyz".to_string(),
            sender,
            content: MessageContent::Text {
                text: "hello".to_string(),
            },
            metadata: Some(json!({"model": "gpt-4"})),
            reply_to: Some("msg_def456".to_string()),
            created_at: UtcTimestamp::try_from(datetime!(2026-02-14 12:00 UTC)).unwrap(),
            updated_at: None,
        };

        let encoded = serde_json::to_value(&message).unwrap();
        assert_eq!(encoded["protocolVersion"], "1.0.0");
        assert_eq!(encoded["roomId"], "room_xyz");
        assert_eq!(encoded["sender"], "nexis:agent:openai/gpt-4");
        assert_eq!(encoded["content"]["type"], "text");
        assert_eq!(encoded["content"]["text"], "hello");
        assert_eq!(encoded["replyTo"], "msg_def456");
        assert_eq!(encoded["metadata"]["model"], "gpt-4");
    }

    #[test]
    fn message_validation_rejects_blank_ids() {
        let sender = "nexis:human:alice@example.com".parse::<MemberId>().unwrap();
        let mut message = Message::new(
            "".to_string(),
            "room_xyz".to_string(),
            sender,
            MessageContent::Text {
                text: "hello".to_string(),
            },
            UtcTimestamp::now_utc(),
        );

        assert!(message.validate().is_err());

        message.id = "msg_1".to_string();
        message.room_id = "".to_string();
        assert!(message.validate().is_err());
    }

    #[test]
    fn permission_allows_wildcard_room_and_admin_action() {
        let permissions = Permissions::new(vec!["*".to_string()], vec![Action::Admin]);
        assert!(permissions.can_access_room("room_any"));
        assert!(permissions.can(Action::Read));
        assert!(permissions.can(Action::Write));
        assert!(permissions.can(Action::Invoke));
        assert!(permissions.can(Action::Admin));
    }

    #[test]
    fn permission_requires_exact_room_when_not_wildcard() {
        let permissions = Permissions::new(
            vec!["room_general".to_string()],
            vec![Action::Read, Action::Write],
        );

        assert!(permissions.can_access_room("room_general"));
        assert!(!permissions.can_access_room("room_private"));
        assert!(permissions.can(Action::Read));
        assert!(permissions.can(Action::Write));
        assert!(!permissions.can(Action::Invoke));
    }
}
