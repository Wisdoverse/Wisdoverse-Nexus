//! The application port for run admission, observation, and state transitions.

use std::collections::HashMap;

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use super::application::{now_millis, room_error, RunActor};
use super::domain::{AgentRun, RunError, RunStatus};
pub use super::domain::{RunMutation, RunSubjectRecord};
pub use super::domain::{ACTIVE_RUN_LIMIT, RETAINED_RUN_LIMIT, RUN_RETENTION_MS};
use crate::rooms::RoomApplication;

#[derive(Debug, Clone)]
pub struct SourceReference {
    pub message_id: String,
    pub author: String,
    /// Compare with the admission snapshot. The repository need only retain the ID and author.
    pub content_digest: [u8; 32],
}

#[derive(Debug, Clone)]
pub struct RunAdmission {
    pub run: AgentRun,
    pub actor: RunActor,
    pub replay_key: String,
    pub fingerprint: [u8; 32],
    pub sources: Vec<SourceReference>,
}

pub enum Admission {
    New(AgentRun),
    Replay(AgentRun),
}

pub struct Mutation {
    pub run: AgentRun,
    pub changed: bool,
}

#[async_trait]
pub trait RunRepository: Send + Sync {
    /// Return a retained, authorized retry before assembling new context.
    async fn replay(
        &self,
        room_id: &str,
        actor: &RunActor,
        key: &str,
        fingerprint: &[u8; 32],
        now: i64,
    ) -> Result<Option<AgentRun>, RunError>;

    /// Recheck replay, source references and capacity in the admission transaction.
    async fn accept(&self, admission: RunAdmission) -> Result<Admission, RunError>;

    async fn read(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        now: i64,
    ) -> Result<AgentRun, RunError>;

    /// Check worker authorization and status without loading the event stream.
    async fn worker_active(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        now: i64,
    ) -> Result<bool, RunError>;

    /// Apply a fenced mutation and return its committed result.
    async fn mutate(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        mutation: RunMutation,
        now: i64,
    ) -> Result<Mutation, RunError>;

    /// Expire retained records. Recover interrupted work before a writer serves requests.
    async fn maintain(&self, now: i64, recover: bool) -> Result<(), RunError>;

    async fn export_subject(
        &self,
        member_id: &str,
        now: i64,
    ) -> Result<Vec<RunSubjectRecord>, RunError>;

    /// Durable adapters delete dependent runs in the room storage transaction.
    async fn purge_subject(&self, _member_id: &str) -> Result<u64, RunError> {
        Ok(0)
    }

    /// Durable adapters delete dependent runs in the room storage transaction.
    async fn purge_room(&self, _room_id: &str) -> Result<u64, RunError> {
        Ok(0)
    }
}

struct MemoryRun {
    run: AgentRun,
    replay_key: String,
    fingerprint: [u8; 32],
    source_authors: Vec<String>,
}

pub(super) struct MemoryRunRepository {
    rooms: RoomApplication,
    runs: Mutex<HashMap<String, MemoryRun>>,
}

impl MemoryRunRepository {
    pub fn new(rooms: RoomApplication) -> Self {
        Self {
            rooms,
            runs: Mutex::new(HashMap::new()),
        }
    }

    async fn authorize(&self, room_id: &str, actor: &RunActor, now: i64) -> Result<(), RunError> {
        if now.div_euclid(1000) >= actor.expires_at {
            return Err(RunError::Forbidden);
        }
        self.rooms
            .authorize(room_id, &actor.member_id, false)
            .await
            .map_err(room_error)
    }

    async fn check_sources(&self, entry: &MemoryRun, actor: &RunActor) -> Result<(), RunError> {
        if entry.source_authors.is_empty() {
            return Ok(());
        }
        let sources = self
            .rooms
            .agent_source_messages(
                &entry.run.room_id,
                &actor.member_id,
                &entry.run.source_message_ids,
                entry.source_authors.len(),
            )
            .await
            .map_err(|error| match room_error(error) {
                RunError::InvalidRequest | RunError::NotFound => RunError::Forbidden,
                error => error,
            })?;
        if sources.len() != entry.source_authors.len()
            || !sources
                .iter()
                .zip(&entry.source_authors)
                .all(|(source, author)| &source.sender == author)
        {
            return Err(RunError::Forbidden);
        }
        Ok(())
    }
}

fn find_replay<'a>(
    runs: &'a HashMap<String, MemoryRun>,
    room_id: &str,
    actor: &RunActor,
    key: &str,
    fingerprint: &[u8; 32],
    now: i64,
) -> Result<Option<&'a MemoryRun>, RunError> {
    let entry = runs.values().find(|entry| {
        entry.run.room_id == room_id
            && entry.run.invoked_by == actor.member_id
            && entry.replay_key == key
            && !entry.run.expired(now)
    });
    match entry {
        Some(entry) if &entry.fingerprint == fingerprint => Ok(Some(entry)),
        Some(_) => Err(RunError::Conflict),
        None => Ok(None),
    }
}

fn expire_runs(runs: &mut HashMap<String, MemoryRun>, now: i64, recover: bool) {
    runs.retain(|_, entry| !entry.run.expired(now));
    for entry in runs
        .values_mut()
        .filter(|entry| !entry.run.status.terminal())
    {
        if recover || entry.run.past_deadline(now) {
            let error = if recover {
                RunError::Interrupted
            } else {
                RunError::Timeout
            };
            entry.run.finish(RunStatus::Failed, Some(error.code()), now);
        }
    }
}

#[async_trait]
impl RunRepository for MemoryRunRepository {
    async fn replay(
        &self,
        room_id: &str,
        actor: &RunActor,
        key: &str,
        fingerprint: &[u8; 32],
        now: i64,
    ) -> Result<Option<AgentRun>, RunError> {
        let runs = self.runs.lock().await;
        let now = now.max(now_millis());
        self.authorize(room_id, actor, now).await?;
        let Some(entry) = find_replay(&runs, room_id, actor, key, fingerprint, now)? else {
            return Ok(None);
        };
        self.check_sources(entry, actor).await?;
        Ok(Some(entry.run.clone()))
    }

    async fn accept(&self, admission: RunAdmission) -> Result<Admission, RunError> {
        let RunAdmission {
            run,
            actor,
            replay_key,
            fingerprint,
            sources,
        } = admission;
        let mut runs = self.runs.lock().await;
        let now = now_millis();
        self.authorize(&run.room_id, &actor, now).await?;
        expire_runs(&mut runs, now, false);
        if let Some(replayed) =
            find_replay(&runs, &run.room_id, &actor, &replay_key, &fingerprint, now)?
        {
            self.check_sources(replayed, &actor).await?;
            return Ok(Admission::Replay(replayed.run.clone()));
        }
        let mut active = runs.values().filter(|entry| !entry.run.status.terminal());
        if runs.len() >= RETAINED_RUN_LIMIT
            || active.clone().count() >= ACTIVE_RUN_LIMIT
            || active.any(|entry| entry.run.room_id == run.room_id)
        {
            return Err(RunError::Capacity);
        }
        if !sources.is_empty() {
            let current = self
                .rooms
                .agent_source_messages(
                    &run.room_id,
                    &actor.member_id,
                    &run.source_message_ids,
                    sources.len(),
                )
                .await
                .map_err(room_error)?;
            if current.len() != sources.len()
                || !current.iter().zip(&sources).all(|(message, reference)| {
                    message.id == reference.message_id
                        && message.sender == reference.author
                        && <[u8; 32]>::from(Sha256::digest(message.text.as_bytes()))
                            == reference.content_digest
                })
            {
                return Err(RunError::Forbidden);
            }
        }
        let accepted_at = now_millis();
        if accepted_at.div_euclid(1000) >= actor.expires_at {
            return Err(RunError::Forbidden);
        }
        if run.past_deadline(accepted_at) {
            return Err(RunError::Timeout);
        }
        let entry = MemoryRun {
            run: run.clone(),
            replay_key,
            fingerprint,
            source_authors: sources.into_iter().map(|source| source.author).collect(),
        };
        runs.insert(run.id.clone(), entry);
        Ok(Admission::New(run))
    }

    async fn read(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        now: i64,
    ) -> Result<AgentRun, RunError> {
        let runs = self.runs.lock().await;
        let now = now.max(now_millis());
        self.authorize(room_id, actor, now).await?;
        let entry = runs
            .get(id)
            .filter(|entry| entry.run.room_id == room_id && !entry.run.expired(now))
            .ok_or(RunError::NotFound)?;
        self.check_sources(entry, actor).await?;
        Ok(entry.run.clone())
    }

    async fn worker_active(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        now: i64,
    ) -> Result<bool, RunError> {
        let runs = self.runs.lock().await;
        let now = now.max(now_millis());
        let entry = runs
            .get(id)
            .filter(|entry| entry.run.room_id == room_id && entry.run.invoked_by == actor.member_id)
            .ok_or(RunError::NotFound)?;
        if entry.run.status.terminal() {
            return Ok(false);
        }
        self.authorize(room_id, actor, now).await?;
        self.check_sources(entry, actor).await?;
        let now = now.max(now_millis());
        if now.div_euclid(1000) >= actor.expires_at {
            return Err(RunError::Forbidden);
        }
        if entry.run.past_deadline(now) {
            return Err(RunError::Timeout);
        }
        Ok(true)
    }

    async fn mutate(
        &self,
        room_id: &str,
        id: &str,
        actor: &RunActor,
        mutation: RunMutation,
        now: i64,
    ) -> Result<Mutation, RunError> {
        let mut runs = self.runs.lock().await;
        let now = now.max(now_millis());
        if !matches!(mutation, RunMutation::Fail(_)) {
            self.authorize(room_id, actor, now).await?;
        }
        let entry = runs
            .get_mut(id)
            .filter(|entry| entry.run.room_id == room_id && !entry.run.expired(now))
            .ok_or(RunError::NotFound)?;
        match mutation {
            RunMutation::Cancel if entry.run.invoked_by != actor.member_id => {
                self.rooms
                    .authorize(room_id, &actor.member_id, true)
                    .await
                    .map_err(room_error)?;
            }
            RunMutation::Cancel => {}
            _ if entry.run.invoked_by != actor.member_id => return Err(RunError::Forbidden),
            RunMutation::Fail(_) => {}
            _ if !entry.run.status.terminal() => self.check_sources(entry, actor).await?,
            _ => {}
        }
        let now = now.max(now_millis());
        if !matches!(mutation, RunMutation::Fail(_)) && now.div_euclid(1000) >= actor.expires_at {
            return Err(RunError::Forbidden);
        }
        if entry.run.expired(now) {
            return Err(RunError::NotFound);
        }
        let changed = mutation.apply(&mut entry.run, now)?;
        Ok(Mutation {
            run: entry.run.clone(),
            changed,
        })
    }

    async fn maintain(&self, now: i64, recover: bool) -> Result<(), RunError> {
        expire_runs(&mut *self.runs.lock().await, now, recover);
        Ok(())
    }

    async fn export_subject(
        &self,
        member_id: &str,
        now: i64,
    ) -> Result<Vec<RunSubjectRecord>, RunError> {
        let runs = self.runs.lock().await;
        let now = now.max(now_millis());
        let actor = RunActor {
            member_id: member_id.to_string(),
            expires_at: i64::MAX,
        };
        let mut records = Vec::new();
        for entry in runs
            .values()
            .filter(|entry| entry.run.invoked_by == member_id && !entry.run.expired(now))
        {
            match self.authorize(&entry.run.room_id, &actor, now).await {
                Ok(()) => {}
                Err(RunError::Forbidden | RunError::NotFound) => continue,
                Err(error) => return Err(error),
            }
            match self.check_sources(entry, &actor).await {
                Ok(()) => records.push(RunSubjectRecord::from(&entry.run)),
                Err(RunError::Forbidden) => {}
                Err(error) => return Err(error),
            }
        }
        records.sort_unstable_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        Ok(records)
    }

    async fn purge_subject(&self, member_id: &str) -> Result<u64, RunError> {
        let mut runs = self.runs.lock().await;
        let before = runs.len();
        runs.retain(|_, entry| {
            entry.run.invoked_by != member_id
                && !entry
                    .source_authors
                    .iter()
                    .any(|author| author == member_id)
        });
        Ok((before - runs.len()) as u64)
    }

    async fn purge_room(&self, room_id: &str) -> Result<u64, RunError> {
        let mut runs = self.runs.lock().await;
        let before = runs.len();
        runs.retain(|_, entry| entry.run.room_id != room_id);
        Ok((before - runs.len()) as u64)
    }
}
