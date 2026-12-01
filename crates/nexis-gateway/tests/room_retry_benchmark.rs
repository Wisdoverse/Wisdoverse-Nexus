//! Measures authorized, in-memory room writes with a fixed set of retry keys.

use std::time::Instant;

use nexis_gateway::rooms::{
    InMemoryRoomRepository, MessageWrite, Room, RoomRepository, StoredMessage,
};

const OPERATIONS: usize = 4_000;

fn message(index: usize) -> StoredMessage {
    StoredMessage {
        id: format!("message-{index}"),
        sender: "benchmark-member".into(),
        text: "Synthetic benchmark message".into(),
        reply_to: None,
    }
}

#[tokio::test]
#[ignore = "prints timings for a fixed repository workload"]
async fn room_retry_benchmark() {
    println!("initial_keys,mode,operations,elapsed_ns");
    for (initial_keys, replay_percent) in [
        (256, Some(50)),
        (256, Some(100)),
        (8_000, Some(50)),
        (8_000, Some(100)),
        (8_000, None),
    ] {
        let repository = InMemoryRoomRepository::default();
        let room = repository
            .create_room(Room {
                id: "benchmark-room".into(),
                name: "Synthetic room".into(),
                creator_id: Some("benchmark-member".into()),
                topic: None,
                #[cfg(feature = "multi-tenant")]
                tenant_id: None,
            })
            .await
            .unwrap();
        for index in 0..initial_keys {
            let accepted = repository
                .append_message(&room.id, message(index), Some(format!("key-{index}")), true)
                .await
                .unwrap();
            assert!(matches!(accepted, MessageWrite::Committed(_)));
        }

        let inputs: Vec<_> = (0..OPERATIONS)
            .map(|index| {
                let replay = replay_percent.is_some_and(|percent| (index * 37) % 100 < percent);
                let next = initial_keys + index;
                let identity = if replay {
                    (index * 127) % initial_keys
                } else {
                    next
                };
                let key = replay_percent.map(|_| format!("key-{identity}"));
                (message(next), key, replay, format!("message-{identity}"))
            })
            .collect();

        let start = Instant::now();
        for (candidate, key, replay, expected_id) in inputs {
            let result = repository
                .append_message(&room.id, candidate, key, true)
                .await
                .unwrap();
            let (replayed, stored) = match result {
                MessageWrite::Committed(stored) => (false, stored),
                MessageWrite::Replayed(stored) => (true, stored),
            };
            assert_eq!(replayed, replay);
            assert_eq!(stored.id, expected_id);
        }
        let elapsed = start.elapsed().as_nanos();
        let mode = replay_percent.map_or("unkeyed".to_string(), |p| format!("replay-{p}"));
        println!("{initial_keys},{mode},{OPERATIONS},{elapsed}");
    }
}
