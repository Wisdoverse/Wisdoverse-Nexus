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
