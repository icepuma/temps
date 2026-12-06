//! The `time` backend against the jiff backend.
//!
//! With a fixed offset there are no daylight-saving rules, so a jiff provider
//! pinned to the same instant in a fixed-offset zone must agree with the
//! `time` provider on every expression away from the range edges. This leans
//! on the jiff backend's much larger suite instead of repeating it.
#![cfg(all(feature = "jiff", feature = "time"))]

use jiff::tz::{Offset, TimeZone};
use std::mem::discriminant;
use temps::jiff::JiffProvider;
use temps::time::{Language, TimeParser, TimeProvider, parse};
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

fn at(y: i32, m: u8, d: u8, hour: u8, minute: u8, offset_hours: i8) -> OffsetDateTime {
    OffsetDateTime::new_in_offset(
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), d).unwrap(),
        Time::from_hms(hour, minute, 0).unwrap(),
        UtcOffset::from_hms(offset_hours, 0, 0).unwrap(),
    )
}

/// The same instant as a jiff `ZonedDateTime` in a fixed-offset zone.
fn as_jiff(now: OffsetDateTime) -> jiff::ZonedDateTime {
    let offset = Offset::from_seconds(now.offset().whole_seconds()).unwrap();
    jiff::Timestamp::from_nanosecond(now.unix_timestamp_nanos())
        .unwrap()
        .to_zoned_datetime(TimeZone::fixed(offset))
}

const PHRASES: &[(Language, &str)] = &[
    (Language::English, "now"),
    (Language::English, "in 5 minutes"),
    (Language::English, "2 hours ago"),
    (Language::English, "in 30s"),
    (Language::English, "in 3 days"),
    (Language::English, "in 2 weeks"),
    (Language::English, "in 1 month"),
    (Language::English, "13 months ago"),
    (Language::English, "in 1 year"),
    (Language::English, "in 1.5 days"),
    (Language::English, "in an hour and a half"),
    (Language::English, "today"),
    (Language::English, "yesterday"),
    (Language::English, "tomorrow"),
    (Language::English, "the day after tomorrow"),
    (Language::English, "tonight"),
    (Language::English, "this evening"),
    (Language::English, "monday"),
    (Language::English, "next friday"),
    (Language::English, "last wed"),
    (Language::English, "friday next week"),
    (Language::English, "friday this week"),
    (Language::English, "this weekend"),
    (Language::English, "3:30 pm"),
    (Language::English, "14:45"),
    (Language::English, "9:00 am"),
    (Language::English, "noon"),
    (Language::English, "midnight"),
    (Language::English, "half past 3"),
    (Language::English, "quarter to four"),
    (Language::English, "tomorrow at 3:30 pm"),
    (Language::English, "next monday at 9:00 am"),
    (Language::English, "today at 9"),
    (Language::English, "tonight at 9"),
    (Language::English, "today at midnight"),
    (Language::English, "later"),
    (Language::English, "later today"),
    (Language::English, "15 march 2024"),
    (Language::English, "15/03/2024"),
    (Language::English, "march 15th, 2024 at 14:30"),
    (Language::English, "on march 15th"),
    (Language::English, "on february 29th"),
    (Language::English, "march 15 at 3pm"),
    (Language::English, "2024-12-25"),
    (Language::English, "2024-12-25T15:30:00"),
    (Language::English, "2024-12-25T15:30:00Z"),
    (Language::English, "2024-12-25T15:30:00.123456789+05:30"),
    (Language::English, "2024-12-25T15:30:00-08:00"),
    (Language::English, "31/02/2024"),
    (Language::English, "in 20000 years"),
    (Language::English, "in 9000 years"),
    (Language::German, "jetzt"),
    (Language::German, "in 5 Minuten"),
    (Language::German, "vor 2 Stunden"),
    (Language::German, "in einem Jahr und 6 Monaten"),
    (Language::German, "heute in einer Woche"),
    (Language::German, "morgen früh"),
    (Language::German, "übermorgen"),
    (Language::German, "heute Abend um 8 Uhr"),
    (Language::German, "nächsten Montag"),
    (Language::German, "übernächsten Montag"),
    (Language::German, "Freitagnacht um 2"),
    (Language::German, "halb vier"),
    (Language::German, "um 8"),
    (Language::German, "viertel acht"),
    (Language::German, "morgen um halb vier"),
    (Language::German, "15.03.2024 um 14 Uhr"),
    (Language::German, "am 1. März"),
    (Language::German, "15.03."),
    (Language::German, "heute um Mitternacht"),
];

#[test]
fn agrees_with_jiff_in_a_fixed_offset() {
    let clocks = [
        at(2024, 3, 15, 10, 30, 0),
        at(2024, 2, 29, 23, 45, 5),
        at(2024, 12, 31, 1, 30, -8),
        at(2025, 1, 31, 15, 0, 0),
        at(2026, 11, 1, 3, 59, 9),
    ];
    for now in clocks {
        let ours = TimeProvider::at(now);
        let jiff = JiffProvider::at(as_jiff(now));
        for &(language, input) in PHRASES {
            let actual = parse(input, language).and_then(|expr| ours.parse_expression(expr));
            let expected = parse(input, language).and_then(|expr| jiff.parse_expression(expr));
            match (actual, expected) {
                (Ok(actual), Ok(expected)) => {
                    assert_eq!(
                        actual.unix_timestamp_nanos(),
                        expected.timestamp().as_nanosecond(),
                        "{input:?} at {now}: time says {actual}, jiff says {expected}"
                    );
                    assert_eq!(actual.offset(), now.offset(), "{input:?} at {now}");
                }
                (Err(actual), Err(expected)) => assert_eq!(
                    discriminant(&actual),
                    discriminant(&expected),
                    "{input:?} at {now}: time says {actual}, jiff says {expected}"
                ),
                (actual, expected) => {
                    panic!("{input:?} at {now}: time says {actual:?}, jiff says {expected:?}")
                }
            }
        }
    }
}
