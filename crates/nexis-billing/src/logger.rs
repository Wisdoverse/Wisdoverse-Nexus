//! Async request logger with bounded channel.

use crate::db::DbPool;
use crate::pricing::calculate_cost;
use nexis_protocol::timestamp::{format_rfc3339, UtcTimestamp};
use serde::Serialize;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Request status enum.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    Success,
    Error,
    RateLimited,
}

impl std::fmt::Display for RequestStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Success => write!(f, "success"),
            Self::Error => write!(f, "error"),
            Self::RateLimited => write!(f, "rate_limited"),
        }
    }
}

/// A log entry to be persisted.
#[derive(Debug, Clone, Serialize)]
pub struct RequestLogEntry {
    pub api_key_id: String,
    pub model: String,
    pub provider: String,
    pub prompt_snippet: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub latency_ms: f64,
    pub status: RequestStatus,
    pub error_message: Option<String>,
}

impl RequestLogEntry {
    /// Keep the first 500 Unicode scalar values of the prompt.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        api_key_id: String,
        model: String,
        provider: String,
        prompt_snippet: String,
        prompt_tokens: u32,
        completion_tokens: u32,
        latency_ms: f64,
        status: RequestStatus,
        error_message: Option<String>,
    ) -> Self {
        let mut snippet = prompt_snippet;
        if let Some((end, _)) = snippet.char_indices().nth(500) {
            snippet.truncate(end);
        }
        Self {
            api_key_id,
            model,
            provider,
            prompt_snippet: snippet,
            prompt_tokens,
            completion_tokens,
            latency_ms,
            status,
            error_message,
        }
    }

    /// Calculate the cost for this log entry.
    pub fn cost_usd(&self) -> f64 {
        calculate_cost(&self.model, self.prompt_tokens, self.completion_tokens)
    }
}

/// Async request logger.
///
/// Uses a bounded mpsc channel (capacity 4096). When the channel is full,
/// logs are dropped and a counter can be incremented externally.
pub struct RequestLogger {
    tx: mpsc::Sender<RequestLogEntry>,
}

impl RequestLogger {
    /// Create and spawn the logger task. Returns the sender half.
    pub fn new(db: DbPool) -> Self {
        let (tx, mut rx) = mpsc::channel::<RequestLogEntry>(4096);

        tokio::spawn(async move {
            while let Some(entry) = rx.recv().await {
                if let Err(e) = persist_entry(&db, &entry).await {
                    tracing::warn!("Failed to persist billing log: {e}");
                }
            }
            tracing::info!("RequestLogger consumer shut down");
        });

        Self { tx }
    }

    /// Try to send a log entry. Returns false if dropped (channel full).
    /// Caller should increment `billing_logs_dropped_total` when false.
    pub fn try_log(&self, entry: RequestLogEntry) -> bool {
        self.tx.try_send(entry).is_ok()
    }
}

async fn persist_entry(db: &DbPool, entry: &RequestLogEntry) -> Result<(), rusqlite::Error> {
    let id = format!("log_{}", Uuid::now_v7());
    let now = UtcTimestamp::now_utc();
    let timestamp = format_rfc3339(now);
    let date = now.date().to_string();
    let cost = entry.cost_usd();
    let status_str = entry.status.to_string();
    let prompt_snippet = entry.prompt_snippet.clone();
    let api_key_id = entry.api_key_id.clone();
    let model = entry.model.clone();
    let provider = entry.provider.clone();
    let prompt_tokens = entry.prompt_tokens;
    let completion_tokens = entry.completion_tokens;
    let latency_ms = entry.latency_ms;
    let error_message = entry.error_message.clone();

    db.spawn_blocking(move |conn| {
        let transaction = conn.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO request_logs (id, timestamp, api_key_id, model, prompt_snippet, \
             prompt_tokens, completion_tokens, latency_ms, status, error_message, cost_usd, provider) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                id,
                timestamp,
                api_key_id,
                model,
                prompt_snippet,
                prompt_tokens,
                completion_tokens,
                latency_ms,
                status_str,
                error_message,
                cost,
                provider,
            ],
        )?;

        transaction.execute(
            "INSERT INTO daily_usage (date, api_key_id, model, prompt_tokens, completion_tokens, cost_usd, request_count) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1) \
             ON CONFLICT(date, api_key_id, model) DO UPDATE SET \
             prompt_tokens = prompt_tokens + ?4, \
             completion_tokens = completion_tokens + ?5, \
             cost_usd = cost_usd + ?6, \
             request_count = request_count + 1",
            rusqlite::params![date, api_key_id, model, prompt_tokens, completion_tokens, cost],
        )?;

        transaction.commit()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;
    use tempfile::tempdir;

    fn make_entry() -> RequestLogEntry {
        RequestLogEntry::new(
            "key_test".into(),
            "gpt-4o".into(),
            "openai".into(),
            "Hello world".into(),
            100,
            50,
            1234.0,
            RequestStatus::Success,
            None,
        )
    }

    async fn insert_test_key(db: &DbPool) {
        db.spawn_blocking(|conn| {
            conn.execute(
                "INSERT INTO api_keys (id, name, key_hash, created_at, updated_at) VALUES ('key_test', 'test', 'hash123', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        }).await.unwrap();
    }

    #[tokio::test]
    async fn test_logger_persists_entry() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let db = DbPool::open(&db_path).unwrap();
        let logger = RequestLogger::new(db.clone());
        insert_test_key(&db).await;

        let entry = make_entry();
        assert!(logger.try_log(entry));

        let count = wait_for_request_log_count(&db, 1).await;
        assert_eq!(count, 1);

        let (cost, timestamp, date): (f64, String, String) = db
            .spawn_blocking(|conn| {
                conn.query_row(
                    "SELECT request_logs.cost_usd, timestamp, date FROM request_logs CROSS JOIN daily_usage",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .await
            .unwrap();
        assert!((cost - (100f64 * 2.5 / 1_000_000.0 + 50f64 * 10.0 / 1_000_000.0)).abs() < 0.0001);
        assert!(timestamp.ends_with("+00:00"));
        assert!(timestamp.starts_with(&format!("{date}T")));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn request_log_and_daily_usage_commit_together(
            operations in prop::collection::vec(
                (
                    0..3usize,
                    any::<u16>(),
                    any::<u16>(),
                    prop::sample::select(vec![
                        RequestStatus::Success,
                        RequestStatus::Error,
                        RequestStatus::RateLimited,
                    ]),
                    any::<bool>(),
                ),
                1..16,
            ),
        ) {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(async {
                    let dir = tempdir().unwrap();
                    let db = DbPool::open(&dir.path().join("test.db")).unwrap();
                    insert_test_key(&db).await;
                    db.spawn_blocking(|conn| {
                        conn.execute_batch(
                            "CREATE TRIGGER reject_test_usage BEFORE INSERT ON daily_usage
                             WHEN NEW.prompt_tokens >= 65536
                             BEGIN SELECT RAISE(ABORT, 'test rejection'); END;",
                        )
                    })
                    .await
                    .unwrap();

                    let models = ["gpt-4o", "gpt-4o-mini", "unpriced-test-model"];
                    let (model, prompt, completion, status, _) = operations[0];
                    // Exercise rejection and recovery in every generated case.
                    let required = [true, false, true, false]
                        .map(|reject| (model, prompt, completion, status, reject));
                    let mut committed = BTreeMap::<_, (i64, i64, i64, f64)>::new();
                    for (model, prompt, completion, status, reject) in required.into_iter().chain(operations) {
                        let model = models[model];
                        let mut entry = make_entry();
                        entry.model = model.to_string();
                        entry.prompt_tokens = u32::from(prompt) + if reject { 65536 } else { 0 };
                        entry.completion_tokens = u32::from(completion);
                        entry.status = status;

                        let result = persist_entry(&db, &entry).await;
                        if reject {
                            prop_assert!(
                                matches!(&result, Err(rusqlite::Error::SqliteFailure(_, Some(message))) if message == "test rejection"),
                                "expected the daily usage write to fail, got {:?}",
                                result,
                            );
                        } else {
                            prop_assert!(result.is_ok(), "{:?}", result);
                            let (count, prompt_total, completion_total, cost) = committed.entry(model).or_default();
                            *count += 1;
                            *prompt_total += i64::from(prompt);
                            *completion_total += i64::from(completion);
                            *cost += entry.cost_usd();
                        }

                        let rows = db
                            .spawn_blocking(|conn| {
                                let mut statement = conn.prepare(
                                    "SELECT 'request_logs' AS source, model, COUNT(*), SUM(prompt_tokens),
                                            SUM(completion_tokens), SUM(cost_usd)
                                     FROM request_logs GROUP BY model
                                     UNION ALL
                                     SELECT 'daily_usage', model, SUM(request_count), SUM(prompt_tokens),
                                            SUM(completion_tokens), SUM(cost_usd)
                                     FROM daily_usage GROUP BY model
                                     ORDER BY source, model",
                                )?;
                                let rows = statement.query_map([], |row| {
                                    Ok((
                                        row.get::<_, String>(0)?,
                                        row.get::<_, String>(1)?,
                                        row.get::<_, i64>(2)?,
                                        row.get::<_, i64>(3)?,
                                        row.get::<_, i64>(4)?,
                                        row.get::<_, f64>(5)?,
                                    ))
                                })?;
                                rows.collect::<Result<Vec<_>, _>>()
                            })
                            .await
                            .unwrap();
                        prop_assert_eq!(rows.len(), 2 * committed.len(), "persisted rows: {:?}", rows);
                        let expected = ["daily_usage", "request_logs"].into_iter().flat_map(|source| {
                            committed.iter().map(move |(&model, &totals)| (source, model, totals))
                        });
                        for ((source, model, count, prompt, completion, cost), (expected_source, expected_model, totals))
                            in rows.into_iter().zip(expected)
                        {
                            let (expected_count, expected_prompt, expected_completion, expected_cost) = totals;
                            prop_assert_eq!(
                                (source.as_str(), model.as_str(), count, prompt, completion),
                                (expected_source, expected_model, expected_count, expected_prompt, expected_completion),
                            );
                            prop_assert!((cost - expected_cost).abs() < 1e-8, "{} {} cost: {} vs {}", source, model, cost, expected_cost);
                        }
                    }
                    Ok(())
                })?;
        }
    }

    #[tokio::test]
    async fn test_channel_overflow_returns_false() {
        let dir = tempdir().unwrap();
        let _db = DbPool::open(&dir.path().join("test2.db")).unwrap();

        // Use a tiny channel to test overflow
        let (tx, _rx) = mpsc::channel::<RequestLogEntry>(1);

        // Fill the channel
        tx.try_send(make_entry()).unwrap(); // capacity=1

        // Block the receiver so channel stays full
        let _guard = tokio::spawn(async move {
            // Never consume — intentionally leak to keep channel full
            std::future::pending::<()>().await;
        });

        // This should fail (dropped)
        assert!(tx.try_send(make_entry()).is_err());
    }

    #[test]
    fn snippet_keeps_the_first_500_unicode_scalars() {
        for prefix in [0, 1, 497, 498, 499, 500, 501] {
            for tail in ["x", "é", "界", "🪐", "e\u{301}"] {
                let prompt = "a".repeat(prefix) + &tail.repeat(300);
                let expected: String = prompt.chars().take(500).collect();
                let entry = RequestLogEntry::new(
                    "k".into(),
                    "m".into(),
                    "p".into(),
                    prompt,
                    100,
                    50,
                    1.0,
                    RequestStatus::Success,
                    None,
                );
                assert_eq!(entry.prompt_snippet, expected);
            }
        }
    }

    async fn wait_for_request_log_count(db: &DbPool, expected: i64) -> i64 {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let count: i64 = db
                .spawn_blocking(|conn| {
                    conn.query_row("SELECT COUNT(*) FROM request_logs", [], |row| {
                        row.get::<_, i64>(0)
                    })
                })
                .await
                .unwrap();

            if count >= expected || tokio::time::Instant::now() >= deadline {
                return count;
            }

            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}
