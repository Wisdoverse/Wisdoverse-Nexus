//! PostgreSQL adapter for the single-tenant room store.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use sqlx::{postgres::PgRow, PgConnection, PgExecutor, Postgres, Row, Transaction};
use tokio::{sync::Mutex, time::timeout};

use crate::db::DatabasePool;

use super::application::{
    validate_message_text, AgentRunDeletion, InviteMemberResult, ListRoomsResult, MemberDataExport,
    MemberDeletionResult, MemberMessageRecord, MemberRoomRecord, MessageWrite, RoomCommandError,
    RoomDetails, RoomRepository, RoomSummary,
};
use super::domain::{Room, StoredMessage};

const RETRY_CAPACITY: i64 = 10_000;
const COUNT_ROOMS: &str = "SELECT COUNT(*) FROM rooms";

#[derive(Clone)]
pub struct SqlxRoomRepository {
    pool: DatabasePool,
    room_count_lock: Arc<Mutex<()>>,
}

impl SqlxRoomRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            room_count_lock: Arc::new(Mutex::new(())),
        }
    }

    async fn snapshot(&self) -> Result<Transaction<'_, Postgres>, RoomCommandError> {
        let mut transaction = self.pool.begin().await.map_err(database_error)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        Ok(transaction)
    }
}

async fn sample_room_count(pool: &DatabasePool) -> Option<usize> {
    let mut transaction = timeout(Duration::from_secs(1), async {
        let mut transaction = pool.begin().await?;
        sqlx::query_scalar::<_, String>(
            "SELECT set_config('statement_timeout', LEAST(NULLIF(setting::int, 0), 1000)::text, true) \
             FROM pg_catalog.pg_settings WHERE name = 'statement_timeout'",
        )
        .fetch_one(&mut *transaction)
        .await?;
        Ok::<_, sqlx::Error>(transaction)
    })
    .await
    .ok()?
    .ok()?;

    let count = sqlx::query_scalar::<_, i64>(COUNT_ROOMS)
        .fetch_one(&mut *transaction)
        .await;
    transaction.rollback().await.ok()?;
    usize::try_from(count.ok()?).ok()
}

fn database_error(error: sqlx::Error) -> RoomCommandError {
    // PostgreSQL error details can contain request data.
    tracing::warn!(
        kind = error
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        "room database operation failed"
    );
    RoomCommandError::ServiceUnavailable
}

fn parse_message(row: &PgRow) -> Result<StoredMessage, RoomCommandError> {
    let payload: Vec<u8> = row.try_get("payload").map_err(database_error)?;
    let text = String::from_utf8(payload).map_err(|_| RoomCommandError::ServiceUnavailable)?;
    Ok(StoredMessage {
        id: row.try_get("id").map_err(database_error)?,
        sender: row.try_get("sender_id").map_err(database_error)?,
        text,
        reply_to: row.try_get("reply_to").map_err(database_error)?,
    })
}

fn validate_member_id(member_id: &str) -> Result<(), RoomCommandError> {
    if member_id.len() > 1024 || member_id.contains('\0') {
        return Err(RoomCommandError::Validation(
            "member ID is invalid for room storage".to_string(),
        ));
    }
    Ok(())
}

async fn is_room_member<'c>(
    connection: impl PgExecutor<'c>,
    room_id: &str,
    member_id: &str,
) -> Result<bool, RoomCommandError> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM room_members WHERE room_id = $1 AND member_id = $2)",
    )
    .bind(room_id)
    .bind(member_id)
    .fetch_one(connection)
    .await
    .map_err(database_error)
}

async fn load_room<'c>(
    connection: impl PgExecutor<'c>,
    id: &str,
) -> Result<Room, RoomCommandError> {
    let (id, name, creator_id, topic) =
        sqlx::query_as("SELECT id, name, creator_id, topic FROM rooms WHERE id = $1")
            .bind(id)
            .fetch_optional(connection)
            .await
            .map_err(database_error)?
            .ok_or(RoomCommandError::RoomNotFound)?;
    Ok(Room {
        id,
        name,
        creator_id,
        topic,
        #[cfg(feature = "multi-tenant")]
        tenant_id: None,
    })
}

async fn lock_room(
    connection: &mut PgConnection,
    id: &str,
) -> Result<Option<String>, RoomCommandError> {
    sqlx::query_scalar("SELECT creator_id FROM rooms WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(connection)
        .await
        .map_err(database_error)?
        .ok_or(RoomCommandError::RoomNotFound)
}

async fn readable_room(
    connection: &mut PgConnection,
    id: &str,
    member: Option<&str>,
) -> Result<Room, RoomCommandError> {
    let room = load_room(&mut *connection, id).await?;
    if let Some(member) = member {
        validate_member_id(member)?;
        if room.creator_id.as_deref() != Some(member)
            && !is_room_member(connection, id, member).await?
        {
            return Err(RoomCommandError::Forbidden);
        }
    }
    Ok(room)
}

async fn lock_room_writes(connection: &mut PgConnection) -> Result<(), RoomCommandError> {
    // Order message acceptance, retry capacity checks and member data deletion.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    sqlx::query("SELECT nexis_lock_room_writes()")
        .execute(connection)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn previous_message(
    connection: &mut PgConnection,
    room_id: &str,
    sender_id: &str,
    key: &str,
) -> Result<Option<StoredMessage>, RoomCommandError> {
    sqlx::query("DELETE FROM room_message_retries WHERE accepted_at <= statement_timestamp() - INTERVAL '1 hour'")
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;

    let previous = sqlx::query(
        "SELECT m.id, m.sender_id, m.reply_to, \
                COALESCE(m.content_bytes, convert_to(m.content, 'UTF8')) AS payload \
         FROM room_message_retries r JOIN messages m ON m.id = r.message_id \
         WHERE r.room_id = $1 AND r.sender_id = $2 AND r.client_message_id = $3",
    )
    .bind(room_id)
    .bind(sender_id)
    .bind(key.as_bytes())
    .fetch_optional(&mut *connection)
    .await
    .map_err(database_error)?;
    if let Some(previous) = previous {
        return parse_message(&previous).map(Some);
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM room_message_retries")
        .fetch_one(&mut *connection)
        .await
        .map_err(database_error)?;
    if count >= RETRY_CAPACITY {
        return Err(RoomCommandError::ServiceUnavailable);
    }
    Ok(None)
}

#[async_trait]
impl RoomRepository for SqlxRoomRepository {
    async fn is_member(&self, room_id: &str, member_id: &str) -> Result<bool, RoomCommandError> {
        validate_member_id(member_id)?;
        is_room_member(&self.pool, room_id, member_id).await
    }

    async fn active_room_count(&self) -> usize {
        match sqlx::query_scalar::<_, i64>(COUNT_ROOMS)
            .fetch_one(&self.pool)
            .await
        {
            Ok(count) => usize::try_from(count).unwrap_or(0),
            Err(error) => {
                database_error(error);
                0
            }
        }
    }

    async fn sample_active_room_count(&self) -> Option<usize> {
        let room_count_guard = Arc::clone(&self.room_count_lock).try_lock_owned().ok()?;
        let pool = self.pool.clone();
        let room_count_worker = tokio::spawn(async move {
            let _room_count_guard = room_count_guard;
            timeout(Duration::from_secs(2), sample_room_count(&pool))
                .await
                .ok()?
        });
        room_count_worker.await.ok()?
    }

    async fn create_room(&self, room: Room) -> Result<Room, RoomCommandError> {
        #[cfg(feature = "multi-tenant")]
        if room.tenant_id.is_some() {
            return Err(RoomCommandError::Forbidden);
        }
        if let Some(creator) = &room.creator_id {
            validate_member_id(creator)?;
        }
        if room.name.contains('\0')
            || room
                .topic
                .as_ref()
                .is_some_and(|topic| topic.contains('\0'))
        {
            return Err(RoomCommandError::Validation(
                "room name and topic cannot contain NUL".to_string(),
            ));
        }

        sqlx::query("INSERT INTO rooms (id, name, creator_id, topic) VALUES ($1, $2, $3, $4)")
            .bind(&room.id)
            .bind(&room.name)
            .bind(&room.creator_id)
            .bind(&room.topic)
            .execute(&self.pool)
            .await
            .map_err(database_error)?;
        Ok(room)
    }

    async fn append_message(
        &self,
        room_id: &str,
        message: StoredMessage,
        retry_key: Option<String>,
        require_membership: bool,
    ) -> Result<MessageWrite, RoomCommandError> {
        validate_member_id(&message.sender)?;
        let mut transaction = self.pool.begin().await.map_err(database_error)?;
        lock_room_writes(&mut transaction).await?;
        // Assign positions while holding the room lock through commit.
        let creator = lock_room(&mut transaction, room_id).await?;
        if require_membership
            && creator.as_deref() != Some(message.sender.as_str())
            && !is_room_member(&mut *transaction, room_id, &message.sender).await?
        {
            return Err(RoomCommandError::Forbidden);
        }
        if let Some(key) = &retry_key {
            if let Some(previous) =
                previous_message(&mut transaction, room_id, &message.sender, key).await?
            {
                let replay = MessageWrite::replay(previous, &message)?;
                transaction.commit().await.map_err(database_error)?;
                return Ok(replay);
            }
            validate_message_text(&message.text)?;
        }

        if let Some(reply_to) = &message.reply_to {
            if reply_to.contains('\0')
                || !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE room_id = $1 AND id = $2)",
                )
                .bind(room_id)
                .bind(reply_to)
                .fetch_one(&mut *transaction)
                .await
                .map_err(database_error)?
            {
                return Err(RoomCommandError::invalid_reply());
            }
        }

        sqlx::query(
            "INSERT INTO messages (id, room_id, sender_id, content_bytes, reply_to) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&message.id)
        .bind(room_id)
        .bind(&message.sender)
        .bind(message.text.as_bytes())
        .bind(&message.reply_to)
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
        if let Some(key) = retry_key {
            sqlx::query(
                "INSERT INTO room_message_retries (room_id, sender_id, client_message_id, message_id) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(room_id)
            .bind(&message.sender)
            .bind(key.as_bytes())
            .bind(&message.id)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        }
        transaction.commit().await.map_err(database_error)?;
        Ok(MessageWrite::Committed(message))
    }

    async fn get_room(&self, id: &str) -> Result<Room, RoomCommandError> {
        load_room(&self.pool, id).await
    }

    async fn get_room_details(
        &self,
        id: &str,
        member_id: Option<&str>,
    ) -> Result<RoomDetails, RoomCommandError> {
        let mut transaction = self.snapshot().await?;
        let room = readable_room(&mut transaction, id, member_id).await?;
        let rows = sqlx::query(
            "SELECT id, sender_id, reply_to, COALESCE(content_bytes, convert_to(content, 'UTF8')) AS payload \
             FROM messages WHERE room_id = $1 ORDER BY position",
        )
        .bind(id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(database_error)?;
        let messages = rows.iter().map(parse_message).collect::<Result<_, _>>()?;
        transaction.commit().await.map_err(database_error)?;
        Ok(RoomDetails { room, messages })
    }

    async fn source_messages(
        &self,
        room_id: &str,
        member_id: &str,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<StoredMessage>, RoomCommandError> {
        let mut transaction = self.snapshot().await?;
        readable_room(&mut transaction, room_id, Some(member_id)).await?;
        let rows = if ids.is_empty() {
            sqlx::query(
                "SELECT id, sender_id, reply_to, COALESCE(content_bytes, convert_to(content, 'UTF8')) AS payload \
                 FROM messages WHERE room_id = $1 ORDER BY position DESC LIMIT $2",
            )
            .bind(room_id)
            .bind(i64::try_from(limit).unwrap_or(i64::MAX))
            .fetch_all(&mut *transaction)
            .await
        } else {
            sqlx::query(
                "SELECT id, sender_id, reply_to, COALESCE(content_bytes, convert_to(content, 'UTF8')) AS payload \
                 FROM messages WHERE room_id = $1 AND id = ANY($2) ORDER BY array_position($2, id)",
            )
            .bind(room_id)
            .bind(ids)
            .fetch_all(&mut *transaction)
            .await
        }.map_err(database_error)?;
        if !ids.is_empty() && rows.len() != ids.len() {
            return Err(RoomCommandError::Validation(
                "source message is unavailable in this room".into(),
            ));
        }
        let mut messages = rows
            .iter()
            .map(parse_message)
            .collect::<Result<Vec<_>, _>>()?;
        if ids.is_empty() {
            messages.reverse();
        }
        transaction.commit().await.map_err(database_error)?;
        Ok(messages)
    }

    async fn invite_member(
        &self,
        room_id: String,
        member_id: String,
    ) -> Result<InviteMemberResult, RoomCommandError> {
        validate_member_id(&member_id)?;
        let mut transaction = self.pool.begin().await.map_err(database_error)?;
        lock_room(&mut transaction, &room_id).await?;
        sqlx::query(
            "INSERT INTO room_members (room_id, member_id) VALUES ($1, $2) \
             ON CONFLICT (room_id, member_id) DO NOTHING",
        )
        .bind(&room_id)
        .bind(&member_id)
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
        transaction.commit().await.map_err(database_error)?;
        Ok(InviteMemberResult { room_id, member_id })
    }

    async fn list_rooms(
        &self,
        member_id: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<ListRoomsResult, RoomCommandError> {
        if let Some(member_id) = member_id {
            validate_member_id(member_id)?;
        }
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let offset = i64::try_from(offset).unwrap_or(i64::MAX);
        let mut transaction = self.snapshot().await?;
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM rooms r \
             WHERE $1::TEXT IS NULL OR r.creator_id = $1 OR EXISTS ( \
                 SELECT 1 FROM room_members m WHERE m.room_id = r.id AND m.member_id = $1 \
             )",
        )
        .bind(member_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(database_error)?;
        let rows: Vec<(String, String, Option<String>, i64)> = sqlx::query_as(
            "SELECT page.id, page.name, page.topic, \
                    (SELECT COUNT(*) FROM room_members rm WHERE rm.room_id = page.id) \
             FROM ( \
                 SELECT r.id, r.name, r.topic, r.created_at FROM rooms r \
                 WHERE $1::TEXT IS NULL OR r.creator_id = $1 OR EXISTS ( \
                     SELECT 1 FROM room_members m WHERE m.room_id = r.id AND m.member_id = $1 \
                 ) \
                 ORDER BY r.created_at, r.id LIMIT $2 OFFSET $3 \
             ) AS page \
             ORDER BY page.created_at, page.id",
        )
        .bind(member_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *transaction)
        .await
        .map_err(database_error)?;
        transaction.commit().await.map_err(database_error)?;
        let rooms = rows
            .into_iter()
            .map(|(id, name, topic, count)| RoomSummary {
                id,
                name,
                topic,
                member_count: usize::try_from(count).ok(),
            })
            .collect();
        Ok(ListRoomsResult {
            rooms,
            total: usize::try_from(total).unwrap_or(0),
        })
    }

    async fn delete_room(&self, id: &str) -> Result<(), RoomCommandError> {
        let result = sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Err(RoomCommandError::RoomNotFound);
        }
        Ok(())
    }

    async fn export_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDataExport, RoomCommandError> {
        validate_member_id(member_id)?;
        let mut transaction = self.snapshot().await?;
        let rows = sqlx::query(
            "SELECT room_id, id, sender_id, reply_to, \
                    COALESCE(content_bytes, convert_to(content, 'UTF8')) AS payload \
             FROM messages WHERE sender_id = $1 ORDER BY position",
        )
        .bind(member_id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(database_error)?;
        let messages = rows
            .iter()
            .map(|row| {
                Ok(MemberMessageRecord {
                    room_id: row.try_get("room_id").map_err(database_error)?,
                    message: parse_message(row)?,
                })
            })
            .collect::<Result<_, RoomCommandError>>()?;
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT id, name, topic FROM rooms WHERE creator_id = $1 ORDER BY created_at, id",
        )
        .bind(member_id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(database_error)?;
        let rooms = rows
            .into_iter()
            .map(|(id, name, topic)| MemberRoomRecord { id, name, topic })
            .collect();
        transaction.commit().await.map_err(database_error)?;
        Ok(MemberDataExport { messages, rooms })
    }

    async fn delete_member_data(
        &self,
        member_id: &str,
    ) -> Result<MemberDeletionResult, RoomCommandError> {
        validate_member_id(member_id)?;
        let mut transaction = self.pool.begin().await.map_err(database_error)?;
        lock_room_writes(&mut transaction).await?;
        let agent_runs: i64 = sqlx::query_scalar("SELECT nexis_delete_member_agent_runs($1)")
            .bind(member_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(database_error)?;
        sqlx::query("DELETE FROM room_message_retries WHERE sender_id = $1")
            .bind(member_id)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        let messages = sqlx::query(
            "UPDATE messages SET content = NULL, content_bytes = $2, sender_id = '[deleted]' \
             WHERE sender_id = $1",
        )
        .bind(member_id)
        .bind(b"[Content removed per GDPR request]".as_slice())
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
        sqlx::query("DELETE FROM room_members WHERE member_id = $1")
            .bind(member_id)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        let rooms = sqlx::query("DELETE FROM rooms WHERE creator_id = $1")
            .bind(member_id)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        transaction.commit().await.map_err(database_error)?;
        Ok(MemberDeletionResult {
            messages: i64::try_from(messages.rows_affected()).unwrap_or(i64::MAX),
            rooms_created: i64::try_from(rooms.rows_affected()).unwrap_or(i64::MAX),
            agent_runs: AgentRunDeletion::Committed(u64::try_from(agent_runs).unwrap_or(0)),
        })
    }
}
