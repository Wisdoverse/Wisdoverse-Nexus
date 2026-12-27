use std::sync::Arc;

use nexis_context::{
    ContextError, ContextManager, ContextWindow, Message, NoOpSummarizer, OverflowStrategy,
    SummarizerConfig,
};

#[cfg(feature = "metrics")]
use nexis_context::{MESSAGES_TRUNCATED, OVERFLOW_EVENTS, SUMMARIZATION_ATTEMPTS};

#[tokio::test]
async fn summarize_overflow_without_a_summarizer_or_after_a_failure() {
    for configured in [false, true] {
        let window = ContextWindow::new(8)
            .with_reserved_tokens(0)
            .with_overflow_strategy(OverflowStrategy::Summarize);
        let manager = if configured {
            ContextManager::with_summarizer_config(
                window,
                Arc::new(NoOpSummarizer),
                SummarizerConfig::default().with_batch_size(3),
            )
        } else {
            ContextManager::new(window)
        };
        let id = manager.create_context(None).await.unwrap();
        let mut old_ids = Vec::new();
        for content in ["seedseed", "seedseed", "seed", "seed"] {
            let message = Message::user(content.into());
            old_ids.push(message.id);
            manager.add_message(id, message).await.unwrap();
        }

        #[cfg(feature = "metrics")]
        let previous = (
            MESSAGES_TRUNCATED.get(),
            OVERFLOW_EVENTS.with_label_values(&["summarize"]).get(),
            OVERFLOW_EVENTS.with_label_values(&["truncate"]).get(),
            SUMMARIZATION_ATTEMPTS.with_label_values(&["failure"]).get(),
        );
        let message = Message::user("x".repeat(20));
        let mut expected = old_ids[2..].to_vec();
        let incoming_id = message.id;
        let result = manager.add_message(id, message).await;
        if configured {
            assert!(matches!(result, Err(ContextError::SummarizationFailed(_))));
        } else {
            result.unwrap();
            expected.push(incoming_id);
        }

        let context = manager.get_context(id).await.unwrap();
        assert!(context
            .messages
            .iter()
            .map(|message| message.id)
            .eq(expected));
        assert_eq!(context.total_tokens(), if configured { 2 } else { 7 });

        #[cfg(feature = "metrics")]
        {
            assert_eq!(MESSAGES_TRUNCATED.get(), previous.0 + 2.0);
            assert_eq!(
                OVERFLOW_EVENTS.with_label_values(&["summarize"]).get(),
                previous.1 + 1.0
            );
            assert_eq!(
                OVERFLOW_EVENTS.with_label_values(&["truncate"]).get(),
                previous.2 + 1.0
            );
            assert_eq!(
                SUMMARIZATION_ATTEMPTS.with_label_values(&["failure"]).get(),
                previous.3 + f64::from(u8::from(configured)),
            );
        }
    }

    #[cfg(feature = "metrics")]
    {
        use nexis_context::metrics::CONTEXT_WINDOW_UTILIZATION as utilization;

        let before = utilization.get_sample_count();
        for capacity in [0, 1, 256, 257] {
            let manager = ContextManager::new(ContextWindow::new(capacity));
            manager
                .add_message_by_room("room", Message::user("seed".into()))
                .await
                .unwrap();
        }
        assert!(utilization.get_sample_sum().is_finite());
        assert_eq!(utilization.get_sample_count(), before + 1);
    }
}
