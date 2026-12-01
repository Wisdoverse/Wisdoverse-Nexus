//! Task reporting models.

use nexis_protocol::timestamp::UtcTimestamp;
use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

/// Report period granularity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportPeriod {
    Weekly,
    Monthly,
}

/// Generated task report artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskReport {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub period: ReportPeriod,
    #[serde(with = "nexis_protocol::timestamp::date")]
    pub period_start: Date,
    #[serde(with = "nexis_protocol::timestamp::date")]
    pub period_end: Date,
    pub content: serde_json::Value,
    pub generated_at: UtcTimestamp,
}
