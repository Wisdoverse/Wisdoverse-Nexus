//! Durable agent run storage and PostgreSQL writer ownership.

use std::time::Duration;

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use sqlx::{
    pool::PoolConnection, postgres::PgRow, Connection, PgConnection, Postgres, Row, Transaction,
};
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};
use uuid::Uuid;

use crate::db::DatabasePool;

use super::{
    application::RunActor,
    domain::{AgentRun, RunError, RunStatus, MAX_CONTEXT_MESSAGES},
    repository::{
        Admission, Mutation, RunAdmission, RunMutation, RunRepository, RunSubjectRecord,
        ACTIVE_RUN_LIMIT, RETAINED_RUN_LIMIT,
    },
};

const MAX_STATE_BYTES: usize = 262_144;
const LOCK_TIMEOUT_MS: i64 = 4_000;
const STATEMENT_TIMEOUT_MS: i64 = 5_000;
const OWNER_WAIT: Duration = Duration::from_secs(5);
const OWNER_LOCK_NAMESPACE: i64 = 13131674330006;

macro_rules! retained_run_query {
    ($prefix:literal $(, $suffix:literal)?) => {
        concat!(
            $prefix,
            "(finished_at IS NULL OR finished_at > statement_timestamp() - INTERVAL '1 hour')"
            $(, $suffix)?
        )
    };
}

struct Owner {
    connection: PoolConnection<Postgres>,
    generation: Uuid,
}

struct StoredRun {
    run: AgentRun,
    generation: Uuid,
    revision: i64,
}

pub struct SqlxAgentRunRepository {
    pool: DatabasePool,
    owner: Option<Mutex<Option<Owner>>>,
}

impl SqlxAgentRunRepository {
    pub fn observer(pool: DatabasePool) -> Self {
        Self { pool, owner: None }
    }

    pub async fn start(pool: DatabasePool) -> Result<Self, RunError> {
        let repository = Self {
            pool,
            owner: Some(Mutex::new(None)),
        };
        repository.ready().await?;
        Ok(repository)
    }

    pub async fn ready(&self) -> Result<(), RunError> {
        if self.owner.is_some() {
            drop(self.owner().await?);
        } else {
            sqlx::query("SELECT 1")
                .execute(&self.pool)
                .await
                .map_err(storage_error)?;
        }
        Ok(())
    }

    async fn owner(&self) -> Result<MappedMutexGuard<'_, Owner>, RunError> {
        let writer = self.owner.as_ref().ok_or(RunError::Disabled)?;
        let mut slot = tokio::time::timeout(OWNER_WAIT, writer.lock())
            .await
            .map_err(|_| RunError::StorageUnavailable)?;
        if let Some(current) = slot.as_mut() {
            if !matches!(
                tokio::time::timeout(OWNER_WAIT, current.connection.ping()).await,
                Ok(Ok(()))
            ) {
                *slot = None;
            }
        }
        if slot.is_none() {
            let mut connection = self.pool.acquire().await.map_err(storage_error)?;
            connection.close_on_drop();
            let claimed = sqlx::query_scalar::<_, bool>(
                "SELECT pg_try_advisory_lock(hashtextextended(current_schema()::TEXT, $1))",
            )
            .bind(OWNER_LOCK_NAMESPACE)
            .fetch_one(&mut *connection)
            .await
            .map_err(storage_error)?;
            if !claimed {
                return Err(RunError::StorageUnavailable);
            }

            let mut transaction = connection.begin().await.map_err(storage_error)?;
            lock_room_writes(&mut transaction).await?;
            sweep(&mut transaction, true).await?;
            transaction.commit().await.map_err(storage_error)?;
            *slot = Some(Owner {
                connection,
                generation: Uuid::new_v4(),
            });
        }
        Ok(MutexGuard::map(slot, |slot| {
            slot.as_mut().expect("writer session initialized")
        }))
    }

    async fn snapshot(&self) -> Result<Transaction<'_, Postgres>, RunError> {
        let mut transaction = self.pool.begin().await.map_err(storage_error)?;
        set_read_snapshot(&mut transaction).await?;
        Ok(transaction)
    }
}

fn storage_error(error: sqlx::Error) -> RunError {
    // PostgreSQL error details can include request data.
    tracing::warn!(
        kind = error
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        "agent database operation failed"
    );
    RunError::StorageUnavailable
}

fn state_bytes(run: &AgentRun) -> Result<Vec<u8>, RunError> {
    let state = serde_json::to_vec(run).map_err(|_| RunError::StorageUnavailable)?;
    if state.len() > MAX_STATE_BYTES {
        return Err(RunError::Budget);
    }
    Ok(state)
}

fn read_state(row: &PgRow) -> Result<AgentRun, RunError> {
    let state: &[u8] = row.try_get("state").map_err(storage_error)?;
    serde_json::from_slice(state).map_err(|_| RunError::StorageUnavailable)
}

fn stored_run(row: &PgRow) -> Result<StoredRun, RunError> {
    Ok(StoredRun {
        run: read_state(row)?,
        generation: row.try_get("owner_generation").map_err(storage_error)?,
        revision: row.try_get("revision").map_err(storage_error)?,
    })
}

fn run_status(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Queued => "queued",
        RunStatus::Running => "running",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, RunError> {
    sqlx::query_scalar("SELECT trunc(extract(epoch FROM clock_timestamp()) * 1000)::BIGINT")
        .fetch_one(connection)
        .await
        .map_err(storage_error)
}

async fn set_query_timeouts(
    connection: &mut PgConnection,
    remaining_ms: i64,
) -> Result<(), RunError> {
    let lock_timeout = remaining_ms.clamp(1, LOCK_TIMEOUT_MS);
    let statement_timeout = remaining_ms.clamp(1, STATEMENT_TIMEOUT_MS);
    sqlx::query(
        "SELECT set_config('lock_timeout', $1, true),
                set_config('statement_timeout', $2, true)",
    )
    .bind(format!("{lock_timeout}ms"))
    .bind(format!("{statement_timeout}ms"))
    .execute(connection)
    .await
    .map_err(storage_error)?;
    Ok(())
}

async fn set_read_snapshot(connection: &mut PgConnection) -> Result<(), RunError> {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *connection)
        .await
        .map_err(storage_error)?;
    set_query_timeouts(connection, STATEMENT_TIMEOUT_MS).await
}

async fn set_read_committed(connection: &mut PgConnection) -> Result<(), RunError> {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *connection)
        .await
        .map_err(storage_error)?;
    set_query_timeouts(connection, STATEMENT_TIMEOUT_MS).await
}

async fn lock_room_gate(connection: &mut PgConnection) -> Result<(), RunError> {
    sqlx::query("SELECT nexis_lock_room_writes()")
        .execute(connection)
        .await
        .map_err(storage_error)?;
    Ok(())
}

async fn lock_room_writes(connection: &mut PgConnection) -> Result<(), RunError> {
    set_read_committed(connection).await?;
    lock_room_gate(connection).await
}

fn check_cutoff(actor: &RunActor, budget: Option<&AgentRun>, now: i64) -> Result<(), RunError> {
    if actor.expires_at <= now.div_euclid(1000) {
        return Err(RunError::Forbidden);
    }
    if budget.is_some_and(|run| run.past_deadline(now)) {
        return Err(RunError::Timeout);
    }
    Ok(())
}

async fn authorize(
    connection: &mut PgConnection,
    room_id: &str,
    actor: &RunActor,
    now: i64,
    lock_room: bool,
) -> Result<bool, RunError> {
    check_cutoff(actor, None, now)?;
    if actor.member_id.trim().is_empty()
        || actor.member_id.len() > 1024
        || actor.member_id.contains('\0')
    {
        return Err(RunError::Forbidden);
    }
    if room_id.contains('\0') {
        return Err(RunError::NotFound);
    }
    macro_rules! room_scope {
        ($suffix:literal) => {
            concat!(
                "SELECT creator_id = $2 AS is_owner, EXISTS (
                     SELECT 1 FROM room_members m WHERE m.room_id = r.id AND m.member_id = $2
                 ) AS is_member FROM rooms r WHERE r.id = $1",
                $suffix
            )
        };
    }
    let query = if lock_room {
        room_scope!(" FOR KEY SHARE OF r")
    } else {
        room_scope!("")
    };
    let (owner, member): (Option<bool>, bool) = sqlx::query_as(query)
        .bind(room_id)
        .bind(&actor.member_id)
        .fetch_optional(connection)
        .await
        .map_err(storage_error)?
        .ok_or(RunError::NotFound)?;
    let owner = owner.unwrap_or(false);
    if owner || member {
        return Ok(owner);
    }
    Err(RunError::Forbidden)
}

async fn replay_run(
    connection: &mut PgConnection,
    room_id: &str,
    actor: &RunActor,
    key: &str,
    fingerprint: &[u8; 32],
) -> Result<Option<AgentRun>, RunError> {
    let key = digest(key.as_bytes());
    let row = sqlx::query(retained_run_query!(
        "SELECT fingerprint, state FROM agent_runs WHERE room_id = $1 AND actor_id = $2
         AND replay_digest = $3 AND "
    ))
    .bind(room_id)
    .bind(&actor.member_id)
    .bind(key.as_slice())
    .fetch_optional(connection)
    .await
    .map_err(storage_error)?;
    row.map(|row| {
        let stored: &[u8] = row.try_get("fingerprint").map_err(storage_error)?;
        if stored != fingerprint {
            return Err(RunError::Conflict);
        }
        read_state(&row)
    })
    .transpose()
}

async fn check_admission_sources(
    connection: &mut PgConnection,
    admission: &RunAdmission,
) -> Result<(), RunError> {
    if admission.sources.len() > MAX_CONTEXT_MESSAGES
        || admission.run.source_message_ids.len() != admission.sources.len()
        || admission
            .run
            .source_message_ids
            .iter()
            .zip(&admission.sources)
            .any(|(id, reference)| id != &reference.message_id || id.contains('\0'))
    {
        return Err(RunError::InvalidRequest);
    }
    let sources: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT id, sender_id, COALESCE(content_bytes, convert_to(content, 'UTF8'))
         FROM messages WHERE room_id = $1 AND id = ANY($2) FOR SHARE",
    )
    .bind(&admission.run.room_id)
    .bind(&admission.run.source_message_ids)
    .fetch_all(connection)
    .await
    .map_err(storage_error)?;
    if sources.len() != admission.sources.len()
        || admission.sources.iter().any(|reference| {
            !sources.iter().any(|(id, author, content)| {
                id == &reference.message_id
                    && author == &reference.author
                    && digest(content) == reference.content_digest
            })
        })
    {
        return Err(RunError::Forbidden);
    }
    Ok(())
}

async fn check_retained_sources(connection: &mut PgConnection, id: &str) -> Result<(), RunError> {
    let changed: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM agent_run_sources s
             LEFT JOIN messages m ON m.room_id = s.room_id AND m.id = s.message_id
             WHERE s.run_id = $1 AND m.sender_id IS DISTINCT FROM s.author_id
         )",
    )
    .bind(id)
    .fetch_one(connection)
    .await
    .map_err(storage_error)?;
    if changed {
        return Err(RunError::Forbidden);
    }
    Ok(())
}

async fn prune(connection: &mut PgConnection) -> Result<(), RunError> {
    sqlx::query(
        "DELETE FROM agent_runs WHERE finished_at <= statement_timestamp() - INTERVAL '1 hour'",
    )
    .execute(connection)
    .await
    .map_err(storage_error)?;
    Ok(())
}

async fn save(connection: &mut PgConnection, stored: &StoredRun) -> Result<(), RunError> {
    let update = sqlx::query(
        "UPDATE agent_runs SET state = $1, status = $2,
         finished_at = to_timestamp($3::DOUBLE PRECISION / 1000), revision = revision + 1
         WHERE id = $4 AND owner_generation = $5 AND revision = $6",
    )
    .bind(state_bytes(&stored.run)?)
    .bind(run_status(stored.run.status))
    .bind(stored.run.finished_at)
    .bind(&stored.run.id)
    .bind(stored.generation)
    .bind(stored.revision)
    .execute(connection)
    .await
    .map_err(storage_error)?;
    if update.rows_affected() != 1 {
        return Err(RunError::StorageUnavailable);
    }
    Ok(())
}

async fn sweep(connection: &mut PgConnection, recover: bool) -> Result<(), RunError> {
    prune(&mut *connection).await?;
    let rows = sqlx::query(
        "SELECT state, owner_generation, revision FROM agent_runs WHERE finished_at IS NULL FOR UPDATE",
    )
    .fetch_all(&mut *connection).await.map_err(storage_error)?;
    let now = db_now(&mut *connection).await?;
    for row in rows {
        let mut stored = stored_run(&row)?;
        if recover || stored.run.past_deadline(now) {
            let error = if recover {
                RunError::Interrupted
            } else {
                RunError::Timeout
            };
            stored
                .run
                .finish(RunStatus::Failed, Some(error.code()), now);
            save(&mut *connection, &stored).await?;
        }
    }
    Ok(())
}

async fn insert_admission(
    connection: &mut PgConnection,
    generation: Uuid,
    admission: &RunAdmission,
) -> Result<Option<AgentRun>, RunError> {
    set_read_committed(connection).await?;
    let now = db_now(connection).await?;
    let deadline = admission.run.created_at.saturating_add(
        i64::try_from(admission.run.deadline_ms).map_err(|_| RunError::InvalidRequest)?,
    );
    let remaining_ms = deadline
        .min(admission.actor.expires_at.saturating_mul(1000))
        .saturating_sub(now);
    set_query_timeouts(connection, remaining_ms).await?;
    lock_room_gate(connection).await?;
    let now = db_now(connection).await?;
    authorize(
        connection,
        &admission.run.room_id,
        &admission.actor,
        now,
        true,
    )
    .await?;
    sweep(connection, false).await?;
    if let Some(replayed) = replay_run(
        connection,
        &admission.run.room_id,
        &admission.actor,
        &admission.replay_key,
        &admission.fingerprint,
    )
    .await?
    {
        let now = db_now(connection).await?;
        check_cutoff(&admission.actor, None, now)?;
        return Ok(Some(replayed));
    }
    let (retained, active, room_busy): (i64, i64, bool) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(*) FILTER (WHERE finished_at IS NULL),
                COALESCE(BOOL_OR(room_id = $1 AND finished_at IS NULL), false)
         FROM agent_runs",
    )
    .bind(&admission.run.room_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(storage_error)?;
    if retained >= RETAINED_RUN_LIMIT as i64 || active >= ACTIVE_RUN_LIMIT as i64 || room_busy {
        return Err(RunError::Capacity);
    }
    if admission.run.invoked_by != admission.actor.member_id
        || admission.run.status != RunStatus::Queued
        || admission.run.finished_at.is_some()
        || !(1..=60_000).contains(&admission.run.deadline_ms)
        || admission.run.id.contains('\0')
        || admission.replay_key.trim().is_empty()
        || admission.replay_key.len() > 128
    {
        return Err(RunError::InvalidRequest);
    }
    check_admission_sources(connection, admission).await?;
    let run = &admission.run;
    let now = db_now(connection).await?;
    check_cutoff(&admission.actor, Some(run), now)?;
    let key = digest(admission.replay_key.as_bytes());
    sqlx::query(
        "INSERT INTO agent_runs
         (id, room_id, actor_id, replay_digest, fingerprint, owner_generation, status, state, created_at, deadline_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'queued', $7,
                 to_timestamp($8::DOUBLE PRECISION / 1000), to_timestamp($9::DOUBLE PRECISION / 1000))",
    )
    .bind(&run.id).bind(&run.room_id).bind(&run.invoked_by)
    .bind(key.as_slice()).bind(admission.fingerprint.as_slice())
    .bind(generation).bind(state_bytes(run)?).bind(run.created_at).bind(deadline)
    .execute(&mut *connection).await.map_err(storage_error)?;
    if !admission.sources.is_empty() {
        let authors: Vec<_> = admission
            .sources
            .iter()
            .map(|reference| reference.author.as_str())
            .collect();
        sqlx::query(
            "INSERT INTO agent_run_sources (run_id, room_id, message_id, author_id)
             SELECT $1, $2, message_id, author_id
             FROM UNNEST($3::TEXT[], $4::TEXT[]) AS sources(message_id, author_id)",
        )
        .bind(&run.id)
        .bind(&run.room_id)
        .bind(&run.source_message_ids)
        .bind(authors)
        .execute(&mut *connection)
        .await
        .map_err(storage_error)?;
    }
    let now = db_now(connection).await?;
    check_cutoff(&admission.actor, Some(run), now)?;
    Ok(None)
}

#[async_trait]
impl RunRepository for SqlxAgentRunRepository {
    async fn replay(
        &self,
        room_id: &str,
        actor: &RunActor,
        key: &str,
        fingerprint: &[u8; 32],
        _now: i64,
    ) -> Result<Option<AgentRun>, RunError> {
        let mut transaction = self.snapshot().await?;
        let now = db_now(&mut transaction).await?;
        authorize(&mut transaction, room_id, actor, now, false).await?;
        let replay = replay_run(&mut transaction, room_id, actor, key, fingerprint).await?;
        transaction.commit().await.map_err(storage_error)?;
        Ok(replay)
    }

    async fn accept(&self, admission: RunAdmission) -> Result<Admission, RunError> {
        let mut owner = self.owner().await?;
        let generation = owner.generation;
        let mut transaction = owner.connection.begin().await.map_err(storage_error)?;
        match insert_admission(&mut transaction, generation, &admission).await {
            Ok(replay) => {
                transaction.commit().await.map_err(storage_error)?;
                Ok(replay.map_or_else(|| Admission::New(admission.run), Admission::Replay))
            }
            Err(error) => {
                transaction.rollback().await.map_err(storage_error)?;
                if error == RunError::StorageUnavailable {
                    let now = db_now(&mut owner.connection).await?;
                    check_cutoff(&admission.actor, Some(&admission.run), now)?;
                }
                Err(error)
            }
        }
    }

    async fn read(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        _now: i64,
    ) -> Result<AgentRun, RunError> {
        let mut transaction = self.snapshot().await?;
        let now = db_now(&mut transaction).await?;
        authorize(&mut transaction, room_id, actor, now, false).await?;
        if id.contains('\0') {
            return Err(RunError::NotFound);
        }
        let row = sqlx::query(retained_run_query!(
            "SELECT state FROM agent_runs WHERE room_id = $1 AND id = $2 AND "
        ))
        .bind(room_id)
        .bind(id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(storage_error)?
        .ok_or(RunError::NotFound)?;
        let run = read_state(&row)?;
        transaction.commit().await.map_err(storage_error)?;
        Ok(run)
    }

    async fn worker_active(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        _now: i64,
    ) -> Result<bool, RunError> {
        if id.contains('\0') || room_id.contains('\0') || actor.member_id.contains('\0') {
            return Err(RunError::NotFound);
        }
        let mut owner = self.owner().await?;
        let generation = owner.generation;
        let mut transaction = owner.connection.begin().await.map_err(storage_error)?;
        set_read_snapshot(&mut transaction).await?;
        let status: Option<(bool, bool, Uuid)> = sqlx::query_as(
            "SELECT finished_at IS NULL, statement_timestamp() >= deadline_at, owner_generation
             FROM agent_runs WHERE room_id = $1 AND id = $2 AND actor_id = $3",
        )
        .bind(room_id)
        .bind(id)
        .bind(&actor.member_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(storage_error)?;
        let (active, overdue, stored_generation) = status.ok_or(RunError::NotFound)?;
        if active {
            if stored_generation != generation {
                return Err(RunError::Interrupted);
            }
            let now = db_now(&mut transaction).await?;
            authorize(&mut transaction, room_id, actor, now, false).await?;
            check_retained_sources(&mut transaction, id).await?;
            if overdue {
                return Err(RunError::Timeout);
            }
        }
        transaction.commit().await.map_err(storage_error)?;
        Ok(active)
    }

    async fn mutate(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        mutation: RunMutation,
        _now: i64,
    ) -> Result<Mutation, RunError> {
        if id.contains('\0') || room_id.contains('\0') {
            return Err(RunError::NotFound);
        }
        let mut owner = self.owner().await?;
        let generation = owner.generation;
        let mut transaction = owner.connection.begin().await.map_err(storage_error)?;
        set_read_committed(&mut transaction).await?;
        // Erasure and source invalidation wait on this row before changing room data.
        let row = sqlx::query(retained_run_query!(
            "SELECT state, owner_generation, revision FROM agent_runs
             WHERE room_id = $1 AND id = $2 AND ",
            " FOR UPDATE"
        ))
        .bind(room_id)
        .bind(id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(storage_error)?;
        let now = db_now(&mut transaction).await?;
        let worker_failure = matches!(mutation, RunMutation::Fail(_));
        let room_owner = if worker_failure {
            false
        } else {
            authorize(&mut transaction, room_id, actor, now, false).await?
        };
        let row = row.ok_or(RunError::NotFound)?;
        let mut stored = stored_run(&row)?;
        let cancel = matches!(mutation, RunMutation::Cancel);
        if stored.run.invoked_by != actor.member_id && !(cancel && room_owner) {
            return Err(RunError::Forbidden);
        }
        if !stored.run.status.terminal() {
            if generation != stored.generation {
                return Err(RunError::Interrupted);
            }
            if !worker_failure && !cancel {
                check_retained_sources(&mut transaction, id).await?;
            }
        }
        let enforce_deadline = !cancel && !stored.run.status.terminal();
        let changed = mutation.apply(&mut stored.run, now)?;
        if changed {
            save(&mut transaction, &stored).await?;
        }
        if !worker_failure {
            let now = db_now(&mut transaction).await?;
            check_cutoff(actor, enforce_deadline.then_some(&stored.run), now)?;
        }
        transaction.commit().await.map_err(storage_error)?;
        Ok(Mutation {
            run: stored.run,
            changed,
        })
    }

    async fn maintain(&self, _now: i64, _recover: bool) -> Result<(), RunError> {
        if self.owner.is_some() {
            let mut owner = self.owner().await?;
            let mut transaction = owner.connection.begin().await.map_err(storage_error)?;
            lock_room_writes(&mut transaction).await?;
            sweep(&mut transaction, false).await?;
            transaction.commit().await.map_err(storage_error)?;
        } else {
            let mut transaction = self.pool.begin().await.map_err(storage_error)?;
            lock_room_writes(&mut transaction).await?;
            let orphaned = sqlx::query_scalar::<_, bool>(
                "SELECT pg_try_advisory_xact_lock(hashtextextended(current_schema()::TEXT, $1))",
            )
            .bind(OWNER_LOCK_NAMESPACE)
            .fetch_one(&mut *transaction)
            .await
            .map_err(storage_error)?;
            if orphaned {
                sweep(&mut transaction, true).await?;
            } else {
                prune(&mut transaction).await?;
            }
            transaction.commit().await.map_err(storage_error)?;
        }
        Ok(())
    }

    async fn export_subject(
        &self,
        member_id: &str,
        _now: i64,
    ) -> Result<Vec<RunSubjectRecord>, RunError> {
        if member_id.contains('\0') || member_id.len() > 1024 {
            return Err(RunError::Forbidden);
        }
        let mut transaction = self.snapshot().await?;
        let rows = sqlx::query(retained_run_query!(
            "SELECT state FROM agent_runs a JOIN rooms r ON r.id = a.room_id
             WHERE a.actor_id = $1 AND ",
            " AND (r.creator_id = $1 OR EXISTS (
                 SELECT 1 FROM room_members m WHERE m.room_id = r.id AND m.member_id = $1
             ))
             ORDER BY a.created_at, a.id"
        ))
        .bind(member_id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(storage_error)?;
        let records = rows
            .iter()
            .map(|row| read_state(row).map(|run| RunSubjectRecord::from(&run)))
            .collect::<Result<_, _>>()?;
        transaction.commit().await.map_err(storage_error)?;
        Ok(records)
    }
}
