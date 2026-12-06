//! Integration tests for the jiff backend.
//!
//! Every test here drives the real [`JiffProvider`]. Time-dependent behaviour is
//! made reproducible with `JiffProvider::at(fixed)` rather than by
//! reimplementing the provider against a mock clock — a mock inevitably drifts
//! from production and hides the very bugs these tests exist to catch.

use jiff::{
    Span, ZonedDateTime,
    civil::{DateTime, date},
    tz::TimeZone,
};
use temps_core::*;
use temps_jiff::*;

/// A `ZonedDateTime` in an explicitly named IANA zone.
///
/// Zone-specific behaviour is pinned this way instead of via the `TZ`
/// environment variable, which is process-wide and would make the suite
/// order-dependent under a parallel test runner.
fn at_zone(zone: &str, y: i16, m: i8, d: i8, hour: i8, minute: i8) -> ZonedDateTime {
    date(y, m, d)
        .at(hour, minute, 0, 0)
        .in_tz(zone)
        .unwrap_or_else(|e| {
            panic!("{zone} {y}-{m}-{d} {hour}:{minute} is not a valid instant: {e}")
        })
}

/// A `ZonedDateTime` in UTC, for tests that only care about arithmetic.
fn utc(y: i16, m: i8, d: i8, hour: i8, minute: i8) -> ZonedDateTime {
    date(y, m, d)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
}

fn resolve(provider: &JiffProvider, input: &str, language: Language) -> ZonedDateTime {
    let expr = parse(input, language).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"));
    provider
        .parse_expression(expr)
        .unwrap_or_else(|e| panic!("failed to resolve {input:?}: {e}"))
}

const ALL_UNITS: [TimeUnit; 7] = [
    TimeUnit::Second,
    TimeUnit::Minute,
    TimeUnit::Hour,
    TimeUnit::Day,
    TimeUnit::Week,
    TimeUnit::Month,
    TimeUnit::Year,
];

const BOTH_DIRECTIONS: [Direction; 2] = [Direction::Past, Direction::Future];

// ===== Provider plumbing =====

#[test]
fn system_clock_provider_returns_a_plausible_now() {
    let provider = JiffProvider::new();
    let now = provider.now();
    assert!(now > ZonedDateTime::default());
}

#[test]
fn now_expression_returns_the_pinned_instant_exactly() {
    let fixed = utc(2024, 3, 15, 10, 30);
    let provider = JiffProvider::at(fixed.clone());

    assert_eq!(provider.now(), fixed);
    assert_eq!(resolve(&provider, "now", Language::English), fixed);
    assert_eq!(resolve(&provider, "jetzt", Language::German), fixed);
}

#[test]
fn pinned_provider_keeps_the_zone_of_the_instant_it_was_given() {
    let provider = JiffProvider::at(at_zone("America/New_York", 2024, 6, 15, 9, 0));
    let today = resolve(&provider, "today", Language::English);

    assert_eq!(today.time_zone().iana_name(), Some("America/New_York"));
    assert_eq!(today.date().to_string(), "2024-06-15");
    assert_eq!(today.hour(), 0);
}

#[test]
fn absolute_and_calendar_dates_resolve_in_the_pinned_zone_not_the_system_one() {
    // Chatham's +13:45 is unlikely to be any machine's system zone.
    let zone = "Pacific/Chatham";
    let provider = JiffProvider::at(at_zone(zone, 2024, 1, 15, 10, 0));
    for (input, wall) in [
        ("2024-01-16", "2024-01-16T00:00:00"),
        ("16/01/2024", "2024-01-16T00:00:00"),
        ("2024-01-16T10:00:00", "2024-01-16T10:00:00"),
        // An explicit offset fixes the instant; the result is shown in the pinned zone.
        ("2024-01-16T10:00:00Z", "2024-01-16T23:45:00"),
    ] {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(resolved.time_zone().iana_name(), Some(zone), "{input:?}");
        assert_eq!(resolved.datetime().to_string(), wall, "{input:?}");
    }
}

// ===== Relative arithmetic =====

#[test]
fn english_relative_expressions_resolve_against_the_pinned_instant() {
    let base = utc(2024, 3, 15, 10, 30);
    let provider = JiffProvider::at(base.clone());

    let cases = vec![
        ("in 30 seconds", Span::new().seconds(30)),
        ("45 seconds ago", Span::new().seconds(-45)),
        ("in a second", Span::new().seconds(1)),
        ("in 5 minutes", Span::new().minutes(5)),
        ("10 minutes ago", Span::new().minutes(-10)),
        ("in a minute", Span::new().minutes(1)),
        ("a minute ago", Span::new().minutes(-1)),
        ("in 2 hours", Span::new().hours(2)),
        ("3 hours ago", Span::new().hours(-3)),
        ("in an hour", Span::new().hours(1)),
        ("an hour ago", Span::new().hours(-1)),
        ("in 1 day", Span::new().days(1)),
        ("2 days ago", Span::new().days(-2)),
        ("in a day", Span::new().days(1)),
        ("in one day", Span::new().days(1)),
        ("in 1 week", Span::new().weeks(1)),
        ("2 weeks ago", Span::new().weeks(-2)),
        ("in a week", Span::new().weeks(1)),
        ("one week ago", Span::new().weeks(-1)),
        ("in 1 month", Span::new().months(1)),
        ("1 month ago", Span::new().months(-1)),
        ("in 3 months", Span::new().months(3)),
        ("in 1 year", Span::new().years(1)),
        ("1 year ago", Span::new().years(-1)),
        ("in 2 years", Span::new().years(2)),
    ];

    for (input, span) in cases {
        let expected = base.checked_add(span).unwrap();
        assert_eq!(
            resolve(&provider, input, Language::English),
            expected,
            "wrong result for {input:?}"
        );
    }
}

#[test]
fn german_relative_expressions_resolve_against_the_pinned_instant() {
    let base = utc(2024, 3, 15, 10, 30);
    let provider = JiffProvider::at(base.clone());

    let cases = vec![
        ("in 30 Sekunden", Span::new().seconds(30)),
        ("vor 45 Sekunden", Span::new().seconds(-45)),
        ("in einer Sekunde", Span::new().seconds(1)),
        ("vor einer Sekunde", Span::new().seconds(-1)),
        ("in 5 Minuten", Span::new().minutes(5)),
        ("vor 10 Minuten", Span::new().minutes(-10)),
        ("in einer Minute", Span::new().minutes(1)),
        ("in 2 Stunden", Span::new().hours(2)),
        ("vor 3 Stunden", Span::new().hours(-3)),
        ("in einer Stunde", Span::new().hours(1)),
        ("vor einer Stunde", Span::new().hours(-1)),
        ("in 1 Tag", Span::new().days(1)),
        ("vor 2 Tagen", Span::new().days(-2)),
        ("in einem Tag", Span::new().days(1)),
        ("vor einem Tag", Span::new().days(-1)),
        ("in 1 Woche", Span::new().weeks(1)),
        ("vor 2 Wochen", Span::new().weeks(-2)),
        ("in einer Woche", Span::new().weeks(1)),
        ("in einem Monat", Span::new().months(1)),
        ("vor einem Monat", Span::new().months(-1)),
        ("in einem Jahr", Span::new().years(1)),
        ("vor einem Jahr", Span::new().years(-1)),
    ];

    for (input, span) in cases {
        let expected = base.checked_add(span).unwrap();
        assert_eq!(
            resolve(&provider, input, Language::German),
            expected,
            "wrong result for {input:?}"
        );
    }
}

#[test]
fn zero_day_offset_is_an_exact_identity() {
    // "in 0 days" must not drift: no rounding to midnight, no DST nudge, and
    // the identity has to hold in a zone that is mid-transition on the day.
    for base in [
        utc(2024, 3, 15, 10, 30),
        at_zone("America/New_York", 2024, 3, 9, 23, 30),
        at_zone("America/New_York", 2024, 11, 3, 12, 0),
    ] {
        let provider = JiffProvider::at(base.clone());

        for input in ["in 0 days", "in 0 seconds", "in 0 months", "in 0 years"] {
            assert_eq!(
                resolve(&provider, input, Language::English),
                base,
                "{input:?} moved the instant in {}",
                base.time_zone().iana_name().unwrap_or("UTC")
            );
        }

        assert_eq!(resolve(&provider, "0 days ago", Language::English), base);
    }
}

// ===== Calendar-aware month and year arithmetic =====

#[test]
fn adding_a_month_clamps_to_the_end_of_a_shorter_month() {
    let leap = JiffProvider::at(utc(2024, 1, 31, 10, 0));
    let result = resolve(&leap, "in 1 month", Language::English);
    assert_eq!(result.date().to_string(), "2024-02-29");

    let non_leap = JiffProvider::at(utc(2023, 1, 31, 10, 0));
    let result = resolve(&non_leap, "in einem Monat", Language::German);
    assert_eq!(result.date().to_string(), "2023-02-28");
}

#[test]
fn adding_a_year_to_a_leap_day_lands_on_february_28() {
    let provider = JiffProvider::at(utc(2024, 2, 29, 12, 0));
    let result = resolve(&provider, "in 1 year", Language::English);
    assert_eq!(result.date().to_string(), "2025-02-28");
}

#[test]
fn month_arithmetic_crosses_the_year_boundary() {
    let provider = JiffProvider::at(utc(2023, 10, 15, 9, 0));
    let result = resolve(&provider, "in 6 months", Language::English);
    assert_eq!(result.date().to_string(), "2024-04-15");

    let result = resolve(&provider, "6 months ago", Language::English);
    assert_eq!(result.date().to_string(), "2023-04-15");

    let result = resolve(&provider, "in 18 months", Language::English);
    assert_eq!(result.date().to_string(), "2025-04-15");
}

#[test]
fn relative_expressions_move_in_the_requested_direction() {
    let base = utc(2024, 3, 15, 10, 30);
    let provider = JiffProvider::at(base.clone());

    for unit in ALL_UNITS {
        let future = provider
            .parse_expression(TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit,
                direction: Direction::Future,
            }))
            .unwrap();
        let past = provider
            .parse_expression(TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit,
                direction: Direction::Past,
            }))
            .unwrap();

        assert!(future > base, "1 {unit:?} into the future did not advance");
        assert!(past < base, "1 {unit:?} into the past did not go back");
    }
}

// ===== Overflow: parseable input must never panic =====

#[test]
fn huge_amounts_overflow_instead_of_panicking_for_every_unit_and_direction() {
    // `Span`'s plain setters panic outside jiff's per-unit range, and the
    // grammar accepts any digit run up to i64::MAX, so an unchecked builder
    // here would abort the process from an API that returns `Result`.
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    for unit in ALL_UNITS {
        for direction in BOTH_DIRECTIONS {
            for amount in [i64::MAX, i64::MAX - 1, 999_999_999_999] {
                let result = provider.parse_expression(TimeExpression::Relative(RelativeTime {
                    amount,
                    unit,
                    direction,
                }));

                assert!(
                    matches!(result, Err(TempsError::ArithmeticOverflow { .. })),
                    "{amount} {unit:?} {direction:?} should overflow cleanly, got {result:?}"
                );
            }
        }
    }
}

#[test]
fn huge_amounts_from_parsed_text_overflow_instead_of_panicking() {
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    let inputs = [
        ("999999999999 days ago", Language::English),
        ("in 999999999999 days", Language::English),
        ("9223372036854775807 seconds ago", Language::English),
        ("in 9223372036854775807 years", Language::English),
        ("vor 999999999999 Tagen", Language::German),
        ("in 999999999999 Wochen", Language::German),
    ];

    for (input, language) in inputs {
        let expr = parse(input, language).unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        let result = provider.parse_expression(expr);
        assert!(
            matches!(result, Err(TempsError::ArithmeticOverflow { .. })),
            "{input:?} should overflow cleanly, got {result:?}"
        );
    }
}

#[test]
fn amounts_within_span_range_but_beyond_the_calendar_fail_without_panicking() {
    // Large-but-representable spans get past the `Span` builder and have to be
    // rejected by the arithmetic instead.
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    for (amount, direction) in [(9_000, Direction::Future), (19_998, Direction::Past)] {
        assert!(
            Span::new().try_years(amount).is_ok(),
            "{amount} years must be a valid span, or this test never reaches the arithmetic"
        );

        let result = provider.parse_expression(TimeExpression::Relative(RelativeTime {
            amount,
            unit: TimeUnit::Year,
            direction,
        }));
        assert!(
            matches!(result, Err(TempsError::OutOfRange { .. })),
            "{amount} years {direction:?} should be rejected by the arithmetic, got {result:?}"
        );
    }
}

/// Asserts that `error` is an `OutOfRange` that names the failure (`site`, a
/// fragment of its message) and keeps jiff's reason after it.
fn assert_says_what_failed(input: &str, error: &TempsError, site: &str) {
    let TempsError::OutOfRange { message } = error else {
        panic!("{input:?} should be an out-of-range error, got {error:?}");
    };
    assert!(
        message.contains(site) && message.contains("outside the supported range: "),
        "{input:?} should say {site:?} is outside the supported range, with jiff's reason, got {message:?}"
    );
}

#[test]
fn arithmetic_beyond_the_calendar_says_what_failed() {
    // Every out-of-range message site gets a case, so none of them can fall
    // back to the tautological "Date calculation error: Date calculation error".
    // "later today" resolves at the upper edge; its one reachable failure is
    // covered by
    // later_today_fails_rather_than_leave_today_when_the_last_instant_reads_as_yesterday.
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));
    let midday_on_the_last_day = JiffProvider::at(utc(9999, 12, 30, 12, 0));
    let near_the_start = JiffProvider::at(just_after_timestamp_min(30, TimeZone::UTC));
    // 300 ms short of a day after `Timestamp::MIN` (`-009999-01-02T01:59:59Z`).
    let almost_a_day_after_the_start = JiffProvider::at(
        date(-9999, 1, 3)
            .at(1, 59, 58, 700_000_000)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap(),
    );

    const RELATIVE: &str = "Relative amount";
    let cases = [
        (&provider, "in 9000 years", Language::English, RELATIVE),
        (&provider, "12100 years ago", Language::English, RELATIVE),
        (&provider, "in 3000000 days", Language::English, RELATIVE),
        (&provider, "in 10000 Jahren", Language::German, RELATIVE),
        // Lands a fraction of a second before `Timestamp::MIN`.
        (
            &almost_a_day_after_the_start,
            "1 day ago",
            Language::English,
            RELATIVE,
        ),
        (
            &near_the_start,
            "today",
            Language::English,
            "Midnight of the requested day",
        ),
        (
            &midday_on_the_last_day,
            "tomorrow",
            Language::English,
            "Midnight of the requested day",
        ),
        (
            &midday_on_the_last_day,
            "tomorrow at 1:00",
            Language::English,
            "The time on the requested day",
        ),
        (
            &near_the_start,
            "heute um 01:00",
            Language::German,
            "The time on the requested day",
        ),
    ];

    for (provider, input, language, site) in cases {
        let expr = parse(input, language).unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        let error = provider
            .parse_expression(expr)
            .expect_err("the result is outside jiff's range");
        assert_says_what_failed(input, &error, site);
    }
}

/// The start of the day after `now`'s local date, as jiff resolves it.
fn start_of_tomorrow(now: &ZonedDateTime) -> std::result::Result<ZonedDateTime, jiff::Error> {
    now.date()
        .tomorrow()?
        .at(0, 0, 0, 0)
        .to_zoned_datetime(now.time_zone().clone())
}

/// jiff cannot represent the start of the day after its last one, but that is
/// no reason to fail while two hours on is still today: nothing needs
/// clamping.
#[test]
fn later_today_on_the_last_representable_day_is_two_hours_on() {
    // In UTC and New York tomorrow's midnight is past `Timestamp::MAX`; in
    // Tokyo the civil date 10000-01-01 does not exist.
    for now in [
        utc(9999, 12, 30, 0, 30),
        utc(9999, 12, 30, 12, 0),
        utc(9999, 12, 30, 19, 59),
        at_zone("America/New_York", 9999, 12, 30, 12, 0),
        at_zone("Asia/Tokyo", 9999, 12, 31, 5, 0),
    ] {
        assert!(
            start_of_tomorrow(&now).is_err(),
            "tomorrow is representable from {now}, so this does not test the edge"
        );
        let two_hours_on = now.checked_add(Span::new().hours(2)).unwrap();
        assert_eq!(two_hours_on.date(), now.date(), "premise from {now}");

        let provider = JiffProvider::at(now.clone());
        let later = resolve(&provider, "later today", Language::English);
        assert_eq!(later, two_hours_on, "later today from {now}");
        assert_eq!(later.offset(), two_hours_on.offset(), "{now}");
    }
}

/// When two hours on is past `Timestamp::MAX`, today ends where jiff's range
/// does, so "later today" stops at the last instant jiff can represent.
#[test]
fn later_today_within_two_hours_of_the_last_instant_stops_at_it() {
    for now in [
        utc(9999, 12, 30, 21, 0),
        utc(9999, 12, 30, 22, 0),
        jiff::Timestamp::MAX.to_zoned_datetime(TimeZone::UTC),
        at_zone("America/New_York", 9999, 12, 30, 16, 30),
        at_zone("Asia/Tokyo", 9999, 12, 31, 6, 0),
    ] {
        assert!(
            now.checked_add(Span::new().hours(2)).is_err(),
            "two hours after {now} is representable, so nothing is clamped"
        );

        let provider = JiffProvider::at(now.clone());
        let later = resolve(&provider, "later today", Language::English);
        assert_eq!(later.timestamp(), jiff::Timestamp::MAX, "from {now}");
        assert_eq!(later.date(), now.date(), "from {now}");
        assert!(later >= now, "from {now}");
    }
}

/// The last instant jiff can represent can read as an earlier date than
/// `now` only where the clocks go back across midnight. "later today" then
/// has no end of today to stop at and says so, rather than landing on
/// another date.
#[test]
fn later_today_fails_rather_than_leave_today_when_the_last_instant_reads_as_yesterday() {
    // UTC-21:15 in summer, UTC-22:15 in winter. Summer time ends at 00:30 on
    // 30 December (J364), when the clocks go back to 23:30 on the 29th.
    let zone = TimeZone::posix("XST22:15XDT21:15,J1/0,J364/0:30").unwrap();
    // 00:15 summer time on 9999-12-30, a quarter of an hour before the clocks
    // go back. `Timestamp::MAX` comes 30 minutes later, at 23:45:00.999999999
    // winter time on the 29th.
    let now = utc(9999, 12, 30, 21, 30).with_time_zone(zone.clone());
    assert_eq!(now.date(), date(9999, 12, 30), "premise");
    assert_eq!(
        jiff::Timestamp::MAX.to_zoned_datetime(zone).date(),
        date(9999, 12, 29),
        "premise"
    );

    let error = JiffProvider::at(now)
        .parse_expression(TimeExpression::LaterToday)
        .expect_err("the last instant reads as yesterday, so today has no end to stop at");
    assert_says_what_failed("later today", &error, "The start of tomorrow");
}

// ===== Range limits =====

/// A clock `minutes` after the first instant jiff can represent,
/// `-009999-01-02T01:59:59Z`, in the given zone.
fn just_after_timestamp_min(minutes: i64, zone: TimeZone) -> ZonedDateTime {
    jiff::Timestamp::MIN
        .checked_add(Span::new().minutes(minutes))
        .unwrap()
        .to_zoned_datetime(zone)
}

#[test]
fn day_at_time_on_the_first_representable_day_matches_the_bare_time() {
    // The local midnight of jiff's first day precedes `Timestamp::MIN`, but its
    // evening does not. A day-at-time expression has to convert only the wall
    // time it asks for, exactly as the bare time does.
    let utc_cases: &[_] = &[
        ("today at 22:00", "22:00", Language::English),
        ("today at 3 pm", "3 pm", Language::English),
        ("tonight", "20:00", Language::English),
        ("this evening", "18:00", Language::English),
        ("heute um 22:00", "22:00", Language::German),
    ];
    // At -05:00 the first representable local instant is 20:59:59 on
    // -9999-01-01, so only a late evening is in range on that local day.
    let minus_five_cases: &[_] = &[
        ("today at 22:00", "22:00", Language::English),
        ("heute um 22:00", "22:00", Language::German),
    ];

    for (zone, cases) in [
        (TimeZone::UTC, utc_cases),
        (TimeZone::fixed(jiff::tz::offset(-5)), minus_five_cases),
    ] {
        let provider = JiffProvider::at(just_after_timestamp_min(30, zone.clone()));

        assert!(
            provider
                .parse_expression(TimeExpression::Day(DayReference::Today))
                .is_err(),
            "the day's own midnight is out of range, so the premise does not hold"
        );

        for &(day_time, bare_time, language) in cases {
            assert_eq!(
                resolve(&provider, day_time, language),
                resolve(&provider, bare_time, language),
                "{day_time:?} disagrees with {bare_time:?} at {zone:?}"
            );
        }
    }
}

#[test]
fn day_at_time_past_either_range_edge_is_out_of_range() {
    // A day with a time fails like the day reference alone, not like a bare
    // time: callers matching on `OutOfRange` for `tomorrow` get the
    // same variant for `tomorrow at 10:00`.
    let near_the_end = JiffProvider::at(utc(9999, 12, 30, 12, 0));
    let near_the_start = JiffProvider::at(just_after_timestamp_min(30, TimeZone::UTC));
    let near_the_end_in_new_york =
        JiffProvider::at(at_zone("America/New_York", 9999, 12, 30, 12, 0));

    // The last and first whole seconds jiff can represent still resolve...
    assert_eq!(
        resolve(&near_the_end, "today at 22:00:00", Language::English),
        utc(9999, 12, 30, 22, 0)
    );
    assert_eq!(
        resolve(&near_the_start, "today at 01:59:59", Language::English).timestamp(),
        jiff::Timestamp::MIN
    );

    // ...and one second beyond them does not.
    let cases = [
        (&near_the_end, "today at 22:00:01", Language::English),
        (&near_the_end, "tomorrow at 1:00", Language::English),
        (&near_the_end, "next friday at 10:00", Language::English),
        (&near_the_end, "tomorrow evening", Language::English),
        (&near_the_end, "morgen um 10:00", Language::German),
        (
            &near_the_end_in_new_york,
            "tomorrow at 10:00",
            Language::English,
        ),
        (&near_the_start, "today at 01:59:58", Language::English),
        (&near_the_start, "heute um 01:00", Language::German),
    ];
    for (provider, input, language) in cases {
        let expr = parse(input, language).unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        let result = provider.parse_expression(expr);
        assert!(
            matches!(result, Err(TempsError::OutOfRange { .. })),
            "{input:?} should be a date calculation error, got {result:?}"
        );
    }
}

#[test]
fn each_kind_of_out_of_range_result_gets_the_documented_variant() {
    // The variants `JiffProvider`'s range-limits docs promise, one row per
    // kind of expression. Absolute expressions carry their own zone here, so
    // the result does not depend on the process's time zone.
    let near_the_end = JiffProvider::at(utc(9999, 12, 30, 12, 0));
    let near_the_start = JiffProvider::at(just_after_timestamp_min(30, TimeZone::UTC));
    let everyday = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    const OUT_OF_RANGE: &str = "OutOfRange";
    const OVERFLOW: &str = "ArithmeticOverflow";
    let cases = [
        // A day with a time, even when only the time is out of range, and
        // a bare time alike.
        (&near_the_end, "today at 22:00:01", OUT_OF_RANGE),
        (&near_the_start, "today at 01:00", OUT_OF_RANGE),
        (&near_the_end, "22:00:01", OUT_OF_RANGE),
        (&near_the_end, "tomorrow", OUT_OF_RANGE),
        (&near_the_end, "in 1 day", OUT_OF_RANGE),
        (&near_the_end, "9999-12-30T22:00:01Z", OUT_OF_RANGE),
        (&near_the_end, "9999-12-30T17:00:01-05:00", OUT_OF_RANGE),
        // The largest amounts a `Span` holds fail in the arithmetic; one more
        // cannot be built at all.
        (&everyday, "in 19998 years", OUT_OF_RANGE),
        (&everyday, "in 19999 years", OVERFLOW),
        (&everyday, "in 7304484 days", OUT_OF_RANGE),
        (&everyday, "in 7304485 days", OVERFLOW),
    ];
    // Before now a bare time has passed whatever its range: tomorrow's.
    assert_eq!(
        resolve(&near_the_start, "01:00", Language::English).date(),
        date(-9999, 1, 3)
    );
    for (provider, input, variant) in cases {
        let expr =
            parse(input, Language::English).unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        let error = provider
            .parse_expression(expr)
            .expect_err("the result is outside jiff's range");
        let actual = match error {
            TempsError::OutOfRange { .. } => OUT_OF_RANGE,
            TempsError::ArithmeticOverflow { .. } => OVERFLOW,
            other => panic!("{input:?} got an unexpected variant: {other:?}"),
        };
        assert_eq!(actual, variant, "{input:?}");
    }
}

#[test]
fn calendar_arithmetic_into_the_second_before_the_first_instant_fails_cleanly() {
    // Regression: jiff 0.2.37 range-checked only the whole second here, so a
    // result a fraction of a second before `Timestamp::MIN` tripped a debug
    // assertion inside jiff or came back out of range in release builds.
    let utc_at = |dt: DateTime| dt.to_zoned_datetime(TimeZone::UTC).unwrap();

    let cases = [
        (
            utc_at(date(-9999, 1, 3).at(1, 59, 58, 700_000_000)),
            "1 day ago",
            Language::English,
        ),
        (
            utc_at(date(-9999, 1, 9).at(1, 59, 58, 700_000_000)),
            "1 week ago",
            Language::English,
        ),
        (
            utc_at(date(-9999, 2, 2).at(1, 59, 58, 700_000_000)),
            "1 month ago",
            Language::English,
        ),
        (
            utc_at(date(-9998, 1, 2).at(1, 59, 58, 700_000_000)),
            "1 year ago",
            Language::English,
        ),
        (
            date(-9999, 1, 2)
                .at(20, 59, 58, 700_000_000)
                .to_zoned_datetime(TimeZone::fixed(jiff::tz::offset(-5)))
                .unwrap(),
            "vor 1 Tag",
            Language::German,
        ),
        // At +23:00 the limit reads as -9999-01-03T00:59:59 locally.
        (
            date(-9999, 1, 4)
                .at(0, 59, 58, 700_000_000)
                .to_zoned_datetime(TimeZone::fixed(jiff::tz::offset(23)))
                .unwrap(),
            "1 day ago",
            Language::English,
        ),
        // Reachable from an everyday clock, too.
        (
            utc_at(date(2024, 1, 2).at(1, 59, 58, 500_000_000)),
            "12023 years ago",
            Language::English,
        ),
    ];
    for (now, input, language) in cases {
        let provider = JiffProvider::at(now.clone());
        let expr = parse(input, language).unwrap_or_else(|e| panic!("{input:?} must parse: {e}"));
        let result = provider.parse_expression(expr);
        assert!(
            matches!(result, Err(TempsError::OutOfRange { .. })),
            "{input:?} from {now} lands before Timestamp::MIN, got {result:?}"
        );
    }

    // Half a second later, the same expressions land just inside the range.
    let first_instant_and_a_bit = |millis| {
        jiff::Timestamp::MIN
            .checked_add(jiff::SignedDuration::from_millis(millis))
            .unwrap()
    };
    let cases = [
        (
            utc_at(date(-9999, 1, 3).at(1, 59, 59, 200_000_000)),
            "1 day ago",
            200,
        ),
        (
            utc_at(date(-9999, 2, 2).at(1, 59, 59, 200_000_000)),
            "1 month ago",
            200,
        ),
        (
            utc_at(date(2024, 1, 2).at(1, 59, 59, 500_000_000)),
            "12023 years ago",
            500,
        ),
    ];
    for (now, input, millis) in cases {
        let provider = JiffProvider::at(now);
        assert_eq!(
            resolve(&provider, input, Language::English).timestamp(),
            first_instant_and_a_bit(millis),
            "{input:?}"
        );
    }
}

#[test]
fn day_at_time_can_reach_back_to_the_first_representable_day() {
    let first_day_at_22 = date(-9999, 1, 2)
        .at(22, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();

    // One day after the first representable day.
    let provider = JiffProvider::at(utc(-9999, 1, 3, 10, 0));
    assert_eq!(
        resolve(&provider, "yesterday at 22:00", Language::English),
        first_day_at_22
    );
    assert_eq!(
        resolve(&provider, "gestern um 22:00", Language::German),
        first_day_at_22
    );

    // -9999-01-02 is a Tuesday; the pinned day is the following Monday.
    let provider = JiffProvider::at(utc(-9999, 1, 8, 8, 0));
    assert_eq!(
        resolve(&provider, "last tuesday at 22:00", Language::English),
        first_day_at_22
    );
}

// ===== Absolute times =====

#[test]
fn an_hour_without_a_minute_is_honoured_rather_than_collapsing_to_midnight() {
    let provider = JiffProvider::new();

    let result = provider
        .parse_expression(TimeExpression::Absolute(AbsoluteTime {
            year: 2024,
            month: 6,
            day: 15,
            hour: Some(14),
            minute: None,
            second: None,
            nanosecond: None,
            timezone: None,
        }))
        .expect("an absolute time with only an hour should resolve");

    assert_eq!(result.date().to_string(), "2024-06-15");
    assert_eq!(result.hour(), 14, "the supplied hour was dropped");
    assert_eq!(result.minute(), 0);
    assert_eq!(result.second(), 0);
}

#[test]
fn an_hour_without_a_minute_is_honoured_in_an_explicit_utc_offset() {
    let provider = JiffProvider::new();

    let result = provider
        .parse_expression(TimeExpression::Absolute(AbsoluteTime {
            year: 2024,
            month: 6,
            day: 15,
            hour: Some(14),
            minute: None,
            second: None,
            nanosecond: None,
            timezone: Some(Timezone::Utc),
        }))
        .expect("an absolute UTC time with only an hour should resolve");

    let expected = utc(2024, 6, 15, 14, 0);
    assert_eq!(
        result.timestamp(),
        expected.timestamp(),
        "the supplied hour was dropped"
    );
}

#[test]
fn a_minute_without_an_hour_is_an_error() {
    let provider = JiffProvider::new();

    let result = provider.parse_expression(TimeExpression::Absolute(AbsoluteTime {
        year: 2024,
        month: 6,
        day: 15,
        hour: None,
        minute: Some(30),
        second: None,
        nanosecond: None,
        timezone: None,
    }));

    assert!(
        matches!(result, Err(TempsError::InvalidTime { minute: 30, .. })),
        "a minute with no hour should be rejected, got {result:?}"
    );
}

#[test]
fn a_date_only_absolute_time_is_local_midnight() {
    let provider = JiffProvider::new();

    let result = provider
        .parse_expression(TimeExpression::Absolute(AbsoluteTime {
            year: 2024,
            month: 6,
            day: 15,
            hour: None,
            minute: None,
            second: None,
            nanosecond: None,
            timezone: None,
        }))
        .unwrap();

    assert_eq!(result.date().to_string(), "2024-06-15");
    assert_eq!(result.hour(), 0);
    assert_eq!(result.minute(), 0);
}

#[test]
fn rfc3339_input_round_trips_to_the_same_instant() {
    let provider = JiffProvider::new();

    let cases = [
        ("2024-01-15T14:30:00Z", "2024-01-15T14:30:00Z"),
        ("2024-01-15T14:30:00+02:00", "2024-01-15T12:30:00Z"),
        ("2024-01-15T14:30:00.123Z", "2024-01-15T14:30:00.123Z"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        let expected: jiff::Timestamp = expected.parse().unwrap();
        assert_eq!(
            resolved.timestamp(),
            expected,
            "wrong instant for {input:?}"
        );
    }
}

// ===== Day references around DST transitions =====

#[test]
fn day_references_use_calendar_days_across_spring_forward() {
    // 23:30 the evening before a spring-forward: a fixed 24-hour step would
    // skip a day, because the following local day is only 23 hours long.
    let provider = JiffProvider::at(at_zone("America/New_York", 2024, 3, 9, 23, 30));

    let cases = [
        ("today", "2024-03-09"),
        ("tomorrow", "2024-03-10"),
        ("yesterday", "2024-03-08"),
        ("the day after tomorrow", "2024-03-11"),
        ("the day before yesterday", "2024-03-07"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(
            resolved.date().to_string(),
            expected,
            "wrong date for {input:?}"
        );
        assert_eq!(resolved.hour(), 0, "{input:?} should be local midnight");
        assert_eq!(resolved.time_zone().iana_name(), Some("America/New_York"));
    }
}

#[test]
fn day_references_use_calendar_days_across_fall_back() {
    // The local day 2024-11-03 in New York is 25 hours long.
    let provider = JiffProvider::at(at_zone("America/New_York", 2024, 11, 3, 23, 30));

    let cases = [
        ("today", "2024-11-03"),
        ("tomorrow", "2024-11-04"),
        ("yesterday", "2024-11-02"),
        ("the day after tomorrow", "2024-11-05"),
        ("the day before yesterday", "2024-11-01"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(
            resolved.date().to_string(),
            expected,
            "wrong date for {input:?}"
        );
        assert_eq!(resolved.hour(), 0, "{input:?} should be local midnight");
    }
}

#[test]
fn german_day_references_use_calendar_days_across_the_eu_transition() {
    // Europe/Berlin springs forward on 2024-03-31 at 02:00 local.
    let provider = JiffProvider::at(at_zone("Europe/Berlin", 2024, 3, 30, 23, 30));

    let cases = [
        ("heute", "2024-03-30"),
        ("morgen", "2024-03-31"),
        ("gestern", "2024-03-29"),
        ("übermorgen", "2024-04-01"),
        ("Übermorgen", "2024-04-01"),
        ("vorgestern", "2024-03-28"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::German);
        assert_eq!(
            resolved.date().to_string(),
            expected,
            "wrong date for {input:?}"
        );
        assert_eq!(resolved.hour(), 0, "{input:?} should be local midnight");
    }
}

#[test]
fn a_nonexistent_local_midnight_shifts_forward_by_the_gap() {
    // Cuba springs forward at midnight: 2024-03-10 00:00 does not exist and
    // 01:00 is the first instant of the day.
    let provider = JiffProvider::at(at_zone("America/Havana", 2024, 3, 10, 12, 0));

    let today = resolve(&provider, "today", Language::English);
    assert_eq!(today.date().to_string(), "2024-03-10");
    assert_eq!(
        today.hour(),
        1,
        "a nonexistent midnight should shift forward by the gap"
    );

    // Reaching the same day from the day before must agree.
    let eve = JiffProvider::at(at_zone("America/Havana", 2024, 3, 9, 22, 0));
    assert_eq!(resolve(&eve, "tomorrow", Language::English), today);
}

#[test]
fn an_ambiguous_local_midnight_resolves_to_the_earlier_instant() {
    // Cuba falls back at 01:00 on 2024-11-03, so local midnight occurs twice.
    let provider = JiffProvider::at(at_zone("America/Havana", 2024, 11, 3, 12, 0));

    let today = resolve(&provider, "today", Language::English);
    assert_eq!(today.date().to_string(), "2024-11-03");
    assert_eq!(today.hour(), 0);
    assert_eq!(
        today.offset(),
        jiff::tz::offset(-4),
        "an ambiguous midnight should pick the earlier (pre-transition) instant"
    );
}

#[test]
fn a_day_skipped_at_the_date_line_does_not_error() {
    // Pacific/Apia jumped straight from 2011-12-29 to 2011-12-31; the whole
    // local day 2011-12-30 is missing.
    let provider = JiffProvider::at(at_zone("Pacific/Apia", 2011, 12, 29, 12, 0));

    let tomorrow = provider
        .parse_expression(TimeExpression::Day(DayReference::Tomorrow))
        .expect("a skipped calendar day must not be an error");

    assert_eq!(
        tomorrow.date().to_string(),
        "2011-12-31",
        "the whole skipped day should shift forward by the gap"
    );

    // A time on the skipped day shifts forward by the same gap.
    let afternoon = resolve(&provider, "tomorrow at 15:00", Language::English);
    assert_eq!(afternoon.date().to_string(), "2011-12-31");
    assert_eq!(afternoon.hour(), 15);
}

// ===== Weekdays =====

#[test]
fn weekday_references_resolve_relative_to_the_pinned_day() {
    // 2024-03-15 is a Friday.
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    let cases = [
        ("monday", "2024-03-18"),
        ("next monday", "2024-03-18"),
        ("last monday", "2024-03-11"),
        ("friday", "2024-03-15"),
        ("next friday", "2024-03-22"),
        ("last friday", "2024-03-08"),
        ("sunday", "2024-03-17"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(
            resolved.date().to_string(),
            expected,
            "wrong date for {input:?}"
        );
        assert_eq!(resolved.hour(), 0);
    }
}

#[test]
fn weekday_references_stay_on_calendar_days_across_a_transition() {
    // Friday 2024-03-08 in New York; the following Sunday is the short day.
    let provider = JiffProvider::at(at_zone("America/New_York", 2024, 3, 8, 20, 0));

    let cases = [
        ("sunday", "2024-03-10"),
        ("monday", "2024-03-11"),
        ("next friday", "2024-03-15"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(
            resolved.date().to_string(),
            expected,
            "wrong date for {input:?}"
        );
        assert_eq!(resolved.hour(), 0);
    }
}

// ===== Times and day-at-time =====

/// A bare time is its next occurrence: today if not yet passed, else tomorrow.
#[test]
fn times_resolve_to_their_next_occurrence() {
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    let cases = [
        ("3:30 pm", 15, 30),
        ("10:15 am", 10, 15),
        ("14:30", 14, 30),
        ("9:00 PM", 21, 0),
        ("12:00 PM", 12, 0),
        ("12:00 AM", 0, 0),
    ];

    for (input, hour, minute) in cases {
        let resolved = resolve(&provider, input, Language::English);
        let day = if (hour, minute) >= (10, 30) {
            "2024-03-15"
        } else {
            "2024-03-16"
        };
        assert_eq!(resolved.date().to_string(), day, "{input:?}");
        assert_eq!(resolved.hour(), hour, "wrong hour for {input:?}");
        assert_eq!(resolved.minute(), minute, "wrong minute for {input:?}");
    }
}

#[test]
fn day_at_time_combines_the_calendar_day_with_the_time() {
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));

    let resolved = resolve(&provider, "tomorrow at 3:30 pm", Language::English);
    assert_eq!(resolved.date().to_string(), "2024-03-16");
    assert_eq!(resolved.hour(), 15);
    assert_eq!(resolved.minute(), 30);

    let resolved = resolve(&provider, "next monday at 9:00 am", Language::English);
    assert_eq!(resolved.date().to_string(), "2024-03-18");
    assert_eq!(resolved.hour(), 9);
    assert_eq!(resolved.minute(), 0);
}

#[test]
fn day_at_time_across_spring_forward_keeps_the_calendar_day() {
    let provider = JiffProvider::at(at_zone("America/New_York", 2024, 3, 9, 23, 30));

    let resolved = resolve(&provider, "tomorrow at 3:30 pm", Language::English);
    assert_eq!(resolved.date().to_string(), "2024-03-10");
    assert_eq!(resolved.hour(), 15);
    assert_eq!(resolved.minute(), 30);
    assert_eq!(resolved.offset(), jiff::tz::offset(-4), "should be on DST");
}

// ===== later today =====

#[test]
fn later_today_advances_two_hours_when_that_stays_on_the_same_day() {
    let base = utc(2024, 3, 15, 10, 30);
    let provider = JiffProvider::at(base.clone());

    let resolved = resolve(&provider, "later today", Language::English);
    assert_eq!(resolved, base.checked_add(Span::new().hours(2)).unwrap());
}

#[test]
fn later_today_never_leaves_today_and_never_goes_backwards() {
    let base = utc(2024, 3, 15, 23, 30);
    let provider = JiffProvider::at(base.clone());

    let resolved = resolve(&provider, "later today", Language::English);
    assert!(resolved >= base, "later today must not move into the past");
    assert_eq!(
        resolved.date().to_string(),
        "2024-03-15",
        "later today must not cross midnight"
    );
}

// ===== Calendar dates =====

#[test]
fn calendar_dates_resolve_to_local_midnight() {
    let provider = JiffProvider::new();

    let cases = [
        ("15/03/2024", "2024-03-15"),
        ("31-12-2025", "2025-12-31"),
        ("01/01/2023", "2023-01-01"),
    ];

    for (input, expected) in cases {
        let resolved = resolve(&provider, input, Language::English);
        assert_eq!(resolved.date().to_string(), expected);
        assert_eq!(resolved.hour(), 0);
        assert_eq!(resolved.minute(), 0);
    }
}

// ===== Programmatic rejection =====

#[test]
fn invalid_programmatic_inputs_are_rejected() {
    let provider = JiffProvider::new();

    let invalid_time = TimeExpression::Time(Time {
        hour: 0,
        minute: 30,
        second: 0,
        meridiem: Some(Meridiem::PM),
    });
    assert!(matches!(
        provider.parse_expression(invalid_time),
        Err(TempsError::InvalidTime { hour: 0, .. })
    ));

    let invalid_timezone = TimeExpression::Absolute(AbsoluteTime {
        year: 2024,
        month: 1,
        day: 15,
        hour: Some(12),
        minute: Some(0),
        second: Some(0),
        nanosecond: None,
        timezone: Some(Timezone::Offset {
            total_minutes: -750,
        }),
    });
    assert!(matches!(
        provider.parse_expression(invalid_timezone),
        Err(TempsError::InvalidTimezoneOffset {
            total_minutes: -750
        })
    ));

    let negative_relative = TimeExpression::Relative(RelativeTime {
        amount: -1,
        unit: TimeUnit::Hour,
        direction: Direction::Future,
    });
    assert!(matches!(
        provider.parse_expression(negative_relative),
        Err(TempsError::InvalidAmount { amount: -1 })
    ));
}

#[test]
fn the_convenience_function_uses_the_system_clock() {
    let before = ZonedDateTime::now();
    let resolved = parse_to_zoned("now", Language::English).unwrap();
    let after = ZonedDateTime::now();

    assert!(resolved >= before && resolved <= after);

    // And it still resolves the whole grammar.
    for (input, language) in [
        ("tomorrow", Language::English),
        ("in 5 minutes", Language::English),
        ("morgen um 15:30", Language::German),
    ] {
        assert!(
            parse_to_zoned(input, language).is_ok(),
            "{input:?} should resolve"
        );
    }
}

#[test]
fn civil_datetime_input_is_accepted_by_the_pinned_provider() {
    // Guards the `DateTime` -> `ZonedDateTime` construction used to pin the provider.
    let fixed = DateTime::constant(2024, 3, 15, 10, 30, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
    let provider = JiffProvider::at(fixed.clone());
    assert_eq!(provider.now(), fixed);
}

// ===== Regressions fixed upstream =====
//
// jiff 0.2.37 truncated a negative Unix timestamp toward zero when it looked up
// a zone's offset, and range-checked only the whole second when it converted a
// civil datetime to an instant. jiff 1.1 (with jiff-core 1.1) fixes both;
// these tests keep it so. jiff 1.0.x still allows the buggy jiff-core 1.0.0,
// which is why the floor is 1.1.0.

#[test]
fn pre_1970_sub_second_instant_gets_the_offset_in_force() {
    // New York fell back at 1961-10-29T06:00:00Z (02:00 EDT became 01:00 EST),
    // so half a second earlier it was still EDT.
    let new_york = TimeZone::get("America/New_York").unwrap();
    let instant: jiff::Timestamp = "1961-10-29T05:59:59.5Z".parse().unwrap();
    assert_eq!(new_york.to_offset(instant), jiff::tz::offset(-4));

    // Havana sprang forward at 1965-06-01T05:00:00Z (00:00 CST became 01:00
    // CDT). Half a second earlier the local time was 23:59:59.5 on May 31, so
    // "today" is that day's midnight, which is never after now.
    let havana = TimeZone::get("America/Havana").unwrap();
    let now = "1965-06-01T04:59:59.5Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .to_zoned_datetime(havana);
    let provider = JiffProvider::at(now.clone());

    let today = resolve(&provider, "today", Language::English);
    assert_eq!(today.date().to_string(), "1965-05-31");
    assert!(today <= now, "today ({today}) is after now ({now})");
}

#[test]
fn later_today_before_a_pre_1970_midnight_transition_stays_today() {
    // Tokyo sprang forward at local midnight on 1950-05-07 (00:00 became 01:00).
    // "later today" clamps to one nanosecond before that midnight, which is
    // still 23:59:59.999999999+09:00 on May 6.
    let provider = JiffProvider::at(at_zone("Asia/Tokyo", 1950, 5, 6, 23, 0));

    let later = resolve(&provider, "later today", Language::English);
    assert_eq!(later.date().to_string(), "1950-05-06");
    assert_eq!(later.offset(), jiff::tz::offset(9));
}

#[test]
fn civil_datetime_just_before_timestamp_min_is_rejected() {
    // One nanosecond before `Timestamp::MIN` (`-009999-01-02T01:59:59Z`). jiff
    // checks only the whole second, which is in range, so a debug build panics
    // in an assertion and a release build accepts the datetime. temps guards
    // against this in its calendar arithmetic; see
    // calendar_arithmetic_into_the_second_before_the_first_instant_fails_cleanly.
    let just_before = date(-9999, 1, 2).at(1, 59, 58, 999_999_999);
    assert!(just_before.to_zoned_datetime(TimeZone::UTC).is_err());

    // Calendar arithmetic goes through the same conversion.
    let a_day_later = date(-9999, 1, 3)
        .at(1, 59, 58, 999_999_999)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
    assert!(a_day_later.checked_sub(Span::new().days(1)).is_err());
}

// ===== German: the 12-hour clock, parts of the day, fractions =====

/// Resolve German `input` in Europe/Berlin at the given local time and give
/// the local result as `YYYY-MM-DDTHH:MM`.
fn berlin(now: (i16, i8, i8, i8, i8), input: &str) -> String {
    let (y, m, d, hour, minute) = now;
    let provider = JiffProvider::at(at_zone("Europe/Berlin", y, m, d, hour, minute));
    resolve(&provider, input, Language::German)
        .strftime("%Y-%m-%dT%H:%M")
        .to_string()
}

/// A bare `halb acht` is whichever of 07:30 and 19:30 comes next.
#[test]
fn a_bare_twelve_hour_time_resolves_to_whichever_reading_comes_next() {
    let sunday = |hour| (2026, 12, 6, hour, 0);
    for (now, input, expected) in [
        (sunday(10), "halb acht", "2026-12-06T19:30"),
        (sunday(6), "halb acht", "2026-12-06T07:30"),
        (sunday(20), "halb acht", "2026-12-07T07:30"),
        (sunday(23), "halb eins", "2026-12-07T00:30"),
        (sunday(10), "halb eins", "2026-12-06T12:30"),
        (sunday(10), "Viertel nach zwölf", "2026-12-06T12:15"),
        (sunday(13), "Viertel nach zwölf", "2026-12-07T00:15"),
        (sunday(10), "um Viertel vor elf", "2026-12-06T10:45"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn german_parts_of_the_day_resolve_on_the_right_day() {
    // Sunday 2026-12-06, 10:00.
    let now = (2026, 12, 6, 10, 0);
    for (input, expected) in [
        ("morgen um halb vier", "2026-12-07T15:30"),
        ("heute Abend um 20 Uhr", "2026-12-06T20:00"),
        ("heute Abend um halb acht", "2026-12-06T19:30"),
        ("Freitagabend um 8 Uhr", "2026-12-11T20:00"),
        ("Freitagnacht um 2 Uhr", "2026-12-12T02:00"),
        ("heute Nacht um 1 Uhr", "2026-12-07T01:00"),
        ("heute Nacht", "2026-12-06T22:00"),
        ("um 2 Uhr nachts", "2026-12-07T02:00"),
        ("um 8 Uhr abends", "2026-12-06T20:00"),
        ("heute um Mitternacht", "2026-12-07T00:00"),
        ("gestern um Mitternacht", "2026-12-06T00:00"),
        ("morgen um Mitternacht", "2026-12-08T00:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?}");
    }
    let friday = (2026, 12, 11, 10, 0);
    assert_eq!(berlin(friday, "Freitagnacht um 2 Uhr"), "2026-12-12T02:00");
    let saturday = (2026, 12, 12, 10, 0);
    assert_eq!(
        berlin(saturday, "Freitagnacht um 2 Uhr"),
        "2026-12-19T02:00"
    );
}

/// A fraction of a day keeps its whole days on the calendar: across the
/// spring-forward night `in 2,5 Tagen` is 12 wall-clock hours after `in 2
/// Tagen`, not 13.
#[test]
fn german_fractional_days_keep_calendar_days_across_a_transition() {
    // Europe/Berlin springs forward on 2024-03-31 at 02:00, falls back on
    // 2024-10-27 at 03:00.
    let spring = (2024, 3, 30, 12, 0);
    let autumn = (2024, 10, 26, 12, 0);
    for (now, input, expected) in [
        (spring, "in 2 Tagen", "2024-04-01T12:00"),
        (spring, "in 2,5 Tagen", "2024-04-02T00:00"),
        (spring, "in anderthalb Tagen", "2024-04-01T00:00"),
        (spring, "in 1,5 Wochen", "2024-04-10T00:00"),
        (spring, "in einer halben Woche", "2024-04-03T00:00"),
        (autumn, "in 2,5 Tagen", "2024-10-29T00:00"),
        // 60 elapsed hours back would be 2024-03-29T23:00.
        ((2024, 4, 1, 12, 0), "vor 2,5 Tagen", "2024-03-30T00:00"),
        // `und` combines amounts the same way.
        (spring, "in 2 Tagen und 12 Stunden", "2024-04-02T00:00"),
        // Hours stay elapsed time: 36 hours from noon, across the lost hour.
        (spring, "in 36 Stunden", "2024-04-01T01:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn a_relative_sum_overflows_like_a_single_amount() {
    let provider = JiffProvider::at(utc(2024, 1, 1, 0, 0));
    let error = provider
        .parse_expression(parse("in 1000000000000000000,5 Tagen", Language::German).unwrap())
        .unwrap_err();
    assert!(
        matches!(error, TempsError::ArithmeticOverflow { .. }),
        "{error:?}"
    );
}

#[test]
fn german_heute_and_spoken_times_resolve_to_the_next_reading() {
    let sunday = |hour| (2026, 12, 6, hour, 0);
    for (now, input, expected) in [
        // `heute um halb acht` at 10:00 is this evening, not this morning.
        (sunday(10), "heute um halb acht", "2026-12-06T19:30"),
        (sunday(6), "heute um halb acht", "2026-12-06T07:30"),
        // Both readings passed: still today, never tomorrow morning.
        (sunday(21), "heute um halb acht", "2026-12-06T19:30"),
        (sunday(21), "heute um zwölf Uhr", "2026-12-06T12:00"),
        (sunday(10), "acht Uhr", "2026-12-06T20:00"),
        (sunday(10), "zehn nach acht", "2026-12-06T20:10"),
        (sunday(10), "fünf vor halb elf", "2026-12-06T10:25"),
        (sunday(10), "morgen um zwei Uhr", "2026-12-07T14:00"),
        (sunday(10), "morgen 15 Uhr", "2026-12-07T15:00"),
        (sunday(10), "morgen mittags", "2026-12-07T12:00"),
        (sunday(10), "um 7 Uhr früh", "2026-12-07T07:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

/// A German date with a time has no zone, so it resolves in the pinned zone.
#[test]
fn a_german_date_with_a_time_resolves_in_the_pinned_zone() {
    let now = (2026, 12, 6, 10, 0);
    for (input, expected) in [
        ("am 15.03.2024 um 14:30", "2024-03-15T14:30"),
        ("15. März 2024 um 9 Uhr", "2024-03-15T09:00"),
        ("am 15. Juli 2024", "2024-07-15T00:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?}");
    }
    let provider = JiffProvider::at(at_zone("Europe/Berlin", 2026, 12, 6, 10, 0));
    let resolved = resolve(&provider, "am 15. Juli 2024 um 12 Uhr", Language::German);
    assert_eq!(resolved.offset().seconds(), 2 * 3600, "CEST in July");
}

/// In the repeated hour of a fall-back night, a time whose second pass is
/// still ahead resolves to that second pass, not to tomorrow or the evening.
#[test]
fn a_time_still_ahead_in_a_repeated_hour_is_not_skipped() {
    // The second 02:15 of 2026-10-25 in Berlin (CET, after the clocks went back).
    let now: jiff::ZonedDateTime = "2026-10-25T02:15+01:00[Europe/Berlin]".parse().unwrap();
    let provider = JiffProvider::at(now);
    for input in ["um 2:30", "halb drei", "heute um halb drei"] {
        assert_eq!(
            resolve(&provider, input, Language::German)
                .strftime("%Y-%m-%dT%H:%M%:z")
                .to_string(),
            "2026-10-25T02:30+01:00",
            "{input:?}"
        );
    }
}

/// `heute Nacht um 1 Uhr` is the coming 01:00, also when said after midnight.
#[test]
fn heute_nacht_after_midnight_is_the_coming_night_time() {
    let sunday = |hour, minute| (2026, 12, 6, hour, minute);
    for (now, input, expected) in [
        (sunday(0, 30), "heute Nacht um 1 Uhr", "2026-12-06T01:00"),
        (sunday(0, 30), "heute Nacht um 3 Uhr", "2026-12-06T03:00"),
        (sunday(22, 0), "heute Nacht um 1 Uhr", "2026-12-07T01:00"),
        (sunday(10, 0), "heute Nacht um 23 Uhr", "2026-12-06T23:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

// ===== German round 6: dates, weekdays, `morgen` before dawn, DST gaps =====

/// A wall time the spring-forward gap skips has passed once now's wall time
/// is past it, even though its shifted instant is still ahead.
#[test]
fn a_time_in_a_skipped_hour_counts_as_passed_by_its_wall_time() {
    // Europe/Berlin springs forward on 2026-03-29 from 02:00 CET to 03:00 CEST.
    let resolve_at = |now: &str, input: &str| {
        let now: jiff::ZonedDateTime = now.parse().unwrap();
        resolve(&JiffProvider::at(now), input, Language::German)
            .strftime("%Y-%m-%dT%H:%M%:z")
            .to_string()
    };
    let after = "2026-03-29T03:10+02:00[Europe/Berlin]";
    for (input, expected) in [
        ("halb drei", "2026-03-29T14:30+02:00"),
        ("um 2:30", "2026-03-30T02:30+02:00"),
        ("heute um halb drei", "2026-03-29T14:30+02:00"),
    ] {
        assert_eq!(resolve_at(after, input), expected, "{input:?} at 03:10");
    }
    // Before the gap the skipped 02:30 is still ahead: the shifted 03:30.
    let before = "2026-03-29T01:50+01:00[Europe/Berlin]";
    assert_eq!(resolve_at(before, "um 2:30"), "2026-03-29T03:30+02:00");
}

/// `morgen` with a time from 04:00, said before 04:00, is the coming morning.
#[test]
fn morgen_before_dawn_is_the_morning_after_the_night() {
    let sunday = |hour, minute| (2026, 12, 6, hour, minute);
    for (now, input, expected) in [
        (sunday(1, 30), "morgen früh", "2026-12-06T08:00"),
        (sunday(1, 30), "morgen um 7 Uhr", "2026-12-06T07:00"),
        (sunday(1, 30), "morgen um halb acht", "2026-12-06T07:30"),
        (sunday(1, 30), "morgen Abend", "2026-12-06T18:00"),
        (sunday(3, 59), "morgen früh", "2026-12-06T08:00"),
        // Bare `morgen` and a time before 04:00 stay the calendar tomorrow.
        (sunday(1, 30), "morgen", "2026-12-07T00:00"),
        (sunday(1, 30), "morgen um 2 Uhr", "2026-12-07T02:00"),
        (sunday(4, 0), "morgen früh", "2026-12-07T08:00"),
        (sunday(10, 0), "morgen um 8", "2026-12-07T08:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn german_weekday_modifiers_and_days_from_today() {
    // Sunday 2026-12-06, 10:00.
    let sunday = (2026, 12, 6, 10, 0);
    let monday = (2026, 12, 7, 10, 0);
    for (now, input, expected) in [
        (sunday, "übernächsten Montag", "2026-12-14T00:00"),
        (monday, "übernächsten Montag", "2026-12-21T00:00"),
        (monday, "am uebernaechsten Montag", "2026-12-21T00:00"),
        (sunday, "vorigen Freitag", "2026-12-04T00:00"),
        (sunday, "Freitag nächste Woche", "2026-12-11T00:00"),
        (monday, "nächste Woche Freitag", "2026-12-18T00:00"),
        (
            monday,
            "am Freitag nächster Woche um 8 Uhr",
            "2026-12-18T08:00",
        ),
        (sunday, "heute in einer Woche", "2026-12-13T00:00"),
        (sunday, "morgen in einer Woche", "2026-12-14T00:00"),
        (sunday, "heute in 14 Tagen", "2026-12-20T00:00"),
        (sunday, "heute in einer Woche um 15 Uhr", "2026-12-13T15:00"),
        (sunday, "vorgestern in zwei Wochen", "2026-12-18T00:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
    // Past jiff's range: an overflow of the amount, as for `in <n> Tagen`.
    let provider = JiffProvider::at(utc(2024, 1, 1, 0, 0));
    for input in [
        "heute in 2000000000 Tagen",
        "morgen in 999999999 Tagen um 8 Uhr",
    ] {
        let expression = parse(input, Language::German).unwrap();
        assert!(
            matches!(
                provider.parse_expression(expression),
                Err(TempsError::ArithmeticOverflow { .. })
            ),
            "{input:?}"
        );
    }
}

#[test]
fn a_german_date_without_a_year_is_its_next_occurrence() {
    // Sunday 2026-12-06, 10:00.
    let now = (2026, 12, 6, 10, 0);
    for (input, expected) in [
        ("am 1. März", "2027-03-01T00:00"),
        ("am 24.12.", "2026-12-24T00:00"),
        ("am ersten Januar um halb acht", "2027-01-01T07:30"),
        // Today counts, unless its time has passed.
        ("am 6. Dezember", "2026-12-06T00:00"),
        ("6.12. um 11 Uhr", "2026-12-06T11:00"),
        ("6.12. um 9 Uhr", "2027-12-06T09:00"),
        ("am 29. Februar", "2028-02-29T00:00"),
        ("Freitag, 20 Uhr", "2026-12-11T20:00"),
        ("1. Jan. 2027 14:30", "2027-01-01T14:30"),
        ("05.03.27", "2027-03-05T00:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?}");
    }
    // 2100 is no leap year: eight years from 2096 to 2104.
    assert_eq!(
        berlin((2097, 3, 1, 10, 0), "am 29. Februar"),
        "2104-02-29T00:00"
    );
}

// ===== German round 7: folds, counted nights, week modifiers =====

/// Resolve German `input` at the RFC 9557 instant `now`, as
/// `YYYY-MM-DDTHH:MM±HH:MM`.
fn resolve_de_at(now: &str, input: &str) -> String {
    let now: jiff::ZonedDateTime = now.parse().unwrap();
    resolve(&JiffProvider::at(now), input, Language::German)
        .strftime("%Y-%m-%dT%H:%M%:z")
        .to_string()
}

/// A date that is today, with a time whose first pass through a repeated
/// hour is over but whose second is ahead, is that second pass, not next
/// year's; likewise the evening reading of `heute um …`.
#[test]
fn german_dates_and_heute_take_the_second_pass_of_a_fold() {
    for (now, input, expected) in [
        // Berlin falls back on 2026-10-25 from 03:00 CEST to 02:00 CET.
        (
            "2026-10-25T02:45+02:00[Europe/Berlin]",
            "am 25. Oktober um 2:30",
            "2026-10-25T02:30+01:00",
        ),
        (
            "2026-10-25T02:45+02:00[Europe/Berlin]",
            "25.10. 02:30",
            "2026-10-25T02:30+01:00",
        ),
        // Santiago falls back at midnight of 2026-04-04/05 to 23:00.
        (
            "2026-04-04T23:45-03:00[America/Santiago]",
            "am 4. April um 23:30",
            "2026-04-04T23:30-04:00",
        ),
        (
            "2026-04-04T23:45-03:00[America/Santiago]",
            "heute um halb zwölf",
            "2026-04-04T23:30-04:00",
        ),
        // Lord Howe falls back half an hour at 02:00 on 2026-04-05.
        (
            "2026-04-05T01:50+11:00[Australia/Lord_Howe]",
            "am 5. April um 1:45",
            "2026-04-05T01:45+10:30",
        ),
    ] {
        assert_eq!(resolve_de_at(now, input), expected, "{input:?} at {now}");
    }
}

/// `morgen` said before 04:00 counts from the day after the current night,
/// for its night and its midnight too, and a week on from it.
#[test]
fn german_morgen_before_dawn_keeps_its_night_together() {
    let sunday = |hour, minute| (2026, 12, 6, hour, minute);
    for (now, input, expected) in [
        (sunday(1, 30), "morgen Nacht um 11 Uhr", "2026-12-06T23:00"),
        (sunday(1, 30), "morgen Nacht um 1 Uhr", "2026-12-07T01:00"),
        (sunday(1, 30), "morgen Nacht um 12", "2026-12-07T00:00"),
        (sunday(1, 30), "morgen um Mitternacht", "2026-12-07T00:00"),
        (
            sunday(1, 30),
            "morgen in einer Woche um 8 Uhr",
            "2026-12-13T08:00",
        ),
        (sunday(1, 30), "morgen in einer Woche", "2026-12-14T00:00"),
        (sunday(10, 0), "morgen Nacht um 1 Uhr", "2026-12-08T01:00"),
        (sunday(10, 0), "morgen um Mitternacht", "2026-12-08T00:00"),
        (
            sunday(10, 0),
            "morgen in einer Woche um 8 Uhr",
            "2026-12-14T08:00",
        ),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn german_week_modifiers_and_days_before_today() {
    // Sunday 2026-12-06 and Wednesday 2026-12-09, 10:00.
    let sunday = (2026, 12, 6, 10, 0);
    let wednesday = (2026, 12, 9, 10, 0);
    for (now, input, expected) in [
        (sunday, "Freitag letzte Woche", "2026-11-27T00:00"),
        (wednesday, "letzte Woche Freitag", "2026-12-04T00:00"),
        (wednesday, "Freitag voriger Woche", "2026-12-04T00:00"),
        (wednesday, "übernächste Woche Freitag", "2026-12-25T00:00"),
        (wednesday, "Freitag übernächster Woche", "2026-12-25T00:00"),
        (sunday, "heute vor einer Woche", "2026-11-29T00:00"),
        (sunday, "gestern vor einer Woche", "2026-11-28T00:00"),
        (sunday, "heute vor 14 Tagen um 9 Uhr", "2026-11-22T09:00"),
        (
            sunday,
            "Freitag, den 11.12.2026 um 14 Uhr",
            "2026-12-11T14:00",
        ),
        (sunday, "in einem Vierteljahr", "2027-03-06T10:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

/// Near the end of jiff's range a date's next occurrence is out of range,
/// not an invalid date.
#[test]
fn a_german_date_past_jiffs_last_year_is_out_of_range() {
    let provider = JiffProvider::at(at_zone("Europe/Berlin", 9999, 12, 30, 21, 0));
    for input in ["am 1. Januar", "29.02."] {
        let expression = parse(input, Language::German).unwrap();
        let error = provider.parse_expression(expression).unwrap_err();
        assert!(
            matches!(error, TempsError::OutOfRange { .. }),
            "{input:?}: {error:?}"
        );
    }
}

// ===== German round 8: today's folds, übermorgen's night, week forms, sums =====

/// A day-at-time on today whose first pass through a repeated hour is over
/// takes the second pass while that is ahead, as a bare time and the 12-hour
/// form do: two phrasings of one wall time no longer resolve an hour apart.
#[test]
fn german_heute_with_a_time_takes_the_second_pass_of_a_fold() {
    let berlin_fold = "2026-10-25T02:45+02:00[Europe/Berlin]";
    let santiago_fold = "2026-04-04T23:45-03:00[America/Santiago]";
    for (now, input, expected) in [
        (berlin_fold, "heute um 2:30", "2026-10-25T02:30+01:00"),
        (berlin_fold, "heute um 2:30 Uhr", "2026-10-25T02:30+01:00"),
        (berlin_fold, "heute um halb drei", "2026-10-25T02:30+01:00"),
        (berlin_fold, "um 2:30", "2026-10-25T02:30+01:00"),
        // Not yet passed: the first pass.
        (berlin_fold, "heute um 2:50", "2026-10-25T02:50+02:00"),
        (santiago_fold, "heute um 23:30", "2026-04-04T23:30-04:00"),
        (
            santiago_fold,
            "heute Abend um halb zwölf",
            "2026-04-04T23:30-04:00",
        ),
        (
            santiago_fold,
            "heute um 11 Uhr abends",
            "2026-04-04T23:00-04:00",
        ),
    ] {
        assert_eq!(resolve_de_at(now, input), expected, "{input:?} at {now}");
    }
}

/// `übermorgen` said before 04:00 counts from the same night as `morgen`.
#[test]
fn german_uebermorgen_before_dawn_counts_from_the_night() {
    let sunday = |hour, minute| (2026, 12, 6, hour, minute);
    for (now, input, expected) in [
        (sunday(1, 30), "morgen früh", "2026-12-06T08:00"),
        (sunday(1, 30), "übermorgen früh", "2026-12-07T08:00"),
        (sunday(1, 30), "übermorgen um 8 Uhr", "2026-12-07T08:00"),
        (
            sunday(1, 30),
            "übermorgen Nacht um 1 Uhr",
            "2026-12-08T01:00",
        ),
        (
            sunday(1, 30),
            "übermorgen um Mitternacht",
            "2026-12-08T00:00",
        ),
        (
            sunday(1, 30),
            "morgen in 2 Tagen um 8 Uhr",
            "2026-12-08T08:00",
        ),
        // Bare, or before 04:00, it stays on the calendar.
        (sunday(1, 30), "übermorgen", "2026-12-08T00:00"),
        (sunday(1, 30), "übermorgen um 2 Uhr", "2026-12-08T02:00"),
        (sunday(10, 0), "übermorgen früh", "2026-12-08T08:00"),
        (
            sunday(10, 0),
            "übermorgen um Mitternacht",
            "2026-12-09T00:00",
        ),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn german_round_eight_week_forms() {
    // Sunday 2026-12-06 and Wednesday 2026-12-09, 10:00.
    let sunday = (2026, 12, 6, 10, 0);
    let wednesday = (2026, 12, 9, 10, 0);
    for (now, input, expected) in [
        (wednesday, "diese Woche Freitag", "2026-12-11T00:00"),
        (wednesday, "Freitag dieser Woche", "2026-12-11T00:00"),
        // This week's Monday, already past.
        (wednesday, "Montag dieser Woche", "2026-12-07T00:00"),
        (wednesday, "Freitag vergangener Woche", "2026-12-04T00:00"),
        (wednesday, "Freitag kommender Woche", "2026-12-18T00:00"),
        (wednesday, "nächste Woche am Freitag", "2026-12-18T00:00"),
        (wednesday, "vorletzten Freitag", "2026-11-27T00:00"),
        (wednesday, "Freitag in einer Woche", "2026-12-18T00:00"),
        (wednesday, "Freitag in 2 Wochen", "2026-12-25T00:00"),
        (wednesday, "Mittwoch in einer Woche", "2026-12-16T00:00"),
        (
            wednesday,
            "nächste Woche Freitagnacht um 2",
            "2026-12-19T02:00",
        ),
        (
            sunday,
            "nächste Woche Sonntagnacht um 2",
            "2026-12-14T02:00",
        ),
        (sunday, "letzte Woche Sonntagnacht um 2", "2026-11-30T02:00"),
        (wednesday, "nächste Freitagnacht", "2026-12-11T22:00"),
        (wednesday, "in der Freitagnacht", "2026-12-11T22:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

/// A year and months add up to months, so they clamp once like the
/// single-unit form; a day fraction folds into the smaller unit after it.
#[test]
fn german_sums_merge_like_their_single_unit_forms() {
    let leap_day = (2028, 2, 29, 10, 0);
    for (input, single) in [
        ("in einem Jahr und 6 Monaten", "in 18 Monaten"),
        ("in einem Jahr und einem Monat", "in 13 Monaten"),
        ("vor einem Jahr und 2 Monaten", "vor 14 Monaten"),
        ("in einer Woche und 3 Tagen", "in 10 Tagen"),
    ] {
        assert_eq!(
            berlin(leap_day, input),
            berlin(leap_day, single),
            "{input:?}"
        );
    }
    let sunday = (2026, 12, 6, 10, 0);
    for (input, expected) in [
        ("in anderthalb Tagen und 3 Stunden", "2026-12-08T01:00"),
        ("in 1,5 Wochen und 3 Stunden", "2026-12-17T01:00"),
        ("in 2,5 Tagen und 30 Minuten", "2026-12-08T22:30"),
        ("in einem Dreivierteljahr", "2027-09-06T10:00"),
    ] {
        assert_eq!(berlin(sunday, input), expected, "{input:?}");
    }
}

/// At the end of jiff's range, `morgen` read after the night fails like
/// `morgen` does, whatever the hour, instead of blaming an amount.
#[test]
fn german_after_night_past_the_range_fails_like_morgen() {
    let now: ZonedDateTime = "9999-12-31T10:00+14:00[Pacific/Kiritimati]"
        .parse()
        .unwrap();
    let provider = JiffProvider::at(now);
    for input in [
        "morgen um 9 Uhr",
        "morgen früh",
        "morgen um 3 Uhr",
        "morgen",
    ] {
        let expression = parse(input, Language::German).unwrap();
        let error = provider.parse_expression(expression).unwrap_err();
        assert!(
            matches!(error, TempsError::OutOfRange { .. }),
            "{input:?}: {error:?}"
        );
    }
}

/// A weekday night without a week is the one still running before 04:00 of
/// its next day, else the next one; a named week keeps week semantics.
#[test]
fn german_weekday_night_said_during_it_is_tonight() {
    // Saturday 2026-12-05.
    let saturday = |hour, minute| (2026, 12, 5, hour, minute);
    for (now, input, expected) in [
        (saturday(1, 30), "Freitagnacht um 2", "2026-12-05T02:00"),
        (
            saturday(1, 30),
            "diese Freitagnacht um 2",
            "2026-12-05T02:00",
        ),
        (
            saturday(1, 30),
            "in der Freitagnacht um 2",
            "2026-12-05T02:00",
        ),
        (saturday(3, 59), "Freitagnacht um 2", "2026-12-05T02:00"),
        (saturday(5, 0), "Freitagnacht um 2", "2026-12-12T02:00"),
        (
            (2026, 12, 4, 22, 0),
            "Freitagnacht um 2",
            "2026-12-05T02:00",
        ),
        ((2026, 12, 6, 1, 0), "Samstagnacht um 2", "2026-12-06T02:00"),
    ] {
        assert_eq!(berlin(now, input), expected, "{input:?} at {now:?}");
    }
}

#[test]
fn german_counted_and_before_last_weeks() {
    let sunday = (2026, 12, 6, 10, 0);
    for (input, expected) in [
        ("in einer Woche am Freitag", "2026-12-11T00:00"),
        ("in 2 Wochen am Freitag", "2026-12-18T00:00"),
        ("in 3 Wochen am Freitag", "2026-12-25T00:00"),
        ("vorletzte Woche Freitag", "2026-11-20T00:00"),
        ("Freitag vorletzter Woche", "2026-11-20T00:00"),
        ("in einem Vierteljahr und 2 Monaten", "2027-05-06T10:00"),
        ("am 15. März abends", "2027-03-15T18:00"),
    ] {
        assert_eq!(berlin(sunday, input), expected, "{input:?}");
    }
}

/// On the Azores the 2026-10-25 fall-back repeats 00:00-00:59; an explicit
/// day's midnight stays at its first pass.
#[test]
fn an_explicit_midnight_in_the_azores_fold_is_not_moved() {
    let now: ZonedDateTime = "2026-10-25T00:30+00:00[Atlantic/Azores]".parse().unwrap();
    let provider = JiffProvider::at(now);
    for (input, language) in [
        ("heute um 0 Uhr", Language::German),
        ("gestern um Mitternacht", Language::German),
        ("Sonntag um 0 Uhr", Language::German),
        ("yesterday at midnight", Language::English),
        ("today at 12 am", Language::English),
    ] {
        assert_eq!(
            resolve(&provider, input, language)
                .strftime("%Y-%m-%dT%H:%M%:z")
                .to_string(),
            "2026-10-25T00:00+00:00",
            "{input:?}"
        );
    }
}

/// At the end of jiff's range a 12-hour time takes the reading that resolves
/// (in Berlin only 20:00, in Kiritimati only 08:00),
/// and a bare time out of range is a date calculation error.
#[test]
fn german_twelve_hour_time_at_the_range_end() {
    let kiritimati = |time: &str| -> JiffProvider {
        JiffProvider::at(
            format!("9999-12-31T{time}+14:00[Pacific/Kiritimati]")
                .parse()
                .unwrap(),
        )
    };
    let show = |provider: &JiffProvider, input| {
        resolve(provider, input, Language::German)
            .strftime("%Y-%m-%dT%H:%M")
            .to_string()
    };
    assert_eq!(berlin((9999, 12, 30, 10, 0), "um 8"), "9999-12-30T20:00");
    assert_eq!(show(&kiritimati("03:30"), "um 8"), "9999-12-31T08:00");
    // jiff's last instant is 9999-12-31T12:00 here: a time already past
    // today has no tomorrow.
    let error = kiritimati("11:00")
        .parse_expression(parse("um 10 Uhr", Language::German).unwrap())
        .unwrap_err();
    assert!(matches!(error, TempsError::OutOfRange { .. }), "{error:?}");
    assert!(parse("in 1,5 Tagen und 12 Stunden", Language::German).is_err());
}

/// One variant per condition, the same as the chrono backend's
/// (`each_condition_has_one_variant` there).
#[test]
fn each_condition_has_one_variant() {
    let near_the_end = JiffProvider::at(utc(9999, 12, 30, 12, 0));
    let time = |hour| Time {
        hour,
        minute: 0,
        second: 0,
        meridiem: None,
    };
    let cases = [
        (
            parse("in 9223372036854775807 years", Language::English).unwrap(),
            "ArithmeticOverflow",
        ),
        (parse("tomorrow", Language::English).unwrap(), "OutOfRange"),
        (parse("22:00:01", Language::English).unwrap(), "OutOfRange"),
        (
            TimeExpression::Date(StandardDate {
                day: 31,
                month: 2,
                year: 2024,
            }),
            "InvalidDate",
        ),
        (TimeExpression::Time(time(25)), "InvalidTime"),
        (TimeExpression::TwelveHourTime(time(13)), "InvalidTime"),
        (TimeExpression::TwelveHourToday(time(0)), "InvalidTime"),
    ];
    for (expression, expected) in cases {
        let error = near_the_end.parse_expression(expression).unwrap_err();
        let actual = match error {
            TempsError::ArithmeticOverflow { .. } => "ArithmeticOverflow",
            TempsError::OutOfRange { .. } => "OutOfRange",
            TempsError::InvalidDate { .. } => "InvalidDate",
            TempsError::InvalidTime { .. } => "InvalidTime",
            other => panic!("{expression:?}: {other:?}"),
        };
        assert_eq!(actual, expected, "{expression:?}");
    }
    // A year jiff cannot hold is out of range, not invalid.
    assert!(matches!(
        JiffProvider::at(utc(2024, 1, 1, 0, 0)).parse_expression(TimeExpression::Date(
            StandardDate {
                day: 1,
                month: 1,
                year: 10000
            }
        )),
        Err(TempsError::OutOfRange { .. })
    ));
}

fn berlin_en(now: (i16, i8, i8, i8, i8), input: &str) -> String {
    let (y, m, d, hour, minute) = now;
    let provider = JiffProvider::at(at_zone("Europe/Berlin", y, m, d, hour, minute));
    resolve(&provider, input, Language::English)
        .strftime("%Y-%m-%dT%H:%M")
        .to_string()
}

/// The English clock readings, parts of the day, week forms and dates,
/// resolved from Sunday 2026-12-06.
#[test]
fn english_forms_resolve_to_the_expected_instant() {
    let morning = (2026, 12, 6, 10, 0);
    let late = (2026, 12, 6, 22, 30);
    for (now, input, expected) in [
        // A 12-hour time alone or after `today`: whichever reading comes next.
        (morning, "half past 3", "2026-12-06T15:30"),
        (late, "half past 3", "2026-12-07T03:30"),
        (morning, "today at 9", "2026-12-06T21:00"),
        (morning, "today at half past 11", "2026-12-06T11:30"),
        // After another day: the daytime reading.
        (morning, "tomorrow at 9", "2026-12-07T09:00"),
        (morning, "tomorrow at 5", "2026-12-07T17:00"),
        (morning, "tomorrow at half past 3", "2026-12-07T15:30"),
        (morning, "tomorrow 3pm", "2026-12-07T15:00"),
        (morning, "monday 9am", "2026-12-07T09:00"),
        // Midnight with a day ends it.
        (morning, "today at midnight", "2026-12-07T00:00"),
        (morning, "tomorrow at midnight", "2026-12-08T00:00"),
        (morning, "midnight tomorrow", "2026-12-08T00:00"),
        (morning, "noon tomorrow", "2026-12-07T12:00"),
        // Parts of the day.
        (morning, "tonight at 9", "2026-12-06T21:00"),
        (morning, "tonight at 2", "2026-12-07T02:00"),
        (morning, "this afternoon at 3", "2026-12-06T15:00"),
        (morning, "tomorrow evening at 8", "2026-12-07T20:00"),
        (morning, "friday night at 1", "2026-12-12T01:00"),
        // Weeks and weekdays.
        (morning, "friday next week", "2026-12-11T00:00"),
        (morning, "next week friday", "2026-12-11T00:00"),
        (morning, "friday last week", "2026-11-27T00:00"),
        (morning, "last weekend", "2026-11-28T00:00"),
        (morning, "fri", "2026-12-11T00:00"),
        // Amounts.
        (morning, "in 1.5 hours", "2026-12-06T11:30"),
        (morning, "half an hour ago", "2026-12-06T09:30"),
        (morning, "in 1.5 days", "2026-12-07T22:00"),
        (morning, "3 days from now", "2026-12-09T10:00"),
        (morning, "in 5min", "2026-12-06T10:05"),
        // Dates: a yearless one is the next occurrence.
        (morning, "march 15 2024", "2024-03-15T00:00"),
        (morning, "march 15 at 3pm", "2027-03-15T15:00"),
        (morning, "the 6th of december", "2026-12-06T00:00"),
        (morning, "15.03.2024", "2024-03-15T00:00"),
    ] {
        assert_eq!(berlin_en(now, input), expected, "{input:?} from {now:?}");
    }
}

/// Boundaries that a mutated comparison would get wrong: the 04:00 end of a
/// night, a time that is exactly now, and the evening reading of `heute um`
/// in a fold.
#[test]
fn german_boundaries_resolve_on_the_right_side() {
    for (now, input, expected) in [
        // Friday night ends at 04:00 on Saturday.
        (
            "2026-12-05T03:59+01:00[Europe/Berlin]",
            "Freitagnacht um 2",
            "2026-12-05T02:00+01:00",
        ),
        (
            "2026-12-05T04:00+01:00[Europe/Berlin]",
            "Freitagnacht um 2",
            "2026-12-12T02:00+01:00",
        ),
        (
            "2026-12-06T03:59+01:00[Europe/Berlin]",
            "morgen früh",
            "2026-12-06T08:00+01:00",
        ),
        (
            "2026-12-06T04:00+01:00[Europe/Berlin]",
            "morgen früh",
            "2026-12-07T08:00+01:00",
        ),
        // A time that is exactly now has not passed.
        (
            "2026-12-06T10:30+01:00[Europe/Berlin]",
            "heute um 10:30",
            "2026-12-06T10:30+01:00",
        ),
        (
            "2026-12-06T10:30+01:00[Europe/Berlin]",
            "heute um halb elf",
            "2026-12-06T10:30+01:00",
        ),
        // 02:30 is skipped on 2026-03-29. Its gap reading, 03:30, is now,
        // but the wall time it names is behind, so it has passed.
        (
            "2026-03-29T03:30+02:00[Europe/Berlin]",
            "um 2:30",
            "2026-03-30T02:30+02:00",
        ),
        // Santiago falls back at 2026-04-05 00:00 -03 to 23:00 -04; at 20:00
        // the evening reading of `heute um halb zwölf` is the first 23:30.
        (
            "2026-04-04T20:00-03:00[America/Santiago]",
            "heute um halb zwölf",
            "2026-04-04T23:30-03:00",
        ),
    ] {
        assert_eq!(resolve_de_at(now, input), expected, "{input:?} at {now}");
    }
}

#[test]
fn a_real_date_in_a_year_past_i16_is_out_of_range_not_invalid() {
    let provider = JiffProvider::at(utc(2024, 3, 15, 10, 30));
    let absolute = |year, month, day| {
        TimeExpression::Absolute(AbsoluteTime {
            year,
            month,
            day,
            hour: None,
            minute: None,
            second: None,
            nanosecond: None,
            timezone: None,
        })
    };
    let date = |year, month, day| TimeExpression::Date(StandardDate { day, month, year });

    // Years 10000 and 40000 are both past jiff's range; i16 tops out between them.
    for year in [10_000, 40_000, u16::MAX] {
        for expr in [absolute(year, 1, 1), date(year, 1, 1)] {
            assert!(
                matches!(
                    provider.parse_expression(expr),
                    Err(TempsError::OutOfRange { .. })
                ),
                "{expr:?}"
            );
        }
        for expr in [absolute(year, 2, 30), date(year, 2, 30)] {
            assert!(
                matches!(
                    provider.parse_expression(expr),
                    Err(TempsError::InvalidDate { .. })
                ),
                "{expr:?}"
            );
        }
    }
}
