//! Synchronization interfaces and in-memory test provider.

use crate::crdt::types::{Clock, DocId};
use std::collections::HashMap;

/// Per-document synchronization metadata.
#[derive(Debug, Clone, Default)]
pub struct SyncState {
    /// Last observed logical clock for this document.
    pub clock: Clock,
    /// Size in bytes for the latest stored update payload.
    pub last_update_len: usize,
}

/// Basic sync abstraction for pushing/pulling document updates.
pub trait DocumentSync {
    /// Store a new update for a document.
    fn push_update(&mut self, doc_id: DocId, update: Vec<u8>);
    /// Fetch the most recent update for a document.
    fn pull_update(&self, doc_id: DocId) -> Option<Vec<u8>>;
    /// Read synchronization metadata for a document.
    fn state(&self, doc_id: DocId) -> Option<&SyncState>;
}

/// In-memory sync provider intended for tests.
#[derive(Debug, Default)]
pub struct InMemorySyncProvider {
    updates: HashMap<DocId, Vec<u8>>,
    states: HashMap<DocId, SyncState>,
}

impl InMemorySyncProvider {
    /// Create a new empty in-memory provider.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl DocumentSync for InMemorySyncProvider {
    fn push_update(&mut self, doc_id: DocId, update: Vec<u8>) {
        let len = update.len();
        self.updates.insert(doc_id, update);

        let state = self.states.entry(doc_id).or_default();
        state.last_update_len = len;
    }

    fn pull_update(&self, doc_id: DocId) -> Option<Vec<u8>> {
        self.updates.get(&doc_id).cloned()
    }

    fn state(&self, doc_id: DocId) -> Option<&SyncState> {
        self.states.get(&doc_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_recent_update_is_visible_for_the_same_document() {
        let mut sync = InMemorySyncProvider::new();
        let doc = DocId::from_u128(1);
        let other_doc = DocId::from_u128(2);
        sync.push_update(doc, vec![1, 2, 3]);
        sync.push_update(other_doc, vec![8]);
        sync.push_update(doc, vec![4, 5, 6, 7]);

        assert_eq!(sync.pull_update(doc), Some(vec![4, 5, 6, 7]));
        assert_eq!(sync.state(doc).unwrap().last_update_len, 4);
        assert_eq!(sync.pull_update(other_doc), Some(vec![8]));
        assert_eq!(sync.state(other_doc).unwrap().last_update_len, 1);
    }
}
