use std::{sync::Arc, time::Instant};

use nexis_ai::{
    AIProvider, GenerateRequest, GenerateResponse, ProviderError, ProviderRegistry, ProviderStream,
};
use nexis_context::{ContextManager, ContextWindow, MessageRole};
use nexis_gateway::ai::{AiApplication, AiApplicationConfig};

#[derive(Debug)]
struct EchoProvider;

#[async_trait::async_trait]
impl AIProvider for EchoProvider {
    fn name(&self) -> &'static str {
        "echo"
    }

    async fn generate(&self, request: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        Ok(GenerateResponse {
            content: request.prompt,
            model: None,
            finish_reason: None,
        })
    }

    async fn generate_stream(&self, _: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        unreachable!("unexpected streaming request")
    }
}

#[tokio::test]
async fn provider_prompt_includes_only_recent_messages_from_the_requested_room() {
    let manager = Arc::new(ContextManager::new(ContextWindow::default()));
    manager.get_or_create_context_by_room("empty").await;
    let registry = Arc::new(ProviderRegistry::new());
    registry.register("echo", Arc::new(EchoProvider)).await;
    let app = AiApplication::with_defaults(manager.clone(), registry.clone());
    let entries = [
        (MessageRole::User, "User", "@ai earlier"),
        (MessageRole::Assistant, "AI", "answer\nsecond line"),
        (MessageRole::System, "System", "Résumé"),
    ];
    let mut histories = Vec::new();
    for (room, count) in [("short", 1), ("busy", 22), ("empty", 0), ("missing", 0)] {
        let mut history = Vec::new();
        for index in 0..count {
            let (role, label, text) = entries[index % entries.len()];
            let content = format!("{room} {index} {text}");
            history.push(format!("[{label}]: {content}\n"));
            app.add_to_context(room, role, content).await;
        }
        histories.push((room, history));
    }

    for limit in [0, 1, 2, 3, 20, 22, 23, usize::MAX] {
        let config = AiApplicationConfig {
            system_prompt: "Test prefix".into(),
            max_context_messages: limit,
            ..AiApplicationConfig::default()
        };
        let app = AiApplication::new(manager.clone(), registry.clone(), config);
        for (room, history) in &histories {
            let recent: String = history
                .iter()
                .rev()
                .take(limit)
                .rev()
                .map(String::as_str)
                .collect();
            let section = if recent.is_empty() {
                String::new()
            } else {
                format!("Recent conversation:\n{recent}\n")
            };
            let response = app
                .handle_message(room, "reader", "@AI Keep My Case")
                .await
                .unwrap();
            assert_eq!(
                response.content,
                format!(
                    "Test prefix\n\n{section}[User reader]: Keep My Case\n\nRespond concisely and helpfully:"
                ),
                "room {room}, limit {limit}"
            );
        }
    }
    assert_eq!(manager.context_count().await, 3);
}

#[tokio::test]
#[ignore = "release performance measurement"]
async fn mention_latency() {
    println!("messages,seed_ns,first_ns,batch_128_ns");
    for size in [0_usize, 20, 256, 3_840, 16_384, 32_768] {
        let window = ContextWindow::new(size.max(3_840) + 256);
        let manager = Arc::new(ContextManager::new(window));
        let registry = Arc::new(ProviderRegistry::new());
        registry.register("echo", Arc::new(EchoProvider)).await;
        let app = AiApplication::with_defaults(manager.clone(), registry);
        let room = "synthetic-room";
        manager.get_or_create_context_by_room(room).await;
        let roles = [
            MessageRole::User,
            MessageRole::Assistant,
            MessageRole::System,
        ];
        let input: Vec<_> = (0..size)
            .map(|i| (roles[i % 3], format!("{i:04X}")))
            .collect();

        let start = Instant::now();
        for (role, text) in input {
            app.add_to_context(room, role, text).await;
        }
        let seed = start.elapsed();
        let ask = || app.handle_message(room, "reader", "@AI Keep My Case");
        let start = Instant::now();
        let first = ask().await.unwrap();
        let single = start.elapsed();
        let mut batch = Vec::with_capacity(128);
        let start = Instant::now();
        for _ in 0..128 {
            batch.push(ask().await.unwrap());
        }
        let elapsed = start.elapsed();

        let mut expected = AiApplicationConfig::default().system_prompt + "\n\n";
        if size > 0 {
            expected.push_str("Recent conversation:\n");
            for i in size.saturating_sub(20)..size {
                let role = ["User", "AI", "System"][i % 3];
                expected.push_str(&format!("[{role}]: {i:04X}\n"));
            }
            expected.push('\n');
        }
        expected.push_str("[User reader]: Keep My Case\n\nRespond concisely and helpfully:");
        assert_eq!(manager.get_context_by_room(room).await.len(), size);
        assert_eq!(first.content, expected);
        assert!(batch.iter().all(|response| response.content == expected));
        println!(
            "{size},{},{},{}",
            seed.as_nanos(),
            single.as_nanos(),
            elapsed.as_nanos()
        );
    }
}
