use std::sync::Arc;

use sqlx::postgres::PgConnectOptions;
use uuid::Uuid;

use crate::rooms::{
    CreateRoomCommand, InviteMemberCommand, Room, RoomApplication, RoomCommandError,
    SendMessageCommand, SqlxRoomRepository,
};

use super::*;

const SCHEMA_PREFIX: &str = "rooms_test_";

struct Fixture {
    admin: PgPool,
    pool: PgPool,
    options: PgConnectOptions,
    schema_id: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        let url = std::env::var("NEXIS_TEST_DATABASE_URL").expect("set NEXIS_TEST_DATABASE_URL");
        let admin = init_pool(&url).await.expect("connect to the test database");
        let schema_id = Uuid::new_v4();
        let schema = format!("{SCHEMA_PREFIX}{}", schema_id.simple());
        // The identifier contains a fixed prefix and hexadecimal digits from a UUID.
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin)
            .await
            .unwrap();
        let options = url
            .parse::<PgConnectOptions>()
            .unwrap()
            .options([("search_path", &schema)]);
        let pool = PgPoolOptions::new()
            .connect_with(options.clone())
            .await
            .unwrap();
        Self {
            admin,
            pool,
            options,
            schema_id,
        }
    }

    async fn clean(self) {
        self.pool.close().await;
        let schema = format!("{SCHEMA_PREFIX}{}", self.schema_id.simple());
        // Drop the same fixture schema using its UUID-derived identifier.
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&self.admin)
            .await
            .unwrap();
    }

    fn rooms(&self) -> RoomApplication {
        RoomApplication::new(Arc::new(SqlxRoomRepository::new(self.pool.clone())))
    }
}

async fn owned_room(rooms: &RoomApplication) -> Room {
    rooms
        .create_room(CreateRoomCommand {
            name: "Synthetic".to_string(),
            creator_id: Some("owner".to_string()),
            topic: None,
            #[cfg(feature = "multi-tenant")]
            tenant_id: None,
        })
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn migrates_confirmed_legacy_plaintext_and_rejects_tenant_data() {
    let fixture = Fixture::new().await;
    for migration in [
        include_str!("../../migrations/0001_initial.sql"),
        include_str!("../../migrations/0002_add_tenant_id.sql"),
        include_str!("../../migrations/0003_multi_tenant_schema.sql"),
        include_str!("../../migrations/0004_room_domain_contract.sql"),
    ] {
        sqlx::raw_sql(migration)
            .execute(&fixture.pool)
            .await
            .unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO rooms (id, name, creator_id, topic, created_at)
         VALUES ('legacy', 'Legacy', 'owner', 'topic', TIMESTAMPTZ '2026-03-04 11:00:00.123456+01');
         INSERT INTO room_members (room_id, member_id) VALUES ('legacy', 'member');
         INSERT INTO messages (id, room_id, sender_id, content, reply_to) VALUES
             ('b', 'legacy', 'member', 'second', 'a'), ('a', 'legacy', 'owner', ' first ', NULL);",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();

    assert!(matches!(
        initialize_schema_with_legacy_plaintext(&fixture.pool, false).await,
        Err(RepositoryError::Migration(_))
    ));
    sqlx::query("UPDATE rooms SET tenant_id = 'other'")
        .execute(&fixture.pool)
        .await
        .unwrap();
    assert!(matches!(
        initialize_schema_with_legacy_plaintext(&fixture.pool, true).await,
        Err(RepositoryError::Migration(_))
    ));
    let unchanged: (String, String) = sqlx::query_as(
        "SELECT rooms.tenant_id, messages.content FROM rooms, messages WHERE messages.id = 'a'",
    )
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(unchanged, ("other".to_string(), " first ".to_string()));

    sqlx::query("UPDATE rooms SET tenant_id = NULL")
        .execute(&fixture.pool)
        .await
        .unwrap();
    initialize_schema_with_legacy_plaintext(&fixture.pool, true)
        .await
        .unwrap();
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    let created_at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT created_at FROM rooms WHERE id = 'legacy'")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    let expected = time::OffsetDateTime::parse(
        "2026-03-04T10:00:00.123456Z",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(created_at, expected);
    assert_eq!(created_at.offset(), time::UtcOffset::UTC);

    let rooms = fixture.rooms();
    rooms.authorize("legacy", "member", false).await.unwrap();
    rooms.authorize("legacy", "owner", true).await.unwrap();
    let history = rooms.get_room("legacy").await.unwrap();
    assert_eq!(history.room.topic.as_deref(), Some("topic"));
    assert_eq!(
        history
            .messages
            .iter()
            .map(|msg| msg.id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(history.messages[0].text, " first ");
    assert_eq!(history.messages[1].reply_to.as_deref(), Some("a"));
    assert_eq!(
        rooms
            .agent_source_messages("legacy", "member", &[], 1)
            .await
            .unwrap(),
        history.messages[1..],
    );
    let chosen = rooms
        .agent_source_messages("legacy", "owner", &["b".into(), "a".into()], 2)
        .await
        .unwrap();
    assert_eq!(
        chosen.iter().map(|msg| msg.id.as_str()).collect::<Vec<_>>(),
        ["b", "a"]
    );
    assert!(matches!(
        rooms
            .agent_source_messages("legacy", "member", &["missing".into()], 1)
            .await,
        Err(RoomCommandError::Validation(_))
    ));
    assert_eq!(
        rooms
            .agent_source_messages("legacy", "outsider", &[], 1)
            .await,
        Err(RoomCommandError::Forbidden)
    );
    rooms.delete_room("legacy").await.unwrap();
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn paginates_visible_rooms_with_explicit_invitation_counts() {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO rooms (id, name, creator_id, topic, created_at) VALUES
             ('c', 'Overlap', 'owner', 'Planning', '2026-03-02 00:00:00+00'),
             ('b', 'Owned', 'owner', NULL, '2026-03-02 00:00:00+00'),
             ('a', 'Invited', 'other', 'Delivery', '2026-03-03 00:00:00+00'),
             ('z', 'Hidden', 'other', NULL, '2026-03-01 00:00:00+00');
         INSERT INTO room_members (room_id, member_id) VALUES
             ('c', 'owner'), ('c', 'member'), ('a', 'member');",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();

    let rooms = fixture.rooms();
    let all = [
        ("z", "Hidden", None, Some(0)),
        ("b", "Owned", None, Some(0)),
        ("c", "Overlap", Some("Planning"), Some(2)),
        ("a", "Invited", Some("Delivery"), Some(1)),
    ];
    for (caller, visible) in [
        (None, &all[..]),
        (Some("owner"), &all[1..3]),
        (Some("member"), &all[2..]),
        (Some("outsider"), &all[..0]),
    ] {
        for offset in 0..=all.len() + 1 {
            for limit in [0, 1, 2, all.len()] {
                let page = match caller {
                    Some(member_id) => rooms.list_rooms_for(member_id, limit, offset).await,
                    None => rooms.list_rooms(limit, offset).await,
                }
                .unwrap();
                let expected: Vec<_> = visible.iter().copied().skip(offset).take(limit).collect();
                let actual: Vec<_> = page
                    .rooms
                    .iter()
                    .map(|room| {
                        (
                            room.id.as_str(),
                            room.name.as_str(),
                            room.topic.as_deref(),
                            room.member_count,
                        )
                    })
                    .collect();
                assert_eq!(
                    (page.total, actual),
                    (visible.len(), expected),
                    "caller={caller:?}, limit={limit}, offset={offset}"
                );
            }
        }
    }
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn commits_retries_once_across_connections_and_reuses_keys_after_expiry() {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    let rooms = fixture.rooms();
    let room = owned_room(&rooms).await;
    rooms
        .invite_member(InviteMemberCommand {
            room_id: room.id.clone(),
            member_id: "member".to_string(),
        })
        .await
        .unwrap();
    let command = SendMessageCommand {
        room_id: room.id.clone(),
        sender: "member".to_string(),
        text: "  exact\0雪\n".to_string(),
        reply_to: None,
    };
    let key = Some("retry\0key".to_string());
    let owner_page = rooms.list_rooms_for("owner", 1, 0).await.unwrap();
    assert_eq!(owner_page.total, 1);
    assert_eq!(owner_page.rooms[0].id, room.id);
    let member_page = rooms.list_rooms_for("member", 1, 0).await.unwrap();
    assert_eq!(member_page.total, 1);
    assert_eq!(member_page.rooms[0].member_count, Some(1));
    for (member_id, offset, total) in [("other", 0, 0), ("member", 1, 1)] {
        let empty_page = rooms.list_rooms_for(member_id, 1, offset).await.unwrap();
        assert!(empty_page.rooms.is_empty());
        assert_eq!(empty_page.total, total);
    }

    let separate_pool = PgPoolOptions::new()
        .connect_with(fixture.options.clone())
        .await
        .unwrap();
    let separate = RoomApplication::new(Arc::new(SqlxRoomRepository::new(separate_pool.clone())));
    let mut first_events = rooms.subscribe();
    let mut second_events = separate.subscribe();
    let (first, second) = tokio::join!(
        rooms.send_authorized_message(command.clone(), key.clone()),
        separate.send_authorized_message(command.clone(), key.clone()),
    );
    let first = first.unwrap();
    assert_eq!(first, second.unwrap());
    assert_eq!(first.text, command.text);
    assert_ne!(
        first_events.try_recv().is_ok(),
        second_events.try_recv().is_ok()
    );
    assert_eq!(
        rooms.get_room(&room.id).await.unwrap().messages.as_slice(),
        std::slice::from_ref(&first)
    );
    drop(separate);
    separate_pool.close().await;

    let reopened = fixture.rooms();
    let mut changed = command.clone();
    changed.reply_to = Some(first.id.clone());
    assert_eq!(
        reopened
            .send_message_idempotent(changed.clone(), key.clone())
            .await,
        Err(RoomCommandError::Conflict),
    );
    sqlx::query(
        "UPDATE room_message_retries SET accepted_at = clock_timestamp() - INTERVAL '61 minutes'",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();
    let reply = reopened
        .send_message_idempotent(changed, key.clone())
        .await
        .unwrap();
    assert_ne!(first.id, reply.id);
    let export = reopened.export_member_data("member").await.unwrap();
    assert_eq!(
        export
            .messages
            .iter()
            .map(|record| &record.message)
            .collect::<Vec<_>>(),
        [&first, &reply]
    );
    assert_eq!(
        reopened
            .delete_member_data("member")
            .await
            .unwrap()
            .messages,
        2
    );
    assert_eq!(
        reopened.authorize(&room.id, "member", false).await,
        Err(RoomCommandError::Forbidden),
    );
    let retries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM room_message_retries")
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(retries, 0);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn failure_at_commit_preserves_key_and_emits_no_event() {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION reject_synthetic_payload() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF NEW.content_bytes = convert_to('fail at commit', 'UTF8') THEN
                 RAISE EXCEPTION 'forced commit rejection';
             END IF;
             RETURN NEW;
         END; $$;
         CREATE CONSTRAINT TRIGGER reject_synthetic_payload
             AFTER INSERT ON messages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
             EXECUTE FUNCTION reject_synthetic_payload();",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();

    let rooms = fixture.rooms();
    let room = owned_room(&rooms).await;
    let mut command = SendMessageCommand {
        room_id: room.id.clone(),
        sender: "owner".to_string(),
        text: "fail at commit".to_string(),
        reply_to: None,
    };
    let mut events = rooms.subscribe();
    let retry_key = Some("failed-write-key".to_string());
    assert_eq!(
        rooms
            .send_message_idempotent(command.clone(), retry_key.clone())
            .await,
        Err(RoomCommandError::ServiceUnavailable),
    );
    assert!(events.try_recv().is_err());
    assert!(rooms.get_room(&room.id).await.unwrap().messages.is_empty());

    command.text = "successful retry".to_string();
    let saved = rooms
        .send_message_idempotent(command, retry_key)
        .await
        .unwrap();
    assert_eq!(events.try_recv().unwrap().message, saved);
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn membership_revocation_and_network_writes_have_a_serial_outcome() {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    let rooms = fixture.rooms();
    let concurrent = fixture.rooms();
    for keyed in [false, true] {
        for before in 0..=3 {
            for race_end in before..=3 {
                let member = format!("member-{keyed}-{before}-{race_end}");
                let room = owned_room(&rooms).await;
                rooms
                    .invite_member(InviteMemberCommand {
                        room_id: room.id.clone(),
                        member_id: member.clone(),
                    })
                    .await
                    .unwrap();
                rooms.authorize(&room.id, &member, false).await.unwrap();

                let command = |index| SendMessageCommand {
                    room_id: room.id.clone(),
                    sender: member.clone(),
                    text: format!("Synthetic content {index}"),
                    reply_to: None,
                };
                let send = |index| {
                    concurrent.send_authorized_message(
                        command(index),
                        keyed.then(|| format!("retry-{index}")),
                    )
                };

                let mut successful_ids = std::collections::BTreeSet::new();
                for index in 0..before {
                    let message = send(index).await.unwrap();
                    assert!(successful_ids.insert(message.id), "{member}, send {index}");
                }
                let (racing, deletion) = tokio::join!(
                    futures::future::join_all((before..race_end).map(send)),
                    rooms.delete_member_data(&member),
                );
                for (index, result) in (before..race_end).zip(racing) {
                    match result {
                        Ok(message) => {
                            assert!(successful_ids.insert(message.id), "{member}, send {index}");
                        }
                        Err(error) => {
                            assert_eq!(
                                error,
                                RoomCommandError::Forbidden,
                                "{member}, send {index}"
                            );
                        }
                    }
                }
                let deletion = deletion.unwrap();
                assert_eq!(
                    deletion.messages,
                    i64::try_from(successful_ids.len()).unwrap(),
                    "{member}"
                );
                for index in race_end..3 {
                    assert_eq!(
                        send(index).await,
                        Err(RoomCommandError::Forbidden),
                        "{member}, send {index}"
                    );
                }
                let export = rooms.export_member_data(&member).await.unwrap();
                assert!(export.messages.is_empty(), "{member}");
                assert!(export.rooms.is_empty(), "{member}");
                assert_eq!(
                    concurrent
                        .send_authorized_message(command(3), Some("after-deletion".to_string()))
                        .await,
                    Err(RoomCommandError::Forbidden),
                    "{member}"
                );

                let history = rooms.get_room(&room.id).await.unwrap();
                for message in history.messages {
                    assert_eq!(message.sender, "[deleted]", "{member}");
                    assert!(
                        successful_ids.remove(&message.id),
                        "{member}: {}",
                        message.id
                    );
                }
                assert!(successful_ids.is_empty(), "{member}: {successful_ids:?}");
            }
        }
    }
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn enforces_retry_capacity_across_connections() {
    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    let rooms = fixture.rooms();
    let another = fixture.rooms();
    let room = owned_room(&rooms).await;
    sqlx::query(
        "WITH seeded AS (
             INSERT INTO messages (id, room_id, sender_id, content_bytes)
             SELECT 'fixture-' || number, $1, 'owner', convert_to('fixture', 'UTF8')
             FROM generate_series(1, 9999) AS number RETURNING id
         )
         INSERT INTO room_message_retries (room_id, sender_id, client_message_id, message_id)
         SELECT $1, 'owner', convert_to(id, 'UTF8'), id FROM seeded",
    )
    .bind(&room.id)
    .execute(&fixture.pool)
    .await
    .unwrap();

    let command = SendMessageCommand {
        room_id: room.id,
        sender: "owner".to_string(),
        text: "fixture".to_string(),
        reply_to: None,
    };
    let (first, second) = tokio::join!(
        rooms.send_authorized_message(command.clone(), Some("fresh-a".to_string())),
        another.send_authorized_message(command.clone(), Some("fresh-b".to_string())),
    );
    assert!(matches!(
        (first, second),
        (Ok(_), Err(RoomCommandError::ServiceUnavailable))
            | (Err(RoomCommandError::ServiceUnavailable), Ok(_))
    ));
    let replay = another
        .send_authorized_message(command, Some("fixture-1".to_string()))
        .await
        .unwrap();
    assert_eq!(replay.id, "fixture-1");
    fixture.clean().await;
}

#[tokio::test]
#[ignore = "requires NEXIS_TEST_DATABASE_URL"]
async fn history_excludes_content_committed_after_the_authorized_snapshot() {
    use crate::agent_runs::{domain::RunError, AgentApplication, RunActor};
    use std::time::Duration;

    let fixture = Fixture::new().await;
    initialize_schema_with_legacy_plaintext(&fixture.pool, false)
        .await
        .unwrap();
    let rooms = fixture.rooms();
    let room = owned_room(&rooms).await;
    rooms
        .invite_member(InviteMemberCommand {
            room_id: room.id.clone(),
            member_id: "member".to_string(),
        })
        .await
        .unwrap();

    let mut revocation = fixture.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE messages IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *revocation)
        .await
        .unwrap();
    let reader = rooms.clone();
    let room_id = room.id.clone();
    let read = tokio::spawn(async move { reader.get_room_for(&room_id, "member").await });
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
                    WHERE NOT l.granted AND l.mode = 'AccessShareLock'
                      AND c.relname = 'messages' AND c.relnamespace = current_schema()::regnamespace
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
    .expect("the scoped read must wait for the history query");

    sqlx::query("DELETE FROM room_members WHERE room_id = $1 AND member_id = 'member'")
        .bind(&room.id)
        .execute(&mut *revocation)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO messages (id, room_id, sender_id, content_bytes)
         VALUES ('later-message', $1, 'owner', convert_to('committed after revocation', 'UTF8'))",
    )
    .bind(&room.id)
    .execute(&mut *revocation)
    .await
    .unwrap();
    revocation.commit().await.unwrap();

    assert!(read.await.unwrap().unwrap().messages.is_empty());
    assert!(matches!(
        rooms.get_room_for(&room.id, "member").await,
        Err(RoomCommandError::Forbidden)
    ));
    let current = rooms.get_room_for(&room.id, "owner").await.unwrap();
    assert_eq!(current.messages[0].id, "later-message");
    let agent = AgentApplication::new(rooms, None);
    let actor = RunActor {
        member_id: "member".to_string(),
        expires_at: time::OffsetDateTime::now_utc().unix_timestamp() + 60,
    };
    assert!(matches!(
        agent.read_tool(&room.id, &actor, "room_history", &[]).await,
        Err(RunError::Forbidden)
    ));
    fixture.clean().await;
}

mod durable_agent;
