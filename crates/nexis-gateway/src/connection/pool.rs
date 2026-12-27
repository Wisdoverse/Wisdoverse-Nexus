//! High-performance connection management for 100K+ WebSocket connections
//!
//! Uses sharding to reduce lock contention.

use std::collections::{hash_map::Entry, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{broadcast, OwnedSemaphorePermit, RwLock, Semaphore};
use uuid::Uuid;

use crate::metrics::{
    record_pool_message_dropped, record_pool_message_sent, track_pool_entry_added,
    track_pool_entry_dropped, POOL_CONNECTIONS_TOTAL,
};

/// Default number of shards for connection pool
const DEFAULT_SHARD_COUNT: usize = 64;

/// Default max connections
const DEFAULT_MAX_CONNECTIONS: usize = 100_000;

/// Connection ID type
pub type ConnectionId = Uuid;

/// A connected client
#[derive(Debug, Clone)]
pub struct Connection {
    pub id: ConnectionId,
    pub member_id: String,
    pub room_id: Option<String>,
    pub connected_at: time::OffsetDateTime,
    pub last_activity: Instant,
    pub last_heartbeat: Instant,
}

impl Connection {
    /// Update heartbeat timestamp
    pub fn update_heartbeat(&mut self) {
        self.last_heartbeat = Instant::now();
    }

    /// Check if connection is stale (no heartbeat for given duration)
    pub fn is_stale(&self, max_idle_secs: u64) -> bool {
        self.last_heartbeat.elapsed().as_secs() > max_idle_secs
    }
}

/// Statistics for the connection pool
#[derive(Debug, Clone, Default)]
pub struct PoolStats {
    pub total_connections: usize,
    pub active_shards: usize,
    pub messages_sent: u64,
    pub messages_dropped: u64,
}

struct ConnectionEntry {
    connection: Connection,
    _permit: OwnedSemaphorePermit,
}

impl Drop for ConnectionEntry {
    fn drop(&mut self) {
        track_pool_entry_dropped();
    }
}

/// High-performance connection manager with sharding
pub struct ShardedConnectionManager {
    shards: Vec<RwLock<HashMap<ConnectionId, ConnectionEntry>>>,
    shard_mask: usize,
    active_connections: AtomicUsize,
    connection_slots: Arc<Semaphore>,
    message_tx: broadcast::Sender<BroadcastMessage>,
    messages_sent: AtomicU64,
    messages_dropped: AtomicU64,
    peak_connections: AtomicUsize,
}

#[derive(Debug, Clone)]
pub struct BroadcastMessage {
    pub room_id: Option<String>,
    pub payload: String,
}

impl ShardedConnectionManager {
    /// Create a new connection manager with default settings (100K connections, 64 shards)
    pub fn new() -> Self {
        Self::with_config(DEFAULT_MAX_CONNECTIONS, DEFAULT_SHARD_COUNT)
    }

    /// Create a new connection manager with explicit max connection count
    pub fn with_max_connections(max_connections: usize) -> Self {
        Self::with_config(max_connections, DEFAULT_SHARD_COUNT)
    }

    /// Create a new connection manager with custom configuration
    pub fn with_config(max_connections: usize, shard_count: usize) -> Self {
        // Ensure shard count is power of 2 for efficient masking
        let shard_count = shard_count.next_power_of_two();
        let shard_mask = shard_count - 1;

        let shards = (0..shard_count)
            .map(|_| RwLock::new(HashMap::new()))
            .collect();

        let (message_tx, _) = broadcast::channel(10000);

        Self {
            shards,
            shard_mask,
            active_connections: AtomicUsize::new(0),
            connection_slots: Arc::new(Semaphore::new(max_connections)),
            message_tx,
            messages_sent: AtomicU64::new(0),
            messages_dropped: AtomicU64::new(0),
            peak_connections: AtomicUsize::new(0),
        }
    }

    /// Get the shard index for a connection ID
    #[inline]
    fn shard_index(&self, id: ConnectionId) -> usize {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        id.hash(&mut hasher);
        (hasher.finish() as usize) & self.shard_mask
    }

    /// Try to add a new connection, returning None when the pool is saturated
    pub async fn try_add_connection(&self, member_id: String) -> Option<ConnectionId> {
        let permit = self.connection_slots.clone().try_acquire_owned().ok()?;
        let id = Uuid::new_v4();
        let shard_idx = self.shard_index(id);
        let connection = Connection {
            id,
            member_id,
            room_id: None,
            connected_at: time::OffsetDateTime::now_utc(),
            last_activity: Instant::now(),
            last_heartbeat: Instant::now(),
        };

        let mut connections = self.shards[shard_idx].write().await;
        let count = match connections.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(ConnectionEntry {
                    connection,
                    _permit: permit,
                });
                track_pool_entry_added();
                self.active_connections.fetch_add(1, Ordering::Relaxed) + 1
            }
            Entry::Occupied(mut entry) => {
                entry.get_mut().connection = connection;
                drop(permit);
                self.connection_count()
            }
        };
        self.peak_connections.fetch_max(count, Ordering::Relaxed);
        POOL_CONNECTIONS_TOTAL.inc();
        drop(connections);

        tracing::debug!(
            connection_id = %id,
            shard = shard_idx,
            total = count,
            "Connection added"
        );

        Some(id)
    }

    /// Add a new connection (panics if pool is saturated)
    pub async fn add_connection(&self, member_id: String) -> ConnectionId {
        self.try_add_connection(member_id)
            .await
            .expect("connection pool saturated")
    }

    /// Remove a connection
    pub async fn remove_connection(&self, id: ConnectionId) {
        let shard_idx = self.shard_index(id);
        let mut connections = self.shards[shard_idx].write().await;
        if let Some(entry) = connections.remove(&id) {
            let count = self.active_connections.fetch_sub(1, Ordering::Relaxed) - 1;
            // Another shard can reuse the permit as soon as the entry drops.
            drop(entry);
            drop(connections);

            tracing::debug!(
                connection_id = %id,
                shard = shard_idx,
                total = count,
                "Connection removed"
            );
        }
    }

    /// Get a connection by ID
    pub async fn get_connection(&self, id: ConnectionId) -> Option<Connection> {
        let shard_idx = self.shard_index(id);
        self.shards[shard_idx]
            .read()
            .await
            .get(&id)
            .map(|entry| entry.connection.clone())
    }

    /// Update connection's room assignment
    pub async fn set_room(&self, id: ConnectionId, room_id: Option<String>) -> bool {
        let shard_idx = self.shard_index(id);
        let mut connections = self.shards[shard_idx].write().await;
        if let Some(entry) = connections.get_mut(&id) {
            entry.connection.room_id = room_id;
            entry.connection.last_activity = Instant::now();
            true
        } else {
            false
        }
    }

    /// Get connection count
    pub fn connection_count(&self) -> usize {
        self.active_connections.load(Ordering::Relaxed)
    }

    /// Get peak connection count
    pub fn peak_connection_count(&self) -> usize {
        self.peak_connections.load(Ordering::Relaxed)
    }

    /// Get pool statistics
    pub fn stats(&self) -> PoolStats {
        let total = self.active_connections.load(Ordering::Relaxed);
        let active_shards = self
            .shards
            .iter()
            .filter(|shard| {
                // Non-blocking check - might be slightly inaccurate
                shard
                    .try_read()
                    .is_ok_and(|connections| !connections.is_empty())
            })
            .count();

        PoolStats {
            total_connections: total,
            active_shards,
            messages_sent: self.messages_sent.load(Ordering::Relaxed),
            messages_dropped: self.messages_dropped.load(Ordering::Relaxed),
        }
    }

    /// Subscribe to broadcast messages
    pub fn subscribe(&self) -> broadcast::Receiver<BroadcastMessage> {
        self.message_tx.subscribe()
    }

    /// Broadcast a message to all connections (or room-specific)
    pub async fn broadcast(&self, room_id: Option<String>, message: String) {
        let msg = BroadcastMessage {
            room_id,
            payload: message,
        };

        let receiver_count = self.message_tx.receiver_count();
        if receiver_count > 0 {
            if self.message_tx.send(msg).is_err() {
                self.messages_dropped.fetch_add(1, Ordering::Relaxed);
                record_pool_message_dropped();
            } else {
                self.messages_sent.fetch_add(1, Ordering::Relaxed);
                record_pool_message_sent();
            }
        }
    }

    /// Get all connection IDs (for debugging/admin)
    pub async fn all_connection_ids(&self) -> Vec<ConnectionId> {
        let mut ids = Vec::new();
        for shard in &self.shards {
            let connections = shard.read().await;
            ids.extend(connections.keys().copied());
        }
        ids
    }

    /// Get connections count per shard (for load balancing diagnostics)
    pub async fn shard_distribution(&self) -> Vec<usize> {
        let mut distribution = Vec::with_capacity(self.shards.len());
        for shard in &self.shards {
            distribution.push(shard.read().await.len());
        }
        distribution
    }

    /// Clean up inactive connections (optional maintenance)
    pub async fn cleanup_inactive(&self, max_idle_secs: u64) -> usize {
        let now = Instant::now();
        self.cleanup(
            |conn| now.duration_since(conn.last_activity).as_secs() > max_idle_secs,
            "Removed inactive connection",
        )
        .await
    }

    /// Remove connections that haven't sent heartbeat
    pub async fn cleanup_stale(&self, max_idle_secs: u64) -> usize {
        self.cleanup(
            |conn| conn.is_stale(max_idle_secs),
            "Removed stale connection (no heartbeat)",
        )
        .await
    }

    async fn cleanup(
        &self,
        is_expired: impl Fn(&Connection) -> bool,
        message: &'static str,
    ) -> usize {
        let mut removed = 0;

        for (shard_idx, shard) in self.shards.iter().enumerate() {
            shard.write().await.retain(|id, entry| {
                if !is_expired(&entry.connection) {
                    return true;
                }
                self.active_connections.fetch_sub(1, Ordering::Relaxed);
                removed += 1;
                tracing::debug!(
                    connection_id = %id,
                    shard = shard_idx,
                    "{message}"
                );
                false
            });
        }

        removed
    }
}

impl Default for ShardedConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn assert_pool_state(
        manager: &ShardedConnectionManager,
        capacity: usize,
        expected: &[ConnectionId],
    ) {
        let mut actual = manager.all_connection_ids().await;
        actual.sort_unstable();
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        assert_eq!(actual, expected);
        assert_eq!(manager.connection_count(), expected.len());
        assert_eq!(manager.stats().total_connections, expected.len());
        assert_eq!(
            manager.shard_distribution().await.iter().sum::<usize>(),
            expected.len()
        );
        assert_eq!(
            manager.connection_slots.available_permits() + expected.len(),
            capacity
        );
    }

    #[tokio::test]
    async fn pool_tracks_capacity_and_peak_through_reuse() {
        for (capacity, fill) in [(0, 0), (1, 1), (2, 2), (5, 5), (10, 2), (100, 50)] {
            let manager = ShardedConnectionManager::with_max_connections(capacity);
            assert_pool_state(&manager, capacity, &[]).await;
            let mut ids = Vec::new();
            for i in 0..fill {
                ids.push(manager.add_connection(format!("user_{i}")).await);
            }
            assert_pool_state(&manager, capacity, &ids).await;
            assert_eq!(manager.peak_connection_count(), fill);
            if fill == capacity {
                assert!(manager
                    .try_add_connection("overflow".to_string())
                    .await
                    .is_none());
            }

            let Some(id) = ids.pop() else { continue };
            manager.remove_connection(id).await;
            manager.remove_connection(id).await;
            assert_pool_state(&manager, capacity, &ids).await;
            ids.push(
                manager
                    .try_add_connection("replacement".to_string())
                    .await
                    .unwrap(),
            );
            assert_pool_state(&manager, capacity, &ids).await;
            for id in ids {
                manager.remove_connection(id).await;
            }
            assert_pool_state(&manager, capacity, &[]).await;
            assert_eq!(manager.peak_connection_count(), fill);
        }
    }

    #[tokio::test]
    async fn pool_tracks_membership_and_room_assignment() {
        let manager = ShardedConnectionManager::with_config(100, 16);
        assert_eq!(manager.stats().active_shards, 0);
        assert!(manager.get_connection(Uuid::nil()).await.is_none());
        assert!(
            !manager
                .set_room(Uuid::nil(), Some("room".to_string()))
                .await
        );
        manager.remove_connection(Uuid::nil()).await;
        assert_pool_state(&manager, 100, &[]).await;
        assert!(manager
            .shard_distribution()
            .await
            .iter()
            .all(|&count| count == 0));

        let id = manager.add_connection("alice".to_string()).await;
        let conn = manager.get_connection(id).await.unwrap();
        assert_eq!(conn.id, id);
        assert_eq!(conn.member_id, "alice");
        assert!(conn.room_id.is_none());

        let old_activity = Instant::now() - Duration::from_secs(120);
        manager.shards[manager.shard_index(id)]
            .write()
            .await
            .get_mut(&id)
            .unwrap()
            .connection
            .last_activity = old_activity;

        for room in [Some("room_123".to_string()), None] {
            assert!(manager.set_room(id, room.clone()).await);
            let updated = manager.get_connection(id).await.unwrap();
            assert_eq!(updated.room_id, room);
            assert!(updated.last_activity > old_activity);
            assert_eq!(updated.last_heartbeat, conn.last_heartbeat);
        }
        assert_pool_state(&manager, 100, &[id]).await;
    }

    #[tokio::test]
    async fn sharded_manager_distributes_across_shards() {
        let manager = ShardedConnectionManager::with_config(1000, 16);

        // Add many connections
        for i in 0..100 {
            manager.add_connection(format!("user_{}", i)).await;
        }

        let distribution = manager.shard_distribution().await;

        // All shards should have roughly similar load (not exact due to hash distribution)
        let total: usize = distribution.iter().sum();
        assert_eq!(total, 100);

        // At least some shards should have connections
        let non_empty = distribution.iter().filter(|&&c| c > 0).count();
        assert!(
            non_empty > 1,
            "Connections should be distributed across shards"
        );
    }

    #[tokio::test]
    async fn sharded_manager_broadcast() {
        let manager = ShardedConnectionManager::new();
        let mut rx = manager.subscribe();

        manager
            .broadcast(Some("room_1".to_string()), "hello".to_string())
            .await;

        let msg = rx.try_recv().unwrap();
        assert_eq!(msg.room_id, Some("room_1".to_string()));
        assert_eq!(msg.payload, "hello");
    }

    #[test]
    fn heartbeat_refresh_leaves_activity_unchanged() {
        let now = Instant::now();
        let mut conn = Connection {
            id: Uuid::nil(),
            member_id: "test".to_string(),
            room_id: None,
            connected_at: time::OffsetDateTime::now_utc(),
            last_activity: now,
            last_heartbeat: now,
        };
        assert!(!conn.is_stale(60));
        conn.last_heartbeat = now - Duration::from_secs(120);
        assert!(conn.is_stale(60));
        conn.update_heartbeat();
        assert!(!conn.is_stale(60));
        assert_eq!(conn.last_activity, now);
    }

    #[tokio::test]
    async fn cleanup_releases_slots_for_the_selected_timestamp() {
        const DAY: u64 = 86_400;
        for threshold in [0, 60] {
            let manager = ShardedConnectionManager::with_max_connections(3);
            assert_eq!(manager.cleanup_inactive(0).await, 0);
            assert_eq!(manager.cleanup_stale(0).await, 0);

            let inactive = manager.add_connection("inactive".to_string()).await;
            let stale = manager.add_connection("stale".to_string()).await;
            let fresh = manager.add_connection("fresh".to_string()).await;
            let now = Instant::now();
            let old = now - Duration::from_secs(120);
            let recent = now + Duration::from_secs(DAY);
            for (id, activity, heartbeat) in [
                (inactive, old, recent),
                (stale, recent, old),
                (fresh, recent, recent),
            ] {
                let mut shard = manager.shards[manager.shard_index(id)].write().await;
                let connection = &mut shard.get_mut(&id).unwrap().connection;
                connection.last_activity = activity;
                connection.last_heartbeat = heartbeat;
            }
            assert_pool_state(&manager, 3, &[inactive, stale, fresh]).await;
            assert_eq!(manager.cleanup_inactive(DAY).await, 0);
            assert_eq!(manager.cleanup_stale(DAY).await, 0);
            assert_eq!(manager.cleanup_inactive(threshold).await, 1);
            assert_pool_state(&manager, 3, &[stale, fresh]).await;
            assert_eq!(manager.cleanup_stale(threshold).await, 1);
            assert_pool_state(&manager, 3, &[fresh]).await;
            let first = manager.add_connection("replacement_1".to_string()).await;
            let second = manager.add_connection("replacement_2".to_string()).await;
            assert_pool_state(&manager, 3, &[fresh, first, second]).await;
            assert_eq!(manager.peak_connection_count(), 3);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_add_remove_connections() {
        let manager = Arc::new(ShardedConnectionManager::with_max_connections(100));
        let adds = (0..100).map(|i| {
            let manager = manager.clone();
            tokio::spawn(async move { manager.add_connection(format!("user_{i}")).await })
        });
        let ids: Vec<_> = futures::future::join_all(adds)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ids.len(), 100);
        assert_pool_state(&manager, 100, &ids).await;

        let replacements = ids.into_iter().map(|id| {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager.remove_connection(id).await;
                manager.add_connection("replacement".to_string()).await
            })
        });
        let ids: Vec<_> = futures::future::join_all(replacements)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert_pool_state(&manager, 100, &ids).await;

        let removes = ids.into_iter().map(|id| {
            let manager = manager.clone();
            tokio::spawn(async move { manager.remove_connection(id).await })
        });
        for result in futures::future::join_all(removes).await {
            result.unwrap();
        }
        assert_pool_state(&manager, 100, &[]).await;
        assert_eq!(manager.peak_connection_count(), 100);
    }

    #[tokio::test]
    async fn concurrent_broadcast_stress() {
        let manager = Arc::new(ShardedConnectionManager::new());

        // Add some connections first
        for i in 0..50 {
            manager.add_connection(format!("user_{}", i)).await;
        }

        let mut handles = vec![];

        // Spawn many concurrent broadcasts
        for i in 0..100 {
            let mgr = manager.clone();
            handles.push(tokio::spawn(async move {
                mgr.broadcast(Some(format!("room_{}", i % 10)), format!("message_{}", i))
                    .await
            }));
        }

        futures::future::join_all(handles).await;

        // Verify message counters work correctly
        let stats = manager.stats();
        // Note: stats might show 0 sent if no subscribers
        assert!(stats.messages_sent + stats.messages_dropped <= 100);
    }

    #[tokio::test]
    async fn high_concurrency_many_shards() {
        let manager = Arc::new(ShardedConnectionManager::with_config(10000, 128));
        let mut handles = vec![];

        // Add 1000 connections concurrently across 128 shards
        for i in 0..1000 {
            let mgr = manager.clone();
            handles.push(tokio::spawn(async move {
                mgr.add_connection(format!("concurrent_user_{}", i)).await
            }));
        }

        futures::future::join_all(handles).await;
        assert_eq!(manager.connection_count(), 1000);

        // Check distribution
        let dist = manager.shard_distribution().await;
        let active_shards = dist.iter().filter(|&&c| c > 0).count();
        // With 1000 connections and 128 shards, many should be active
        assert!(active_shards > 50);
    }

    #[tokio::test]
    async fn canceling_lock_wait_preserves_membership_and_slots() {
        let manager = ShardedConnectionManager::with_config(1, 1);
        let shard = manager.shards[0].write().await;
        {
            let mut add = Box::pin(manager.try_add_connection("canceled".to_string()));
            assert!(futures::poll!(&mut add).is_pending());
            assert_eq!(manager.connection_slots.available_permits(), 0);
            assert!(manager
                .try_add_connection("overflow".to_string())
                .await
                .is_none());
        }
        assert!(shard.is_empty());
        drop(shard);
        assert_pool_state(&manager, 1, &[]).await;

        let id = manager.add_connection("admitted".to_string()).await;
        let shard = manager.shards[0].write().await;
        {
            let mut remove = Box::pin(manager.remove_connection(id));
            assert!(futures::poll!(&mut remove).is_pending());
        }
        assert!(shard.contains_key(&id));
        drop(shard);
        assert_pool_state(&manager, 1, &[id]).await;

        manager.remove_connection(id).await;
        assert_pool_state(&manager, 1, &[]).await;
        assert!(manager
            .try_add_connection("replacement".to_string())
            .await
            .is_some());
    }
}
