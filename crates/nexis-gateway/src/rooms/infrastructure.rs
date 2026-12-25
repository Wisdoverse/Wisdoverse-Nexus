//! Infrastructure adapters for room and message storage.

use std::collections::{hash_map::RandomState, HashMap, HashSet};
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
    room_messages: Arc<RwLock<HashMap<String, RoomHistory>>>,
    room_members: Arc<RwLock<HashMap<String, HashSet<String>>>>,
    retries: Arc<Mutex<RetryLedger>>,
    write_gate: Arc<Semaphore>,
    encryption: Option<DataEncryption>,
}

#[derive(Default)]
struct RoomHistory {
    messages: Vec<StoredMessage>,
    first_position_by_id: HashMap<String, usize>,
}

impl RoomHistory {
    fn push(&mut self, message: StoredMessage) {
        // Direct repository callers can reuse IDs. Source reads return the first match.
        self.first_position_by_id
            .entry(message.id.clone())
            .or_insert(self.messages.len());
        self.messages.push(message);
    }

    fn get(&self, id: &str) -> Option<&StoredMessage> {
        self.first_position_by_id
            .get(id)
            .map(|&position| &self.messages[position])
    }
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
            .is_some_and(|members| members.contains(member_id)))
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
        let history = room_messages.entry(room_id.to_string()).or_default();
        if message
            .reply_to
            .as_ref()
            .is_some_and(|reply_to| !history.first_position_by_id.contains_key(reply_to))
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
        history.push(stored);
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
            .map(|history| history.messages.clone())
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
        let history = stored.get(room_id);
        let ordered: &[StoredMessage] = history.map_or(&[], |history| history.messages.as_slice());
        let messages = select_messages(ordered, ids, limit, |id| {
            history.and_then(|history| history.get(id))
        })?;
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
        members
            .entry(room_id.clone())
            .or_default()
            .insert(member_id.clone());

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
                        .is_some_and(|members| members.contains(member_id))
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
                member_count: members.get(&room.id).map(HashSet::len),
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
                .flat_map(|(room_id, history)| {
                    history
                        .messages
                        .iter()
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
            for history in messages.values_mut() {
                for message in &mut history.messages {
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
                members.remove(member_id);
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
    use crate::rooms::{CreateRoomCommand, InviteMemberCommand, SendMessageCommand};
    use proptest::prelude::*;

    const ROOM_IDS: [&str; 3] = ["room-a", "room-b", "room-c"];
    const MEMBER_IDS: [&str; 4] = ["member-a", "member-b", "member-c", "member-d"];

    #[derive(Debug)]
    enum MembershipOperation {
        Create(usize, Option<usize>),
        Invite(usize, usize),
        Erase(usize),
        Delete(usize),
    }

    fn membership_operation() -> impl Strategy<Value = MembershipOperation> {
        use MembershipOperation::*;
        prop_oneof![
            1 => (0..ROOM_IDS.len(), prop::option::of(0..MEMBER_IDS.len()))
                .prop_map(|(room, owner)| Create(room, owner)),
            3 => (0..ROOM_IDS.len(), 0..MEMBER_IDS.len())
                .prop_map(|(room, member)| Invite(room, member)),
            1 => (0..MEMBER_IDS.len()).prop_map(Erase),
            1 => (0..ROOM_IDS.len()).prop_map(Delete),
        ]
    }

    #[derive(Default)]
    struct MembershipModel {
        creator: Option<&'static str>,
        invited: Option<Vec<&'static str>>,
    }

    async fn assert_memberships(
        application: &RoomApplication,
        model: &HashMap<&str, MembershipModel>,
    ) {
        for member in std::iter::once(None).chain(MEMBER_IDS.map(Some)) {
            let mut visible = HashMap::new();
            for room in ROOM_IDS {
                let expected = model.get(room).ok_or(RoomCommandError::RoomNotFound);
                let owner = expected.as_ref().is_ok_and(|state| state.creator == member);
                let allowed = expected.and_then(|state| {
                    if member.is_none_or(|member| {
                        owner
                            || state
                                .invited
                                .as_ref()
                                .is_some_and(|ids| ids.contains(&member))
                    }) {
                        visible.insert(room, state.invited.as_ref().map(Vec::len));
                        Ok(())
                    } else {
                        Err(RoomCommandError::Forbidden)
                    }
                });
                if let Some(member) = member {
                    assert_eq!(application.authorize(room, member, false).await, allowed);
                    let owner_only = if model.contains_key(room) && !owner {
                        Err(RoomCommandError::Forbidden)
                    } else {
                        allowed.clone()
                    };
                    assert_eq!(application.authorize(room, member, true).await, owner_only);
                    assert_eq!(
                        application.get_room_for(room, member).await.map(|_| ()),
                        allowed
                    );
                } else {
                    assert_eq!(application.get_room(room).await.map(|_| ()), allowed);
                }
            }
            let actual = match member {
                Some(member) => application.list_rooms_for(member, ROOM_IDS.len(), 0).await,
                None => application.list_rooms(ROOM_IDS.len(), 0).await,
            }
            .unwrap();
            assert_eq!(actual.total, visible.len());
            assert_eq!(actual.rooms.len(), visible.len());
            assert_eq!(
                actual
                    .rooms
                    .iter()
                    .map(|room| (room.id.as_str(), room.member_count))
                    .collect::<HashMap<_, _>>(),
                visible
            );
        }
    }

    proptest! {
        #[test]
        fn invitations_erasure_and_room_lifecycle_match_scan_model(
            operations in prop::collection::vec(membership_operation(), 0..96)
        ) {
            use MembershipOperation::*;
            let required = [
                Create(0, Some(0)), Create(1, Some(1)), Invite(0, 2), Invite(0, 2),
                Invite(1, 2), Erase(2), Erase(2), Invite(0, 0), Invite(1, 0),
                Erase(0), Create(0, Some(2)), Invite(1, 2), Delete(1), Delete(1),
                Create(1, None), Invite(2, 0),
            ];
            tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
                let repository = InMemoryRoomRepository::without_encryption();
                let application = RoomApplication::new(Arc::new(repository.clone()));
                let mut model = HashMap::<_, MembershipModel>::new();
                for operation in required.into_iter().chain(operations) {
                    match operation {
                        Create(room, owner) => {
                            let id = ROOM_IDS[room];
                            let creator = owner.map(|owner| MEMBER_IDS[owner]);
                            repository.create_room(Room {
                                id: id.into(), name: id.into(), creator_id: creator.map(str::to_owned),
                                topic: None,
                                #[cfg(feature = "multi-tenant")]
                                tenant_id: None,
                            }).await.unwrap();
                            model.entry(id).or_default().creator = creator;
                        }
                        Invite(room, member) => {
                            let (room, member) = (ROOM_IDS[room], MEMBER_IDS[member]);
                            let actual = application.invite_member(InviteMemberCommand {
                                room_id: room.into(), member_id: member.into(),
                            }).await.map(|result| (result.room_id, result.member_id));
                            let expected = model.get_mut(room).map(|state| {
                                let ids = state.invited.get_or_insert_default();
                                if !ids.contains(&member) {
                                    ids.push(member);
                                }
                                (room.to_owned(), member.to_owned())
                            }).ok_or(RoomCommandError::RoomNotFound);
                            assert_eq!(actual, expected);
                        }
                        Erase(member) => {
                            let member = MEMBER_IDS[member];
                            let mut removed: Vec<_> = model.iter()
                                .filter(|(_, room)| room.creator == Some(member))
                                .map(|(id, _)| id.to_string()).collect();
                            removed.sort_unstable();
                            model.retain(|_, room| room.creator != Some(member));
                            for room in model.values_mut() {
                                if let Some(ids) = &mut room.invited {
                                    ids.retain(|id| *id != member);
                                }
                            }
                            let result = application.delete_member_data(member).await.unwrap();
                            assert_eq!(result.messages, 0);
                            assert_eq!(result.rooms_created, removed.len() as i64);
                            let AgentRunDeletion::Pending { mut removed_rooms } = result.agent_runs else {
                                panic!("expected pending room cleanup");
                            };
                            removed_rooms.sort_unstable();
                            assert_eq!(removed_rooms, removed);
                        }
                        Delete(room) => {
                            let id = ROOM_IDS[room];
                            let expected = model.remove(id).map(|_| ()).ok_or(RoomCommandError::RoomNotFound);
                            assert_eq!(application.delete_room(id).await, expected);
                        }
                    }
                    assert_memberships(&application, &model).await;
                }
            });
        }
    }

    async fn create_room_for_history_test(repository: &InMemoryRoomRepository, id: String) {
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
        repository.invite_member(id, "reader".into()).await.unwrap();
    }

    async fn assert_history_matches_scan(
        repository: &InMemoryRoomRepository,
        room_id: &str,
        history: &[StoredMessage],
        limit: usize,
    ) {
        let member = "reader";
        assert_eq!(
            repository
                .get_room_details(room_id, Some(member))
                .await
                .unwrap()
                .messages,
            history
        );

        let mut latest = history
            .iter()
            .rev()
            .take(limit)
            .cloned()
            .collect::<Vec<_>>();
        latest.reverse();
        assert_eq!(
            repository
                .source_messages(room_id, member, &[], limit)
                .await,
            Ok(latest)
        );

        // Use existing IDs to exercise ordered matches even after a short write sequence.
        let mut ids = history
            .iter()
            .rev()
            .take(3)
            .map(|row| row.id.clone())
            .collect::<Vec<_>>();
        if let Some(first) = history.first() {
            ids.push(first.id.clone());
            ids.push(first.id.clone());
        }
        for missing in [false, true] {
            if missing {
                ids.push("absent".into());
            } else if ids.is_empty() {
                continue;
            }
            let expected = ids
                .iter()
                .map(|id| {
                    history
                        .iter()
                        .find(|row| &row.id == id)
                        .cloned()
                        .ok_or_else(|| {
                            RoomCommandError::Validation(
                                "source message is unavailable in this room".into(),
                            )
                        })
                })
                .collect();
            assert_eq!(
                repository
                    .source_messages(room_id, member, &ids, limit)
                    .await,
                expected
            );
        }
    }

    proptest! {
        #[test]
        fn retries_and_room_history_match_scan_model(
            operations in prop::collection::vec(
                (
                    0..10u8,
                    0..3u8,
                    0..2u8,
                    0..4u8,
                    any::<bool>(),
                    prop::sample::select(vec![0, 1, 1000, 3_599_999, 3_600_000, 3_600_001]),
                    0..5u8,
                    prop::option::of(0..5u8),
                    0..12usize,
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
                        create_room_for_history_test(&repository, format!("room-{room}")).await;
                    }
                    let mut accepted = HashMap::<_, (StoredMessage, u64)>::new();
                    let mut histories: [Vec<StoredMessage>; 3] = Default::default();
                    let start = Instant::now();
                    let mut now = 0;
                    for (step, (operation, room, sender, key, different_text, elapsed, id, reply_to, limit))
                        in operations.into_iter().enumerate()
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
                                histories[usize::from(room)].clear();
                                assert_eq!(
                                    repository.source_messages(&room_id, "reader", &[], limit).await,
                                    Err(RoomCommandError::RoomNotFound)
                                );
                                create_room_for_history_test(&repository, room_id.clone()).await;
                            }
                            2 => {
                                repository.delete_member_data(&sender).await.unwrap();
                                accepted.retain(|(member, room, _), _| {
                                    member != &sender && (sender != "sender-0" || room != "room-0")
                                });
                                for message in histories.iter_mut().flatten() {
                                    if message.sender == sender {
                                        message.text = "[Content removed per GDPR request]".into();
                                        message.sender = "[deleted]".into();
                                    }
                                }
                                if sender == "sender-0" {
                                    histories[0].clear();
                                    assert_eq!(
                                        repository.source_messages("room-0", "reader", &[], limit).await,
                                        Err(RoomCommandError::RoomNotFound)
                                    );
                                    create_room_for_history_test(&repository, "room-0".into()).await;
                                }
                            }
                            _ => {
                                let identity = (sender.clone(), room_id.clone(), key.clone());
                                let message = StoredMessage {
                                    id: format!("message-{id}"),
                                    sender,
                                    text: if different_text { "different" } else { "original" }
                                        .to_string(),
                                    reply_to: reply_to.map(|id| format!("message-{id}")),
                                };
                                let history = &mut histories[usize::from(room)];
                                accepted.retain(|_, (_, at)| now - *at < 3_600_000);
                                let expected = match accepted.get(&identity) {
                                    Some((prior, _)) if prior.text == message.text && prior.reply_to == message.reply_to => {
                                        Ok((false, prior.clone()))
                                    }
                                    Some(_) => Err(RoomCommandError::Conflict),
                                    None if message.reply_to.as_ref().is_some_and(|id| {
                                        history.iter().all(|previous| &previous.id != id)
                                    }) => Err(RoomCommandError::Validation(
                                        "replyTo must reference a message in this room".into(),
                                    )),
                                    None => {
                                        accepted.insert(identity, (message.clone(), now));
                                        history.push(message.clone());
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
                        for (room, history) in histories.iter().enumerate() {
                            assert_history_matches_scan(&repository, &format!("room-{room}"), history, limit).await;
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

    #[tokio::test]
    async fn source_reads_preserve_validation_and_access_order() {
        let key: [u8; 32] = rand::random();
        let repository = Arc::new(InMemoryRoomRepository::with_encryption(Some(
            DataEncryption::new(&key),
        )));
        let room_id = "room-0";
        create_room_for_history_test(&repository, room_id.into()).await;
        let application = RoomApplication::new(repository.clone());
        let missing = ["absent".into()];
        assert_eq!(
            application
                .agent_source_messages("missing", "outsider", &[String::new()], 1)
                .await,
            Err(RoomCommandError::Validation(
                "invalid source message IDs".into()
            ))
        );
        assert_eq!(
            application
                .agent_source_messages("missing", "outsider", &missing, 1)
                .await,
            Err(RoomCommandError::RoomNotFound)
        );
        assert_eq!(
            application
                .agent_source_messages(room_id, "outsider", &missing, 1)
                .await,
            Err(RoomCommandError::Forbidden)
        );

        let message = application
            .send_authorized_message(
                SendMessageCommand {
                    room_id: room_id.into(),
                    sender: "sender-0".into(),
                    text: "source text".into(),
                    reply_to: None,
                },
                None,
            )
            .await
            .unwrap();
        let stored = repository.export_member_data("sender-0").await.unwrap();
        assert_ne!(stored.messages[0].message.text, message.text);
        let ids = [message.id.clone()];
        assert_eq!(
            application
                .agent_source_messages(room_id, "reader", &ids, 1)
                .await,
            Ok(vec![message])
        );
        repository.delete_member_data("reader").await.unwrap();
        assert_eq!(
            application
                .agent_source_messages(room_id, "reader", &ids, 1)
                .await,
            Err(RoomCommandError::Forbidden)
        );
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
