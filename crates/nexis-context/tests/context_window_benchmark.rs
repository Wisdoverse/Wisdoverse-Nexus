use std::time::Instant;

use nexis_context::{ContextManager, ContextWindow, Message, MessageRole};
use nexis_protocol::UtcTimestamp;
use uuid::Uuid;

const CAPACITY: usize = 3_840;

fn message(position: usize, tokens: usize, timestamp: UtcTimestamp) -> Message {
    Message {
        id: Uuid::from_u128(position as u128),
        role: MessageRole::User,
        content: "x".repeat(tokens * 4),
        created_at: timestamp,
        token_count: None,
    }
}

#[tokio::test]
#[ignore = "release performance measurement"]
async fn context_window_fill() {
    println!("size,by_room,repeats,elapsed_ns");
    let timestamp = UtcTimestamp::now_utc();
    let room = "synthetic-room";
    for size in [16, 256, CAPACITY, 16_384, 32_768] {
        let repeats = (2_048 / size).max(1);
        for by_room in [false, true] {
            let mut elapsed = 0;
            for _ in 0..repeats {
                let manager = ContextManager::new(ContextWindow::new(size).with_reserved_tokens(0));
                let id = if by_room {
                    manager.get_or_create_context_by_room(room).await
                } else {
                    manager.create_context(None).await.unwrap()
                };
                let input: Vec<_> = (0..size)
                    .map(|i| Message {
                        content: "seed".into(),
                        token_count: Some(999),
                        ..message(i, 0, timestamp)
                    })
                    .collect();
                let start = Instant::now();
                for item in input {
                    if by_room {
                        manager.add_message_by_room(room, item).await.unwrap();
                    } else {
                        manager.add_message(id, item).await.unwrap();
                    }
                }
                elapsed += start.elapsed().as_nanos();
                let context = manager.get_context(id).await.unwrap();
                assert_eq!(context.total_tokens(), size);
                assert_eq!(context.messages.len(), size);
                for (i, item) in context.messages.iter().enumerate() {
                    assert_eq!(item.id, Uuid::from_u128(i as u128));
                    assert_eq!(item.token_count, Some(1));
                    assert_eq!(item.content, "seed");
                    assert_eq!(item.role, MessageRole::User);
                    assert_eq!(item.created_at, timestamp);
                }
            }
            println!("{size},{by_room},{repeats},{elapsed}");
        }
    }
}

#[tokio::test]
#[ignore = "release performance measurement"]
async fn context_window_eviction() {
    let timestamp = UtcTimestamp::now_utc();
    assert_eq!(ContextWindow::default().available_tokens(), CAPACITY);
    println!("evictions,trial,elapsed_ns");
    for evictions in [0, 1, 2_048] {
        for trial in 0..=5 {
            let manager = ContextManager::new(ContextWindow::default());
            let id = manager.create_context(None).await.unwrap();
            for position in 0..CAPACITY {
                manager
                    .add_message(id, message(position, 1, timestamp))
                    .await
                    .unwrap();
            }
            let incoming = message(CAPACITY, evictions, timestamp);

            let start = Instant::now();
            let result = manager.add_message(id, incoming).await;
            let elapsed = start.elapsed();

            result.unwrap();
            let context = manager.get_context(id).await.unwrap();
            assert_eq!(context.messages.len(), CAPACITY + 1 - evictions);
            assert_eq!(context.total_tokens(), CAPACITY);
            for (position, actual) in (evictions..=CAPACITY).zip(&context.messages) {
                let tokens = if position == CAPACITY { evictions } else { 1 };
                assert_eq!(actual.id, Uuid::from_u128(position as u128));
                assert_eq!(actual.token_count, Some(tokens));
                assert_eq!(actual.content.len(), tokens * 4);
                assert!(actual.content.bytes().all(|byte| byte == b'x'));
                assert_eq!(actual.role, MessageRole::User);
                assert_eq!(actual.created_at, timestamp);
            }
            println!("{evictions},{trial},{}", elapsed.as_nanos());
        }
    }
}
