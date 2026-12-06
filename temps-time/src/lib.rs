//! # temps-time
//!
//! [`time`](https://docs.rs/time) integration for the temps time expression parser.
//!
//! This crate provides a [`TimeProvider`] that implements the `TimeParser`
//! trait using the `time` crate, resolving natural language time expressions
//! into [`OffsetDateTime`] values.
//!
//! ## Example
//!
//! ```
//! use temps_time::{TimeProvider, parse_to_offset_datetime};
//! use temps_core::{Language, TimeParser};
//!
//! // Parse using the convenience function
//! let datetime = parse_to_offset_datetime("in 5 minutes", Language::English).unwrap();
//! println!("In 5 minutes: {}", datetime);
//!
//! // Or use the provider directly
//! let provider = TimeProvider::new();
//! let expr = temps_core::parse("tomorrow at 3:30 pm", Language::English).unwrap();
//! let datetime = provider.parse_expression(expr).unwrap();
//! ```
//!
//! ## Fixed offsets, not time zones
//!
//! The `time` crate has no time zone database: an [`OffsetDateTime`] carries a
//! fixed UTC offset. Every expression resolves in the offset of the provider's
//! clock — the pinned instant's offset ([`TimeProvider::at`]), or the system's
//! current local offset — and keeps that offset even when the result lies
//! across a daylight-saving change. `tomorrow at 9:00` said the evening before
//! clocks change is 09:00 at *today's* offset, which reads as 08:00 or 10:00 on
//! the new local clock. Use the chrono or jiff backend when results must follow
//! a zone's rules; with a fixed offset there are no skipped or repeated wall
//! times, so every wall time names exactly one instant.
//!
//! The unpinned provider reads the system's local offset each time it reads
//! the clock, and falls back to UTC when the platform cannot report one
//! ([`time::UtcOffset::local_offset_at`]). To choose the offset yourself, or
//! to get reproducible results, pin the clock:
//!
//! ```
//! use temps_time::TimeProvider;
//! use time::OffsetDateTime;
//!
//! let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
//! let provider = TimeProvider::at(now);
//! ```
//!
//! ## Month and Year Arithmetic
//!
//! Month and year offsets move the calendar date and clamp the day to the end
//! of a shorter month:
//!
//! - January 31 + 1 month = February 29 (leap year) or February 28 (non-leap year)
//! - February 29, 2024 + 1 year = February 28, 2025
//!
//! ## Error Handling
//!
//! All parsing operations return `Result<OffsetDateTime, TempsError>`. Common errors include:
//!
//! - `ParseError`: Invalid input that cannot be parsed
//! - `OutOfRange`: A result whose local date falls outside `time`'s years
//!   `-9999..=9999` (`tomorrow` on 9999-12-31), or whose instant does once an
//!   absolute expression's own offset is converted to the provider's. If any
//!   crate in the build enables `time`'s `large-dates` feature, the range
//!   widens to `-999999..=999999` and these limits move with it
//! - `ArithmeticOverflow`: A relative amount longer than `time`'s whole range,
//!   so it fails from any instant (`in 20000 years`); its `operation` is
//!   [`ERR_AMOUNT_OUT_OF_RANGE`]
//! - `InvalidAmount`: A negative relative amount
//! - `InvalidDate`/`InvalidTime`: Components that are out of valid ranges
//!
//! The chrono and jiff backends report the same conditions with the same
//! variants; only the ranges differ.

use temps_core::{
    DayReference, Direction, Language, Result, TempsError, TimeExpression, TimeParser, TimeUnit,
    Weekday,
    constants::{DAYS_PER_WEEK, MONTHS_PER_YEAR},
    errors::*,
    time_utils::{
        after_night, calculate_timezone_offset_seconds, calculate_weekday_offset,
        convert_12_to_24_hour, is_valid_calendar_date, is_valid_time, is_valid_timezone_offset,
    },
};
use time::{Date, Duration, Month, OffsetDateTime, Time, UtcOffset};

/// `time`-based implementation of the `TimeParser` trait.
///
/// Results are [`OffsetDateTime`]s in the offset of the provider's clock; see
/// the [crate docs](crate#fixed-offsets-not-time-zones) for what a fixed offset
/// means around daylight-saving changes.
///
/// ## Example
///
/// ```
/// use temps_time::TimeProvider;
/// use temps_core::{TimeParser, parse, Language};
///
/// let provider = TimeProvider::new();
/// let expr = parse("next Monday", Language::English).unwrap();
/// let datetime = provider.parse_expression(expr).unwrap();
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct TimeProvider {
    /// Fixed instant to resolve against, or `None` to read the system clock.
    now: Option<OffsetDateTime>,
}

impl TimeProvider {
    /// A provider that resolves expressions against the system clock, in the
    /// system's local offset (UTC when that cannot be determined).
    #[must_use]
    pub fn new() -> Self {
        Self { now: None }
    }

    /// A provider pinned to a fixed instant.
    ///
    /// "now", "tomorrow" and every relative expression resolve relative to
    /// this instant, and in its offset, which makes results reproducible.
    ///
    /// # Examples
    ///
    /// ```
    /// use temps_time::TimeProvider;
    /// use temps_core::{Language, TimeParser, parse};
    /// use time::{Date, Month, Time, UtcOffset, OffsetDateTime};
    ///
    /// let fixed = OffsetDateTime::new_in_offset(
    ///     Date::from_calendar_date(2024, Month::January, 31).unwrap(),
    ///     Time::from_hms(10, 0, 0).unwrap(),
    ///     UtcOffset::UTC,
    /// );
    /// let provider = TimeProvider::at(fixed);
    /// let expr = parse("tomorrow", Language::English).unwrap();
    /// let resolved = provider.parse_expression(expr).unwrap();
    /// assert_eq!(resolved.date().to_string(), "2024-02-01");
    /// ```
    #[must_use]
    pub fn at(now: OffsetDateTime) -> Self {
        Self { now: Some(now) }
    }
}

/// A result outside `time`'s range.
fn result_out_of_range() -> TempsError {
    TempsError::out_of_range(ERR_RESULT_OUT_OF_RANGE)
}

/// Whether `amount` of `unit` is longer than `time`'s whole range, so that it
/// cannot be applied from any instant. The chrono backend draws the same line
/// for chrono's range.
fn longer_than_range(amount: i64, unit: TimeUnit) -> bool {
    let days = i64::from(Date::MAX.to_julian_day() - Date::MIN.to_julian_day()) + 1;
    let years = i64::from(Date::MAX.year() - Date::MIN.year());
    let limit = match unit {
        TimeUnit::Second => days * 86_400,
        TimeUnit::Minute => days * 1_440,
        TimeUnit::Hour => days * 24,
        TimeUnit::Day => days,
        TimeUnit::Week => days / i64::from(DAYS_PER_WEEK),
        TimeUnit::Month => years * i64::from(MONTHS_PER_YEAR) + 11,
        _ => years,
    };
    amount.unsigned_abs() > limit.unsigned_abs()
}

/// The error for a temps-core variant this backend does not handle. The temps
/// crates pin each other to one exact version, so this cannot happen in
/// practice; the enums are `#[non_exhaustive]` and the backend must still
/// answer something.
fn unsupported(what: &impl std::fmt::Debug) -> TempsError {
    TempsError::unsupported_operation(format!("{what:?}"))
}

/// A 12-hour time names an hour of 1-12 and no meridiem; anything else is
/// rejected as [`TempsError::InvalidTime`], as for any other time.
fn check_twelve_hour(time: &temps_core::Time) -> Result<()> {
    if (1..=12).contains(&time.hour) && time.meridiem.is_none() {
        Ok(())
    } else {
        Err(TempsError::invalid_time(
            time.hour,
            time.minute,
            time.second,
        ))
    }
}

/// The wall time a parsed time names, validated.
fn wall_time(time: &temps_core::Time) -> Result<Time> {
    let invalid = || TempsError::invalid_time(time.hour, time.minute, time.second);
    if !is_valid_time(time.hour, time.minute, time.second, time.meridiem) {
        return Err(invalid());
    }
    let hour = convert_12_to_24_hour(time.hour, time.meridiem.as_ref());
    Time::from_hms(hour, time.minute, time.second).map_err(|_| invalid())
}

/// The calendar date for parsed components: invalid as a date, or valid but
/// outside `time`'s years.
fn calendar_date(year: u16, month: u8, day: u8) -> Result<Date> {
    if !is_valid_calendar_date(year, month, day) {
        return Err(TempsError::invalid_date(year, month, day));
    }
    let month = Month::try_from(month).map_err(|_| TempsError::invalid_date(year, month, day))?;
    Date::from_calendar_date(i32::from(year), month, day).map_err(|_| result_out_of_range())
}

/// `date` moved by `days` calendar days.
fn add_days(date: Date, days: i64) -> Result<Date> {
    date.checked_add(Duration::days(days))
        .ok_or_else(result_out_of_range)
}

/// `now` moved by `months` calendar months, clamping the day to the end of a
/// shorter month and keeping the wall time and offset.
fn add_months(now: OffsetDateTime, months: i64) -> Result<OffsetDateTime> {
    let index = i64::from(now.year()) * 12 + i64::from(u8::from(now.month())) - 1 + months;
    let year = i32::try_from(index.div_euclid(12)).map_err(|_| result_out_of_range())?;
    // `rem_euclid(12)` is 0..=11, so the month is 1..=12.
    let month =
        Month::try_from(index.rem_euclid(12) as u8 + 1).map_err(|_| result_out_of_range())?;
    let day = now.day().min(month.length(year));
    let date = Date::from_calendar_date(year, month, day).map_err(|_| result_out_of_range())?;
    Ok(now.replace_date(date))
}

/// The civil date `day_ref` names, counted in calendar days from `now`'s local
/// date.
fn day_reference_date(now: OffsetDateTime, day_ref: DayReference) -> Result<Date> {
    let today = now.date();
    let days = match day_ref {
        DayReference::Today => return Ok(today),
        DayReference::DaysFromToday(days) => i64::from(days),
        // Before 04:00 the day after the current night is today.
        DayReference::AfterNight(days) => i64::from(days) - i64::from(now.hour() < 4),
        DayReference::Yesterday => -1,
        DayReference::Tomorrow => 1,
        DayReference::DayBeforeYesterday => -2,
        DayReference::DayAfterTomorrow => 2,
        DayReference::Weekday { day, modifier } => {
            let target = match day {
                Weekday::Monday => 0,
                Weekday::Tuesday => 1,
                Weekday::Wednesday => 2,
                Weekday::Thursday => 3,
                Weekday::Friday => 4,
                Weekday::Saturday => 5,
                Weekday::Sunday => 6,
            };
            calculate_weekday_offset(
                i64::from(today.weekday().number_days_from_monday()),
                target,
                after_night(modifier, now.hour() < 4),
            )
        }
        other => return Err(unsupported(&other)),
    };
    if longer_than_range(days, TimeUnit::Day) {
        return Err(TempsError::arithmetic_overflow(ERR_AMOUNT_OUT_OF_RANGE));
    }
    add_days(today, days)
}

impl TimeProvider {
    /// `wall` on `date`, in `now`'s offset.
    fn on(now: OffsetDateTime, date: Date, wall: Time) -> OffsetDateTime {
        OffsetDateTime::new_in_offset(date, wall, now.offset())
    }

    /// The next occurrence of `wall`: today if it has not passed yet,
    /// otherwise tomorrow.
    fn next_time(now: OffsetDateTime, wall: Time) -> Result<OffsetDateTime> {
        let today = Self::on(now, now.date(), wall);
        if today >= now {
            Ok(today)
        } else {
            Ok(Self::on(now, add_days(now.date(), 1)?, wall))
        }
    }
}

impl TimeParser for TimeProvider {
    type DateTime = OffsetDateTime;

    fn now(&self) -> Self::DateTime {
        self.now.unwrap_or_else(|| {
            OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
        })
    }

    fn parse_expression(&self, expr: TimeExpression) -> Result<Self::DateTime> {
        let now = self.now();
        match expr {
            TimeExpression::Now => Ok(now),
            TimeExpression::Relative(rel) => {
                if rel.amount < 0 {
                    return Err(TempsError::invalid_amount(rel.amount));
                }
                if longer_than_range(rel.amount, rel.unit) {
                    return Err(TempsError::arithmetic_overflow(ERR_AMOUNT_OUT_OF_RANGE));
                }
                // In range per the check above, so none of these overflow.
                let amount = match rel.direction {
                    Direction::Past => -rel.amount,
                    Direction::Future => rel.amount,
                };
                let duration = match rel.unit {
                    TimeUnit::Second => Duration::seconds(amount),
                    TimeUnit::Minute => Duration::minutes(amount),
                    TimeUnit::Hour => Duration::hours(amount),
                    TimeUnit::Day => Duration::days(amount),
                    TimeUnit::Week => Duration::weeks(amount),
                    TimeUnit::Month => return add_months(now, amount),
                    TimeUnit::Year => return add_months(now, amount * 12),
                    other => return Err(unsupported(&other)),
                };
                now.checked_add(duration).ok_or_else(result_out_of_range)
            }
            TimeExpression::Absolute(abs) => {
                let date = calendar_date(abs.year, abs.month, abs.day)?;
                let invalid = || {
                    TempsError::invalid_time(
                        abs.hour.unwrap_or(0),
                        abs.minute.unwrap_or(0),
                        abs.second.unwrap_or(0),
                    )
                };
                // The parser caps this field; a hand-built value past it is not a
                // nanosecond of this second, with or without an hour.
                if abs.nanosecond.is_some_and(|ns| ns > 999_999_999) {
                    return Err(invalid());
                }
                let Some(hour) = abs.hour else {
                    // A minute without an hour is not a time we can honour; say so
                    // rather than silently falling through to midnight.
                    if abs.minute.is_some() {
                        return Err(invalid());
                    }
                    return Ok(Self::on(now, date, Time::MIDNIGHT));
                };
                let wall = Time::from_hms_nano(
                    hour,
                    abs.minute.unwrap_or(0),
                    abs.second.unwrap_or(0),
                    abs.nanosecond.unwrap_or(0),
                )
                .map_err(|_| invalid())?;

                let offset = match &abs.timezone {
                    None => return Ok(Self::on(now, date, wall)),
                    Some(temps_core::Timezone::Utc) => UtcOffset::UTC,
                    Some(tz @ temps_core::Timezone::Offset { total_minutes }) => {
                        if !is_valid_timezone_offset(*tz) {
                            return Err(TempsError::invalid_timezone_offset(*total_minutes));
                        }
                        UtcOffset::from_whole_seconds(calculate_timezone_offset_seconds(
                            *total_minutes,
                        ))
                        .map_err(|_| TempsError::invalid_timezone_offset(*total_minutes))?
                    }
                    Some(other) => return Err(unsupported(other)),
                };
                OffsetDateTime::new_in_offset(date, wall, offset)
                    .checked_to_offset(now.offset())
                    .ok_or_else(result_out_of_range)
            }
            TimeExpression::Day(day_ref) => Ok(Self::on(
                now,
                day_reference_date(now, day_ref)?,
                Time::MIDNIGHT,
            )),
            TimeExpression::Time(time) => Self::next_time(now, wall_time(&time)?),
            TimeExpression::TwelveHourTime(time) => {
                check_twelve_hour(&time)?;
                // Both readings resolve as bare times; the earlier comes next.
                // At the end of the range one may not resolve: the other then
                // comes next.
                let am = Time::from_hms(time.hour % 12, time.minute, time.second)
                    .map_err(|_| TempsError::invalid_time(time.hour, time.minute, time.second))?;
                let pm = Time::from_hms(time.hour % 12 + 12, time.minute, time.second)
                    .map_err(|_| TempsError::invalid_time(time.hour, time.minute, time.second))?;
                match (Self::next_time(now, am), Self::next_time(now, pm)) {
                    (Ok(am), Ok(pm)) => Ok(am.min(pm)),
                    (Ok(one), Err(_)) | (Err(_), Ok(one)) => Ok(one),
                    (Err(error), Err(_)) => Err(error),
                }
            }
            TimeExpression::TwelveHourToday(time) => {
                check_twelve_hour(&time)?;
                // Today's a.m. reading if it is still ahead, else the p.m. one.
                let am = Time::from_hms(time.hour % 12, time.minute, time.second)
                    .map_err(|_| TempsError::invalid_time(time.hour, time.minute, time.second))?;
                let morning = Self::on(now, now.date(), am);
                if morning >= now {
                    Ok(morning)
                } else {
                    Ok(morning.replace_hour(time.hour % 12 + 12).unwrap_or(morning))
                }
            }
            TimeExpression::RelativeSum([first, second]) => {
                let first = self.parse_expression(TimeExpression::Relative(first))?;
                Self::at(first).parse_expression(TimeExpression::Relative(second))
            }
            TimeExpression::DayTime(day_time) => {
                let date = day_reference_date(now, day_time.day)?;
                Ok(Self::on(now, date, wall_time(&day_time.time)?))
            }
            TimeExpression::LaterToday => {
                // Two hours on, but never past the last instant of today.
                let last_today = Self::on(now, now.date(), Time::MAX);
                let later = now
                    .checked_add(Duration::hours(2))
                    .map_or(last_today, |later| later.min(last_today));
                Ok(later.max(now))
            }
            TimeExpression::Date(date) => Ok(Self::on(
                now,
                calendar_date(date.year, date.month, date.day)?,
                Time::MIDNIGHT,
            )),
            TimeExpression::YearlessDate { day, month, time } => {
                let wall = time.as_ref().map(wall_time).transpose()?;
                let today = now.date();
                let invalid = || {
                    TempsError::invalid_date(u16::try_from(today.year()).unwrap_or(0), month, day)
                };
                let month_value = Month::try_from(month).map_err(|_| invalid())?;
                // 29 February recurs at most 8 years apart (2096, then 2104).
                for offset in 0..=8 {
                    let Ok(date) =
                        Date::from_calendar_date(today.year() + offset, month_value, day)
                    else {
                        continue;
                    };
                    if date < today {
                        continue;
                    }
                    let resolved = Self::on(now, date, wall.unwrap_or(Time::MIDNIGHT));
                    if wall.is_some() && resolved < now {
                        continue;
                    }
                    return Ok(resolved);
                }
                // A real date (29 February included) whose next occurrence is
                // past `time`'s last year is out of range, not invalid.
                if is_valid_calendar_date(2000, month, day) {
                    Err(result_out_of_range())
                } else {
                    Err(invalid())
                }
            }
            other => Err(unsupported(&other)),
        }
    }
}

/// Parse a natural language time expression into a `time` [`OffsetDateTime`].
///
/// This is a convenience function that combines parsing and time calculation
/// in a single call, resolving against the system clock in the local offset
/// (UTC when that cannot be determined; see the
/// [crate docs](crate#fixed-offsets-not-time-zones)).
///
/// # Examples
///
/// ```
/// use temps_time::parse_to_offset_datetime;
/// use temps_core::Language;
///
/// let dt = parse_to_offset_datetime("in 30 minutes", Language::English).unwrap();
/// let dt = parse_to_offset_datetime("morgen um 15:30", Language::German).unwrap();
/// ```
///
/// # Errors
///
/// This function will return an error if:
/// - The input cannot be parsed as a valid time expression
///   ([`TempsError::ParseError`])
/// - Components are out of valid ranges, e.g. month 13
///   ([`TempsError::InvalidDate`], [`TempsError::InvalidTime`])
/// - The result is outside `time`'s range ([`TempsError::OutOfRange`])
/// - A relative amount is longer than `time`'s whole range
///   ([`TempsError::ArithmeticOverflow`])
pub fn parse_to_offset_datetime(input: &str, language: Language) -> Result<OffsetDateTime> {
    let expr = temps_core::parse(input, language)?;
    TimeProvider::new().parse_expression(expr)
}
