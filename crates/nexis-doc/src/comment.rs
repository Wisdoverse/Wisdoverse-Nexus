//! Comment and thread models for document collaboration.

use nexis_protocol::timestamp::UtcTimestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Anchor location for a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentAnchor {
    pub start_offset: usize,
    pub end_offset: usize,
    pub block_id: Option<String>,
}

/// Single comment entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: Uuid,
    pub doc_id: Uuid,
    pub author_id: Uuid,
    pub content: String,
    pub anchor: CommentAnchor,
    pub created_at: UtcTimestamp,
}

/// Thread of comments with lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentThread {
    pub id: Uuid,
    pub doc_id: Uuid,
    pub comments: Vec<Comment>,
    pub resolved: bool,
    pub resolved_by: Option<Uuid>,
    pub resolved_at: Option<UtcTimestamp>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn thread_resolution_accepts_missing_null_and_historical_leap_timestamps() {
        let mut record = json!({
            "id": Uuid::nil(),
            "doc_id": Uuid::nil(),
            "comments": [],
            "resolved": false,
        });
        let thread: CommentThread = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(thread.resolved_at, None);

        record["resolved_at"] = json!(null);
        let thread: CommentThread = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(thread.resolved_at, None);

        record["resolved_at"] = json!("2017-01-01T00:59:60.123456789+01:00");
        let thread: CommentThread = serde_json::from_value(record).unwrap();
        assert_eq!(
            serde_json::to_value(thread).unwrap()["resolved_at"],
            "2016-12-31T23:59:60.123456789Z"
        );
    }
}
