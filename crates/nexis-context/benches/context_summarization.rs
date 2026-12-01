//! Benchmarks for context summarization
//!
//! Run with: cargo bench -p nexis-context --features ai-summarizer --bench context_summarization

use std::{error::Error, hint::black_box, sync::Arc};

use async_trait::async_trait;
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use nexis_context::{
    summarizer_types::{AiProvider, Message, MessageRole},
    AISummarizer,
};
use nexis_protocol::timestamp::UtcTimestamp;

struct FastMockProvider;

#[async_trait]
impl AiProvider for FastMockProvider {
    async fn complete(&self, _prompt: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        Ok(r#"{"summary":"Summarized content","key_points":[],"action_items":[]}"#.to_owned())
    }

    fn provider_name(&self) -> &str {
        "fast-mock"
    }
}

fn bench_summarization(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();

    let mut group = c.benchmark_group("summarization");

    // Test with different message counts
    for count in [5, 10, 20, 50].iter() {
        group.throughput(Throughput::Elements(*count as u64));

        let messages: Vec<Message> = (0..*count)
            .map(|i| {
                let (role, sender_name) = if i % 2 == 0 {
                    (MessageRole::User, "User")
                } else {
                    (MessageRole::Assistant, "Assistant")
                };
                Message {
                    id: i.to_string(),
                    role,
                    content: format!("{sender_name} message {i} with some detailed information"),
                    sender_name: sender_name.to_owned(),
                    timestamp: UtcTimestamp::now_utc(),
                    metadata: None,
                }
            })
            .collect();

        let provider = Arc::new(FastMockProvider);
        let summarizer = AISummarizer::with_defaults(provider);

        group.bench_with_input(
            BenchmarkId::new("ai_summarize", count),
            &messages,
            |b, messages| {
                b.iter(|| {
                    black_box(
                        rt.block_on(summarizer.summarize_messages(messages))
                            .expect("mocked summarization should succeed"),
                    )
                });
            },
        );
    }

    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(10);
    targets = bench_summarization
}

criterion_main!(benches);
