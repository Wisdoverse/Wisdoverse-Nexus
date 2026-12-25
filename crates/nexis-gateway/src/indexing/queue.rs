//! Background task queue for async indexing operations

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use super::service::{IndexingError, IndexingService};

/// Indexing task to be processed
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexTask {
    /// Unique task ID
    pub id: Uuid,
    /// Message content to index
    pub message: String,
    /// Room ID
    pub room_id: Uuid,
    /// Custom metadata
    pub metadata: serde_json::Value,
    /// Number of retry attempts
    pub attempts: u32,
    /// Maximum retries before giving up
    pub max_retries: u32,
}

impl IndexTask {
    /// Create a new indexing task
    pub fn new(message: String, room_id: Uuid, metadata: serde_json::Value) -> Self {
        Self {
            id: Uuid::new_v4(),
            message,
            room_id,
            metadata,
            attempts: 0,
            max_retries: 3,
        }
    }

    /// Set maximum retries
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Increment retry count
    pub fn increment_attempt(&mut self) {
        self.attempts = self.attempts.saturating_add(1);
    }

    /// Check if task can be retried
    pub fn can_retry(&self) -> bool {
        self.attempts < self.max_retries
    }
}

/// Task status for tracking
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    /// Task is pending processing
    Pending,
    /// Task is currently being processed
    Processing,
    /// Task completed successfully
    Completed,
    /// Task failed permanently
    Failed,
}

/// Task queue statistics
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueueStats {
    /// Number of pending tasks
    pub pending: usize,
    /// Number of completed tasks
    pub completed: u64,
    /// Number of failed tasks
    pub failed: u64,
    /// Number of retries
    pub retries: u64,
}

struct QueuedTask {
    task: IndexTask,
    // Accepted work can rejoin the queue after the last producer leaves.
    retry_sender: mpsc::Sender<QueuedTask>,
}

/// Background task queue for indexing
pub struct IndexingQueue {
    sender: mpsc::Sender<QueuedTask>,
    stats: Arc<Mutex<QueueStats>>,
}

impl IndexingQueue {
    /// Create a new indexing queue with the given service
    pub fn new(service: Arc<dyn IndexingService>, buffer_size: usize) -> Self {
        let (sender, mut receiver) = mpsc::channel::<QueuedTask>(buffer_size);
        let stats = Arc::new(Mutex::new(QueueStats::default()));
        let worker_stats = stats.clone();

        tokio::spawn(async move {
            while let Some(QueuedTask {
                mut task,
                retry_sender,
            }) = receiver.recv().await
            {
                loop {
                    debug!(task_id = %task.id, attempt = task.attempts, "Processing indexing task");

                    let completed = match service
                        .index_message(&task.message, task.room_id, task.metadata.clone())
                        .await
                    {
                        Ok(doc_id) => {
                            info!(task_id = %task.id, doc_id = %doc_id, "Indexing task completed");
                            true
                        }
                        Err(IndexingError::EmbeddingError(e)) => {
                            warn!(task_id = %task.id, error = %e, "Embedding error, will retry");
                            task.increment_attempt();
                            if task.can_retry() {
                                worker_stats.lock().await.retries += 1;

                                if let Ok(permit) = retry_sender.try_reserve() {
                                    permit.send(QueuedTask {
                                        task,
                                        retry_sender: retry_sender.clone(),
                                    });
                                    break;
                                }

                                // The only receiver cannot wait for space in its own queue.
                                continue;
                            }
                            error!(task_id = %task.id, "Task failed after max retries");
                            false
                        }
                        Err(e) => {
                            error!(task_id = %task.id, error = %e, "Indexing task failed");
                            false
                        }
                    };

                    let mut stats = worker_stats.lock().await;
                    if completed {
                        stats.completed += 1;
                    } else {
                        stats.failed += 1;
                    }
                    stats.pending -= 1;
                    break;
                }
            }
            debug!("Indexing queue processor stopped");
        });

        Self { sender, stats }
    }

    /// Enqueue a task for background processing
    pub async fn enqueue(&self, task: IndexTask) -> Result<(), IndexingError> {
        let permit = self
            .sender
            .reserve()
            .await
            .map_err(|_| IndexingError::InvalidMessage("Queue channel closed".to_string()))?;

        // Register the task before the worker can complete it.
        self.stats.lock().await.pending += 1;
        permit.send(QueuedTask {
            task,
            retry_sender: self.sender.clone(),
        });

        Ok(())
    }

    /// Enqueue a message for indexing
    pub async fn index_message(
        &self,
        message: String,
        room_id: Uuid,
        metadata: serde_json::Value,
    ) -> Result<Uuid, IndexingError> {
        let task = IndexTask::new(message, room_id, metadata);
        let task_id = task.id;
        self.enqueue(task).await?;
        Ok(task_id)
    }

    /// Get queue statistics
    pub async fn stats(&self) -> QueueStats {
        self.stats.lock().await.clone()
    }
}

/// Synchronous task queue for non-async contexts
#[derive(Default)]
pub struct SyncIndexingQueue {
    tasks: Mutex<VecDeque<IndexTask>>,
}

impl SyncIndexingQueue {
    /// Create a new synchronous queue
    pub fn new() -> Self {
        Self::default()
    }

    /// Push a task to the queue
    pub async fn push(&self, task: IndexTask) {
        let mut tasks = self.tasks.lock().await;
        tasks.push_back(task);
    }

    /// Pop a task from the queue
    pub async fn pop(&self) -> Option<IndexTask> {
        let mut tasks = self.tasks.lock().await;
        tasks.pop_front()
    }

    /// Get queue length
    pub async fn len(&self) -> usize {
        self.tasks.lock().await.len()
    }

    /// Check if queue is empty
    pub async fn is_empty(&self) -> bool {
        self.tasks.lock().await.is_empty()
    }

    /// Get statistics
    pub async fn stats(&self) -> QueueStats {
        QueueStats {
            pending: self.len().await,
            ..QueueStats::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use nexis_vector::prelude::SearchResult;
    use tokio::sync::Notify;

    use super::*;
    use crate::indexing::service::IndexingResult;

    struct ScriptedIndexer {
        failures_before_success: u64,
        paused_calls: u64,
        calls: AtomicU64,
        resume: Arc<Notify>,
        messages: mpsc::UnboundedSender<String>,
    }

    #[async_trait::async_trait]
    impl IndexingService for ScriptedIndexer {
        async fn index_message(
            &self,
            message: &str,
            _room_id: Uuid,
            _metadata: serde_json::Value,
        ) -> IndexingResult<Uuid> {
            let call = self.calls.fetch_add(1, Ordering::Relaxed);
            let _ = self.messages.send(message.to_owned());
            if call < self.paused_calls {
                self.resume.notified().await;
            }
            if call < self.failures_before_success {
                return Err(IndexingError::EmbeddingError(
                    "scripted failure".to_string(),
                ));
            }
            Ok(Uuid::nil())
        }

        async fn search(&self, _query: &str, _limit: usize) -> IndexingResult<Vec<SearchResult>> {
            unreachable!("queue should only index messages")
        }

        async fn search_in_room(
            &self,
            _query: &str,
            _room_id: Uuid,
            _limit: usize,
        ) -> IndexingResult<Vec<SearchResult>> {
            unreachable!("queue should only index messages")
        }
    }

    #[tokio::test]
    async fn enqueue_registers_pending_before_publishing() {
        use std::future::{poll_fn, Future};
        use std::pin::pin;
        use std::task::Poll;

        let (sender, mut receiver) = mpsc::channel(1);
        let queue = IndexingQueue {
            sender,
            stats: Arc::new(Mutex::new(QueueStats::default())),
        };
        let task = IndexTask::new(
            "Test message".to_string(),
            Uuid::nil(),
            serde_json::json!({}),
        );
        let task_id = task.id;
        let stats = queue.stats.lock().await;
        let mut enqueue = pin!(queue.enqueue(task));

        assert!(poll_fn(|cx| Poll::Ready(enqueue.as_mut().poll(cx).is_pending())).await);
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));

        drop(stats);
        enqueue.await.unwrap();
        assert_eq!(receiver.try_recv().unwrap().task.id, task_id);
        assert_eq!(queue.stats().await.pending, 1);
    }

    fn scripted_queue(
        capacity: usize,
        failures_before_success: u64,
        paused_calls: u64,
    ) -> (IndexingQueue, Arc<Notify>, mpsc::UnboundedReceiver<String>) {
        let (messages, received) = mpsc::unbounded_channel();
        let resume = Arc::new(Notify::new());
        let service = Arc::new(ScriptedIndexer {
            failures_before_success,
            paused_calls,
            calls: AtomicU64::new(0),
            resume: resume.clone(),
            messages,
        });
        (IndexingQueue::new(service, capacity), resume, received)
    }

    async fn next_message(received: &mut mpsc::UnboundedReceiver<String>) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(5), received.recv())
            .await
            .expect("the indexing worker stopped making progress")
    }

    async fn enqueue_first_and_second(
        queue: &IndexingQueue,
        received: &mut mpsc::UnboundedReceiver<String>,
    ) {
        queue
            .index_message("first".to_string(), Uuid::nil(), serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(next_message(received).await.as_deref(), Some("first"));
        queue
            .index_message("second".to_string(), Uuid::nil(), serde_json::json!({}))
            .await
            .unwrap();
    }

    async fn terminal_stats(queue: &IndexingQueue, tasks: u64) -> QueueStats {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let stats = queue.stats().await;
                if stats.completed + stats.failed >= tasks {
                    return stats;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("scripted indexing did not reach a terminal state")
    }

    #[tokio::test]
    async fn background_queue_retries_and_records_terminal_stats() {
        for max_retries in 0..=4 {
            for failures in 0..=5 {
                let (queue, _, mut received) = scripted_queue(4, failures, 0);
                queue
                    .enqueue(
                        IndexTask::new(
                            "Test message".to_string(),
                            Uuid::nil(),
                            serde_json::json!({}),
                        )
                        .with_max_retries(max_retries),
                    )
                    .await
                    .unwrap();

                let stats = terminal_stats(&queue, 1).await;
                let calls = std::iter::from_fn(|| received.try_recv().ok()).count();
                let expected_calls = (failures + 1).min(u64::from(max_retries.max(1)));
                let completed = u64::from(expected_calls > failures);
                assert_eq!(calls as u64, expected_calls);
                assert_eq!(stats.completed, completed);
                assert_eq!(stats.failed, 1 - completed);
                assert_eq!(stats.retries, expected_calls - 1);
                assert_eq!(stats.pending, 0);
            }
        }
    }

    #[tokio::test]
    async fn embedding_retry_makes_progress_with_full_queue() {
        let (queue, resume, mut received) = scripted_queue(1, 1, 1);
        enqueue_first_and_second(&queue, &mut received).await;
        resume.notify_one();

        let mut messages = tokio::time::timeout(Duration::from_secs(5), async {
            [
                received.recv().await.unwrap(),
                received.recv().await.unwrap(),
            ]
        })
        .await
        .expect("the retry and buffered work must both make progress");
        messages.sort();
        assert_eq!(messages, ["first", "second"]);

        let stats = terminal_stats(&queue, 2).await;
        assert_eq!(stats.completed, 2);
        assert_eq!(stats.failed, 0);
        assert_eq!(stats.retries, 1);
        assert_eq!(stats.pending, 0);
    }

    #[tokio::test]
    async fn embedding_retry_joins_queue_tail_when_space_is_available() {
        let (queue, resume, mut received) = scripted_queue(2, 1, 1);
        enqueue_first_and_second(&queue, &mut received).await;
        resume.notify_one();

        assert_eq!(next_message(&mut received).await.as_deref(), Some("second"));
        assert_eq!(next_message(&mut received).await.as_deref(), Some("first"));
    }

    #[tokio::test]
    async fn dropping_queue_drains_accepted_work_and_releases_service() {
        let (queue, resume, mut received) = scripted_queue(2, 1, 1);
        enqueue_first_and_second(&queue, &mut received).await;
        drop(queue);
        resume.notify_one();

        assert_eq!(next_message(&mut received).await.as_deref(), Some("second"));
        assert_eq!(next_message(&mut received).await.as_deref(), Some("first"));
        assert_eq!(next_message(&mut received).await, None);
    }

    #[tokio::test]
    async fn repeated_task_ids_count_each_accepted_task() {
        let (queue, resume, mut received) = scripted_queue(2, 0, 2);
        let task = IndexTask::new("repeated".to_string(), Uuid::nil(), serde_json::json!({}));
        queue.enqueue(task.clone()).await.unwrap();
        assert_eq!(
            next_message(&mut received).await.as_deref(),
            Some("repeated")
        );
        queue.enqueue(task).await.unwrap();

        let stats = queue.stats().await;
        assert_eq!((stats.pending, stats.completed, stats.failed), (2, 0, 0));

        resume.notify_one();
        assert_eq!(
            next_message(&mut received).await.as_deref(),
            Some("repeated")
        );
        let stats = queue.stats().await;
        assert_eq!((stats.pending, stats.completed, stats.failed), (1, 1, 0));

        resume.notify_one();
        let stats = terminal_stats(&queue, 2).await;
        assert_eq!((stats.pending, stats.completed, stats.failed), (0, 2, 0));
    }

    #[tokio::test]
    async fn maxed_attempt_counter_fails_without_stopping_the_queue() {
        let (queue, _, _) = scripted_queue(2, 1, 0);
        let mut task = IndexTask::new("first".to_string(), Uuid::nil(), serde_json::json!({}));
        task.attempts = u32::MAX;
        task.max_retries = u32::MAX;
        queue.enqueue(task).await.unwrap();
        queue
            .index_message("second".to_string(), Uuid::nil(), serde_json::json!({}))
            .await
            .unwrap();

        let stats = terminal_stats(&queue, 2).await;
        assert_eq!(
            (stats.pending, stats.completed, stats.failed, stats.retries),
            (0, 1, 1, 0)
        );
    }

    #[test]
    fn index_task_creation() {
        let room_id = Uuid::new_v4();
        let task = IndexTask::new("Hello world".to_string(), room_id, serde_json::json!({}));

        assert!(!task.message.is_empty());
        assert_eq!(task.room_id, room_id);
        assert_eq!(task.attempts, 0);
    }

    #[test]
    fn index_task_retry_logic() {
        let mut task = IndexTask::new("Test".to_string(), Uuid::new_v4(), serde_json::json!({}));
        task.max_retries = 2;

        assert!(task.can_retry());
        task.increment_attempt();
        assert!(task.can_retry());
        task.increment_attempt();
        assert!(!task.can_retry());
    }

    #[tokio::test]
    async fn sync_queue_operations() {
        let queue = SyncIndexingQueue::new();

        assert!(queue.is_empty().await);

        let task = IndexTask::new("Test".to_string(), Uuid::new_v4(), serde_json::json!({}));
        queue.push(task).await;

        assert_eq!(queue.len().await, 1);
        assert_eq!(queue.stats().await.pending, 1);
        assert!(!queue.is_empty().await);

        let popped = queue.pop().await;
        assert!(popped.is_some());
        assert!(queue.is_empty().await);
    }

    #[tokio::test]
    async fn queue_stats() {
        let queue = SyncIndexingQueue::new();
        let stats = queue.stats().await;

        assert_eq!(stats.pending, 0);
        assert_eq!(stats.completed, 0);
        assert_eq!(stats.failed, 0);
        assert_eq!(stats.retries, 0);
    }

    #[test]
    fn retry_respects_max_retries() {
        let mut task = IndexTask::new("Test".to_string(), Uuid::new_v4(), serde_json::json!({}));
        task.max_retries = 3;

        assert!(task.can_retry());
        task.increment_attempt();
        assert_eq!(task.attempts, 1);
        assert!(task.can_retry());

        task.increment_attempt();
        task.increment_attempt();
        assert_eq!(task.attempts, 3);
        assert!(!task.can_retry());
    }
}
