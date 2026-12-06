//! Every backend against the others, on one phrase list.
//!
//! Two zone modes, because the backends model zones differently:
//!
//! - **Fixed offset**: jiff in `TimeZone::fixed` and time. With no
//!   daylight-saving rules every wall time is one instant, so they must agree
//!   exactly, at any offset.
//! - **System zone**: chrono (which only resolves in `Local`), jiff in
//!   `TimeZone::system()` and time at the system zone's offset at the clock.
//!   chrono and jiff follow the same zone rules and must agree exactly. time
//!   keeps the clock's offset, so it is compared only where the zone's offset
//!   stays the same from the clock to the result; across a DST change, even
//!   one undone before the result, it differs by design.
//!
//! The system zone is whatever the process runs in. `just test` and CI run
//! this crate a second time under `TZ=Europe/Berlin` (process-wide, never set
//! per test), so the system-zone mode crosses real DST changes.
//!
//! Range edges are left out: the backends' ranges differ (chrono's is far
//! wider), and each backend's own suite pins its edges.

use chrono::{DateTime, Local};
use jiff::tz::{Offset, TimeZone};
use proptest::prelude::*;
use std::mem::discriminant;
use std::sync::OnceLock;
use temps::chrono::ChronoProvider;
use temps::jiff::JiffProvider;
use temps::time::{Language, Result, TempsError, TimeExpression, TimeParser, TimeProvider, parse};
use time::{OffsetDateTime, UtcOffset};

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
    (Language::English, "in -5 minutes"),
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

/// Each phrase with what it parses to, parsed once: parsing does not depend on
/// the clock, and it dominates the run time otherwise.
fn parsed() -> &'static [(&'static str, Result<TimeExpression>)] {
    static PARSED: OnceLock<Vec<(&str, Result<TimeExpression>)>> = OnceLock::new();
    PARSED.get_or_init(|| {
        PHRASES
            .iter()
            .map(|&(language, input)| (input, parse(input, language)))
            .collect()
    })
}

/// A resolved instant as every backend can report it: Unix nanoseconds and
/// the UTC offset in seconds.
type Instant = (i128, i32);

/// What a backend made of a phrase: the instant, or which error it was.
#[derive(Debug, PartialEq)]
enum Outcome {
    Resolved(Instant),
    Failed(std::mem::Discriminant<TempsError>),
}

fn outcome<T>(
    expr: &Result<TimeExpression>,
    resolve: impl Fn(TimeExpression) -> Result<T>,
    instant: impl Fn(T) -> Instant,
) -> Outcome {
    match expr.clone().and_then(resolve) {
        Ok(value) => Outcome::Resolved(instant(value)),
        Err(error) => Outcome::Failed(discriminant(&error)),
    }
}

fn via_jiff(clock: jiff::Timestamp, zone: TimeZone, expr: &Result<TimeExpression>) -> Outcome {
    let provider = JiffProvider::at(clock.to_zoned_datetime(zone));
    outcome(
        expr,
        |expr| provider.parse_expression(expr),
        |z| (z.timestamp().as_nanosecond(), z.offset().seconds()),
    )
}

fn via_time(clock: jiff::Timestamp, offset: i32, expr: &Result<TimeExpression>) -> Outcome {
    let now = OffsetDateTime::from_unix_timestamp_nanos(clock.as_nanosecond())
        .unwrap()
        .to_offset(UtcOffset::from_whole_seconds(offset).unwrap());
    let provider = TimeProvider::at(now);
    outcome(
        expr,
        |expr| provider.parse_expression(expr),
        |t| (t.unix_timestamp_nanos(), t.offset().whole_seconds()),
    )
}

fn via_chrono(clock: jiff::Timestamp, expr: &Result<TimeExpression>) -> Outcome {
    // jiff's sub-second part is negative before 1970; chrono's never is.
    let nanos = clock.as_nanosecond();
    let secs = i64::try_from(nanos.div_euclid(1_000_000_000)).unwrap();
    let subsec = u32::try_from(nanos.rem_euclid(1_000_000_000)).unwrap();
    let now = DateTime::from_timestamp(secs, subsec)
        .unwrap()
        .with_timezone(&Local);
    let provider = ChronoProvider::at(now);
    outcome(
        expr,
        |expr| provider.parse_expression(expr),
        |c| {
            (
                i128::from(c.timestamp_nanos_opt().unwrap()),
                c.offset().local_minus_utc(),
            )
        },
    )
}

/// jiff and time at a fixed offset.
fn check_fixed(clock: jiff::Timestamp, offset: i32) {
    let zone = TimeZone::fixed(Offset::from_seconds(offset).unwrap());
    for (input, expr) in parsed() {
        let jiff = via_jiff(clock, zone.clone(), expr);
        let time = via_time(clock, offset, expr);
        assert_eq!(time, jiff, "{input:?} at {clock} {offset:+}s: time vs jiff");
    }
}

/// Whether `zone` changes its offset anywhere between the earliest and the
/// latest of `instants` (Unix nanoseconds), the latest one included.
fn offset_changes(zone: &TimeZone, instants: &[i128]) -> bool {
    let earliest = *instants.iter().min().unwrap();
    let latest = *instants.iter().max().unwrap();
    zone.following(jiff::Timestamp::from_nanosecond(earliest).unwrap())
        .next()
        .is_some_and(|transition| transition.timestamp().as_nanosecond() <= latest)
}

/// chrono, jiff and time in the process's zone.
fn check_system(clock: jiff::Timestamp) {
    let zone = TimeZone::system();
    let offset = zone.to_offset(clock).seconds();
    for (input, expr) in parsed() {
        let jiff = via_jiff(clock, zone.clone(), expr);
        let chrono = via_chrono(clock, expr);
        assert_eq!(
            chrono, jiff,
            "{input:?} at {clock} in the system zone: chrono vs jiff"
        );
        // time keeps the clock's offset, so it is comparable only where the
        // zone's offset does not change between the clock and either result:
        // a wall time in a gap reads before the change in time, after it in jiff.
        let time = via_time(clock, offset, expr);
        let instants = [&jiff, &time]
            .into_iter()
            .filter_map(|outcome| match outcome {
                Outcome::Resolved((nanos, _)) => Some(*nanos),
                Outcome::Failed(_) => None,
            });
        let span: Vec<i128> = instants.chain([clock.as_nanosecond()]).collect();
        if !offset_changes(&zone, &span) {
            assert_eq!(
                time, jiff,
                "{input:?} at {clock} in the system zone: time vs jiff"
            );
        }
    }
}

/// Clocks that have tripped backends before: leap day, month and year ends,
/// just before the 04:00 night boundary, and DST change days in Europe and
/// the US.
const CLOCKS: &[&str] = &[
    "2024-03-15T10:30:00Z",
    "2024-02-29T23:45:00Z",
    "2024-12-31T01:30:00Z",
    "2025-01-31T15:00:00Z",
    "2026-11-01T03:59:59.999999999Z",
    "2024-03-31T00:30:00Z",
    "2024-10-27T00:30:00Z",
    "2024-03-10T06:30:00Z",
    "2024-11-03T05:30:00Z",
];

const OFFSETS: &[i32] = &[0, 3600, -28_800, 19_800, 50_400, -43_200, 20_700];

#[test]
fn fixed_offset_clocks_agree() {
    for clock in CLOCKS {
        for &offset in OFFSETS {
            check_fixed(clock.parse().unwrap(), offset);
        }
    }
}

#[test]
fn system_zone_clocks_agree() {
    for clock in CLOCKS {
        check_system(clock.parse().unwrap());
    }
}

/// Instants from 1900 to 2200, to the nanosecond.
fn any_clock() -> impl Strategy<Value = jiff::Timestamp> {
    (-2_208_988_800_i64..7_258_118_400, 0..1_000_000_000_i32)
        .prop_map(|(secs, nanos)| jiff::Timestamp::new(secs, nanos).unwrap())
}

proptest! {
    // Each case resolves every phrase with every backend, and a run takes well
    // under a second, so the default 256 cases would be leaving coverage idle.
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn random_fixed_offset_clocks_agree(
        clock in any_clock(),
        // UTC-12:00 to UTC+14:00 in quarter hours, as real offsets go.
        quarters in -48_i32..=56,
    ) {
        check_fixed(clock, quarters * 900);
    }

    #[test]
    fn random_system_zone_clocks_agree(clock in any_clock()) {
        check_system(clock);
    }
}
