//! Calendar event domain models.

use nexis_protocol::timestamp::{ClockTime, UtcTimestamp};
use serde::{Deserialize, Serialize};
use time::Duration;
use uuid::Uuid;

/// Attendee response status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseStatus {
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
}

/// Event attendee metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventAttendee {
    /// Member identifier.
    pub member_id: Uuid,
    /// Display name at event creation time.
    pub display_name: String,
    /// RSVP state from the attendee.
    pub response_status: ResponseStatus,
    /// Whether attendance is optional.
    pub optional: bool,
}

/// Calendar event entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    /// Event identifier.
    pub id: Uuid,
    /// Owning tenant identifier.
    pub tenant_id: Uuid,
    /// Event organizer identifier.
    pub owner_id: Uuid,
    /// Event title.
    pub title: String,
    /// Event start timestamp (UTC).
    pub start_at: UtcTimestamp,
    /// Event end timestamp (UTC).
    pub end_at: UtcTimestamp,
    /// Attendee list.
    pub attendees: Vec<EventAttendee>,
    /// Optional upstream source type (for example `meeting`).
    pub source_type: Option<String>,
    /// Optional upstream source entity ID.
    pub source_ref_id: Option<Uuid>,
}

impl CalendarEvent {
    /// Whether two events overlap.
    pub fn overlaps_with(&self, other: &CalendarEvent) -> bool {
        self.start_at < other.end_at && other.start_at < self.end_at
    }

    /// Event duration.
    pub fn duration(&self) -> Duration {
        self.end_at - self.start_at
    }

    /// True when event spans one or more full days and is aligned to midnight UTC.
    pub fn is_all_day(&self) -> bool {
        let duration_secs = self.duration().whole_seconds();
        duration_secs > 0
            && duration_secs % 86_400 == 0
            && self.start_at.time() == ClockTime::MIDNIGHT
            && self.end_at.time() == ClockTime::MIDNIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{detect_overlap, TimeRange};
    use nexis_protocol::timestamp::parse_rfc3339;

    fn event(start_at: UtcTimestamp, duration: Duration) -> CalendarEvent {
        CalendarEvent {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            owner_id: Uuid::nil(),
            title: "Synthetic calendar event".to_string(),
            start_at,
            end_at: start_at + duration,
            attendees: Vec::new(),
            source_type: None,
            source_ref_id: None,
        }
    }

    #[test]
    fn all_day_is_aligned_to_utc_midnight() {
        let start_at = parse_rfc3339("2026-01-15T05:30:00+05:30").unwrap();
        let mut event = event(start_at, Duration::days(1));
        assert!(event.is_all_day());

        event.start_at = parse_rfc3339("2026-01-15T00:00:00+05:30").unwrap();
        event.end_at = event.start_at + Duration::days(1);
        assert!(!event.is_all_day());

        event.start_at = parse_rfc3339("2016-12-31T23:59:60Z").unwrap();
        event.end_at = parse_rfc3339("2017-01-02T00:00:00Z").unwrap();
        assert!(!event.is_all_day());
    }

    #[test]
    fn weekly_events_conflict_only_with_the_matching_occurrence() {
        let first = parse_rfc3339("2026-01-15T09:00:00Z").unwrap();
        let weekly =
            [0, 1, 2, 3].map(|weeks| event(first + Duration::weeks(weeks), Duration::hours(1)));
        for pair in weekly.windows(2) {
            assert!(!pair[0].overlaps_with(&pair[1]));
        }

        let third = &weekly[2];
        let conflict = event(
            third.start_at + Duration::minutes(30),
            Duration::minutes(45),
        );
        let conflict_range = TimeRange::new(conflict.start_at, conflict.end_at);
        for (index, occurrence) in weekly.iter().enumerate() {
            assert_eq!(occurrence.overlaps_with(&conflict), index == 2);
            assert_eq!(
                detect_overlap(
                    TimeRange::new(occurrence.start_at, occurrence.end_at),
                    conflict_range,
                ),
                (index == 2).then_some(TimeRange::new(conflict.start_at, third.end_at)),
            );
        }
    }
}
