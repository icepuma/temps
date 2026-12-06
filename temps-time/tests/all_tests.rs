//! Integration tests for the `time` backend.
//!
//! These pin what is specific to `time`. `temps/tests/time_agrees_with_jiff.rs`
//! checks the backend against the jiff backend's behaviour on a broad phrase
//! list; it lives in `temps` because that crate depends on both backends.

use temps_core::*;
use temps_time::*;
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

fn at(y: i32, m: u8, d: u8, hour: u8, minute: u8, offset_hours: i8) -> OffsetDateTime {
    OffsetDateTime::new_in_offset(
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), d).unwrap(),
        Time::from_hms(hour, minute, 0).unwrap(),
        UtcOffset::from_hms(offset_hours, 0, 0).unwrap(),
    )
}

fn resolve(provider: &TimeProvider, input: &str, language: Language) -> Result<OffsetDateTime> {
    provider.parse_expression(parse(input, language)?)
}

#[test]
fn unpinned_provider_returns_a_plausible_now() {
    let now = TimeProvider::new().now();
    assert!(now.year() >= 2024);
    assert!(parse_to_offset_datetime("in 5 minutes", Language::English).unwrap() > now);
}

#[test]
fn results_keep_the_clock_offset_across_a_dst_change() {
    // Berlin goes from +01:00 to +02:00 on 2024-03-31; a fixed offset does not.
    let provider = TimeProvider::at(at(2024, 3, 30, 20, 0, 1));
    let tomorrow = resolve(&provider, "tomorrow at 9:00", Language::English).unwrap();
    assert_eq!(tomorrow, at(2024, 3, 31, 9, 0, 1));
}

#[test]
fn month_arithmetic_clamps_to_the_end_of_the_month() {
    let provider = TimeProvider::at(at(2024, 1, 31, 10, 0, 0));
    assert_eq!(
        resolve(&provider, "in 1 month", Language::English).unwrap(),
        at(2024, 2, 29, 10, 0, 0)
    );
    let provider = TimeProvider::at(at(2024, 2, 29, 10, 0, 0));
    assert_eq!(
        resolve(&provider, "in 1 year", Language::English).unwrap(),
        at(2025, 2, 28, 10, 0, 0)
    );
}

#[test]
fn absolute_offsets_convert_to_the_clock_offset() {
    let provider = TimeProvider::at(at(2024, 3, 15, 10, 30, 2));
    let resolved = resolve(&provider, "2024-12-25T15:30:00Z", Language::English).unwrap();
    assert_eq!(resolved, at(2024, 12, 25, 17, 30, 2));
    assert_eq!(resolved.offset(), UtcOffset::from_hms(2, 0, 0).unwrap());
}

#[test]
fn range_edges_report_out_of_range_and_overflow() {
    let last_day = TimeProvider::at(at(9999, 12, 31, 12, 0, 0));
    assert!(matches!(
        resolve(&last_day, "tomorrow", Language::English),
        Err(TempsError::OutOfRange { .. })
    ));
    assert!(matches!(
        resolve(&last_day, "in 1 month", Language::English),
        Err(TempsError::OutOfRange { .. })
    ));
    // A bare time already passed on the last day has no tomorrow.
    assert!(matches!(
        resolve(&last_day, "10:00", Language::English),
        Err(TempsError::OutOfRange { .. })
    ));
    assert_eq!(
        resolve(&last_day, "later today", Language::English).unwrap(),
        at(9999, 12, 31, 14, 0, 0)
    );
    // 20:00 UTC on the last day is already year 10000 at +05:00.
    let east = TimeProvider::at(at(9999, 12, 31, 0, 0, 5));
    assert!(resolve(&east, "9999-12-31T20:00:00Z", Language::English).is_err());
    assert!(matches!(
        resolve(&last_day, "in 20000 years", Language::English),
        Err(TempsError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        resolve(
            &last_day,
            "in 9223372036854775807 seconds",
            Language::English
        ),
        Err(TempsError::ArithmeticOverflow { .. })
    ));
}

#[test]
fn an_over_large_nanosecond_is_invalid_even_without_an_hour() {
    let provider = TimeProvider::at(at(2024, 3, 15, 10, 30, 0));
    let expr = TimeExpression::Absolute(AbsoluteTime {
        nanosecond: Some(1_000_000_000),
        ..match parse("2024-02-29", Language::English).unwrap() {
            TimeExpression::Absolute(abs) => abs,
            other => panic!("expected an absolute time, got {other:?}"),
        }
    });
    assert!(matches!(
        provider.parse_expression(expr),
        Err(TempsError::InvalidTime { .. })
    ));
}
