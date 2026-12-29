//! Application service for room and message use cases.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{broadcast, Mutex};
use uuid::Uuid;

use super::domain::{Room, StoredMessage};

const MAX_MESSAGE_TEXT_LEN: usize = 32 * 1024;

#[derive(Debug, Clone)]
pub struct CreateRoomCommand {
    pub name: String,
    pub creator_id: Option<String>,
    pub topic: Option<String>,
    #[cfg(feature = "multi-tenant")]
    pub tenant_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SendMessageCommand {
    pub room_id: String,
    pub sender: String,
    pub text: String,
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InviteMemberCommand {
    pub room_id: String,
    pub member_id: String,
}

#[derive(Debug, Clone)]
pub struct InviteMemberResult {
    pub room_id: String,
    pub member_id: String,
}

#[derive(Debug, Clone)]
pub struct RoomDetails {
    pub room: Room,
    pub messages: Vec<StoredMessage>,
}

#[derive(Debug, Clone)]
pub struct RoomSummary {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    pub member_count: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct ListRoomsResult {
    pub rooms: Vec<RoomSummary>,
    pub total: usize,
}

#[derive(Debug, Clone)]
pub struct MemberMessageRecord {
    pub room_id: String,
    pub message: StoredMessage,
}

#[derive(Debug, Clone)]
pub struct MemberRoomRecord {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemberDataExport {
    pub messages: Vec<MemberMessageRecord>,
    pub rooms: Vec<MemberRoomRecord>,
}

#[derive(Debug, Clone)]
pub struct MemberDeletionResult {
    pub messages: i64,
    pub rooms_created: i64,
    pub agent_runs: AgentRunDeletion,
}

#[derive(Debug, Clone)]
pub enum AgentRunDeletion {
    Committed(u64),
    Pending { removed_rooms: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomCommandError {
    Validation(String),
    Forbidden,
    Conflict,
    RoomNotFound,
    ServiceUnavailable,
}

#[async_trait]
pub trait RoomRepository: Send + Sync {
    async fn check_access(
        &self,
        room_id: &str,
        member_id: &str,
        owner_only: bool,
    ) -> Result<(), RoomCommandError> {
        let room = self.get_room(room_id).await?;
        if room.creator_id.as_deref() == Some(member_id)
            || (!owner_only && self.is_member(room_id, member_id).await?)
        {
            Ok(())
        } else {
            Err(RoomCommandError::Forbidden)
        }
    }

    async fn is_member(&self, room_id: &str, member_id: &str) -> Result<bool, RoomCommandError>;
    async fn active_room_count(&self) -> usize;

    /// Return the current room count, if available.
    async fn sample_active_room_count(&self) -> Option<usize> {
        Some(self.active_room_count().await)
    }

    async fn create_room(&self, room: Room) -> Result<Room, RoomCommandError>;
    async fn append_message(
        &self,
        room_id: &str,
        message: StoredMessage,
        retry_key: Option<String>,
        require_membership: bool,
    ) -> Result<MessageWrite, RoomCommandError>;
    async fn get_room(&self, id: &str) -> Result<Room, RoomCommandError>;
    async fn get_room_details(
        &self,
        id: &str,
        member_id: Option<&str>,
    ) -> Result<RoomDetails, RoomCommandError>;
    async fn source_messages(
        &self,
        room_id: &str,
        member_id: &str,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<StoredMessage>, RoomCommandError> {
        let room = self.get_room_details(room_id, Some(member_id)).await?;
        select_messages(&room.messages, ids, limit, |id| {
            room.messages.iter().find(|message| message.id == id)
        })
    }
    async fn invite_member(
        &self,
        room_id: String,
        member_id: String,
    ) -> Result<InviteMemberResult, RoomCommandError>;
    async fn list_rooms(
        &self,
        member_id: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<ListRoomsResult, RoomCommandError>;
    async fn delete_room(&self, id: &str) -> Result<(), RoomCommandError>;
    async fn export_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDataExport, RoomCommandError>;
    async fn delete_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDeletionResult, RoomCommandError>;
}

#[derive(Clone)]
pub struct RoomApplication {
    repository: Arc<dyn RoomRepository>,
    events: broadcast::Sender<RoomMessageEvent>,
    message_order: Arc<Mutex<()>>,
}

/// Result of a message write. A retry returns the previously committed message.
pub enum MessageWrite {
    Committed(StoredMessage),
    Replayed(StoredMessage),
}

impl MessageWrite {
    pub(super) fn replay(
        previous: StoredMessage,
        candidate: &StoredMessage,
    ) -> Result<Self, RoomCommandError> {
        if previous.text != candidate.text || previous.reply_to != candidate.reply_to {
            return Err(RoomCommandError::Conflict);
        }
        Ok(Self::Replayed(previous))
    }
}

impl RoomCommandError {
    fn missing_message_fields() -> Self {
        Self::Validation("roomId, sender, and text are required".to_string())
    }

    pub(super) fn invalid_reply() -> Self {
        Self::Validation("replyTo must reference a message in this room".to_string())
    }
}

pub(super) fn validate_message_text(text: &str) -> Result<(), RoomCommandError> {
    if text.trim().is_empty() {
        return Err(RoomCommandError::missing_message_fields());
    }
    if text.len() > MAX_MESSAGE_TEXT_LEN {
        return Err(RoomCommandError::Validation(
            "text exceeds maximum length of 32768 characters".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn select_messages<'a>(
    messages: &[StoredMessage],
    ids: &[String],
    limit: usize,
    find_by_id: impl Fn(&str) -> Option<&'a StoredMessage>,
) -> Result<Vec<StoredMessage>, RoomCommandError> {
    if ids.is_empty() {
        return Ok(messages[messages.len().saturating_sub(limit)..].to_vec());
    }
    ids.iter()
        .map(|id| {
            find_by_id(id).cloned().ok_or_else(|| {
                RoomCommandError::Validation("source message is unavailable in this room".into())
            })
        })
        .collect()
}

/// A committed message, shared by HTTP and realtime consumers.
#[derive(Debug, Clone)]
pub struct RoomMessageEvent {
    pub room_id: String,
    pub message: StoredMessage,
    pub timestamp: i64,
}

impl RoomApplication {
    pub fn new(repository: Arc<dyn RoomRepository>) -> Self {
        let (events, _) = broadcast::channel(1024);
        Self {
            repository,
            events,
            message_order: Arc::new(Mutex::new(())),
        }
    }

    /// Subscribe to committed messages. Lagging consumers must reload history.
    pub fn subscribe(&self) -> broadcast::Receiver<RoomMessageEvent> {
        self.events.subscribe()
    }

    /// Authorize members for reads/writes and the creator for room administration.
    pub async fn authorize(
        &self,
        room_id: &str,
        member_id: &str,
        owner_only: bool,
    ) -> Result<(), RoomCommandError> {
        self.repository
            .check_access(room_id, member_id, owner_only)
            .await
    }

    pub async fn active_room_count(&self) -> usize {
        self.repository.active_room_count().await
    }

    pub(crate) async fn sample_active_room_count(&self) -> Option<usize> {
        self.repository.sample_active_room_count().await
    }

    pub async fn create_room(&self, command: CreateRoomCommand) -> Result<Room, RoomCommandError> {
        if command.name.trim().is_empty() {
            return Err(RoomCommandError::Validation(
                "room name cannot be empty".to_string(),
            ));
        }

        let room = Room {
            id: format!("room_{}", Uuid::new_v4().simple()),
            name: command.name,
            creator_id: command.creator_id,
            topic: command.topic,
            #[cfg(feature = "multi-tenant")]
            tenant_id: command.tenant_id,
        };

        self.repository.create_room(room).await
    }

    pub async fn send_message(
        &self,
        command: SendMessageCommand,
    ) -> Result<StoredMessage, RoomCommandError> {
        self.send_message_idempotent(command, None).await
    }

    pub async fn send_message_idempotent(
        &self,
        command: SendMessageCommand,
        key: Option<String>,
    ) -> Result<StoredMessage, RoomCommandError> {
        self.write_message(command, key, false).await
    }

    /// Write a network-originated message after checking membership in storage.
    pub async fn send_authorized_message(
        &self,
        command: SendMessageCommand,
        key: Option<String>,
    ) -> Result<StoredMessage, RoomCommandError> {
        self.write_message(command, key, true).await
    }

    async fn write_message(
        &self,
        command: SendMessageCommand,
        key: Option<String>,
        require_membership: bool,
    ) -> Result<StoredMessage, RoomCommandError> {
        if key
            .as_ref()
            .is_some_and(|key| key.trim().is_empty() || key.len() > 128)
        {
            return Err(RoomCommandError::Validation(
                "clientMessageId must contain 1–128 bytes".to_string(),
            ));
        }

        if command.room_id.trim().is_empty() || command.sender.trim().is_empty() {
            return Err(RoomCommandError::missing_message_fields());
        }
        if key.is_none() {
            validate_message_text(&command.text)?;
        }

        let _order = self.message_order.lock().await;
        let message = StoredMessage {
            id: format!("msg_{}", Uuid::new_v4().simple()),
            sender: command.sender,
            text: command.text,
            reply_to: command.reply_to,
        };

        match self
            .repository
            .append_message(&command.room_id, message, key, require_membership)
            .await?
        {
            MessageWrite::Replayed(message) => Ok(message),
            MessageWrite::Committed(message) => {
                let now = time::OffsetDateTime::now_utc();
                let _ = self.events.send(RoomMessageEvent {
                    room_id: command.room_id,
                    message: message.clone(),
                    timestamp: now.unix_timestamp() * 1_000 + i64::from(now.millisecond()),
                });
                Ok(message)
            }
        }
    }

    pub async fn get_room(&self, id: &str) -> Result<RoomDetails, RoomCommandError> {
        self.repository.get_room_details(id, None).await
    }

    /// Read room history from the same snapshot that establishes room access.
    pub async fn get_room_for(
        &self,
        id: &str,
        member_id: &str,
    ) -> Result<RoomDetails, RoomCommandError> {
        self.repository.get_room_details(id, Some(member_id)).await
    }

    /// Select explicit source IDs in request order, or the last messages in room order.
    pub async fn agent_source_messages(
        &self,
        room_id: &str,
        member_id: &str,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<StoredMessage>, RoomCommandError> {
        if ids.len() > limit
            || ids
                .iter()
                .enumerate()
                .any(|(i, id)| id.is_empty() || id.contains('\0') || ids[..i].contains(id))
        {
            return Err(RoomCommandError::Validation(
                "invalid source message IDs".into(),
            ));
        }
        self.repository
            .source_messages(room_id, member_id, ids, limit)
            .await
    }

    pub async fn invite_member(
        &self,
        command: InviteMemberCommand,
    ) -> Result<InviteMemberResult, RoomCommandError> {
        if command.member_id.trim().is_empty() {
            return Err(RoomCommandError::Validation(
                "memberId is required".to_string(),
            ));
        }

        self.repository
            .invite_member(command.room_id, command.member_id)
            .await
    }

    pub async fn list_rooms(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<ListRoomsResult, RoomCommandError> {
        self.repository.list_rooms(None, limit, offset).await
    }

    pub async fn list_rooms_for(
        &self,
        member_id: &str,
        limit: usize,
        offset: usize,
    ) -> Result<ListRoomsResult, RoomCommandError> {
        self.repository
            .list_rooms(Some(member_id), limit, offset)
            .await
    }

    pub async fn delete_room(&self, id: &str) -> Result<(), RoomCommandError> {
        self.repository.delete_room(id).await
    }

    pub async fn export_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDataExport, RoomCommandError> {
        self.repository.export_member_data(member_id).await
    }

    pub async fn delete_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDeletionResult, RoomCommandError> {
        self.repository.delete_member_data(member_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::super::infrastructure::InMemoryRoomRepository;
    use super::*;

    fn application_without_encryption() -> RoomApplication {
        RoomApplication::new(Arc::new(InMemoryRoomRepository::without_encryption()))
    }

    #[tokio::test]
    async fn create_room_rejects_blank_name() {
        let application = application_without_encryption();

        let result = application
            .create_room(CreateRoomCommand {
                name: "  ".to_string(),
                creator_id: None,
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await;

        assert_eq!(
            result,
            Err(RoomCommandError::Validation(
                "room name cannot be empty".to_string()
            ))
        );
    }

    #[tokio::test]
    async fn send_message_requires_existing_room() {
        let application = application_without_encryption();

        let result = application
            .send_message(SendMessageCommand {
                room_id: "missing".to_string(),
                sender: "member-1".to_string(),
                text: "hello".to_string(),
                reply_to: None,
            })
            .await;

        assert_eq!(result, Err(RoomCommandError::RoomNotFound));
    }

    #[tokio::test]
    async fn create_room_and_send_message_roundtrip() {
        let application = application_without_encryption();
        let room = application
            .create_room(CreateRoomCommand {
                name: "Engineering".to_string(),
                creator_id: None,
                topic: Some("architecture".to_string()),
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .expect("room should be created");

        let message = application
            .send_message(SendMessageCommand {
                room_id: room.id.clone(),
                sender: "member-1".to_string(),
                text: "hello".to_string(),
                reply_to: None,
            })
            .await
            .expect("message should be stored");

        let details = application
            .get_room(&room.id)
            .await
            .expect("room should be readable");

        assert_eq!(details.room.name, "Engineering");
        assert_eq!(details.messages, vec![message]);
    }

    #[tokio::test]
    async fn delete_member_data_anonymizes_messages_and_removes_membership() {
        let application = application_without_encryption();
        let room = application
            .create_room(CreateRoomCommand {
                name: "Privacy".to_string(),
                creator_id: None,
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .expect("room should be created");

        application
            .invite_member(InviteMemberCommand {
                room_id: room.id.clone(),
                member_id: "member-1".to_string(),
            })
            .await
            .expect("member should be invited");
        application
            .send_message(SendMessageCommand {
                room_id: room.id.clone(),
                sender: "member-1".to_string(),
                text: "delete me".to_string(),
                reply_to: None,
            })
            .await
            .expect("message should be stored");

        let deletion = application
            .delete_member_data("member-1")
            .await
            .expect("member data should be deleted");
        let export = application.export_member_data("member-1").await.unwrap();
        let details = application
            .get_room(&room.id)
            .await
            .expect("room should still exist");

        assert_eq!(deletion.messages, 1);
        assert_eq!(deletion.rooms_created, 0);
        assert!(export.messages.is_empty());
        assert_eq!(details.messages[0].sender, "[deleted]");
        assert_eq!(
            details.messages[0].text,
            "[Content removed per GDPR request]"
        );
    }

    #[tokio::test]
    async fn delete_member_data_removes_rooms_created_by_member() {
        let application = application_without_encryption();
        let room = application
            .create_room(CreateRoomCommand {
                name: "Owned".to_string(),
                creator_id: Some("member-1".to_string()),
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .expect("room should be created");

        let deletion = application
            .delete_member_data("member-1")
            .await
            .expect("member data should be deleted");

        assert_eq!(deletion.rooms_created, 1);
        assert!(matches!(
            application.get_room(&room.id).await,
            Err(RoomCommandError::RoomNotFound)
        ));
    }
    async fn owned_room(application: &RoomApplication) -> Room {
        application
            .create_room(CreateRoomCommand {
                name: "synthetic-room".to_string(),
                creator_id: Some("alice".to_string()),
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .unwrap()
    }

    fn message_command(room_id: &str, text: &str) -> SendMessageCommand {
        SendMessageCommand {
            room_id: room_id.to_string(),
            sender: "alice".to_string(),
            text: text.to_string(),
            reply_to: None,
        }
    }

    #[tokio::test]
    async fn authorizes_members_and_reserves_administration_for_owner() {
        let application = application_without_encryption();
        let room = owned_room(&application).await;
        assert_eq!(
            application.authorize(&room.id, "bob", false).await,
            Err(RoomCommandError::Forbidden)
        );
        assert_eq!(
            application
                .list_rooms_for("bob", 10, 0)
                .await
                .unwrap()
                .total,
            0
        );
        application
            .invite_member(InviteMemberCommand {
                room_id: room.id.clone(),
                member_id: "bob".to_string(),
            })
            .await
            .unwrap();
        assert_eq!(application.authorize(&room.id, "bob", false).await, Ok(()));
        assert_eq!(
            application.authorize(&room.id, "bob", true).await,
            Err(RoomCommandError::Forbidden)
        );
        assert_eq!(
            application
                .list_rooms_for("bob", 10, 0)
                .await
                .unwrap()
                .total,
            1
        );
        application.delete_room(&room.id).await.unwrap();
        assert_eq!(
            application.authorize(&room.id, "bob", false).await,
            Err(RoomCommandError::RoomNotFound)
        );
    }

    #[tokio::test]
    async fn concurrent_retries_commit_once_and_publish_once() {
        let application = application_without_encryption();
        let room = owned_room(&application).await;
        let mut events = application.subscribe();
        let command = message_command(&room.id, "accepted-once");
        let (first, second) = tokio::join!(
            application.send_message_idempotent(command.clone(), Some("retry-1".to_string())),
            application.send_message_idempotent(command, Some("retry-1".to_string())),
        );
        assert_eq!(first.unwrap(), second.unwrap());
        assert_eq!(
            application.get_room(&room.id).await.unwrap().messages.len(),
            1
        );
        assert_eq!(events.try_recv().unwrap().message.text, "accepted-once");
        assert!(events.try_recv().is_err());
        assert_eq!(
            application
                .send_message_idempotent(
                    message_command(&room.id, " "),
                    Some("retry-1".to_string())
                )
                .await,
            Err(RoomCommandError::Conflict)
        );
    }

    #[tokio::test]
    async fn rejects_invalid_retry_keys() {
        let application = application_without_encryption();
        let room = owned_room(&application).await;
        for key in [" ".to_string(), "x".repeat(129)] {
            assert!(matches!(
                application
                    .send_message_idempotent(message_command(&room.id, "test"), Some(key))
                    .await,
                Err(RoomCommandError::Validation(_))
            ));
        }
    }

    #[tokio::test]
    async fn failed_writes_do_not_consume_keys_or_emit_events_and_replies_stay_in_room() {
        let application = application_without_encryption();
        let room = owned_room(&application).await;
        let other_room = owned_room(&application).await;
        let mut events = application.subscribe();
        assert_eq!(
            application
                .send_message_idempotent(
                    message_command("missing", "test"),
                    Some("retry".to_string())
                )
                .await,
            Err(RoomCommandError::RoomNotFound)
        );
        assert!(events.try_recv().is_err());
        let original = application
            .send_message_idempotent(
                message_command(&room.id, "source"),
                Some("retry".to_string()),
            )
            .await
            .unwrap();
        let mut reply = message_command(&other_room.id, "reply");
        reply.reply_to = Some(original.id.clone());
        assert!(matches!(
            application.send_message(reply.clone()).await,
            Err(RoomCommandError::Validation(_))
        ));
        reply.room_id = room.id;
        assert_eq!(
            application.send_message(reply).await.unwrap().reply_to,
            Some(original.id)
        );
    }
}
