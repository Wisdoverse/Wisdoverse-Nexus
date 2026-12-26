//! Conversation context types

use nexis_protocol::timestamp::UtcTimestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Message role
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

/// Message in a conversation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub role: MessageRole,
    pub content: String,
    pub created_at: UtcTimestamp,
    pub token_count: Option<usize>,
}

impl Message {
    pub fn new(role: MessageRole, content: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            role,
            content,
            created_at: UtcTimestamp::now_utc(),
            token_count: None,
        }
    }

    pub fn user(content: String) -> Self {
        Self::new(MessageRole::User, content)
    }

    pub fn assistant(content: String) -> Self {
        Self::new(MessageRole::Assistant, content)
    }

    pub fn system(content: String) -> Self {
        Self::new(MessageRole::System, content)
    }

    /// Check if this is a system message (typically a summary)
    pub fn is_summary(&self) -> bool {
        matches!(self.role, MessageRole::System)
    }
}

/// Conversation context
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationContext {
    pub id: Uuid,
    pub room_id: Option<Uuid>,
    pub messages: Vec<Message>,
    pub metadata: serde_json::Value,
    pub created_at: UtcTimestamp,
    pub updated_at: UtcTimestamp,
}

impl ConversationContext {
    pub fn new(room_id: Option<Uuid>) -> Self {
        let now = UtcTimestamp::now_utc();
        Self {
            id: Uuid::new_v4(),
            room_id,
            messages: Vec::new(),
            metadata: serde_json::json!({}),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn add_message(&mut self, message: Message) {
        self.messages.push(message);
        self.updated_at = UtcTimestamp::now_utc();
    }

    pub fn total_tokens(&self) -> usize {
        self.messages
            .iter()
            .filter_map(|message| message.token_count)
            .fold(0, usize::saturating_add)
    }
}
