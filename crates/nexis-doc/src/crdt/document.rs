//! Yrs-backed CRDT document wrapper.

use crate::error::{DocError, DocResult};
use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Transact, Update, WriteTxn};

const CONTENT: &str = "content";

/// Placeholder token returned by `observe_changes`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubscriptionToken;

/// Thin wrapper around a Yrs document.
#[derive(Debug)]
pub struct CRDTDocument {
    doc: Doc,
}

impl Clone for CRDTDocument {
    fn clone(&self) -> Self {
        let clone = Self::new();
        clone
            .apply_update(&self.encode_update())
            .expect("internally encoded document state must apply");
        clone
    }
}

impl PartialEq for CRDTDocument {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other) || self.encode_update() == other.encode_update()
    }
}

impl Eq for CRDTDocument {}

impl CRDTDocument {
    /// Creates a new empty CRDT document.
    #[must_use]
    pub fn new() -> Self {
        let doc = Doc::new();
        doc.get_or_insert_text(CONTENT);
        Self { doc }
    }

    /// Returns the current textual content.
    #[must_use]
    pub fn get_content(&self) -> String {
        let txn = self.doc.transact();
        txn.get_text(CONTENT)
            .map_or_else(String::new, |text| text.get_string(&txn))
    }

    /// Applies a remote Yrs V1 update. An empty byte slice is a legacy no-op.
    pub fn apply_update(&self, update: &[u8]) -> DocResult<()> {
        if update.is_empty() {
            return Ok(());
        }
        let update = Update::decode_v1(update)
            .map_err(|error| DocError::InvalidCrdtUpdate(error.to_string()))?;
        let mut txn = self.doc.transact_mut();
        txn.apply_update(update)
            .map_err(|error| DocError::InvalidCrdtUpdate(error.to_string()))?;

        // shortcut: retry pending dependencies once until a Yrs release passes the #780 regression.
        if let Some(pending) = txn.prune_pending() {
            txn.apply_update(pending)
                .map_err(|error| DocError::InvalidCrdtUpdate(error.to_string()))?;
        }
        Ok(())
    }

    /// Encodes the full Yrs V1 state, including pending updates and deletions.
    #[must_use]
    pub fn encode_update(&self) -> Vec<u8> {
        let encoded = self
            .doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        if encoded == Update::EMPTY_V1 {
            Vec::new()
        } else {
            encoded
        }
    }

    /// Stub for future observer registration.
    #[must_use]
    pub fn observe_changes(&self) -> SubscriptionToken {
        SubscriptionToken
    }
}

impl Default for CRDTDocument {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use crate::{DocMetadata, DocVersion, Document};
    use proptest::prelude::*;
    use uuid::Uuid;
    use yrs::Text;

    use super::*;

    // Yrs 0.25 V1 update for client 1 inserting "x" into "content".
    const LEGACY_V1: &[u8] = &[
        1, 1, 1, 0, 4, 1, 7, b'c', b'o', b'n', b't', b'e', b'n', b't', 1, b'x', 0,
    ];

    fn insert(doc: &Doc, index: u32, value: &str) -> Vec<u8> {
        let text = doc.get_or_insert_text(CONTENT);
        let mut txn = doc.transact_mut();
        text.insert(&mut txn, index, value);
        txn.encode_update_v1()
    }

    fn apply_reference(doc: &Doc, update: &[u8]) {
        doc.transact_mut()
            .apply_update(Update::decode_v1(update).unwrap())
            .unwrap();
    }

    #[test]
    fn replica_preserves_the_content_of_a_new_document_revision() {
        let writer = Doc::with_client_id(1);
        let crdt = CRDTDocument::new();
        crdt.apply_update(&insert(&writer, 0, "Draft")).unwrap();
        assert_eq!(crdt.get_content(), "Draft");
        crdt.apply_update(&insert(&writer, 5, " + action items"))
            .unwrap();

        let created_at = "2026-01-15T09:00:00Z".parse().unwrap();
        let updated_at = "2026-01-15T10:00:00Z".parse().unwrap();
        let author = Uuid::from_u128(1);
        let document = Document {
            metadata: DocMetadata {
                id: Uuid::from_u128(2),
                tenant_id: Uuid::from_u128(3),
                title: "Sprint notes".to_string(),
                created_by: author,
                created_at,
                updated_at,
            },
            content: crdt.get_content(),
            current_version: DocVersion {
                version: 2,
                created_at: updated_at,
                created_by: author,
                checksum: None,
            },
            crdt_doc: Some(crdt),
        };
        let bytes = serde_json::to_vec(&document).unwrap();
        let restored: Document = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.current_version.version, 2);
        assert_eq!(restored.metadata.updated_at, updated_at);
        assert_eq!(restored.content, "Draft + action items");

        let replica = CRDTDocument::new();
        replica
            .apply_update(&document.crdt_doc.unwrap().encode_update())
            .unwrap();
        assert_eq!(replica.get_content(), restored.content);
    }

    fn reference_text(updates: &[&[u8]]) -> String {
        let doc = Doc::new();
        let text = doc.get_or_insert_text(CONTENT);
        for update in updates {
            apply_reference(&doc, update);
        }
        let txn = doc.transact();
        text.get_string(&txn)
    }

    #[test]
    fn empty_updates_preserve_legacy_empty_snapshots() {
        let doc = CRDTDocument::new();
        doc.apply_update(&[]).unwrap();
        doc.apply_update(Update::EMPTY_V1).unwrap();
        assert_eq!(doc.get_content(), "");
        assert!(doc.encode_update().is_empty());
        assert_eq!(doc.observe_changes(), SubscriptionToken);
    }

    #[test]
    fn legacy_update_round_trips_as_visible_content() {
        let doc = CRDTDocument::new();
        doc.apply_update(LEGACY_V1).unwrap();
        doc.apply_update(&[]).unwrap();
        doc.apply_update(Update::EMPTY_V1).unwrap();
        assert_eq!(doc.get_content(), "x");
        assert_eq!(reference_text(&[&doc.encode_update()]), "x");

        let clone = doc.clone();
        let writer = Doc::with_client_id(1);
        assert_eq!(insert(&writer, 0, "x"), LEGACY_V1);
        clone.apply_update(&insert(&writer, 1, "é")).unwrap();
        assert_eq!(clone.get_content(), "xé");
        assert_eq!(doc.get_content(), "x");
        assert_ne!(clone, doc);
        let same = &doc;
        assert_eq!(&doc, same);
    }

    #[test]
    fn cross_client_dependencies_integrate_after_reordering() {
        let a = Doc::with_client_id(1);
        let b = Doc::with_client_id(2);
        let x = insert(&b, 0, "x");
        let y = insert(&a, 0, "y");
        apply_reference(&b, &y);
        let word = insert(&b, 0, "word ");
        apply_reference(&a, &x);
        apply_reference(&a, &word);
        let next = insert(&a, 5, "next ");

        let expected = reference_text(&[&x, &y, &word, &next]);
        assert_eq!(expected, "word next yx");
        let updates = [&x, &y, &word, &next];
        let mut orders = 0;
        let mut snapshots = 0;
        // Each swap chooses a distinct next index from the remaining positions.
        for first in 0..updates.len() {
            for second in 1..updates.len() {
                for third in 2..updates.len() {
                    let mut order = [0, 1, 2, 3];
                    order.swap(0, first);
                    order.swap(1, second);
                    order.swap(2, third);

                    let reordered = CRDTDocument::new();
                    for cut in 0..=order.len() {
                        let suffix = &order[cut..];
                        let restored = CRDTDocument::new();
                        restored
                            .apply_update(&reordered.encode_update())
                            .unwrap_or_else(|error| {
                                panic!("restore failed for order {order:?}, cut {cut}: {error}")
                            });
                        for &index in suffix {
                            restored.apply_update(updates[index]).unwrap_or_else(|error| {
                                panic!("update {index} failed for order {order:?}, cut {cut}: {error}")
                            });
                        }
                        assert_eq!(
                            restored.get_content(),
                            expected,
                            "order {order:?}, cut {cut}"
                        );
                        assert!(
                            !restored.doc.transact().has_missing_updates(),
                            "missing updates for order {order:?}, cut {cut}"
                        );
                        snapshots += 1;

                        if let Some(&index) = suffix.first() {
                            reordered
                                .apply_update(updates[index])
                                .unwrap_or_else(|error| {
                                    panic!("direct order {order:?}, cut {cut}: {error}")
                                });
                        }
                    }
                    assert_eq!(reordered.get_content(), expected, "direct order {order:?}");
                    assert!(
                        !reordered.doc.transact().has_missing_updates(),
                        "missing updates for direct order {order:?}"
                    );
                    orders += 1;
                }
            }
        }
        assert_eq!(orders, 24);
        assert_eq!(snapshots, 120);
    }

    #[test]
    fn snapshot_and_clone_preserve_an_insert_waiting_for_a_predecessor() {
        let writer = Doc::with_client_id(1);
        let predecessor = insert(&writer, 0, "x");
        let dependent = insert(&writer, 1, "文");
        let partial = CRDTDocument::new();
        partial.apply_update(&dependent).unwrap();
        assert_eq!(partial.get_content(), "");
        let saved = partial.encode_update();
        assert!(!saved.is_empty());

        let restored = CRDTDocument::new();
        restored.apply_update(&saved).unwrap();
        let clone = partial.clone();
        assert_eq!(partial, clone);
        for replica in [&restored, &clone] {
            replica.apply_update(&predecessor).unwrap();
            assert_eq!(replica.get_content(), "x文");
            assert!(!replica.doc.transact().has_missing_updates());
        }
        assert_eq!(partial.get_content(), "");
        assert_eq!(partial.encode_update(), saved);
        partial.apply_update(&predecessor).unwrap();
        assert_eq!(partial, restored);
    }

    #[test]
    fn snapshot_preserves_a_delete_waiting_for_its_insert() {
        let writer = Doc::with_client_id(1);
        let insertion = insert(&writer, 0, "x");
        let deletion = {
            let text = writer.get_or_insert_text(CONTENT);
            let mut txn = writer.transact_mut();
            text.remove_range(&mut txn, 0, 1);
            txn.encode_update_v1()
        };
        let partial = CRDTDocument::new();
        partial.apply_update(&deletion).unwrap();
        assert_eq!(partial.get_content(), "");
        let saved = partial.encode_update();
        assert!(!saved.is_empty());

        let restored = CRDTDocument::new();
        restored.apply_update(&saved).unwrap();
        assert!(restored.doc.transact().has_missing_updates());
        restored.apply_update(&insertion).unwrap();
        assert_eq!(restored.get_content(), "");
        assert!(!restored.doc.transact().has_missing_updates());
        assert!(!restored.encode_update().is_empty());
    }

    proptest! {
        #[test]
        fn valid_peer_updates_converge_and_export_to_an_independent_replica(
            left in "[a-zé文🧪]{1,12}",
            right in "[a-zé文🧪]{1,12}",
        ) {
            let left = insert(&Doc::with_client_id(1), 0, &left);
            let right = insert(&Doc::with_client_id(2), 0, &right);
            let expected = reference_text(&[&left, &right]);
            let first = CRDTDocument::new();
            for update in [&left, &right, &left] {
                first.apply_update(update).unwrap();
            }
            let second = CRDTDocument::new();
            for update in [&right, &left, &right] {
                second.apply_update(update).unwrap();
            }
            prop_assert_eq!(first.get_content(), expected.as_str());
            prop_assert_eq!(second.get_content(), expected.as_str());
            let saved = first.encode_update();
            let replicated = second.encode_update();
            prop_assert_eq!(reference_text(&[&replicated]), expected.as_str());
            let third = CRDTDocument::new();
            third.apply_update(&saved).unwrap();
            prop_assert_eq!(third.get_content(), expected.as_str());
            prop_assert_eq!(reference_text(&[&saved]), expected.as_str());
        }
    }
}
