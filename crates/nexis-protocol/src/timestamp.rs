//! UTC timestamps and calendar formats used by the Nexus wire and storage contracts.

mod parse;
mod value;
pub use value::{ClockTime, UtcTimestamp};

use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, str::FromStr};
use time::{Date, Duration};

impl fmt::Display for ClockTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m, s, nanos) = self.as_hms_nano();
        write!(f, "{h:02}:{m:02}:{s:02}")?;
        if nanos == 0 {
            Ok(())
        } else if nanos.is_multiple_of(1_000_000) {
            write!(f, ".{:03}", nanos / 1_000_000)
        } else if nanos.is_multiple_of(1_000) {
            write!(f, ".{:06}", nanos / 1_000)
        } else {
            write!(f, ".{nanos:09}")
        }
    }
}

impl FromStr for ClockTime {
    type Err = &'static str;

    fn from_str(mut text: &str) -> Result<Self, Self::Err> {
        let clock = parse::clock(&mut text, false)?;
        if !text.trim().is_empty() {
            return Err("invalid clock time");
        }
        Ok(clock)
    }
}

impl Serialize for ClockTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ClockTime {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// Format a UTC timestamp for existing billing and vector text records.
pub fn format_rfc3339(value: UtcTimestamp) -> String {
    format!("{}T{}+00:00", value.date(), value.time())
}

/// Read a Nexus wire or storage timestamp, including historical offsets and leap seconds.
pub fn parse_rfc3339(mut input: &str) -> Result<UtcTimestamp, &'static str> {
    let day = parse::date(&mut input)?;
    let mut clock = input
        .strip_prefix(['T', 't', ' '])
        .ok_or("missing date or time")?;
    let time = parse::clock(&mut clock, true)?;
    UtcTimestamp::from_parts(day, time, parse::offset(clock)?)
}

impl FromStr for UtcTimestamp {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse_rfc3339(text)
    }
}

impl fmt::Display for UtcTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} UTC", self.date(), self.time())
    }
}

impl Serialize for UtcTimestamp {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("{}T{}Z", self.date(), self.time()))
    }
}

impl<'de> Deserialize<'de> for UtcTimestamp {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// Use the UTC wire format for system-generated, POSIX-only instants.
pub mod instant {
    use super::*;
    use time::OffsetDateTime;

    pub fn serialize<S: Serializer>(value: &OffsetDateTime, s: S) -> Result<S::Ok, S::Error> {
        UtcTimestamp::try_from(*value)
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<OffsetDateTime, D::Error> {
        UtcTimestamp::deserialize(d)?
            .try_into()
            .map_err(D::Error::custom)
    }
}

/// ISO calendar dates, including signed extended years in historical records.
pub mod date {
    use super::*;

    pub(super) fn parse(mut text: &str) -> Result<Date, &'static str> {
        let day = parse::date(&mut text)?;
        if !text.trim().is_empty() {
            return Err("invalid calendar date");
        }
        Ok(day)
    }

    pub fn serialize<S: Serializer>(value: &Date, s: S) -> Result<S::Ok, S::Error> {
        if !value::in_calendar_range(*value) {
            return Err(serde::ser::Error::custom(
                "date is outside the calendar range",
            ));
        }
        s.collect_str(value)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
        parse(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

/// The legacy duration tuple contains floor seconds and a positive nanosecond remainder.
pub mod duration {
    use super::*;

    const MAX_NANOS: i128 = i64::MAX as i128 * 1_000_000;

    fn check_range(nanos: i128) -> Result<(), &'static str> {
        if (-MAX_NANOS..=MAX_NANOS).contains(&nanos) {
            Ok(())
        } else {
            Err("duration exceeds the wire range")
        }
    }

    pub fn serialize<S: Serializer>(value: &Duration, s: S) -> Result<S::Ok, S::Error> {
        let nanos = value.whole_nanoseconds();
        check_range(nanos).map_err(serde::ser::Error::custom)?;
        let seconds =
            i64::try_from(nanos.div_euclid(1_000_000_000)).map_err(serde::ser::Error::custom)?;
        (seconds, nanos.rem_euclid(1_000_000_000) as u32).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        let (seconds, nanos) = <(i64, u32)>::deserialize(d)?;
        if nanos >= 1_000_000_000 {
            return Err(D::Error::custom(
                "nanosecond remainder must be less than one second",
            ));
        }
        check_range(i128::from(seconds) * 1_000_000_000 + i128::from(nanos))
            .map_err(D::Error::custom)?;
        Ok(Duration::new(seconds, nanos as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn existing_wire_and_storage_records_keep_their_precision() {
        for (input, canonical) in [
            ("1969-12-31T23:59:59Z", "1969-12-31T23:59:59Z"),
            ("2024-01-02T03:04:05+05:30", "2024-01-01T21:34:05Z"),
            ("2024-02-29T12:34:56.1Z", "2024-02-29T12:34:56.100Z"),
            ("2024-02-29T12:34:56.00001Z", "2024-02-29T12:34:56.000010Z"),
            (
                "2024-02-29T12:34:56.000000004Z",
                "2024-02-29T12:34:56.000000004Z",
            ),
            ("0000-01-02T03:04:05Z", "0000-01-02T03:04:05Z"),
            ("-0001-01-02T03:04:05Z", "-0001-01-02T03:04:05Z"),
            ("+010000-01-02T03:04:05+0000", "+10000-01-02T03:04:05Z"),
            ("2016-12-31T23:59:60Z", "2016-12-31T23:59:60Z"),
            ("2017-01-01T00:59:60.250+01:00", "2016-12-31T23:59:60.250Z"),
        ] {
            let time: UtcTimestamp = serde_json::from_value(json!(input)).unwrap();
            assert_eq!(
                serde_json::to_value(time).unwrap(),
                json!(canonical),
                "{input}"
            );
            assert_eq!(format_rfc3339(time), canonical.replace('Z', "+00:00"));
        }
    }

    #[test]
    fn calendar_values_preserve_the_old_wire_contract() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Schedule {
            #[serde(with = "date")]
            day: Date,
            start: ClockTime,
            #[serde(with = "duration")]
            delta: Duration,
            last_seen: Option<UtcTimestamp>,
        }
        let record =
            json!({"day":"2024-02-29","start":"23:59:60.000000004","delta":[-1,999999999]});
        let decoded: Schedule = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(decoded.delta, Duration::nanoseconds(-1));
        assert_eq!(decoded.last_seen, None);
        let mut with_null = record.clone();
        with_null["last_seen"] = serde_json::Value::Null;
        assert_eq!(serde_json::to_value(decoded).unwrap(), with_null);
        let mut invalid = record;
        invalid["delta"] = json!([0, 1000000000]);
        assert!(serde_json::from_value::<Schedule>(invalid).is_err());
    }

    #[test]
    fn duration_wire_range_is_inclusive() {
        #[derive(Debug, Serialize, Deserialize)]
        struct WireDuration(#[serde(with = "duration")] Duration);

        for (limit, wire, outside) in [
            (
                i64::MAX,
                json!([9_223_372_036_854_775i64, 807_000_000]),
                json!([9_223_372_036_854_775i64, 807_000_001]),
            ),
            (
                -i64::MAX,
                json!([-9_223_372_036_854_776i64, 193_000_000]),
                json!([-9_223_372_036_854_776i64, 192_999_999]),
            ),
        ] {
            let duration = Duration::milliseconds(limit);
            let decoded: WireDuration = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(decoded.0, duration);
            assert_eq!(serde_json::to_value(WireDuration(duration)).unwrap(), wire);
            assert!(serde_json::from_value::<WireDuration>(outside).is_err());
            let outside = duration + Duration::nanoseconds(limit.signum());
            assert!(serde_json::to_value(WireDuration(outside)).is_err());
        }
    }

    #[test]
    fn clock_preserves_the_last_nanosecond_of_a_leap_second() {
        let wire = json!("23:59:60.999999999");
        let clock: ClockTime = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(clock.as_hms_nano(), (23, 59, 60, 999_999_999));
        assert_eq!(serde_json::to_value(clock).unwrap(), wire);
        assert!(serde_json::from_value::<ClockTime>(json!("23:59:61")).is_err());
    }

    proptest! {
        #[test]
        fn utc_json_and_explicit_offset_storage_round_trip(
            seconds in -8_000_000_000_000i64..8_000_000_000_000,
            nanos in 0u32..1_000_000_000,
        ) {
            let instant = i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
            let timestamp = UtcTimestamp::from_unix_timestamp_nanos(instant).unwrap();
            let json = serde_json::to_string(&timestamp).unwrap();
            prop_assert_eq!(serde_json::from_str::<UtcTimestamp>(&json).unwrap(), timestamp);
            prop_assert_eq!(parse_rfc3339(&format_rfc3339(timestamp)).unwrap(), timestamp);
        }
    }
}
