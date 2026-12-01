use std::ops::{Add, Sub};

use time::{error::ComponentRange, Date, Duration, OffsetDateTime, Time, UtcOffset};

const SECOND: u32 = 1_000_000_000;
const MINUTE: i64 = 60;
const DAY: i64 = 86_400;
const SECOND_NANOS: i128 = SECOND as i128;

pub(super) fn in_calendar_range(date: Date) -> bool {
    (-262_143..=262_142).contains(&date.year())
}

/// A UTC date and clock time that can retain a leap second.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct UtcTimestamp {
    seconds: i64,
    nanosecond: u32,
}

/// A wall clock time that can retain a leap second.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClockTime {
    seconds_since_midnight: u32,
    nanosecond: u32,
}

impl UtcTimestamp {
    /// Get the current UTC time from the system clock.
    #[must_use]
    pub fn now_utc() -> Self {
        Self::try_from(OffsetDateTime::now_utc()).expect("system time is inside the UTC range")
    }

    /// Construct a UTC timestamp from ordinary POSIX nanoseconds.
    ///
    /// # Errors
    ///
    /// The timestamp must fall within the supported calendar range.
    pub fn from_unix_timestamp_nanos(timestamp: i128) -> Result<Self, ComponentRange> {
        let value = OffsetDateTime::from_unix_timestamp_nanos(timestamp)?;
        if !in_calendar_range(value.date()) {
            // The time crate owns the ComponentRange constructor.
            return Err(
                OffsetDateTime::from_unix_timestamp(i64::MAX).expect_err("invalid timestamp")
            );
        }
        Ok(Self::from_ordinary(value))
    }

    /// Convert a local date and clock time to UTC while preserving a leap second.
    ///
    /// # Errors
    ///
    /// The UTC date must be in range. An offset must preserve the minute boundary of a leap second.
    pub fn from_parts(
        date: Date,
        clock: ClockTime,
        offset: UtcOffset,
    ) -> Result<Self, &'static str> {
        if !in_calendar_range(date) {
            return Err("date is outside the calendar range");
        }
        if offset.whole_seconds().unsigned_abs() >= DAY as u32 {
            return Err("UTC offset must be less than one day");
        }
        let seconds = OffsetDateTime::new_utc(date, Time::MIDNIGHT).unix_timestamp()
            + i64::from(clock.seconds_since_midnight)
            - i64::from(offset.whole_seconds());
        OffsetDateTime::from_unix_timestamp(seconds)
            .ok()
            .filter(|value| in_calendar_range(value.date()))
            .ok_or("timestamp is outside the UTC range")?;
        if clock.nanosecond >= SECOND && seconds.rem_euclid(MINUTE) != MINUTE - 1 {
            return Err("UTC offset does not preserve the leap second");
        }
        Ok(Self {
            seconds,
            nanosecond: clock.nanosecond,
        })
    }

    /// Get POSIX seconds, using the preceding second for a leap second.
    #[must_use]
    pub const fn unix_timestamp(self) -> i64 {
        self.seconds
    }

    /// Get POSIX nanoseconds. A leap second aliases the next ordinary second.
    #[must_use]
    pub fn unix_timestamp_nanos(self) -> i128 {
        i128::from(self.seconds) * SECOND_NANOS + i128::from(self.nanosecond)
    }

    /// Get the UTC calendar date that contains the timestamp.
    #[must_use]
    pub fn date(self) -> Date {
        OffsetDateTime::from_unix_timestamp(self.seconds)
            .expect("UTC timestamp seconds are within the calendar range")
            .date()
    }

    /// Get the clock time in UTC.
    #[must_use]
    pub fn time(self) -> ClockTime {
        ClockTime {
            seconds_since_midnight: u32::try_from(self.seconds.rem_euclid(DAY))
                .expect("seconds within a day fit in u32"),
            nanosecond: self.nanosecond,
        }
    }

    fn from_ordinary(value: OffsetDateTime) -> Self {
        Self {
            seconds: value.unix_timestamp(),
            nanosecond: value.nanosecond(),
        }
    }

    fn shift(self, nanoseconds: i128) -> Self {
        let position = i128::from(self.nanosecond) + nanoseconds;
        let mut absolute = i128::from(self.seconds) * SECOND_NANOS + position;
        if self.nanosecond >= SECOND {
            // The input second has an extra interval. All other seconds have normal length.
            if position >= 2 * SECOND_NANOS {
                absolute -= SECOND_NANOS;
            } else if let Ok(nanosecond) = u32::try_from(position) {
                return Self { nanosecond, ..self };
            }
        }
        Self::from_unix_timestamp_nanos(absolute)
            .expect("timestamp arithmetic is outside the UTC range")
    }
}

impl ClockTime {
    /// The first clock time of a day.
    pub const MIDNIGHT: Self = Self {
        seconds_since_midnight: 0,
        nanosecond: 0,
    };

    /// Construct a clock time, including second 60 with a fractional part below one second.
    ///
    /// # Errors
    ///
    /// Each component must be within the clock range.
    pub fn from_hms_nano(
        hour: u8,
        minute: u8,
        second: u8,
        nanosecond: u32,
    ) -> Result<Self, &'static str> {
        if hour >= 24 || minute >= 60 || second > 60 || nanosecond >= SECOND {
            return Err("invalid clock time");
        }
        Ok(Self {
            seconds_since_midnight: u32::from(hour) * 3_600
                + u32::from(minute) * 60
                + u32::from(second.min(59)),
            nanosecond: nanosecond + if second == 60 { SECOND } else { 0 },
        })
    }

    /// Get the textual hour, minute, second, and fraction, including a possible second 60.
    #[must_use]
    pub fn as_hms_nano(self) -> (u8, u8, u8, u32) {
        let seconds = self.seconds_since_midnight;
        let hour = u8::try_from(seconds / 3_600).expect("valid clock hour");
        let minute = u8::try_from(seconds / 60 % 60).expect("valid clock minute");
        let second = if self.nanosecond >= SECOND {
            60
        } else {
            u8::try_from(seconds % 60).expect("valid clock second")
        };
        (hour, minute, second, self.nanosecond % SECOND)
    }
}

impl TryFrom<OffsetDateTime> for UtcTimestamp {
    type Error = &'static str;

    fn try_from(value: OffsetDateTime) -> Result<Self, Self::Error> {
        value
            .checked_to_offset(UtcOffset::UTC)
            .filter(|value| in_calendar_range(value.date()))
            .map(Self::from_ordinary)
            .ok_or("timestamp is outside the UTC range")
    }
}

impl TryFrom<UtcTimestamp> for OffsetDateTime {
    type Error = &'static str;

    fn try_from(value: UtcTimestamp) -> Result<Self, Self::Error> {
        if value.nanosecond >= SECOND {
            return Err("leap second cannot be represented as an OffsetDateTime");
        }
        Self::from_unix_timestamp_nanos(value.unix_timestamp_nanos())
            .map_err(|_| "timestamp is outside the UTC range")
    }
}

impl From<Time> for ClockTime {
    fn from(value: Time) -> Self {
        let (hour, minute, second, nanosecond) = value.as_hms_nano();
        Self {
            seconds_since_midnight: u32::from(hour) * 3_600
                + u32::from(minute) * 60
                + u32::from(second),
            nanosecond,
        }
    }
}

impl TryFrom<ClockTime> for Time {
    type Error = &'static str;

    fn try_from(value: ClockTime) -> Result<Self, Self::Error> {
        let (hour, minute, second, nanosecond) = value.as_hms_nano();
        Self::from_hms_nano(hour, minute, second, nanosecond)
            .map_err(|_| "leap second cannot be represented as a Time")
    }
}

impl Add<Duration> for UtcTimestamp {
    type Output = Self;

    fn add(self, rhs: Duration) -> Self::Output {
        self.shift(rhs.whole_nanoseconds())
    }
}

impl Sub<Duration> for UtcTimestamp {
    type Output = Self;

    fn sub(self, rhs: Duration) -> Self::Output {
        self.shift(-rhs.whole_nanoseconds())
    }
}

impl Sub for UtcTimestamp {
    type Output = Duration;

    fn sub(self, rhs: Self) -> Self::Output {
        let left_time = self.seconds.rem_euclid(DAY);
        let right_time = rhs.seconds.rem_euclid(DAY);
        // Chrono compares clock times for the leap adjustment, even across calendar dates.
        let adjustment = if left_time > right_time && rhs.nanosecond >= SECOND {
            SECOND_NANOS
        } else if left_time < right_time && self.nanosecond >= SECOND {
            -SECOND_NANOS
        } else {
            0
        };
        Duration::nanoseconds_i128(
            self.unix_timestamp_nanos() - rhs.unix_timestamp_nanos() + adjustment,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn timestamp(seconds: i64, nanosecond: u32) -> UtcTimestamp {
        let ordinary = OffsetDateTime::from_unix_timestamp(seconds).unwrap();
        let second = if nanosecond >= SECOND {
            60
        } else {
            ordinary.second()
        };
        let clock = ClockTime::from_hms_nano(
            ordinary.hour(),
            ordinary.minute(),
            second,
            nanosecond % SECOND,
        )
        .unwrap();
        UtcTimestamp::from_parts(ordinary.date(), clock, UtcOffset::UTC).unwrap()
    }

    fn clock_nanoseconds(clock: ClockTime, leap_slots: &[u32]) -> i128 {
        let (hour, minute, second, fraction) = clock.as_hms_nano();
        let seconds = u32::from(hour) * 3_600 + u32::from(minute) * 60 + u32::from(second.min(59));
        let preceding_leaps = leap_slots.iter().filter(|&&slot| slot < seconds).count();
        let seconds = i128::from(seconds)
            + i128::try_from(preceding_leaps).unwrap()
            + i128::from(second == 60);
        seconds * SECOND_NANOS + i128::from(fraction)
    }

    #[test]
    fn keeps_leap_order_and_posix_alias_distinct() {
        let leap = timestamp(86_399, 1_500_000_000);
        let ordinary = timestamp(86_400, 500_000_000);
        assert!(leap < ordinary);
        assert!(leap.time() > ClockTime::from_hms_nano(23, 59, 59, 999_999_999).unwrap());
        assert_eq!(leap.unix_timestamp(), 86_399);
        assert_eq!(leap.unix_timestamp_nanos(), ordinary.unix_timestamp_nanos());
        assert_eq!(
            UtcTimestamp::from_unix_timestamp_nanos(leap.unix_timestamp_nanos()),
            Ok(ordinary),
        );
        assert!(OffsetDateTime::try_from(leap).is_err());
        assert!(Time::try_from(leap.time()).is_err());
        assert_eq!(Time::try_from(ClockTime::MIDNIGHT), Ok(Time::MIDNIGHT));
    }

    #[test]
    fn normalizes_offset_without_losing_the_leap_label() {
        let offset = UtcOffset::from_hms(1, 0, 0).unwrap();
        let local = ClockTime::from_hms_nano(0, 59, 60, 300_000_001).unwrap();
        let next_day = OffsetDateTime::from_unix_timestamp(DAY).unwrap().date();
        let utc = UtcTimestamp::from_parts(next_day, local, offset).unwrap();
        assert_eq!(utc, timestamp(DAY - 1, 1_300_000_001));
        assert_eq!(utc.time().as_hms_nano(), (23, 59, 60, 300_000_001));
        let seconds_offset = UtcOffset::from_hms(0, 0, 1).unwrap();
        assert!(UtcTimestamp::from_parts(next_day, local, seconds_offset).is_err());

        let ordinary = OffsetDateTime::new_in_offset(next_day, Time::MIDNIGHT, offset);
        let utc = UtcTimestamp::try_from(ordinary).unwrap();
        assert_eq!(utc, timestamp(DAY - 3_600, 0));
        assert_eq!(
            OffsetDateTime::try_from(utc).unwrap().offset(),
            UtcOffset::UTC
        );
    }

    #[test]
    fn freezes_chrono_0_4_45_leap_arithmetic_at_midnight() {
        let leap = timestamp(DAY - 1, 1_300_000_000);
        for (delta, seconds, nanosecond) in [
            (-86_400_000, 0, 300_000_000),
            (-10_000, DAY - 10, 300_000_000),
            (-1_000, DAY - 1, 300_000_000),
            (-500, DAY - 1, 800_000_000),
            (0, DAY - 1, 1_300_000_000),
            (500, DAY - 1, 1_800_000_000),
            (700, DAY, 0),
            (800, DAY, 100_000_000),
            (10_000, DAY + 9, 300_000_000),
            (86_400_000, 2 * DAY - 1, 300_000_000),
        ] {
            let duration = Duration::milliseconds(delta);
            let expected = timestamp(seconds, nanosecond);
            assert_eq!(leap + duration, expected);
            assert_eq!(leap - -duration, expected);
        }
        let midnight = timestamp(DAY, 0);
        assert!(midnight > leap);
        assert_eq!(midnight - leap, Duration::milliseconds(-300));
        assert_eq!(leap - midnight, Duration::milliseconds(300));
        assert_eq!(
            timestamp(DAY + 3_600, 0) - leap,
            Duration::milliseconds(3_599_700)
        );
        let earlier = timestamp(DAY - 61, 1_300_000_000);
        assert_eq!(leap - earlier, Duration::seconds(61));
    }

    #[test]
    fn checks_construction_and_calendar_boundaries() {
        for (h, m, s, n) in [
            (24, 0, 0, 0),
            (0, 60, 0, 0),
            (0, 0, 61, 0),
            (0, 0, 60, SECOND),
        ] {
            assert!(ClockTime::from_hms_nano(h, m, s, n).is_err());
        }
        assert!(UtcTimestamp::from_unix_timestamp_nanos(i128::MIN).is_err());
        assert!(UtcTimestamp::from_unix_timestamp_nanos(i128::MAX).is_err());
        let first = Date::from_calendar_date(-262_143, time::Month::January, 1).unwrap();
        let last = Date::from_calendar_date(262_142, time::Month::December, 31).unwrap();
        let min = UtcTimestamp::from_parts(first, ClockTime::MIDNIGHT, UtcOffset::UTC).unwrap();
        let latest_clock = ClockTime::from_hms_nano(23, 59, 60, SECOND - 1).unwrap();
        let max = UtcTimestamp::from_parts(last, latest_clock, UtcOffset::UTC).unwrap();
        assert_eq!(min.date(), first);
        assert_eq!(max.date(), last);
        assert_eq!(max + Duration::ZERO, max);
        assert_eq!(
            (max - min).whole_nanoseconds(),
            max.unix_timestamp_nanos() - min.unix_timestamp_nanos()
        );
        assert!(std::panic::catch_unwind(|| min - Duration::nanoseconds(1)).is_err());
        assert!(std::panic::catch_unwind(|| max + Duration::nanoseconds(1)).is_err());
    }

    #[test]
    #[should_panic(expected = "timestamp arithmetic is outside the UTC range")]
    fn subtracts_extreme_duration_with_checked_calendar_conversion() {
        let epoch = UtcTimestamp::from_unix_timestamp_nanos(0).unwrap();
        let _ = epoch - Duration::MIN;
    }

    fn endpoints() -> impl Strategy<Value = (i64, u32)> {
        (-300_000i64..300_000, 0..SECOND, any::<bool>()).prop_map(|(seconds, fraction, leap)| {
            if leap {
                (seconds.div_euclid(MINUTE) * MINUTE + 59, SECOND + fraction)
            } else {
                (seconds, fraction)
            }
        })
    }

    proptest! {
        #[test]
        fn preserves_ordinary_posix_values(seconds in -8_000_000_000_000i64..8_000_000_000_000, fraction in 0..SECOND) {
            let unix = i128::from(seconds) * SECOND_NANOS + i128::from(fraction);
            let value = UtcTimestamp::from_unix_timestamp_nanos(unix).unwrap();
            prop_assert_eq!(value.unix_timestamp(), seconds);
            prop_assert_eq!(value.unix_timestamp_nanos(), unix);
            let ordinary = OffsetDateTime::try_from(value).unwrap();
            prop_assert_eq!(ordinary.unix_timestamp_nanos(), unix);
            prop_assert_eq!(UtcTimestamp::try_from(ordinary), Ok(value));
            prop_assert_eq!(ClockTime::from(ordinary.time()), value.time());
        }

        #[test]
        fn shifts_inside_or_beyond_the_leap_window(fraction in 0..SECOND, signed in -4_000_000_000i64..4_000_000_000) {
            let time = timestamp(-1, SECOND + fraction);
            let leap_origin = OffsetDateTime::from_unix_timestamp(-1).unwrap();
            let elapsed = Duration::nanoseconds(signed) + Duration::nanoseconds(i64::from(SECOND + fraction));
            let expected = if elapsed >= Duration::seconds(2) {
                UtcTimestamp::try_from(leap_origin + elapsed - Duration::seconds(1)).unwrap()
            } else if elapsed < Duration::ZERO {
                UtcTimestamp::try_from(leap_origin + elapsed).unwrap()
            } else {
                timestamp(-1, u32::try_from(elapsed.whole_nanoseconds()).unwrap())
            };
            prop_assert_eq!(time + Duration::nanoseconds(signed), expected);
            prop_assert_eq!(time - Duration::nanoseconds(-signed), expected);
        }

        #[test]
        fn subtraction_matches_clock_projection(
            (left_sec, left_nanos) in endpoints(),
            (right_sec, right_nanos) in endpoints(),
        ) {
            let left = timestamp(left_sec, left_nanos);
            let right = timestamp(right_sec, right_nanos);
            let mut leap_slots = Vec::new();
            for (seconds, nanos) in [(left_sec, left_nanos), (right_sec, right_nanos)] {
                if nanos >= SECOND {
                    let slot = u32::try_from(seconds.rem_euclid(DAY)).unwrap();
                    if !leap_slots.contains(&slot) {
                        leap_slots.push(slot);
                    }
                }
            }
            let calendar = (left.date() - right.date()).whole_nanoseconds();
            let projected = clock_nanoseconds(left.time(), &leap_slots) - clock_nanoseconds(right.time(), &leap_slots);
            prop_assert_eq!((left - right).whole_nanoseconds(), calendar + projected);
            prop_assert_eq!(left.cmp(&right), (left_sec, left_nanos).cmp(&(right_sec, right_nanos)));
        }
    }
}
