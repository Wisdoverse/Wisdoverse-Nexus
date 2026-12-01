use sha2::{Digest, Sha256};

use crate::agent_runs::{
    domain::{AgentRun, RunError, RunStatus, Usage},
    postgres::SqlxAgentRunRepository,
    repository::{Admission, RunAdmission, RunMutation, RunRepository, SourceReference},
    RunActor,
};
use crate::rooms::application::AgentRunDeletion;

use super::*;

async fn fixture() -> Fixture {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    fixture
}

fn actor(member_id: &str) -> RunActor {
    RunActor {
        member_id: member_id.to_string(),
        expires_at: time::OffsetDateTime::now_utc().unix_timestamp() + 300,
    }
}

fn admission(
    room: &Room,
    subject: &RunActor,
    key: &str,
    sources: Vec<SourceReference>,
) -> RunAdmission {
    let now = time::OffsetDateTime::now_utc();
    let now_ms = now.unix_timestamp() * 1_000 + i64::from(now.millisecond());
    let mut run = AgentRun {
        contract_version: "1.0".to_string(),
        id: format!("run_{}", Uuid::new_v4().simple()),
        room_id: room.id.clone(),
        invoked_by: subject.member_id.clone(),
        agent_id: "nexis:ai:room-assistant".to_string(),
        agent_name: "Room Assistant".to_string(),
        trace_id: Uuid::new_v4().to_string(),
        status: RunStatus::Queued,
        answer: String::new(),
        source_message_ids: sources
            .iter()
            .map(|source| source.message_id.clone())
            .collect(),
        usage: Usage::default(),
        max_output_tokens: 1024,
        max_output_bytes: 1024,
        deadline_ms: 60_000,
        created_at: now_ms,
        finished_at: None,
        latency_ms: None,
        error_code: None,
        events: Vec::new(),
    };
    run.event("queued", None, now_ms);
    RunAdmission {
        run,
        actor: subject.clone(),
        replay_key: key.to_string(),
        fingerprint: [13; 32],
        sources,
    }
}

async fn accepted(repository: &SqlxAgentRunRepository, command: RunAdmission) -> AgentRun {
    let Admission::New(run) = repository.accept(command).await.unwrap() else {
        panic!("expected a new run");
    };
    run
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn recovers_after_writer_session_loss_without_interrupting_a_live_writer() {
    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let room = owned_room(&rooms).await;
    let subject = actor("owner");
    let repo = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    let observer = SqlxAgentRunRepository::observer(fixture.pool.clone());
    let command = admission(&room, &subject, "retry-key\0exact", vec![]);
    let run = accepted(&repo, command.clone()).await;
    repo.mutate(&room.id, &run.id, &subject, RunMutation::Start, 0)
        .await
        .unwrap();
    let text = "phase\0雪";
    repo.mutate(
        &room.id,
        &run.id,
        &subject,
        RunMutation::Delta(text.to_string()),
        0,
    )
    .await
    .unwrap();

    assert!(matches!(
        SqlxAgentRunRepository::start(fixture.pool.clone()).await,
        Err(RunError::StorageUnavailable)
    ));
    observer.maintain(0, true).await.unwrap();
    let live = observer.read(&room.id, &run.id, &subject, 0).await.unwrap();
    assert_eq!(live.status, RunStatus::Running);

    let terminated: bool = sqlx::query_scalar(
        "SELECT pg_terminate_backend(pid, 5000) FROM pg_locks
         WHERE locktype = 'advisory' AND mode = 'ExclusiveLock' AND granted AND objsubid = 1
           AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
           AND classid::BIGINT = (hashtextextended(current_schema()::TEXT, 13131674330006) >> 32) & 4294967295
           AND objid::BIGINT = hashtextextended(current_schema()::TEXT, 13131674330006) & 4294967295",
    )
    .fetch_one(&fixture.pool).await.unwrap();
    assert!(terminated);
    let replacement = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    assert!(matches!(
        repo.ready().await,
        Err(RunError::StorageUnavailable)
    ));
    replacement.maintain(0, true).await.unwrap();
    let Admission::Replay(replayed) = replacement.accept(command.clone()).await.unwrap() else {
        panic!("expected retained replay");
    };
    assert_eq!(replayed.id, run.id);
    assert_eq!(replayed.status, RunStatus::Failed);
    assert_eq!(replayed.error_code.as_deref(), Some("AGENT_INTERRUPTED"));
    assert_eq!(replayed.answer, text);
    assert_eq!(
        replayed
            .events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    assert!(!replacement
        .worker_active(&room.id, &run.id, &subject, 0)
        .await
        .unwrap());
    assert!(matches!(
        observer
            .replay(&room.id, &subject, &command.replay_key, &[91; 32], 0)
            .await,
        Err(RunError::Conflict)
    ));
    rooms
        .invite_member(InviteMemberCommand {
            room_id: room.id.clone(),
            member_id: "guest".to_string(),
        })
        .await
        .unwrap();
    assert!(observer
        .replay(
            &room.id,
            &actor("guest"),
            &command.replay_key,
            &command.fingerprint,
            0
        )
        .await
        .unwrap()
        .is_none());

    drop(repo);
    drop(replacement);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn erases_runs_for_actors_sources_and_owned_rooms_in_one_transaction() {
    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let repository = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    let owner = actor("owner");
    let subject = actor("source-author");
    let source_room = owned_room(&rooms).await;
    let subject_room = rooms
        .create_room(CreateRoomCommand {
            name: "Subject room".to_string(),
            creator_id: Some(subject.member_id.clone()),
            topic: None,
            #[cfg(feature = "multi-tenant")]
            tenant_id: None,
        })
        .await
        .unwrap();
    let actor_room = owned_room(&rooms).await;
    for (room_id, member_id) in [
        (&source_room.id, &subject.member_id),
        (&actor_room.id, &subject.member_id),
        (&subject_room.id, &owner.member_id),
    ] {
        rooms
            .invite_member(InviteMemberCommand {
                room_id: room_id.clone(),
                member_id: member_id.clone(),
            })
            .await
            .unwrap();
    }
    let text = "synthetic source\0雪";
    let source = rooms
        .send_authorized_message(
            SendMessageCommand {
                room_id: source_room.id.clone(),
                sender: subject.member_id.clone(),
                text: text.to_string(),
                reply_to: None,
            },
            None,
        )
        .await
        .unwrap();
    let reference = SourceReference {
        message_id: source.id,
        author: source.sender,
        content_digest: Sha256::digest(text.as_bytes()).into(),
    };
    let source_admission = admission(&source_room, &owner, "source-run", vec![reference]);
    let source_run = accepted(&repository, source_admission.clone()).await;
    let owner_room_run = accepted(
        &repository,
        admission(&subject_room, &owner, "room-run", vec![]),
    )
    .await;
    let actor_run = accepted(
        &repository,
        admission(&actor_room, &subject, "actor-run", vec![]),
    )
    .await;
    assert_eq!(
        repository
            .export_subject(&owner.member_id, 0)
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        repository
            .export_subject(&subject.member_id, 0)
            .await
            .unwrap()[0]
            .id,
        actor_run.id
    );

    let result = rooms.delete_member_data(&subject.member_id).await.unwrap();
    assert!(matches!(result.agent_runs, AgentRunDeletion::Committed(3)));
    assert!(repository
        .export_subject(&owner.member_id, 0)
        .await
        .unwrap()
        .is_empty());
    assert!(matches!(
        repository
            .read(&source_room.id, &source_run.id, &owner, 0)
            .await,
        Err(RunError::NotFound)
    ));
    assert!(matches!(
        repository
            .read(&subject_room.id, &owner_room_run.id, &owner, 0)
            .await,
        Err(RunError::NotFound)
    ));
    assert!(matches!(
        repository
            .mutate(
                &actor_room.id,
                &actor_run.id,
                &subject,
                RunMutation::Fail(RunError::Timeout),
                0
            )
            .await,
        Err(RunError::NotFound)
    ));
    assert!(matches!(
        repository.accept(source_admission).await,
        Err(RunError::Forbidden)
    ));
    let retained: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM agent_runs), (SELECT COUNT(*) FROM agent_run_sources)",
    )
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(retained, (0, 0));

    let history = rooms.get_room(&source_room.id).await.unwrap();
    let redacted = &history.messages[0];
    let room_run = accepted(
        &repository,
        admission(
            &source_room,
            &owner,
            "room-delete",
            vec![SourceReference {
                message_id: redacted.id.clone(),
                author: redacted.sender.clone(),
                content_digest: Sha256::digest(redacted.text.as_bytes()).into(),
            }],
        ),
    )
    .await;
    rooms.delete_room(&source_room.id).await.unwrap();
    assert!(matches!(
        repository
            .read(&source_room.id, &room_run.id, &owner, 0)
            .await,
        Err(RunError::NotFound)
    ));
    drop(repository);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn publishes_only_committed_agent_mutations_and_purges_idle_expired_records() {
    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let room = owned_room(&rooms).await;
    let subject = actor("owner");
    let repo = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    let observer = SqlxAgentRunRepository::observer(fixture.pool.clone());
    let command = admission(&room, &subject, "retry-expiry", vec![]);
    let run = accepted(&repo, command.clone()).await;
    sqlx::raw_sql(
        "CREATE FUNCTION reject_agent_commit() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'forced commit rejection';
         END; $$;
         CREATE CONSTRAINT TRIGGER reject_agent_commit
             AFTER UPDATE ON agent_runs DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
             EXECUTE FUNCTION reject_agent_commit();",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();
    assert!(matches!(
        repo.mutate(&room.id, &run.id, &subject, RunMutation::Start, 0)
            .await,
        Err(RunError::StorageUnavailable)
    ));
    let visible = observer.read(&room.id, &run.id, &subject, 0).await.unwrap();
    assert_eq!(visible.status, RunStatus::Queued);
    assert_eq!(visible.events.len(), 1);
    sqlx::query("DROP TRIGGER reject_agent_commit ON agent_runs")
        .execute(&fixture.pool)
        .await
        .unwrap();
    let started = repo
        .mutate(&room.id, &run.id, &subject, RunMutation::Start, 0)
        .await
        .unwrap();
    assert_eq!(started.run.events.last().unwrap().sequence, 2);
    let cancelled = repo
        .mutate(&room.id, &run.id, &subject, RunMutation::Cancel, 0)
        .await
        .unwrap();
    assert_eq!(cancelled.run.status, RunStatus::Cancelled);
    sqlx::query("UPDATE agent_runs SET finished_at = statement_timestamp() - INTERVAL '61 minutes' WHERE id = $1")
        .bind(&run.id).execute(&fixture.pool).await.unwrap();
    assert!(matches!(
        observer.read(&room.id, &run.id, &subject, 0).await,
        Err(RunError::NotFound)
    ));
    observer.maintain(0, false).await.unwrap();
    let retained: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs")
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(retained, 0);
    let mut reused = command;
    reused.run.id = format!("run_{}", Uuid::new_v4().simple());
    let accepted = accepted(&repo, reused).await;
    assert_ne!(accepted.id, run.id);
    drop(repo);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn enforces_room_and_global_agent_capacity() {
    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let repo = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    let subject = actor("owner");
    let room = owned_room(&rooms).await;
    let first = accepted(&repo, admission(&room, &subject, "first", vec![])).await;
    assert!(matches!(
        repo.accept(admission(&room, &subject, "second", vec![]))
            .await,
        Err(RunError::Capacity)
    ));
    for _ in 0..3 {
        let another = owned_room(&rooms).await;
        accepted(&repo, admission(&another, &subject, "first", vec![])).await;
    }
    let another = owned_room(&rooms).await;
    assert!(matches!(
        repo.accept(admission(&another, &subject, "first", vec![]))
            .await,
        Err(RunError::Capacity)
    ));
    repo.mutate(&room.id, &first.id, &subject, RunMutation::Cancel, 0)
        .await
        .unwrap();
    let admitted = accepted(&repo, admission(&another, &subject, "first", vec![])).await;
    assert_eq!(admitted.room_id, another.id);
    drop(repo);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn existing_run_mutations_do_not_wait_for_unrelated_room_writes() {
    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let subject = actor("owner");
    let room = owned_room(&rooms).await;
    let other_room = owned_room(&rooms).await;
    let repo = SqlxAgentRunRepository::start(fixture.pool.clone())
        .await
        .unwrap();
    let run = accepted(&repo, admission(&room, &subject, "run-key", vec![])).await;
    repo.mutate(&room.id, &run.id, &subject, RunMutation::Start, 0)
        .await
        .unwrap();

    let mut room_write = fixture.pool.begin().await.unwrap();
    sqlx::query("SELECT nexis_lock_room_writes()")
        .execute(&mut *room_write)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM rooms WHERE id = $1 FOR UPDATE")
        .bind(&other_room.id)
        .execute(&mut *room_write)
        .await
        .unwrap();
    let change = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        repo.mutate(
            &room.id,
            &run.id,
            &subject,
            RunMutation::Delta("continued".to_string()),
            0,
        ),
    )
    .await
    .expect("an established agent run does not need the room write lock")
    .unwrap();
    assert_eq!(change.run.answer, "continued");
    assert_eq!(change.run.events.last().unwrap().sequence, 3);

    room_write.rollback().await.unwrap();
    drop(repo);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn rolls_back_admission_when_source_insert_wait_crosses_cutoff() {
    use std::time::Duration;

    let fixture = fixture().await;
    let rooms = fixture.rooms();
    let repo = Arc::new(
        SqlxAgentRunRepository::start(fixture.pool.clone())
            .await
            .unwrap(),
    );
    let room = owned_room(&rooms).await;
    let message = rooms
        .send_authorized_message(
            SendMessageCommand {
                room_id: room.id.clone(),
                sender: "owner".to_string(),
                text: "synthetic source".to_string(),
                reply_to: None,
            },
            None,
        )
        .await
        .unwrap();
    let source = SourceReference {
        message_id: message.id,
        author: message.sender,
        content_digest: Sha256::digest(message.text.as_bytes()).into(),
    };

    for actor_cutoff in [false, true] {
        let mut blocker = fixture.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE agent_run_sources IN SHARE MODE")
            .execute(&mut *blocker)
            .await
            .unwrap();
        let before: i64 = sqlx::query_scalar(
            "SELECT trunc(extract(epoch FROM clock_timestamp()) * 1000)::BIGINT",
        )
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
        let mut subject = actor("owner");
        if actor_cutoff {
            subject.expires_at = before.div_euclid(1000) + 4;
        }
        let mut command = admission(&room, &subject, "blocked-source", vec![source.clone()]);
        command.run.created_at = before;
        if !actor_cutoff {
            command.run.deadline_ms = 3500;
        }
        let writer = repo.clone();
        let pending = tokio::spawn(async move { writer.accept(command).await });
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS (
                        SELECT 1 FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
                        WHERE NOT l.granted AND l.mode = 'RowExclusiveLock'
                          AND c.relname = 'agent_run_sources'
                          AND c.relnamespace = current_schema()::regnamespace
                    )",
                )
                .fetch_one(&fixture.pool)
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the insert must be waiting before the cutoff");
        let cutoff = if actor_cutoff {
            subject.expires_at * 1000
        } else {
            before + 3500
        };
        sqlx::query(
            "SELECT pg_sleep(GREATEST(
                 0, $1::DOUBLE PRECISION / 1000 - extract(epoch FROM clock_timestamp())
             ) + 0.01)",
        )
        .bind(cutoff)
        .execute(&fixture.pool)
        .await
        .unwrap();
        blocker.rollback().await.unwrap();
        let result = pending.await.unwrap();
        if actor_cutoff {
            assert!(matches!(result, Err(RunError::Forbidden)));
        } else {
            assert!(matches!(result, Err(RunError::Timeout)));
        }
        let committed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
        assert_eq!(committed, 0);
    }

    drop(repo);
    fixture.clean().await;
}
