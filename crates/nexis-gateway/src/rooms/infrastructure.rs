//! Infrastructure adapters for room and message storage.

use std::collections::{hash_map::RandomState, HashMap};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use hashlink::LinkedHashMap;
use tokio::sync::{Mutex, RwLock, Semaphore};
use tokio::time::Instant;

use crate::crypto::DataEncryption;

use super::application::{
    select_messages, validate_message_text, AgentRunDeletion, InviteMemberResult, ListRoomsResult,
    MemberDataExport, MemberDeletionResult, MemberMessageRecord, MemberRoomRecord, MessageWrite,
    RoomApplication, RoomCommandError, RoomDetails, RoomRepository, RoomSummary,
};
use super::domain::{Room, StoredMessage};

#[derive(Clone)]
pub struct InMemoryRoomRepository {
    rooms: Arc<RwLock<HashMap<String, Room>>>,
    room_messages: Arc<RwLock<HashMap<String, Vec<StoredMessage>>>>,
    room_members: Arc<RwLock<HashMap<String, Vec<String>>>>,
    retries: Arc<Mutex<RetryLedger>>,
    write_gate: Arc<Semaphore>,
    encryption: Option<DataEncryption>,
}

const RETRY_TTL: Duration = Duration::from_secs(3600);

type RetryLedger = LinkedHashMap<(String, String, String), AcceptedMessage, RandomState>;

struct AcceptedMessage {
    message: StoredMessage,
    accepted_at: Instant,
}

impl Default for InMemoryRoomRepository {
    fn default() -> Self {
        Self::with_encryption(DataEncryption::from_env())
    }
}

impl InMemoryRoomRepository {
    fn with_encryption(encryption: Option<DataEncryption>) -> Self {
        Self {
            rooms: Arc::new(RwLock::new(HashMap::new())),
            room_messages: Arc::new(RwLock::new(HashMap::new())),
            room_members: Arc::new(RwLock::new(HashMap::new())),
            retries: Arc::new(Mutex::new(RetryLedger::default())),
            write_gate: Arc::new(Semaphore::new(2_048)),
            encryption,
        }
    }

    async fn readable_room(
        &self,
        id: &str,
        member: Option<&str>,
    ) -> Result<Room, RoomCommandError> {
        let room = self.get_room(id).await?;
        if let Some(member) = member {
            if room.creator_id.as_deref() != Some(member) && !self.is_member(id, member).await? {
                return Err(RoomCommandError::Forbidden);
            }
        }
        Ok(room)
    }

    fn decode_messages(&self, mut messages: Vec<StoredMessage>) -> Vec<StoredMessage> {
        if let Some(encryption) = &self.encryption {
            for msg in &mut messages {
                match encryption.decrypt_string(&msg.text) {
                    Ok(text) => msg.text = text,
                    Err(error) => tracing::warn!("failed to decrypt message {}: {}", msg.id, error),
                }
            }
        }
        messages
    }

    #[cfg(test)]
    pub fn without_encryption() -> Self {
        Self::with_encryption(None)
    }

    async fn acquire_write(&self) -> Result<tokio::sync::OwnedSemaphorePermit, RoomCommandError> {
        self.write_gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| RoomCommandError::ServiceUnavailable)
    }
}

impl Default for RoomApplication {
    fn default() -> Self {
        Self::new(Arc::new(InMemoryRoomRepository::default()))
    }
}

#[async_trait]
impl RoomRepository for InMemoryRoomRepository {
    async fn is_member(&self, room_id: &str, member_id: &str) -> Result<bool, RoomCommandError> {
        Ok(self
            .room_members
            .read()
            .await
            .get(room_id)
            .is_some_and(|members| members.iter().any(|member| member == member_id)))
    }
    async fn active_room_count(&self) -> usize {
        self.rooms.read().await.len()
    }

    async fn create_room(&self, room: Room) -> Result<Room, RoomCommandError> {
        let _permit = self.acquire_write().await?;
        self.rooms
            .write()
            .await
            .insert(room.id.clone(), room.clone());
        Ok(room)
    }

    async fn append_message(
        &self,
        room_id: &str,
        message: StoredMessage,
        retry_key: Option<String>,
        require_membership: bool,
    ) -> Result<MessageWrite, RoomCommandError> {
        let _permit = self.acquire_write().await?;
        let mut retries = self.retries.lock().await;
        if require_membership {
            let room = self.get_room(room_id).await?;
            if room.creator_id.as_deref() != Some(message.sender.as_str())
                && !self.is_member(room_id, &message.sender).await?
            {
                return Err(RoomCommandError::Forbidden);
            }
        }
        let identity = retry_key.map(|key| (message.sender.clone(), room_id.to_string(), key));
        if let Some(identity) = &identity {
            let now = Instant::now();
            // The fixed TTL and insertion order put every expired acceptance at the front.
            while retries
                .front()
                .is_some_and(|(_, accepted)| now - accepted.accepted_at >= RETRY_TTL)
            {
                retries.pop_front();
            }
            if let Some(previous) = retries.get(identity) {
                return MessageWrite::replay(previous.message.clone(), &message);
            }
            if retries.len() >= 10_000 {
                return Err(RoomCommandError::ServiceUnavailable);
            }
            validate_message_text(&message.text)?;
        }
        if !self.rooms.read().await.contains_key(room_id) {
            return Err(RoomCommandError::RoomNotFound);
        }

        let mut room_messages = self.room_messages.write().await;
        let messages = room_messages.entry(room_id.to_string()).or_default();
        if message
            .reply_to
            .as_ref()
            .is_some_and(|reply_to| !messages.iter().any(|previous| &previous.id == reply_to))
        {
            return Err(RoomCommandError::invalid_reply());
        }
        let mut stored = message.clone();
        if let Some(ref enc) = self.encryption {
            stored.text = enc.encrypt_string(&stored.text).unwrap_or_else(|error| {
                tracing::error!("encryption failed: {}\n", error);
                stored.text.clone()
            });
        }
        messages.push(stored);
        if let Some(identity) = identity {
            retries.insert(
                identity,
                AcceptedMessage {
                    message: message.clone(),
                    accepted_at: Instant::now(),
                },
            );
        }
        Ok(MessageWrite::Committed(message))
    }

    async fn get_room(&self, id: &str) -> Result<Room, RoomCommandError> {
        self.rooms
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or(RoomCommandError::RoomNotFound)
    }

    async fn get_room_details(
        &self,
        id: &str,
        member_id: Option<&str>,
    ) -> Result<RoomDetails, RoomCommandError> {
        let snapshot = self.retries.lock().await;
        let room = self.readable_room(id, member_id).await?;
        let raw_messages = self
            .room_messages
            .read()
            .await
            .get(id)
            .cloned()
            .unwrap_or_default();
        drop(snapshot);

        Ok(RoomDetails {
            room,
            messages: self.decode_messages(raw_messages),
        })
    }

    async fn source_messages(
        &self,
        room_id: &str,
        member_id: &str,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<StoredMessage>, RoomCommandError> {
        let snapshot = self.retries.lock().await;
        self.readable_room(room_id, Some(member_id)).await?;
        let stored = self.room_messages.read().await;
        let messages = select_messages(stored.get(room_id).map_or(&[], Vec::as_slice), ids, limit)?;
        drop(stored);
        drop(snapshot);
        Ok(self.decode_messages(messages))
    }

    async fn invite_member(
        &self,
        room_id: String,
        member_id: String,
    ) -> Result<InviteMemberResult, RoomCommandError> {
        if !self.rooms.read().await.contains_key(&room_id) {
            return Err(RoomCommandError::RoomNotFound);
        }

        let _permit = self.acquire_write().await?;
        let mut members = self.room_members.write().await;
        let room_members = members.entry(room_id.clone()).or_default();
        if !room_members.contains(&member_id) {
            room_members.push(member_id.clone());
        }

        Ok(InviteMemberResult { room_id, member_id })
    }

    async fn list_rooms(
        &self,
        member_id: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<ListRoomsResult, RoomCommandError> {
        let rooms = self.rooms.read().await;
        let members = self.room_members.read().await;

        let visible_rooms = rooms.values().filter(|room| {
            member_id.is_none_or(|member_id| {
                room.creator_id.as_deref() == Some(member_id)
                    || members
                        .get(&room.id)
                        .is_some_and(|members| members.iter().any(|member| member == member_id))
            })
        });
        let total = visible_rooms.clone().count();
        let items = visible_rooms
            .skip(offset)
            .take(limit)
            .map(|room| RoomSummary {
                id: room.id.clone(),
                name: room.name.clone(),
                topic: room.topic.clone(),
                member_count: members.get(&room.id).map(Vec::len),
            })
            .collect();

        Ok(ListRoomsResult {
            rooms: items,
            total,
        })
    }

    async fn delete_room(&self, id: &str) -> Result<(), RoomCommandError> {
        let _permit = self.acquire_write().await?;
        let mut retries = self.retries.lock().await;

        if self.rooms.write().await.remove(id).is_none() {
            return Err(RoomCommandError::RoomNotFound);
        }

        self.room_messages.write().await.remove(id);
        self.room_members.write().await.remove(id);
        retries.retain(|(_, room, _), _| room != id);

        Ok(())
    }

    async fn export_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDataExport, RoomCommandError> {
        let messages = {
            let room_messages = self.room_messages.read().await;
            room_messages
                .iter()
                .flat_map(|(room_id, list)| {
                    list.iter()
                        .filter(|message| message.sender == member_id)
                        .map(|message| MemberMessageRecord {
                            room_id: room_id.clone(),
                            message: message.clone(),
                        })
                })
                .collect()
        };

        let rooms = {
            let rooms = self.rooms.read().await;
            rooms
                .values()
                .filter(|room| room.creator_id.as_deref() == Some(member_id))
                .map(|room| MemberRoomRecord {
                    id: room.id.clone(),
                    name: room.name.clone(),
                    topic: room.topic.clone(),
                })
                .collect()
        };

        Ok(MemberDataExport { messages, rooms })
    }

    async fn delete_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDeletionResult, RoomCommandError> {
        let _permit = self.acquire_write().await?;

        let mut retries = self.retries.lock().await;
        let mut message_count = 0i64;
        {
            let mut messages = self.room_messages.write().await;
            for list in messages.values_mut() {
                for message in list.iter_mut() {
                    if message.sender == member_id {
                        message.text = "[Content removed per GDPR request]".to_string();
                        message.sender = "[deleted]".to_string();
                        message_count += 1;
                    }
                }
            }
        }

        {
            let mut room_members = self.room_members.write().await;
            for members in room_members.values_mut() {
                if let Some(position) = members.iter().position(|member| member == member_id) {
                    members.remove(position);
                }
            }
        }

        let room_ids = {
            let rooms = self.rooms.read().await;
            rooms
                .iter()
                .filter(|(_, room)| room.creator_id.as_deref() == Some(member_id))
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        };
        let rooms_created = room_ids.len() as i64;

        {
            let mut rooms = self.rooms.write().await;
            for id in &room_ids {
                rooms.remove(id);
            }
        }

        {
            let mut messages = self.room_messages.write().await;
            let mut members = self.room_members.write().await;
            for id in &room_ids {
                messages.remove(id);
                members.remove(id);
            }
        }

        retries.retain(|(sender, room, _), _| sender != member_id && !room_ids.contains(room));
        Ok(MemberDeletionResult {
            messages: message_count,
            rooms_created,
            agent_runs: AgentRunDeletion::Pending {
                removed_rooms: room_ids,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::{CreateRoomCommand, SendMessageCommand};
    use proptest::prelude::*;

    async fn create_test_room(repository: &InMemoryRoomRepository, id: String) {
        repository
            .create_room(Room {
                id: id.clone(),
                name: id.clone(),
                creator_id: (id == "room-0").then(|| "sender-0".to_string()),
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .unwrap();
    }

    proptest! {
        #[test]
        fn retries_match_scan_model(
            operations in prop::collection::vec(
                (
                    0..10u8,
                    0..3u8,
                    0..2u8,
                    0..4u8,
                    any::<bool>(),
                    prop::sample::select(vec![0, 1, 1000, 3_599_999, 3_600_000, 3_600_001]),
                ),
                1..512,
            )
        ) {
            tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .start_paused(true)
                .build()
                .unwrap()
                .block_on(async {
                    let repository = InMemoryRoomRepository::without_encryption();
                    for room in 0..3 {
                        create_test_room(&repository, format!("room-{room}")).await;
                    }
                    let mut accepted = HashMap::<_, (StoredMessage, u64)>::new();
                    let start = Instant::now();
                    let mut now = 0;
                    for (step, (operation, room, sender, key, different_text, elapsed)) in
                        operations.into_iter().enumerate()
                    {
                        let room_id = format!("room-{room}");
                        let sender = format!("sender-{sender}");
                        let key = format!("key-{key}");
                        match operation {
                            0 => {
                                now += elapsed;
                                tokio::time::advance(Duration::from_millis(elapsed)).await;
                            }
                            1 => {
                                repository.delete_room(&room_id).await.unwrap();
                                accepted.retain(|(_, room, _), _| room != &room_id);
                                create_test_room(&repository, room_id).await;
                            }
                            2 => {
                                repository.delete_member_data(&sender).await.unwrap();
                                accepted.retain(|(member, room, _), _| {
                                    member != &sender && (sender != "sender-0" || room != "room-0")
                                });
                                if sender == "sender-0" {
                                    create_test_room(&repository, "room-0".to_string()).await;
                                }
                            }
                            _ => {
                                let identity = (sender.clone(), room_id.clone(), key.clone());
                                let message = StoredMessage {
                                    id: format!("message-{step}"),
                                    sender,
                                    text: if different_text { "different" } else { "original" }
                                        .to_string(),
                                    reply_to: None,
                                };
                                accepted.retain(|_, (_, at)| now - *at < 3_600_000);
                                let expected = match accepted.get(&identity) {
                                    Some((prior, _)) if prior.text == message.text => {
                                        Ok((false, prior.clone()))
                                    }
                                    Some(_) => Err(RoomCommandError::Conflict),
                                    None => {
                                        accepted.insert(identity, (message.clone(), now));
                                        Ok((true, message.clone()))
                                    }
                                };
                                let actual = repository
                                    .append_message(&room_id, message, Some(key), false)
                                    .await
                                    .map(|write| match write {
                                        MessageWrite::Committed(message) => (true, message),
                                        MessageWrite::Replayed(message) => (false, message),
                                    });
                                assert_eq!(actual, expected, "operation {step}");
                            }
                        }
                        let ledger = repository.retries.lock().await;
                        assert_eq!(ledger.len(), accepted.len(), "operation {step}");
                        let mut previous = start;
                        for (key, entry) in ledger.iter() {
                            let (message, elapsed) = &accepted[key];
                            assert_eq!(&entry.message, message, "operation {step}");
                            assert_eq!(entry.accepted_at, start + Duration::from_millis(*elapsed));
                            assert!(entry.accepted_at >= previous, "operation {step}");
                            previous = entry.accepted_at;
                        }
                    }
                });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn retries_recover_expired_capacity() {
        let repository = InMemoryRoomRepository::without_encryption();
        let application = RoomApplication::new(Arc::new(repository.clone()));
        let room = application
            .create_room(CreateRoomCommand {
                name: "synthetic-room".to_string(),
                creator_id: Some("member".to_string()),
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .unwrap();
        let command = SendMessageCommand {
            room_id: room.id.clone(),
            sender: "member".to_string(),
            text: "message".to_string(),
            reply_to: None,
        };
        let message = application.send_message(command.clone()).await.unwrap();
        {
            let mut ledger = repository.retries.lock().await;
            for index in 0..10_000 {
                ledger.insert(
                    ("member".to_string(), room.id.clone(), index.to_string()),
                    AcceptedMessage {
                        message: message.clone(),
                        accepted_at: Instant::now(),
                    },
                );
            }
        }
        assert_eq!(
            application
                .send_message_idempotent(command.clone(), Some("new-key".to_string()))
                .await,
            Err(RoomCommandError::ServiceUnavailable),
        );
        tokio::time::advance(RETRY_TTL - Duration::from_nanos(1)).await;
        assert_eq!(
            application
                .send_message_idempotent(command.clone(), Some("0".to_string()))
                .await,
            Ok(message.clone()),
        );
        assert_eq!(
            application
                .send_message_idempotent(command.clone(), Some("new-key".to_string()))
                .await,
            Err(RoomCommandError::ServiceUnavailable),
        );
        tokio::time::advance(Duration::from_nanos(1)).await;
        let recommitted = application
            .send_message_idempotent(command, Some("0".to_string()))
            .await
            .unwrap();
        assert_ne!(recommitted.id, message.id);
        assert_eq!(repository.retries.lock().await.len(), 1);
    }
}
