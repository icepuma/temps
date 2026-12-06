//! # temps-chrono
//!
//! Chrono integration for the temps time expression parser.
//!
//! This crate provides a `ChronoProvider` that implements the `TimeParser` trait
//! using the chrono datetime library. It enables parsing natural language time
//! expressions into chrono's `DateTime<Local>` type.
//!
//! ## Maintenance status
//!
//! chrono is unmaintained: RustSec advisory
//! [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html),
//! issued 2026-11-17, covers every chrono release, and `cargo audit` and
//! `cargo deny` report it for any tree that contains this crate. temps keeps
//! this backend for existing users; new code should use `temps-jiff` (full
//! time zone support) or `temps-time` (fixed UTC offsets), which accept the
//! same expressions and report the same errors.
//!
//! ## Features
//!
//! - Full implementation of the temps `TimeParser` trait
//! - Support for all time expression types
//! - Proper handling of month/year arithmetic
//! - Timezone support (UTC and fixed offsets)
//! - DST-aware local time handling
//!
//! ## Example
//!
//! ```
//! use temps_chrono::{ChronoProvider, parse_to_datetime};
//! use temps_core::{Language, TimeParser};
//!
//! // Parse using the convenience function
//! let datetime = parse_to_datetime("in 5 minutes", Language::English).unwrap();
//! println!("In 5 minutes: {}", datetime);
//!
//! // Or use the provider directly
//! let provider = ChronoProvider::new();
//! let expr = temps_core::parse("tomorrow at 3:30 pm", Language::English).unwrap();
//! let datetime = provider.parse_expression(expr).unwrap();
//! ```
//!
//! ## Month and Year Arithmetic
//!
//! Month and year offsets move the local wall-clock reading with chrono's
//! `checked_add_months` / `checked_sub_months`, which clamp to the end of a
//! shorter month:
//!
//! - January 31 + 1 month = February 29 (leap year) or February 28 (non-leap year)
//! - February 29, 2024 + 1 year = February 28, 2025
//!
//! The shifted wall time is then resolved like any other local time, as the
//! jiff backend does: a time skipped by a daylight-saving gap moves forward by
//! the gap's width, and a repeated time takes the earlier instant.
//!
//! ## Error Handling
//!
//! All parsing operations return `Result<DateTime<Local>, TempsError>`. Common errors include:
//!
//! - `ParseError`: Invalid input that cannot be parsed
//! - `OutOfRange`: A result outside the range chrono can represent, about
//!   262,000 years either side of year 0: a relative amount whose result is
//!   past it (`in 300000 years`), a day reference past chrono's first or last
//!   date (`tomorrow` on the last one), or a time of day that is out of range
//!   on one of those dates. A provider pinned with [`ChronoProvider::at`] to an
//!   instant whose own local reading is out of range reports it for every
//!   expression that reads the pin, even where the result itself would be in
//!   range.
//! - `ArithmeticOverflow`: A relative amount (or a count of days) longer than
//!   chrono's whole range, so it fails from any instant
//!   (`in 9223372036854775807 years`); its `operation` is
//!   [`ERR_AMOUNT_OUT_OF_RANGE`].
//! - `InvalidAmount`: A negative relative amount
//! - `InvalidDate`/`InvalidTime`: Components that are out of valid ranges
//!
//! ### Out-of-range results
//!
//! Both backends report the same condition with the same variant; only the
//! ranges differ (jiff's is the years -9999 to 9999). A bare time, a 12-hour
//! time or a date without a year whose reading today (this year) is out of
//! range but before now has passed, and resolves to tomorrow's (next year's).

use chrono::{
    DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta,
    TimeZone, Timelike, Utc,
};
use temps_core::{
    DayReference, Direction, Language, Result, TempsError, Time, TimeExpression, TimeParser,
    TimeUnit, Weekday,
    constants::{DAYS_PER_WEEK, MONTHS_PER_YEAR},
    errors::*,
    time_utils::{
        after_night, calculate_timezone_offset_seconds, calculate_weekday_offset,
        convert_12_to_24_hour, is_valid_time, is_valid_timezone_offset,
    },
};

/// Message for a pinned instant whose own local reading is outside chrono's
/// range, so that nothing relative to it can be resolved.
const ERR_NOW_OUT_OF_RANGE: &str =
    "The reference time's local reading is outside the range chrono can represent";

/// A result outside chrono's range.
fn result_out_of_range() -> TempsError {
    TempsError::out_of_range(ERR_RESULT_OUT_OF_RANGE)
}

/// A relative amount longer than chrono's whole range.
fn amount_out_of_range() -> TempsError {
    TempsError::arithmetic_overflow(ERR_AMOUNT_OUT_OF_RANGE)
}

/// Whether `amount` of `unit` is longer than chrono's whole range, so that it
/// cannot be applied from any instant. jiff's `Span` limits draw the same line
/// for jiff's range.
fn longer_than_range(amount: i64, unit: TimeUnit) -> bool {
    let span = NaiveDateTime::MAX.signed_duration_since(NaiveDateTime::MIN);
    let years = i64::from(NaiveDate::MAX.year()) - i64::from(NaiveDate::MIN.year());
    let limit = match unit {
        TimeUnit::Second => span.num_seconds(),
        TimeUnit::Minute => span.num_minutes(),
        TimeUnit::Hour => span.num_hours(),
        TimeUnit::Day => span.num_days(),
        TimeUnit::Week => span.num_days() / i64::from(DAYS_PER_WEEK),
        TimeUnit::Month => years * i64::from(MONTHS_PER_YEAR) + 11,
        _ => years,
    };
    amount.unsigned_abs() > limit.unsigned_abs()
}

/// An out-of-range failure of a relative `amount` of `unit`: the amount's
/// doing if it is longer than chrono's whole range, else the result's.
fn classify_range(error: TempsError, amount: i64, unit: TimeUnit) -> TempsError {
    match error {
        TempsError::OutOfRange { .. } if longer_than_range(amount, unit) => amount_out_of_range(),
        other => other,
    }
}

/// `dt`, provided its local wall-clock reading is within chrono's range.
///
/// chrono range-checks only the UTC instant when it shifts a `DateTime`, so
/// within one zone offset of either end of its range it hands back instants
/// whose local reading is past `NaiveDateTime::MAX` or before
/// `NaiveDateTime::MIN`. `date_naive()` and `naive_local()` panic on such a
/// value, so none may escape as a result.
fn local_in_range(dt: DateTime<Local>) -> Option<DateTime<Local>> {
    dt.naive_utc().checked_add_offset(*dt.offset()).map(|_| dt)
}

/// The last instant chrono can represent in the local zone.
///
/// East of UTC that is where the wall clock reaches `NaiveDateTime::MAX`;
/// west of it, UTC runs out first, while the wall clock still reads the same
/// last date.
fn last_local_instant() -> Result<DateTime<Local>> {
    resolve_local(NaiveDateTime::MAX).or_else(|_| {
        local_in_range(DateTime::<Utc>::MAX_UTC.with_timezone(&Local))
            .ok_or_else(result_out_of_range)
    })
}

/// Resolve a naive local datetime to a concrete instant, matching the jiff
/// backend's default `compatible` disambiguation.
///
/// Every `LocalResult` branch needs care, including `Single`:
///
/// * **`Single`** is normally an unremarkable local time, and re-normalising it
///   through UTC is a no-op. It is not always unremarkable: a nonexistent local
///   time is not reliably reported as `None`. When a spring-forward gap begins
///   exactly at midnight, chrono returns `Single` carrying the offset from
///   *before* the gap — in `America/Havana`, `2024-03-10 00:00:00` comes back as
///   `Single` at `-05:00`, a wall-clock reading that never occurred, while
///   `00:30:00` on the same date is `None`. Converting to UTC and back
///   (`naive_utc`, then `with_timezone(&Local)`) reinterprets that instant under
///   the offset actually in force and yields `2024-03-10 01:00:00-04:00`, the
///   same forward shift jiff performs.
/// * An **`Ambiguous`** local time (a DST fall-back fold) maps to two instants.
///   chrono's `LocalResult::Ambiguous` is not ordered by instant — `.earliest()`
///   can hand back the *later* one — so choose explicitly by comparison. It
///   also reports the wall time that *ends* a fold (`02:00` in
///   `America/New_York` on a fall-back night) as ambiguous, with a second
///   candidate under the old offset that the zone never shows; candidates
///   whose instant does not read back as the same wall time are dropped.
/// * **`None`** is the ordinary report for a nonexistent local time (a
///   spring-forward gap). jiff shifts such a time forward by the gap's own
///   width; interpreting the civil time with the offset in force *before* the
///   gap does exactly that, and works for any width — including whole days
///   skipped at the date line, where a fixed-size probe would give up.
///
///   chrono answers `None` as well for a local time whose instant would lie
///   outside its range, within one zone offset of `NaiveDateTime::MAX` or
///   `MIN`. There is no gap there to shift across, so that is reported as
///   [`TempsError::OutOfRange`], like every other result chrono cannot
///   represent.
///
/// Every instant returned has a local reading within chrono's range, so
/// `date_naive()` on it cannot panic.
fn resolve_local(naive: NaiveDateTime) -> Result<DateTime<Local>> {
    use chrono::offset::LocalResult;

    let resolved = match naive.and_local_timezone(Local) {
        LocalResult::Single(dt) => Utc.from_utc_datetime(&dt.naive_utc()).with_timezone(&Local),
        LocalResult::Ambiguous(a, b) => {
            // chrono reports the wall time at the very end of a fold as
            // ambiguous too, with a bogus second candidate that keeps the old
            // offset. Keep only candidates whose instant really reads as
            // `naive` in this zone.
            let real = |dt: &DateTime<Local>| {
                Local.offset_from_utc_datetime(&dt.naive_utc()) == *dt.offset()
            };
            match (real(&a), real(&b)) {
                (true, true) => a.min(b),
                (true, false) => a,
                (false, true) => b,
                (false, false) => resolve_gap(naive)?,
            }
        }
        LocalResult::None => resolve_gap(naive)?,
    };
    local_in_range(resolved).ok_or_else(result_out_of_range)
}

/// The second instant of `dt`'s wall time, when that wall time falls in a
/// fall-back fold and `dt` is the first (as [`resolve_local`] picks).
fn later_in_fold(dt: DateTime<Local>) -> Option<DateTime<Local>> {
    use chrono::offset::LocalResult;

    let LocalResult::Ambiguous(a, b) = dt.naive_local().and_local_timezone(Local) else {
        return None;
    };
    let later = a.max(b);
    // Skip chrono's bogus candidate at the very end of a fold (see `resolve_local`).
    let real = Local.offset_from_utc_datetime(&later.naive_utc()) == *later.offset();
    (real && later > dt)
        .then(|| local_in_range(later))
        .flatten()
}

/// Resolve a local time that chrono cannot place (a spring-forward gap) by
/// reading it with the offset in force before the gap; see [`resolve_local`].
fn resolve_gap(naive: NaiveDateTime) -> Result<DateTime<Local>> {
    let mut pre_gap_offset = None;
    for days in 1..=3 {
        // Looking back past the first date chrono can name means the
        // time is at the start of its range, not in a gap.
        let probe = naive
            .checked_sub_days(Days::new(days))
            .ok_or_else(result_out_of_range)?;
        if let Some(dt) = probe.and_local_timezone(Local).earliest() {
            pre_gap_offset = Some(*dt.offset());
            break;
        }
    }
    // Three days without a local reading: no zone has a gap that wide.
    let pre_gap_offset = pre_gap_offset.ok_or_else(|| {
        TempsError::backend_error(format!("no local reading near {naive}"), "chrono")
    })?;
    // With the offset known, only the end of the range can stop this.
    let utc = naive
        .checked_sub_offset(pre_gap_offset)
        .ok_or_else(result_out_of_range)?;
    Ok(Utc.from_utc_datetime(&utc).with_timezone(&Local))
}

/// The error for a temps-core variant this backend does not handle. The temps
/// crates pin each other to one exact version, so this cannot happen in
/// practice; the enums are `#[non_exhaustive]` and the backend must still
/// answer something.
fn unsupported(what: &impl std::fmt::Debug) -> TempsError {
    TempsError::unsupported_operation(format!("{what:?}"))
}

/// Whether `resolved`, the instant for the wall time `requested`, has passed
/// at `now`. A wall time a spring-forward gap skips (so `resolved` reads
/// later) has passed iff it is before now's wall time: at 03:10, just after
/// the gap, 02:30 has passed even though its shifted 03:30 has not.
fn has_passed(resolved: DateTime<Local>, requested: NaiveDateTime, now: DateTime<Local>) -> bool {
    if resolved.naive_local() == requested {
        resolved < now
    } else {
        requested < now.naive_local()
    }
}

/// The civil date `day_ref` names, counted in calendar days from `now`'s
/// local date.
///
/// Only the date is computed; turning it into an instant is left to the
/// caller, so a day-at-time expression never resolves a midnight it was not
/// asked for. On chrono's first date, east of UTC, that midnight is before the
/// first UTC instant even though the afternoon is not.
fn day_reference_date(now: NaiveDateTime, day_ref: DayReference) -> Result<NaiveDate> {
    let today = now.date();
    let days = match day_ref {
        DayReference::Today => 0,
        DayReference::DaysFromToday(days) if longer_than_range(days.into(), TimeUnit::Day) => {
            return Err(amount_out_of_range());
        }
        DayReference::AfterNight(days) if longer_than_range(days.into(), TimeUnit::Day) => {
            return Err(amount_out_of_range());
        }
        DayReference::DaysFromToday(days) => i64::from(days),
        // Before 04:00 the day after the current night is today.
        DayReference::AfterNight(days) => i64::from(days) - i64::from(now.hour() < 4),
        DayReference::Yesterday => -1,
        DayReference::Tomorrow => 1,
        DayReference::DayBeforeYesterday => -2,
        DayReference::DayAfterTomorrow => 2,
        DayReference::Weekday { day, modifier } => {
            let target_weekday = match day {
                Weekday::Monday => chrono::Weekday::Mon,
                Weekday::Tuesday => chrono::Weekday::Tue,
                Weekday::Wednesday => chrono::Weekday::Wed,
                Weekday::Thursday => chrono::Weekday::Thu,
                Weekday::Friday => chrono::Weekday::Fri,
                Weekday::Saturday => chrono::Weekday::Sat,
                Weekday::Sunday => chrono::Weekday::Sun,
            };

            let current_offset = i64::from(today.weekday().num_days_from_monday());
            let target_offset = i64::from(target_weekday.num_days_from_monday());
            calculate_weekday_offset(
                current_offset,
                target_offset,
                after_night(modifier, now.hour() < 4),
            )
        }
        other => return Err(unsupported(&other)),
    };

    let step = Days::new(days.unsigned_abs());
    if days >= 0 {
        today.checked_add_days(step)
    } else {
        today.checked_sub_days(step)
    }
    // Past the first or last date chrono can name.
    .ok_or_else(result_out_of_range)
}

/// A 12-hour time names an hour of 1-12 and no meridiem; anything else is
/// rejected as [`TempsError::InvalidTime`], as for any other time.
fn check_twelve_hour(time: &Time) -> Result<()> {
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

/// The wall-clock time `time` names, on the 24-hour clock.
fn wall_time(time: &Time) -> Result<NaiveTime> {
    let invalid = || TempsError::invalid_time(time.hour, time.minute, time.second);
    if !is_valid_time(time.hour, time.minute, time.second, time.meridiem) {
        return Err(invalid());
    }

    let hour = convert_12_to_24_hour(time.hour, time.meridiem.as_ref());
    NaiveTime::from_hms_opt(hour.into(), time.minute.into(), time.second.into()).ok_or_else(invalid)
}

/// `now` moved by `months` calendar months in `direction`, keeping the wall
/// clock.
fn shift_months(
    now: DateTime<Local>,
    months: Months,
    direction: Direction,
) -> Result<DateTime<Local>> {
    // Shift the wall-clock reading and resolve it like any other local time,
    // so a result in a gap or fold gets the same treatment as jiff gives it.
    let naive = match direction {
        Direction::Past => now.naive_local().checked_sub_months(months),
        Direction::Future => now.naive_local().checked_add_months(months),
    };
    naive.map_or_else(|| Err(result_out_of_range()), resolve_local)
}

/// Chrono-based implementation of the TimeParser trait.
///
/// This provider uses chrono's `DateTime<Local>` as its datetime type,
/// providing full support for timezones, DST, and proper date arithmetic.
///
/// ## Range limits
///
/// chrono represents about 262,000 years either side of year 0. Every result
/// outside that range fails with [`TempsError::OutOfRange`], and a relative
/// amount longer than the whole range with [`TempsError::ArithmeticOverflow`];
/// see the [crate documentation](crate#out-of-range-results).
///
/// ## Example
///
/// ```
/// use temps_chrono::ChronoProvider;
/// use temps_core::{TimeParser, parse, Language};
///
/// let provider = ChronoProvider::new();
/// let expr = parse("next Monday", Language::English).unwrap();
/// let datetime = provider.parse_expression(expr).unwrap();
/// ```
#[derive(Debug, Clone, Default)]
pub struct ChronoProvider {
    /// Fixed instant to resolve against, or `None` to read the system clock.
    now: Option<DateTime<Local>>,
}

impl ChronoProvider {
    /// A provider that resolves expressions against the system clock.
    #[must_use]
    pub fn new() -> Self {
        Self { now: None }
    }

    /// A provider pinned to a fixed instant.
    ///
    /// Resolution of "now", "tomorrow" and every relative expression is
    /// relative to this instant, which makes results reproducible — including
    /// around daylight-saving transitions, where behaviour otherwise depends on
    /// the day the code happens to run.
    ///
    /// # Examples
    ///
    /// ```
    /// use chrono::{Local, TimeZone};
    /// use temps_chrono::ChronoProvider;
    /// use temps_core::{Language, TimeParser, parse};
    ///
    /// let fixed = Local.with_ymd_and_hms(2024, 1, 31, 10, 0, 0).unwrap();
    /// let provider = ChronoProvider::at(fixed);
    /// let expr = parse("tomorrow", Language::English).unwrap();
    /// let resolved = provider.parse_expression(expr).unwrap();
    /// assert_eq!(resolved.date_naive().to_string(), "2024-02-01");
    /// ```
    ///
    /// chrono can hold instants within one zone offset of either end of its
    /// range whose local reading is past `NaiveDateTime::MAX` or before
    /// `NaiveDateTime::MIN`; the system clock never produces one. Pinned to
    /// such an instant, every expression resolved relative to the pin (`now`,
    /// relative offsets, day references, times of day and `later today`) fails
    /// with [`TempsError::OutOfRange`]. That holds even where the result
    /// would be in range: from a pin whose local reading would be a few hours
    /// past `NaiveDateTime::MAX`, `10 hours ago` is rejected although its
    /// result has a local reading. The check is on the pin, not on the result.
    /// Absolute dates and times, which do not read the pin, still resolve.
    #[must_use]
    pub fn at(now: DateTime<Local>) -> Self {
        Self { now: Some(now) }
    }

    /// The instant to resolve against, provided its local reading is within
    /// chrono's range.
    ///
    /// Every arm that reads the clock goes through this, so none can reach
    /// `date_naive()` or `naive_local()` on a pin that would make them panic.
    fn local_now(&self) -> Result<DateTime<Local>> {
        local_in_range(self.now()).ok_or_else(|| TempsError::out_of_range(ERR_NOW_OUT_OF_RANGE))
    }
}

impl TimeParser for ChronoProvider {
    type DateTime = DateTime<Local>;

    fn now(&self) -> Self::DateTime {
        self.now.unwrap_or_else(Local::now)
    }

    fn parse_expression(&self, expr: TimeExpression) -> Result<Self::DateTime> {
        match expr {
            TimeExpression::Now => self.local_now(),
            TimeExpression::Relative(rel) => (|| -> Result<DateTime<Local>> {
                if rel.amount < 0 {
                    return Err(TempsError::invalid_amount(rel.amount));
                }

                let now = self.local_now()?;

                if rel.amount == 0 {
                    return Ok(now);
                }

                // Handle months and years separately for proper date arithmetic
                match rel.unit {
                    TimeUnit::Month => {
                        let months =
                            Months::new(rel.amount.try_into().map_err(|_| amount_out_of_range())?);
                        shift_months(now, months, rel.direction)
                    }
                    TimeUnit::Year => {
                        // Convert years to months for proper arithmetic
                        let months_count = rel
                            .amount
                            .checked_mul(MONTHS_PER_YEAR as i64)
                            .ok_or_else(amount_out_of_range)?;
                        let months = Months::new(
                            months_count.try_into().map_err(|_| amount_out_of_range())?,
                        );
                        shift_months(now, months, rel.direction)
                    }
                    TimeUnit::Day | TimeUnit::Week => {
                        // Calendar-aware, matching the jiff backend: "in 3 days"
                        // keeps the wall-clock time across a DST transition.
                        let days = if matches!(rel.unit, TimeUnit::Week) {
                            rel.amount.checked_mul(i64::from(DAYS_PER_WEEK))
                        } else {
                            Some(rel.amount)
                        }
                        .and_then(|d| u64::try_from(d).ok())
                        .ok_or_else(amount_out_of_range)?;

                        let date = match rel.direction {
                            Direction::Past => now.date_naive().checked_sub_days(Days::new(days)),
                            Direction::Future => now.date_naive().checked_add_days(Days::new(days)),
                        }
                        .ok_or_else(result_out_of_range)?;

                        resolve_local(date.and_time(now.time()))
                    }
                    _ => {
                        // Fixed-length units. Use the fallible constructors and a
                        // checked add: a large parsed amount must be an error, not
                        // a panic.
                        let duration = match rel.unit {
                            TimeUnit::Second => TimeDelta::try_seconds(rel.amount),
                            TimeUnit::Minute => TimeDelta::try_minutes(rel.amount),
                            TimeUnit::Hour => TimeDelta::try_hours(rel.amount),
                            _ => unreachable!(), // Day/Week/Month/Year handled above
                        }
                        .ok_or_else(amount_out_of_range)?;

                        let shifted = match rel.direction {
                            Direction::Past => now.checked_sub_signed(duration),
                            Direction::Future => now.checked_add_signed(duration),
                        };
                        // chrono checks only that the UTC instant is in range;
                        // the local wall clock can run out before it does.
                        shifted
                            .and_then(local_in_range)
                            .ok_or_else(result_out_of_range)
                    }
                }
            })()
            .map_err(|error| classify_range(error, rel.amount, rel.unit)),
            TimeExpression::Absolute(abs) => {
                use chrono::FixedOffset;

                let date =
                    NaiveDate::from_ymd_opt(abs.year as i32, abs.month as u32, abs.day as u32)
                        .ok_or_else(|| TempsError::invalid_date(abs.year, abs.month, abs.day))?;

                if abs.hour.is_none() && abs.minute.is_some() {
                    // A minute without an hour is not a time we can honour; say so
                    // rather than silently falling through to midnight.
                    return Err(TempsError::invalid_time(
                        0,
                        abs.minute.unwrap_or(0),
                        abs.second.unwrap_or(0),
                    ));
                }
                // The parser caps this field; a hand-built value past it is not a
                // nanosecond of this second (chrono would read it as a leap second).
                if abs.nanosecond.is_some_and(|ns| ns > 999_999_999) {
                    return Err(TempsError::invalid_time(
                        abs.hour.unwrap_or(0),
                        abs.minute.unwrap_or(0),
                        abs.second.unwrap_or(0),
                    ));
                }

                let datetime = if let Some(hour) = abs.hour {
                    // Default only the components below the one supplied.
                    let minute = abs.minute.unwrap_or(0);
                    let time = NaiveTime::from_hms_nano_opt(
                        hour as u32,
                        minute as u32,
                        abs.second.unwrap_or(0) as u32,
                        abs.nanosecond.unwrap_or(0),
                    )
                    .ok_or_else(|| {
                        TempsError::invalid_time(hour, minute, abs.second.unwrap_or(0))
                    })?;

                    let naive_dt = NaiveDateTime::new(date, time);

                    match &abs.timezone {
                        Some(temps_core::Timezone::Utc) => {
                            Utc.from_utc_datetime(&naive_dt).with_timezone(&Local)
                        }
                        Some(temps_core::Timezone::Offset { total_minutes }) => {
                            if !is_valid_timezone_offset(temps_core::Timezone::Offset {
                                total_minutes: *total_minutes,
                            }) {
                                return Err(TempsError::invalid_timezone_offset(*total_minutes));
                            }

                            let offset_seconds = calculate_timezone_offset_seconds(*total_minutes);
                            let offset =
                                FixedOffset::east_opt(offset_seconds).ok_or_else(|| {
                                    TempsError::invalid_timezone_offset(*total_minutes)
                                })?;
                            offset
                                .from_local_datetime(&naive_dt)
                                .single()
                                .ok_or_else(result_out_of_range)?
                                .with_timezone(&Local)
                        }
                        Some(other) => return Err(unsupported(other)),
                        None => {
                            // No timezone specified, treat as local time
                            resolve_local(naive_dt)?
                        }
                    }
                } else {
                    // Date only, set time to midnight
                    resolve_local(date.and_time(NaiveTime::MIN))?
                };

                Ok(datetime)
            }
            TimeExpression::Day(day_ref) => {
                let date = day_reference_date(self.local_now()?.naive_local(), day_ref)?;
                resolve_local(date.and_time(NaiveTime::MIN))
            }
            TimeExpression::Time(time) => {
                // A bare time means its next occurrence: today if it has not
                // passed yet, otherwise tomorrow.
                let wall = wall_time(&time)?;
                let now = self.local_now()?;
                let requested = now.date_naive().and_time(wall);
                let tomorrow = || {
                    self.parse_expression(TimeExpression::DayTime(temps_core::DayTime {
                        day: DayReference::Tomorrow,
                        time,
                    }))
                };
                let today = match resolve_local(requested) {
                    Ok(today) => today,
                    // Out of range but before now: passed, whatever its range.
                    Err(TempsError::OutOfRange { .. }) if requested < now.naive_local() => {
                        return tomorrow();
                    }
                    Err(error) => return Err(error),
                };
                if !has_passed(today, requested, now) {
                    Ok(today)
                } else if let Some(later) = later_in_fold(today).filter(|later| *later >= now) {
                    // The first pass through a repeated hour is over; the second is ahead.
                    Ok(later)
                } else {
                    tomorrow()
                }
            }
            TimeExpression::TwelveHourTime(time) => {
                check_twelve_hour(&time)?;
                // Both readings resolve as bare times; the earlier comes next.
                let am = Time {
                    hour: time.hour % 12,
                    meridiem: None,
                    ..time
                };
                let pm = Time {
                    hour: am.hour + 12,
                    ..am
                };
                // At either end of the range one reading may not resolve:
                // the other then comes next. Only if neither does is it an
                // error, the a.m. reading's.
                match (
                    self.parse_expression(TimeExpression::Time(am)),
                    self.parse_expression(TimeExpression::Time(pm)),
                ) {
                    (Ok(am), Ok(pm)) => Ok(am.min(pm)),
                    (Ok(one), Err(_)) | (Err(_), Ok(one)) => Ok(one),
                    (Err(error), Err(_)) => Err(error),
                }
            }
            TimeExpression::TwelveHourToday(time) => {
                check_twelve_hour(&time)?;
                // Today's a.m. reading if it is still ahead, else the p.m. one.
                let am = Time {
                    hour: time.hour % 12,
                    meridiem: None,
                    ..time
                };
                let today = |time| {
                    self.parse_expression(TimeExpression::DayTime(temps_core::DayTime {
                        day: DayReference::Today,
                        time,
                    }))
                };
                let evening = Time {
                    hour: am.hour + 12,
                    ..am
                };
                // At the start of the range the morning may not resolve; the
                // evening then still can.
                let morning = match today(am) {
                    Ok(morning) => morning,
                    Err(error) => return today(evening).map_err(|_| error),
                };
                let now = self.local_now()?;
                let requested = now.date_naive().and_time(wall_time(&am)?);
                if !has_passed(morning, requested, now) {
                    Ok(morning)
                } else if let Some(later) = later_in_fold(morning).filter(|later| *later >= now) {
                    Ok(later)
                } else {
                    let evening = today(evening)?;
                    // The evening's second pass through a repeated hour, if
                    // that is still ahead; otherwise the evening, even passed.
                    Ok(later_in_fold(evening)
                        .filter(|later| evening < now && *later >= now)
                        .unwrap_or(evening))
                }
            }
            TimeExpression::RelativeSum([first, second]) => {
                let first = self.parse_expression(TimeExpression::Relative(first))?;
                Self::at(first).parse_expression(TimeExpression::Relative(second))
            }
            TimeExpression::DayTime(day_time) => {
                // Only the requested wall time is resolved to an instant. Going
                // through the day's midnight first would fail on a day whose
                // midnight is out of range even though the time itself is not.
                let now = self.local_now()?;
                let date = day_reference_date(now.naive_local(), day_time.day)?;
                let resolved = resolve_local(date.and_time(wall_time(&day_time.time)?))?;
                // Today, past the first pass through a repeated hour: the
                // second pass, if that is still ahead.
                Ok(later_in_fold(resolved)
                    .filter(|later| {
                        // An explicit day's 00:00 is its first instant, even
                        // where a fold repeats midnight.
                        let midnight = resolved.naive_local().time() == NaiveTime::MIN;
                        !midnight && date == now.date_naive() && resolved < now && *later >= now
                    })
                    .unwrap_or(resolved))
            }
            TimeExpression::LaterToday => {
                let now = self.local_now()?;
                // `None` when two hours on is past the end of chrono's range;
                // the clamp below then applies.
                let later = now
                    .checked_add_signed(TimeDelta::hours(2))
                    .and_then(local_in_range);

                // Clamp against the true end of the local day. A fixed 23:59:59
                // is wrong in zones where the day is cut short by a transition,
                // and would drop sub-second precision.
                let last_today = match now.date_naive().succ_opt() {
                    Some(tomorrow) => resolve_local(tomorrow.and_time(NaiveTime::MIN))?
                        .checked_sub_signed(TimeDelta::nanoseconds(1))
                        .ok_or_else(result_out_of_range)?,
                    // chrono cannot name tomorrow, so today ends with its range.
                    None => last_local_instant()?,
                };

                // Compare instants, not dates: `later` may be on a date chrono
                // cannot name.
                let clamped = later.map_or(last_today, |later| later.min(last_today));
                // Never resolve into the past.
                Ok(clamped.max(now))
            }
            TimeExpression::Date(date) => {
                NaiveDate::from_ymd_opt(date.year as i32, date.month as u32, date.day as u32)
                    .ok_or_else(|| TempsError::invalid_date(date.year, date.month, date.day))
                    .and_then(|date| resolve_local(date.and_time(NaiveTime::MIN)))
            }
            TimeExpression::YearlessDate { day, month, time } => {
                let now = self.local_now()?;
                let today = now.date_naive();
                let wall = time.as_ref().map(wall_time).transpose()?;
                // 29 February recurs at most 8 years apart (2096, then 2104).
                for offset in 0..=8 {
                    let Some(date) = today.year().checked_add(offset).and_then(|year| {
                        NaiveDate::from_ymd_opt(year, u32::from(month), u32::from(day))
                    }) else {
                        continue;
                    };
                    if date < today {
                        continue;
                    }
                    let requested = date.and_time(wall.unwrap_or(NaiveTime::MIN));
                    let resolved = match resolve_local(requested) {
                        Ok(resolved) => resolved,
                        // Out of range but before now: passed, so next year's.
                        Err(TempsError::OutOfRange { .. }) if requested < now.naive_local() => {
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    if wall.is_some() && date == today && has_passed(resolved, requested, now) {
                        // The second pass through a repeated hour may still be ahead.
                        if let Some(later) = later_in_fold(resolved).filter(|later| *later >= now) {
                            return Ok(later);
                        }
                        continue;
                    }
                    return Ok(resolved);
                }
                // A real date whose next occurrence chrono cannot name is out
                // of range, not invalid.
                if temps_core::time_utils::is_valid_calendar_date(2000, month, day) {
                    Err(result_out_of_range())
                } else {
                    Err(TempsError::invalid_date(
                        u16::try_from(today.year()).unwrap_or(0),
                        month,
                        day,
                    ))
                }
            }
            other => Err(unsupported(&other)),
        }
    }
}

/// Parse a natural language time expression into a chrono `DateTime<Local>`.
///
/// This is a convenience function that combines parsing and time calculation
/// in a single call.
///
/// # Arguments
///
/// * `input` - The natural language time expression to parse
/// * `language` - The language to use for parsing
///
/// # Returns
///
/// Returns `Ok(DateTime<Local>)` if parsing succeeds, or `Err(TempsError)`
/// if the input cannot be parsed or the date calculation fails.
///
/// # Examples
///
/// ```
/// use temps_chrono::parse_to_datetime;
/// use temps_core::Language;
///
/// // Parse English expressions
/// let dt = parse_to_datetime("in 30 minutes", Language::English).unwrap();
/// let dt = parse_to_datetime("tomorrow at 12:00", Language::English).unwrap();
/// let dt = parse_to_datetime("last Monday", Language::English).unwrap();
///
/// // Parse German expressions  
/// let dt = parse_to_datetime("in 30 Minuten", Language::German).unwrap();
/// let dt = parse_to_datetime("morgen um 15:30", Language::German).unwrap();
/// ```
///
/// # Errors
///
/// This function will return an error if:
/// - The input cannot be parsed as a valid time expression
///   ([`TempsError::ParseError`])
/// - The result is outside the range chrono can represent
///   ([`TempsError::OutOfRange`])
/// - A relative amount is longer than chrono's whole range
///   ([`TempsError::ArithmeticOverflow`])
pub fn parse_to_datetime(input: &str, language: Language) -> Result<DateTime<Local>> {
    let expr = temps_core::parse(input, language)?;
    ChronoProvider::new().parse_expression(expr)
}
