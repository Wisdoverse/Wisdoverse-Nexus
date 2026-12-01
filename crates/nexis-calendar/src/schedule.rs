//! Scheduling helpers.

use nexis_protocol::timestamp::{ClockTime, UtcTimestamp};
use serde::{Deserialize, Serialize};
use time::Duration;

use crate::{CalendarEvent, TimeRange};

/// Member scheduling preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulePreferences {
    pub working_hours: WorkingHours,
    #[serde(with = "nexis_protocol::timestamp::duration")]
    pub slot_duration: Duration,
}

/// Working-hour window configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingHours {
    pub start_time: ClockTime,
    pub end_time: ClockTime,
    pub timezone: String,
}

/// Check if a UTC timestamp falls within configured working hours.
pub fn is_within_working_hours(at: UtcTimestamp, working_hours: &WorkingHours) -> bool {
    let _timezone = &working_hours.timezone;
    let time = at.time();

    if working_hours.start_time <= working_hours.end_time {
        time >= working_hours.start_time && time < working_hours.end_time
    } else {
        // Overnight schedule like 22:00-06:00.
        time >= working_hours.start_time || time < working_hours.end_time
    }
}

/// Placeholder for future slot-finding implementation.
pub fn find_available_slots(
    _range: TimeRange,
    _existing_events: &[CalendarEvent],
    _preferences: &SchedulePreferences,
) -> Vec<TimeRange> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexis_protocol::timestamp::parse_rfc3339;
    use time::macros::time;

    #[test]
    fn working_hours_use_utc_and_keep_the_existing_preference_wire_format() {
        let preferences = SchedulePreferences {
            working_hours: WorkingHours {
                start_time: time!(22:00).into(),
                end_time: time!(06:00).into(),
                timezone: "UTC".to_string(),
            },
            slot_duration: Duration::minutes(15),
        };
        assert!(is_within_working_hours(
            parse_rfc3339("2026-01-15T18:00:00-06:00").unwrap(),
            &preferences.working_hours
        ));
        assert!(!is_within_working_hours(
            parse_rfc3339("2026-01-15T06:00:00Z").unwrap(),
            &preferences.working_hours
        ));

        assert!(is_within_working_hours(
            parse_rfc3339("2016-12-31T23:59:60.500Z").unwrap(),
            &preferences.working_hours
        ));

        let value = serde_json::to_value(&preferences).unwrap();
        assert_eq!(value["working_hours"]["start_time"], "22:00:00");
        assert_eq!(value["slot_duration"], serde_json::json!([900, 0]));
        assert_eq!(
            serde_json::from_value::<SchedulePreferences>(value).unwrap(),
            preferences
        );
    }
}
