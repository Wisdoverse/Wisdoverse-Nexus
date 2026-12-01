use time::{Date, Month, UtcOffset};

use super::{value::in_calendar_range, ClockTime};

fn digits<'a>(input: &mut &'a str, width: usize) -> Result<&'a str, &'static str> {
    let count = input
        .bytes()
        .take(width)
        .take_while(u8::is_ascii_digit)
        .count();
    if count == 0 {
        return Err("missing decimal digits");
    }
    let (token, rest) = input.split_at(count);
    *input = rest;
    Ok(token)
}

fn field(input: &mut &str) -> Result<u8, &'static str> {
    *input = input.trim_start();
    digits(input, 2)?
        .parse()
        .map_err(|_| "invalid numeric component")
}

fn separator(input: &mut &str, delimiter: char) -> Result<(), &'static str> {
    *input = input
        .trim_start()
        .strip_prefix(delimiter)
        .ok_or("missing delimiter")?;
    Ok(())
}

pub(super) fn date(input: &mut &str) -> Result<Date, &'static str> {
    *input = input.trim_start();
    let (negative, width) = if let Some(rest) = input.strip_prefix('-') {
        *input = rest;
        (true, usize::MAX)
    } else if let Some(rest) = input.strip_prefix('+') {
        *input = rest;
        (false, usize::MAX)
    } else {
        (false, 4)
    };
    let year: i32 = digits(input, width)?.parse().map_err(|_| "invalid year")?;
    let year = if negative { -year } else { year };
    separator(input, '-')?;
    let month = Month::try_from(field(input)?).map_err(|_| "invalid month")?;
    separator(input, '-')?;
    let day = Date::from_calendar_date(year, month, field(input)?)
        .map_err(|_| "invalid calendar date")?;
    if !in_calendar_range(day) {
        return Err("date is outside the calendar range");
    }
    Ok(day)
}

pub(super) fn clock(input: &mut &str, seconds_required: bool) -> Result<ClockTime, &'static str> {
    let hour = field(input)?;
    separator(input, ':')?;
    let minute = field(input)?;
    if !seconds_required && !input.trim_start().starts_with(':') {
        return ClockTime::from_hms_nano(hour, minute, 0, 0);
    }
    separator(input, ':')?;
    let second = field(input)?;
    let mut nanos = 0;
    if let Some(fraction) = input.strip_prefix('.') {
        *input = fraction;
        let fraction = digits(input, usize::MAX)?;
        let significant = fraction.len().min(9);
        let value: u32 = fraction[..significant]
            .parse()
            .map_err(|_| "invalid fraction")?;
        let digits = u32::try_from(significant).expect("fraction uses at most nine digits");
        nanos = value * 10u32.pow(9 - digits);
    }
    ClockTime::from_hms_nano(hour, minute, second, nanos)
}

pub(super) fn offset(input: &str) -> Result<UtcOffset, &'static str> {
    let mut input = input.trim();
    if input.eq_ignore_ascii_case("z") || input.eq_ignore_ascii_case("utc") {
        return Ok(UtcOffset::UTC);
    }
    let sign = if let Some(rest) = input.strip_prefix('+') {
        input = rest;
        1
    } else if let Some(rest) = input.strip_prefix(['-', '−']) {
        input = rest;
        -1
    } else {
        return Err("invalid UTC offset");
    };
    let hour = digits(&mut input, 2)?;
    input = input.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    let minute = digits(&mut input, 2)?;
    if hour.len() != 2 || minute.len() != 2 || !input.is_empty() {
        return Err("invalid UTC offset");
    }
    let hour: i32 = hour.parse().map_err(|_| "invalid offset hour")?;
    let minute: i32 = minute.parse().map_err(|_| "invalid offset minute")?;
    if hour >= 24 || minute >= 60 {
        return Err("invalid UTC offset");
    }
    UtcOffset::from_whole_seconds(sign * (hour * 3_600 + minute * 60))
        .map_err(|_| "invalid UTC offset")
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use time::{Date, Month};

    use crate::timestamp::{date, parse_rfc3339, ClockTime, UtcTimestamp};

    #[test]
    fn keeps_legacy_calendar_and_offset_spellings() {
        for (text, canonical) in [
            ("1-1-1T23:59:60Z", "0001-01-01T23:59:60Z"),
            ("+17-2-9T23:59:60Z", "0017-02-09T23:59:60Z"),
            ("2012-  12-12T17:  12:04Z", "2012-12-12T17:12:04Z"),
            ("2024 -02-09T01:02 :03Z", "2024-02-09T01:02:03Z"),
            ("2016-12-31T23:59:60−01:30", "2017-01-01T01:29:60Z"),
            ("2016-12-31T23:59:60+00 00", "2016-12-31T23:59:60Z"),
            ("2016-12-31T23:59:60+00::00", "2016-12-31T23:59:60Z"),
            (
                "2016-12-31T23:59:60.00000000001 UTC",
                "2016-12-31T23:59:60Z",
            ),
        ] {
            let time = parse_rfc3339(text).unwrap();
            assert_eq!(serde_json::to_value(time).unwrap(), canonical);
        }
        let day = date::parse("  +17- 2 -9 \t").unwrap();
        assert_eq!(
            day,
            Date::from_calendar_date(17, Month::February, 9).unwrap()
        );
        assert_eq!(
            " 17:  12 ".parse::<ClockTime>().unwrap().as_hms_nano(),
            (17, 12, 0, 0),
        );
        assert_eq!(
            "23:59 : 60.123456789987"
                .parse::<ClockTime>()
                .unwrap()
                .as_hms_nano(),
            (23, 59, 60, 123_456_789),
        );
    }

    #[test]
    fn rejects_split_digits_and_incomplete_components() {
        for text in [
            "20 16-12-31T23:59:60Z",
            "2016-1 2-31T23:59:60Z",
            "2016-12-31T2 3:59:60Z",
            "2016-12-31T23:59:6 0Z",
            "2016-12-31T23:59:60 .5Z",
            "2016-12-31T23:59:60.Z",
            "2016-12-31T23:59Z",
            "2016-12-31T23:59:60+0 000",
            "2016-12-31T23:59:60+00:0 0",
            "2016-12-31T23:59:60+24:00",
            "2016-12-31T23:59:60+00:60",
            "2016-12-31T23:59:60 UTCZ",
        ] {
            assert!(parse_rfc3339(text).is_err(), "{text}");
        }
        for text in ["1 7:12", "17:12.3", "17:12:04 .2", "17:12:04.", "17:12:61"] {
            assert!(text.parse::<ClockTime>().is_err(), "{text}");
        }
        for text in [
            "20 24-1-2",
            "10000-1-1",
            "2024-001-1",
            "2023-02-29",
            "−1-1-1",
        ] {
            assert!(date::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn reads_and_writes_only_the_legacy_calendar_range() {
        for input in [
            "-262143-01-01T00:00:00Z",
            "+262142-12-31T23:59:60.999999999Z",
        ] {
            let timestamp = parse_rfc3339(input).unwrap();
            assert_eq!(serde_json::to_value(timestamp).unwrap(), input);
        }
        for input in [
            "-262144-12-31T23:59:59Z",
            "+262143-01-01T00:00:00Z",
            "-262143-01-01T00:00:00+00:01",
            "+262142-12-31T23:59:60-00:01",
        ] {
            assert!(parse_rfc3339(input).is_err(), "{input}");
        }

        #[derive(Serialize)]
        struct DateRecord(#[serde(with = "date")] Date);

        for outside in [
            Date::from_calendar_date(-262_144, Month::December, 31).unwrap(),
            Date::from_calendar_date(262_143, Month::January, 1).unwrap(),
        ] {
            let utc = outside.midnight().assume_utc();
            assert!(date::parse(&outside.to_string()).is_err());
            assert!(serde_json::to_string(&DateRecord(outside)).is_err());
            assert!(UtcTimestamp::try_from(utc).is_err());
            assert!(UtcTimestamp::from_unix_timestamp_nanos(utc.unix_timestamp_nanos()).is_err());
        }
    }
}
