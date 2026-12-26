//! Context manager implementation

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::context::{ConversationContext, Message};
use crate::error::{ContextError, ContextResult};
use crate::summarizer::{ContextSummarizer, SummarizerConfig};
use crate::window::{ContextWindow, OverflowStrategy};

#[cfg(feature = "metrics")]
use crate::metrics::{
    record_summarization_failure, record_summarization_overflow, record_summarization_success,
    record_truncation, record_window_utilization, set_active_contexts,
};

/// Context manager for handling conversation contexts
///
/// Supports both context_id (Uuid) and room_id (String) based lookups.
/// room_id is the primary identifier for M2 AI member integration.
pub struct ContextManager {
    contexts: RwLock<HashMap<Uuid, ManagedContext>>,
    window: ContextWindow,
    summarizer: Option<Arc<dyn ContextSummarizer>>,
    summarizer_config: SummarizerConfig,
}

struct ManagedContext {
    conversation: ConversationContext,
    total_tokens: usize,
}

impl ManagedContext {
    fn new(conversation: ConversationContext) -> Self {
        Self {
            total_tokens: conversation.total_tokens(),
            conversation,
        }
    }
}

impl ContextManager {
    /// Create a new context manager with default settings
    pub fn new(window: ContextWindow) -> Self {
        Self {
            contexts: RwLock::new(HashMap::new()),
            window,
            summarizer: None,
            summarizer_config: SummarizerConfig::default(),
        }
    }

    /// Create a new context manager with a summarizer
    pub fn with_summarizer(window: ContextWindow, summarizer: Arc<dyn ContextSummarizer>) -> Self {
        Self {
            summarizer: Some(summarizer),
            ..Self::new(window)
        }
    }

    /// Create a new context manager with custom summarizer config
    pub fn with_summarizer_config(
        window: ContextWindow,
        summarizer: Arc<dyn ContextSummarizer>,
        config: SummarizerConfig,
    ) -> Self {
        Self {
            contexts: RwLock::new(HashMap::new()),
            window,
            summarizer: Some(summarizer),
            summarizer_config: config,
        }
    }

    /// Create a new context
    pub async fn create_context(&self, room_id: Option<Uuid>) -> ContextResult<Uuid> {
        let context = ConversationContext::new(room_id);
        let id = context.id;
        let mut contexts = self.contexts.write().await;
        contexts.insert(id, ManagedContext::new(context));

        #[cfg(feature = "metrics")]
        set_active_contexts(contexts.len());

        Ok(id)
    }

    /// Get a context by ID
    pub async fn get_context(&self, id: Uuid) -> ContextResult<ConversationContext> {
        self.contexts
            .read()
            .await
            .get(&id)
            .map(|context| context.conversation.clone())
            .ok_or_else(|| ContextError::NotFound(id.to_string()))
    }

    /// Add a message to a context
    pub async fn add_message(&self, context_id: Uuid, message: Message) -> ContextResult<()> {
        let mut contexts = self.contexts.write().await;
        let context = contexts
            .get_mut(&context_id)
            .ok_or_else(|| ContextError::NotFound(context_id.to_string()))?;
        self.append_message(context, message).await
    }

    async fn append_message(
        &self,
        context: &mut ManagedContext,
        message: Message,
    ) -> ContextResult<()> {
        let available = self.window.available_tokens();
        let estimated_tokens = estimate_tokens(&message.content);
        let new_total = context.total_tokens.saturating_add(estimated_tokens);

        if new_total > available {
            match self.window.overflow_strategy {
                OverflowStrategy::TruncateOldest => {
                    let _count = self.truncate_oldest_with_count(context, new_total - available);
                    #[cfg(feature = "metrics")]
                    record_truncation(_count);
                }
                OverflowStrategy::Fail => {
                    return Err(ContextError::WindowFull);
                }
                OverflowStrategy::Summarize => {
                    self.handle_overflow_with_summarization(context, new_total - available)
                        .await?;
                }
            }
        }

        let mut message = message;
        message.token_count = Some(estimated_tokens);
        context.conversation.add_message(message);
        context.total_tokens = context.total_tokens.saturating_add(estimated_tokens);

        #[cfg(feature = "metrics")]
        if available > 0 {
            record_window_utilization(context.total_tokens as f64 / available as f64 * 100.0);
        }

        Ok(())
    }

    /// Handle overflow using summarization strategy
    async fn handle_overflow_with_summarization(
        &self,
        context: &mut ManagedContext,
        tokens_to_free: usize,
    ) -> ContextResult<()> {
        #[cfg(feature = "metrics")]
        record_summarization_overflow();

        // If no summarizer configured, fall back to truncation
        let Some(ref summarizer) = self.summarizer else {
            debug!("No summarizer configured, falling back to truncation");
            let _truncated = self.truncate_oldest_with_count(context, tokens_to_free);
            #[cfg(feature = "metrics")]
            record_truncation(_truncated);
            return Ok(());
        };

        // Collect messages to summarize (respecting batch size)
        let batch_size = self
            .summarizer_config
            .batch_size
            .min(context.conversation.messages.len());
        if batch_size == 0 {
            warn!("No messages to summarize");
            return Ok(());
        }

        debug!(batch_size = batch_size, "Attempting to summarize messages");

        let start = Instant::now();
        match summarizer
            .summarize(&context.conversation.messages[..batch_size])
            .await
        {
            Ok(summary) => {
                drop(
                    context
                        .conversation
                        .messages
                        .splice(..batch_size, [summary]),
                );
                context.total_tokens = context.conversation.total_tokens();
                let latency = start.elapsed().as_secs_f64();

                #[cfg(feature = "metrics")]
                record_summarization_success(batch_size, latency);

                debug!(
                    "Successfully summarized {} messages in {:.2}s",
                    batch_size, latency
                );
                Ok(())
            }
            Err(e) => {
                warn!(error = ?e, "Summarization failed, falling back to truncation");
                let _truncated = self.truncate_oldest_with_count(context, tokens_to_free);

                #[cfg(feature = "metrics")]
                {
                    record_summarization_failure();
                    record_truncation(_truncated);
                }

                Err(ContextError::SummarizationFailed(e.to_string()))
            }
        }
    }

    /// Delete a context
    pub async fn delete_context(&self, id: Uuid) -> ContextResult<()> {
        if self.remove_context(id).await {
            Ok(())
        } else {
            Err(ContextError::NotFound(id.to_string()))
        }
    }

    async fn remove_context(&self, id: Uuid) -> bool {
        let mut contexts = self.contexts.write().await;
        let removed = contexts.remove(&id).is_some();

        #[cfg(feature = "metrics")]
        if removed {
            set_active_contexts(contexts.len());
        }

        removed
    }

    /// Get or create a context for a room
    ///
    /// This is the primary API for M2 AI member integration.
    /// Returns the context_id (Uuid) for the room's context.
    pub async fn get_or_create_context_by_room(&self, room_id: &str) -> Uuid {
        let id = room_context_id(room_id);
        let mut contexts = self.contexts.write().await;
        Self::get_or_insert_room_context(&mut contexts, id);
        id
    }

    fn get_or_insert_room_context(
        contexts: &mut HashMap<Uuid, ManagedContext>,
        id: Uuid,
    ) -> &mut ManagedContext {
        #[cfg(feature = "metrics")]
        let new_count = contexts.len() + 1;

        contexts.entry(id).or_insert_with(|| {
            let mut context = ConversationContext::new(Some(id));
            context.id = id;

            #[cfg(feature = "metrics")]
            set_active_contexts(new_count);

            ManagedContext::new(context)
        })
    }

    /// Get all messages for a room in conversation order.
    pub async fn get_context_by_room(&self, room_id: &str) -> Vec<Message> {
        self.get_recent_by_room(room_id, usize::MAX).await
    }

    /// Get up to `limit` recent messages for a room in conversation order.
    ///
    /// Returns an empty vector if the room has no messages or the limit is zero.
    pub async fn get_recent_by_room(&self, room_id: &str, limit: usize) -> Vec<Message> {
        self.contexts
            .read()
            .await
            .get(&room_context_id(room_id))
            .map(|context| {
                let messages = &context.conversation.messages;
                messages[messages.len().saturating_sub(limit)..].to_vec()
            })
            .unwrap_or_default()
    }

    /// Add a message to a room's context
    ///
    /// Creates the room's context if it doesn't exist.
    pub async fn add_message_by_room(&self, room_id: &str, message: Message) -> ContextResult<()> {
        let id = room_context_id(room_id);
        let mut contexts = self.contexts.write().await;
        let context = Self::get_or_insert_room_context(&mut contexts, id);
        self.append_message(context, message).await
    }

    /// Delete a room's context
    ///
    /// Returns Ok(()) if the context was deleted, or error if not found.
    pub async fn delete_context_by_room(&self, room_id: &str) -> ContextResult<()> {
        if self.remove_context(room_context_id(room_id)).await {
            Ok(())
        } else {
            Err(ContextError::NotFound(room_id.to_string()))
        }
    }

    /// Get number of active contexts
    pub async fn context_count(&self) -> usize {
        self.contexts.read().await.len()
    }

    /// Truncate oldest messages and return count of messages removed
    fn truncate_oldest_with_count(
        &self,
        context: &mut ManagedContext,
        tokens_to_free: usize,
    ) -> usize {
        let mut freed = 0_usize;
        let mut count = 0;
        let messages = &mut context.conversation.messages;
        let removable = messages.len().saturating_sub(1);
        for message in messages.iter().take(removable) {
            if freed >= tokens_to_free {
                break;
            }
            freed = freed.saturating_add(message.token_count.unwrap_or(0));
            count += 1;
        }
        if count > 0 {
            drop(messages.drain(..count));
            // Saturation hides how many tokens exceeded the limit.
            context.total_tokens = if context.total_tokens == usize::MAX {
                context.conversation.total_tokens()
            } else {
                context.total_tokens - freed
            };
        }
        count
    }
}

fn room_context_id(room_id: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, room_id.as_bytes())
}

/// Estimate token count for text
///
/// Simple estimation that considers CJK characters:
/// - CJK characters: ~1.5 chars/token
/// - ASCII text: ~4 chars/token
fn estimate_tokens(text: &str) -> usize {
    let char_count = text.chars().count();
    let byte_len = text.len();

    // If byte length significantly exceeds char count, we have multi-byte (CJK/Unicode)
    if byte_len > char_count * 3 / 2 {
        // Multi-byte chars: approximately 1.5 characters per token
        (char_count as f64 / 1.5).ceil() as usize
    } else {
        // ASCII/English: approximately 4 characters per token
        if char_count == 0 {
            0
        } else {
            (char_count / 4).max(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summarizer::MockSummarizer;
    use std::collections::VecDeque;

    #[test]
    fn truncation_matches_repeated_front_removal() {
        let manager = ContextManager::new(ContextWindow::default());
        let weights = [None, Some(0), Some(1), Some(3), Some(usize::MAX)];

        for len in 0..=5 {
            for mut encoded in 0..weights.len().pow(len) {
                let mut input = ConversationContext::new(None);
                for _ in 0..len {
                    let mut message = Message::user(String::new());
                    message.token_count = weights[encoded % weights.len()];
                    input.messages.push(message);
                    encoded /= weights.len();
                }

                for target in (0..=16).chain([usize::MAX]) {
                    let mut expected = VecDeque::from(input.messages.clone());
                    let mut needed = target;
                    while needed > 0 && expected.len() > 1 {
                        let message = expected.pop_front().unwrap();
                        needed = needed.saturating_sub(message.token_count.unwrap_or(0));
                    }

                    let mut actual = ManagedContext::new(input.clone());
                    let count = manager.truncate_oldest_with_count(&mut actual, target);
                    assert_eq!(
                        count,
                        input.messages.len() - expected.len(),
                        "target {target}"
                    );
                    assert_eq!(actual.total_tokens, actual.conversation.total_tokens());
                    let key = |message: &Message| (message.id, message.token_count);
                    assert!(
                        actual
                            .conversation
                            .messages
                            .iter()
                            .map(key)
                            .eq(expected.iter().map(key)),
                        "wrong retained suffix for target {target}: {:?}",
                        input.messages
                    );
                }
            }
        }
    }

    #[test]
    fn estimate_tokens_across_text_types() {
        for (text, expected) in [
            ("hello world test message", 6),
            ("你好世界", 3),
            ("Hello你好", 5),
            ("这是一个测试消息内容", 7),
            ("こんにちはせかい", 6),
            ("안녕하세요", 4),
            ("Hello世界Test测试", 9),
            ("This is a very long English sentence that should be tokenized using the ASCII ratio of approximately four characters per token", 31),
            ("a", 1),
            ("你", 1),
            ("", 0),
            ("   ", 1),
            ("😀🎉🚀", 2),
            ("abc你", 1),
            ("ab你", 2),
        ] {
            assert_eq!(estimate_tokens(text), expected, "{text:?}");
        }
    }

    async fn assert_token_total(manager: &ContextManager, id: Uuid, expected: usize) {
        let context = manager.get_context(id).await.unwrap();
        let fresh = context.messages.iter().fold(0_usize, |total, message| {
            total.saturating_add(message.token_count.unwrap_or(0))
        });
        assert_eq!(fresh, expected);
        assert_eq!(context.total_tokens(), fresh);
        assert_eq!(manager.contexts.read().await[&id].total_tokens, fresh);
    }

    #[tokio::test]
    async fn token_total_matches_stored_messages_across_overflow_strategies() {
        use crate::summarizer::NoOpSummarizer;

        #[derive(Debug)]
        struct LargeSummary;

        #[async_trait::async_trait]
        impl ContextSummarizer for LargeSummary {
            async fn summarize(&self, messages: &[Message]) -> ContextResult<Message> {
                let mut summary = Message::system("summary".into());
                if !messages[0].is_summary() {
                    summary.token_count = Some(usize::MAX);
                }
                Ok(summary)
            }
        }

        for (strategy, summarizer, failing_summary, third, fourth) in [
            (OverflowStrategy::TruncateOldest, None, false, 2, 2),
            (OverflowStrategy::Fail, None, false, 2, 2),
            (OverflowStrategy::Summarize, None, false, 2, 2),
            (
                OverflowStrategy::Summarize,
                Some(Arc::new(NoOpSummarizer) as Arc<dyn ContextSummarizer>),
                true,
                1,
                2,
            ),
            (
                OverflowStrategy::Summarize,
                Some(Arc::new(LargeSummary) as Arc<dyn ContextSummarizer>),
                false,
                usize::MAX,
                1,
            ),
        ] {
            let window = ContextWindow::new(2)
                .with_reserved_tokens(0)
                .with_overflow_strategy(strategy);
            let manager = match summarizer {
                Some(summarizer) => ContextManager::with_summarizer(window, summarizer),
                None => ContextManager::new(window),
            };
            let direct_id = manager.create_context(None).await.unwrap();
            let room = "token accounting";
            let room_id = manager.get_or_create_context_by_room(room).await;

            for (step, expected) in [1, 2, third, fourth].into_iter().enumerate() {
                let message = Message::user("seed".into());
                for result in [
                    manager.add_message(direct_id, message.clone()).await,
                    manager.add_message_by_room(room, message).await,
                ] {
                    match (strategy, step) {
                        (OverflowStrategy::Fail, 2..) => {
                            assert!(matches!(result, Err(ContextError::WindowFull)));
                        }
                        (OverflowStrategy::Summarize, 2) if failing_summary => {
                            assert!(matches!(result, Err(ContextError::SummarizationFailed(_))));
                        }
                        _ => result.unwrap(),
                    }
                }
                for id in [direct_id, room_id] {
                    assert_token_total(&manager, id, expected).await;
                }
            }

            manager.delete_context_by_room(room).await.unwrap();
            assert_eq!(manager.get_or_create_context_by_room(room).await, room_id);
            assert_token_total(&manager, room_id, 0).await;
            manager
                .add_message_by_room(room, Message::user("new".into()))
                .await
                .unwrap();
            assert_token_total(&manager, room_id, 1).await;
        }
    }

    #[tokio::test]
    async fn direct_contexts_are_independent_and_missing_ids_never_insert() {
        let manager = ContextManager::new(ContextWindow::default());
        let missing = Uuid::new_v4();
        assert_eq!(manager.context_count().await, 0);
        for count in 1..=2 {
            let id = manager.create_context(None).await.unwrap();
            assert!(manager.get_context(id).await.unwrap().messages.is_empty());
            manager
                .add_message(id, Message::user("Hello".into()))
                .await
                .unwrap();
            assert_token_total(&manager, id, 1).await;
            assert!(matches!(
                manager.get_context(missing).await,
                Err(ContextError::NotFound(_))
            ));
            assert!(matches!(
                manager
                    .add_message(missing, Message::user("seed".into()))
                    .await,
                Err(ContextError::NotFound(_))
            ));
            assert!(matches!(
                manager.delete_context(missing).await,
                Err(ContextError::NotFound(_))
            ));
            assert_eq!(manager.context_count().await, count);
        }
    }

    #[tokio::test]
    async fn summary_replaces_only_the_selected_prefix() {
        for batch in [1, 2, 4, 10] {
            let window = ContextWindow::new(4)
                .with_reserved_tokens(0)
                .with_overflow_strategy(OverflowStrategy::Summarize);
            let manager = ContextManager::with_summarizer_config(
                window,
                Arc::new(MockSummarizer::new("earlier")),
                SummarizerConfig::default().with_batch_size(batch),
            );
            let id = manager.create_context(None).await.unwrap();
            let mut ids = Vec::new();
            for _ in 0..5 {
                let message = Message::user("seed".into());
                ids.push(message.id);
                manager.add_message(id, message).await.unwrap();
            }
            let replaced = batch.min(4);
            let context = manager.get_context(id).await.unwrap();
            let (summary, suffix) = context.messages.split_first().unwrap();
            assert!(summary.is_summary());
            assert_eq!(
                summary.content,
                format!("[Summary of {replaced} messages] earlier")
            );
            assert!(suffix
                .iter()
                .map(|message| message.id)
                .eq(ids[replaced..].iter().copied()));
            assert_token_total(&manager, id, replaced * 10 + suffix.len()).await;
        }
    }

    #[tokio::test]
    async fn recent_room_messages_preserve_order_and_identity() {
        let manager = ContextManager::new(ContextWindow::default());
        manager.get_or_create_context_by_room("empty").await;
        let mut ids = Vec::new();
        for content in ["first", "second", "third"] {
            let message = Message::user(content.into());
            ids.push(message.id);
            manager.add_message_by_room("room", message).await.unwrap();
        }

        for (limit, expected) in [
            (0, &ids[3..]),
            (1, &ids[2..]),
            (2, &ids[1..]),
            (3, &ids[..]),
            (4, &ids[..]),
            (usize::MAX, &ids[..]),
        ] {
            let recent = manager.get_recent_by_room("room", limit).await;
            assert!(recent
                .iter()
                .map(|message| message.id)
                .eq(expected.iter().copied()));
            for room in ["empty", "missing"] {
                assert!(manager.get_recent_by_room(room, limit).await.is_empty());
            }
        }
        let all = manager.get_context_by_room("room").await;
        assert!(all.iter().map(|message| message.id).eq(ids));
        assert_eq!(manager.context_count().await, 2);
    }

    #[tokio::test]
    async fn room_context_can_be_recreated_after_either_delete_method() {
        let manager = ContextManager::new(ContextWindow::default());
        for room in ["Room/你好", "blue", "blue ", ""] {
            let expected_id = Uuid::new_v5(&Uuid::NAMESPACE_URL, room.as_bytes());

            for delete_by_room in [false, true] {
                manager
                    .add_message_by_room(room, Message::user("before deletion".into()))
                    .await
                    .unwrap();
                let id = manager.get_or_create_context_by_room(room).await;
                assert_eq!(id, expected_id);
                assert_eq!(manager.get_context(id).await.unwrap().room_id, Some(id));
                assert_eq!(manager.get_context_by_room(room).await.len(), 1);

                if delete_by_room {
                    manager.delete_context_by_room(room).await.unwrap();
                } else {
                    manager.delete_context(id).await.unwrap();
                }
                assert_eq!(manager.context_count().await, 0);
                assert!(manager.get_context_by_room(room).await.is_empty());
                assert!(matches!(
                    manager.delete_context_by_room(room).await,
                    Err(ContextError::NotFound(name)) if name == room
                ));

                let message = Message::user("after deletion".into());
                let message_id = message.id;
                manager.add_message_by_room(room, message).await.unwrap();
                assert_eq!(manager.get_or_create_context_by_room(room).await, id);
                let messages = manager.get_context_by_room(room).await;
                assert_eq!(messages.len(), 1);
                assert_eq!(messages[0].id, message_id);
                manager.delete_context_by_room(room).await.unwrap();
            }
        }
    }

    #[tokio::test]
    async fn direct_context_with_room_metadata_has_an_independent_lifecycle() {
        let manager = ContextManager::new(ContextWindow::default());
        let room_uuid = Uuid::new_v4();
        let room = room_uuid.to_string();
        let direct_id = manager.create_context(Some(room_uuid)).await.unwrap();
        assert_eq!(direct_id.get_version_num(), 4);
        assert!(manager.get_context_by_room(&room).await.is_empty());

        let room_id = manager.get_or_create_context_by_room(&room).await;
        assert_ne!(direct_id, room_id);
        assert_eq!(manager.context_count().await, 2);
        assert_eq!(
            manager.get_context(direct_id).await.unwrap().room_id,
            Some(room_uuid)
        );
        manager
            .add_message_by_room(&room, Message::user("room message".into()))
            .await
            .unwrap();
        manager.delete_context(direct_id).await.unwrap();
        assert_eq!(manager.context_count().await, 1);
        assert_eq!(manager.get_context_by_room(&room).await.len(), 1);
        assert_eq!(manager.get_or_create_context_by_room(&room).await, room_id);
    }

    #[tokio::test]
    async fn cancelling_a_pending_summary_preserves_existing_messages() {
        use std::future::pending;

        #[derive(Debug)]
        struct PendingSummarizer(usize);

        #[async_trait::async_trait]
        impl ContextSummarizer for PendingSummarizer {
            async fn summarize(&self, messages: &[Message]) -> ContextResult<Message> {
                assert_eq!(messages.len(), self.0.min(2));
                pending().await
            }
        }

        for batch in [1, 2, 10] {
            let window = ContextWindow::new(2)
                .with_reserved_tokens(0)
                .with_overflow_strategy(OverflowStrategy::Summarize);
            let manager = ContextManager::with_summarizer_config(
                window,
                Arc::new(PendingSummarizer(batch)),
                SummarizerConfig::default().with_batch_size(batch),
            );
            let id = manager.get_or_create_context_by_room("room").await;
            let mut expected = Vec::new();
            for text in ["one", "two"] {
                let message = Message::user(text.into());
                expected.push(message.id);
                manager.add_message(id, message).await.unwrap();
            }

            for by_room in [false, true] {
                {
                    let mut append = tokio_test::task::spawn(async {
                        let message = Message::user("three".into());
                        if by_room {
                            manager.add_message_by_room("room", message).await
                        } else {
                            manager.add_message(id, message).await
                        }
                    });
                    assert!(append.poll().is_pending());
                }
                let context = manager.get_context(id).await.unwrap();
                assert!(context
                    .messages
                    .iter()
                    .map(|message| message.id)
                    .eq(expected.iter().copied()));
                assert_token_total(&manager, id, 2).await;
            }
        }
    }

    // ============== Overflow Boundary Tests ==============

    #[tokio::test]
    async fn truncation_preserves_the_exact_suffix_at_window_boundaries() {
        for (max, reserved, count, weight) in [
            (0, 0, 1, 1),
            (50, 256, 100, 1),
            (50, 256, 10, 8),
            (100, 256, 1, 24),
            (100, 76, 1, 24),
            (10, 0, 1, 11),
            (10, 0, 11, 1),
            (10, 0, 100, 3),
        ] {
            let window = ContextWindow::new(max).with_reserved_tokens(reserved);
            let keep = (window.available_tokens() / weight).max(2).min(count);
            let manager = ContextManager::new(window);
            let id = manager.create_context(None).await.unwrap();
            let mut ids = Vec::new();
            for _ in 0..count {
                let message = Message::user("seed".repeat(weight));
                ids.push(message.id);
                manager.add_message(id, message).await.unwrap();
            }
            let context = manager.get_context(id).await.unwrap();
            assert!(context
                .messages
                .iter()
                .map(|m| m.id)
                .eq(ids[count - keep..].iter().copied()));
            assert_token_total(&manager, id, keep * weight).await;
        }
    }

    #[tokio::test]
    async fn oversized_message_keeps_the_last_old_message() {
        let window = ContextWindow::new(3).with_reserved_tokens(0);
        let manager = ContextManager::new(window);

        for count in [0, 3] {
            let id = manager.create_context(None).await.unwrap();
            let mut last_id = None;
            for _ in 0..count {
                let message = Message::user("seed".into());
                last_id = Some(message.id);
                manager.add_message(id, message).await.unwrap();
            }

            let message = Message::user("x".repeat(20));
            let expected: Vec<_> = last_id.into_iter().chain([message.id]).collect();
            manager.add_message(id, message).await.unwrap();

            let context = manager.get_context(id).await.unwrap();
            assert!(context
                .messages
                .iter()
                .map(|message| message.id)
                .eq(expected));
            assert_eq!(context.total_tokens(), 5 + usize::from(last_id.is_some()));
        }
    }

    #[tokio::test]
    async fn fail_strategy_preserves_exact_fit_and_rejects_larger_messages() {
        for available in [0, 1, 10, 24] {
            let window = ContextWindow::new(available)
                .with_reserved_tokens(0)
                .with_overflow_strategy(OverflowStrategy::Fail);
            let manager = ContextManager::new(window);
            let id = manager.create_context(None).await.unwrap();
            manager
                .add_message(id, Message::user("seed".repeat(available)))
                .await
                .unwrap();
            for size in [1, 11] {
                assert!(matches!(
                    manager
                        .add_message(id, Message::user("seed".repeat(size)))
                        .await,
                    Err(ContextError::WindowFull)
                ));
            }
            assert_eq!(manager.get_context(id).await.unwrap().messages.len(), 1);
            assert_token_total(&manager, id, available).await;
        }
    }
}
