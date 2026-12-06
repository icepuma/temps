//! # temps-core
//!
//! Core functionality for parsing human-readable time expressions.
//!
//! This crate provides the fundamental types and traits for parsing natural language
//! time expressions like "in 5 minutes", "yesterday at 3pm", or "next Monday".
//! It is designed to be backend-agnostic, allowing different datetime libraries
//! (chrono, jiff, etc.) to implement the parsing logic.
//!
//! ## Overview
//!
//! The crate consists of several key components:
//!
//! - **Types**: Core data structures representing different time expressions
//! - **Traits**: Interfaces for implementing time parsing with different backends
//! - **Parsers**: Language-specific parsers (English and German)
//! - **Utilities**: Helper functions for time calculations and conversions
//!
//! ## Example
//!
//! ```
//! use temps_core::{parse, Language, TimeExpression};
//!
//! // Parse a relative time expression
//! let expr = parse("in 5 minutes", Language::English).unwrap();
//! match expr {
//!     TimeExpression::Relative(rel) => {
//!         println!("Amount: {}, Unit: {:?}", rel.amount, rel.unit);
//!     }
//!     _ => {}
//! }
//!
//! // Parse with German language
//! let expr = parse("in 5 Minuten", Language::German).unwrap();
//! ```
//!
//! ## Supported Languages
//!
//! - English
//! - German
//!
//! ## Error Handling
//!
//! All parsing operations return a `Result<T, TempsError>` where `TempsError`
//! provides detailed information about what went wrong during parsing or
//! date calculations.

// ===== Error Module =====
pub mod error;
#[doc(hidden)]
pub mod lexer;
pub use error::{Result, TempsError};

// ===== Core Types =====

/// Represents a parsed time expression.
///
/// This is the main output type of the parsing functions. It can represent
/// various forms of time expressions from natural language input.
///
/// # Examples
///
/// ```
/// use temps_core::{parse, Language, TimeExpression};
///
/// let kind = |input| match parse(input, Language::English).unwrap() {
///     TimeExpression::Now => "Now",
///     TimeExpression::Relative(_) => "Relative",
///     TimeExpression::RelativeSum(_) => "RelativeSum",
///     TimeExpression::Absolute(_) => "Absolute",
///     TimeExpression::Day(_) => "Day",
///     TimeExpression::Time(_) => "Time",
///     TimeExpression::TwelveHourTime(_) => "TwelveHourTime",
///     TimeExpression::DayTime(_) => "DayTime",
///     TimeExpression::YearlessDate { .. } => "YearlessDate",
///     _ => "other",
/// };
/// assert_eq!(kind("now"), "Now");
/// assert_eq!(kind("in 5 minutes"), "Relative");
/// // A fraction of a day keeps whole days on the calendar: 1 day, then 12 hours.
/// assert_eq!(kind("in 1.5 days"), "RelativeSum");
/// assert_eq!(kind("2024-01-15T14:30:00Z"), "Absolute");
/// assert_eq!(kind("tomorrow"), "Day");
/// assert_eq!(kind("3:30 pm"), "Time");
/// // 03:30 or 15:30, whichever comes next.
/// assert_eq!(kind("half past 3"), "TwelveHourTime");
/// assert_eq!(kind("tomorrow at 3:30 pm"), "DayTime");
/// // The next March 15th.
/// assert_eq!(kind("march 15"), "YearlessDate");
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum TimeExpression {
    /// The current moment in time (e.g., "now", "jetzt")
    Now,
    /// A time relative to now (e.g., "in 5 minutes", "3 days ago")
    Relative(RelativeTime),
    /// An absolute date/time (e.g., "2024-01-15T14:30:00Z")
    Absolute(AbsoluteTime),
    /// A day reference (e.g., "tomorrow", "next Monday")
    Day(DayReference),
    /// A time of day (e.g., "3:30 pm", "14:30", "noon").
    ///
    /// Resolves to its next occurrence: today if that instant has not passed
    /// yet, otherwise tomorrow. Say "today at 9:00" to mean today regardless.
    /// A wall time that a spring-forward gap skips today has passed once now's
    /// wall time is past it: at 03:10, just after a 02:00-03:00 gap, "2:30" is
    /// tomorrow's 02:30, not today's shifted 03:30. The same holds for the
    /// readings of [`TwelveHourTime`](TimeExpression::TwelveHourTime) and the
    /// morning reading of [`TwelveHourToday`](TimeExpression::TwelveHourToday).
    Time(Time),
    /// A calendar date (e.g., "15/03/2024", "31-12-2025")
    Date(StandardDate),
    /// A day with a specific time (e.g., "tomorrow at 3:30 pm")
    ///
    /// On today, where a fall-back fold repeats the wall time and its first
    /// pass is over, the second pass counts while that is still ahead (as for
    /// [`Time`](TimeExpression::Time)).
    DayTime(DayTime),
    /// A short way into the future, clamped so it cannot leave today
    /// (e.g., "later today").
    ///
    /// Resolves to `now + 2h`, clamped to the last instant of the local day:
    /// one nanosecond before the next local day begins, `23:59:59.999999999` on
    /// an ordinary day. It is never earlier than now. At the end of the
    /// backend's range, where the next local day cannot be represented, both
    /// backends clamp to the last instant they can represent instead.
    /// `JiffProvider` fails with `OutOfRange` only in the rare zone
    /// where that instant reads as an earlier local date than now.
    LaterToday,
    /// A time read on the 12-hour clock with no morning or afternoon given
    /// (e.g. German "halb acht", "Viertel nach zwölf").
    ///
    /// `hour` is the hour as on a clock face, 1-12, and `meridiem` is `None`:
    /// "halb acht" is 7:30, "halb eins" 12:30. Resolves to whichever of the
    /// a.m. reading (`hour % 12`) and the p.m. reading (12 hours later) comes
    /// next, each taken as a bare [`Time`](TimeExpression::Time) would be:
    /// "halb acht" asked at 10:00 is 19:30 today, asked at 06:00 07:30 today.
    TwelveHourTime(Time),
    /// A 12-hour time said with "today" (German "heute um halb acht"); it
    /// never leaves today.
    ///
    /// `hour` is 1-12 as in [`TwelveHourTime`](TimeExpression::TwelveHourTime).
    /// Resolves to today's a.m. reading if it has not passed yet, otherwise
    /// to today's p.m. reading, even once that has passed too: "heute um halb
    /// acht" is 07:30 at 06:00, 19:30 at 10:00 and still 19:30 at 21:00.
    /// Where a fall-back fold repeats a reading's wall time, its second pass
    /// counts while that is still ahead.
    TwelveHourToday(Time),
    /// Two relative amounts in the same direction, applied one after the
    /// other, the larger unit first (e.g. German "in 2,5 Tagen" = 2 days,
    /// then 12 hours; "in 3 Stunden und 20 Minuten").
    ///
    /// Each part resolves exactly as [`Relative`](TimeExpression::Relative)
    /// does, from the result of the one before, so a day part keeps the
    /// wall-clock time and an hour part counts elapsed time: across a
    /// daylight-saving change, "in 2,5 Tagen" lands 12 wall-clock hours after
    /// "in 2 Tagen". The parsers produce this only when one amount cannot say
    /// it; anything a single unit holds stays `Relative` (German "in einem
    /// Jahr und 6 Monaten" is 18 months, "in einer Woche und 3 Tagen" 10
    /// days).
    RelativeSum([RelativeTime; 2]),
    /// A day and month without a year (e.g. German "am 1. März", "15.03.",
    /// "am ersten März um 14 Uhr"), optionally with a time on the 24-hour
    /// clock.
    ///
    /// Resolves to the next occurrence: this year's date if it is today or
    /// later, otherwise next year's. With a time, a date that is today counts
    /// only while the time has not passed (or, in a fall-back fold, while its
    /// second pass has not). 29 February resolves to the next
    /// year that has it. Without a time it is local midnight, like
    /// [`Date`](TimeExpression::Date).
    YearlessDate {
        /// Day of month (1-31)
        day: u8,
        /// Month (1-12)
        month: u8,
        /// The time on that date, if one was given
        time: Option<Time>,
    },
}

/// Represents a time relative to the current moment.
///
/// Day, week, month and year amounts move the local calendar date and keep
/// the wall-clock time; a result that a daylight-saving gap skips moves
/// forward by the gap's width, as in both backends. Where a zone skipped a
/// whole calendar day (`Pacific/Apia` on 2011-12-30), that forward shift can
/// make `1 day ago` land on now and `yesterday` on today; both backends agree
/// on this.
///
/// # Examples
///
/// ```
/// use temps_core::{RelativeTime, TimeUnit, Direction};
///
/// // "in 5 minutes"
/// let future = RelativeTime {
///     amount: 5,
///     unit: TimeUnit::Minute,
///     direction: Direction::Future,
/// };
///
/// // "3 days ago"
/// let past = RelativeTime {
///     amount: 3,
///     unit: TimeUnit::Day,
///     direction: Direction::Past,
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct RelativeTime {
    /// The numeric amount (e.g., 5 in "5 minutes")
    pub amount: i64,
    /// The time unit (second, minute, hour, etc.)
    pub unit: TimeUnit,
    /// Whether this is in the past or future
    pub direction: Direction,
}

/// Represents an absolute date and time.
///
/// This type can represent various levels of precision, from just a date
/// to a full timestamp with timezone and nanosecond precision.
///
/// # Examples
///
/// ```
/// use temps_core::{AbsoluteTime, Timezone};
///
/// // Date only: "2024-01-15"
/// let date_only = AbsoluteTime {
///     year: 2024,
///     month: 1,
///     day: 15,
///     hour: None,
///     minute: None,
///     second: None,
///     nanosecond: None,
///     timezone: None,
/// };
///
/// // Full timestamp: "2024-01-15T14:30:00Z"
/// let full_timestamp = AbsoluteTime {
///     year: 2024,
///     month: 1,
///     day: 15,
///     hour: Some(14),
///     minute: Some(30),
///     second: Some(0),
///     nanosecond: None,
///     timezone: Some(Timezone::Utc),
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct AbsoluteTime {
    /// The year (e.g., 2024)
    pub year: u16,
    /// The month (1-12)
    pub month: u8,
    /// The day of month (1-31)
    pub day: u8,
    /// The hour (0-23), if specified
    pub hour: Option<u8>,
    /// The minute (0-59), if specified
    pub minute: Option<u8>,
    /// The second (0-59), if specified
    pub second: Option<u8>,
    /// The nanosecond (0-999999999), if specified
    pub nanosecond: Option<u32>,
    /// The timezone, if specified
    pub timezone: Option<Timezone>,
}

/// Represents a timezone specification.
///
/// # Examples
///
/// ```
/// use temps_core::Timezone;
///
/// // UTC timezone ("Z")
/// let utc = Timezone::Utc;
///
/// // Offset timezone ("+02:00")
/// let offset = Timezone::Offset { total_minutes: 120 };
///
/// // Negative offset ("-05:30")
/// let negative = Timezone::Offset { total_minutes: -330 };
///
/// // Negative sub-hour offset ("-00:30")
/// let half_hour_west = Timezone::Offset { total_minutes: -30 };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum Timezone {
    /// UTC timezone (represented as "Z" in ISO format)
    Utc,
    /// Timezone offset from UTC, in minutes east of UTC.
    ///
    /// A single signed field so that negative sub-hour offsets such as
    /// `-00:30` are representable; a split hour/minute pair cannot carry the
    /// sign when the hour component is zero.
    Offset {
        /// Offset from UTC in minutes, from -720 (-12:00) to +840 (+14:00)
        total_minutes: i16,
    },
}

/// Represents a reference to a specific day.
///
/// # Examples
///
/// ```
/// use temps_core::{DayReference, Weekday, WeekdayModifier};
///
/// // "today"
/// let today = DayReference::Today;
///
/// // "next Monday"
/// let next_monday = DayReference::Weekday {
///     day: Weekday::Monday,
///     modifier: Some(WeekdayModifier::Next),
/// };
///
/// // "Friday" (upcoming Friday)
/// let friday = DayReference::Weekday {
///     day: Weekday::Friday,
///     modifier: None,
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum DayReference {
    /// Today's date
    Today,
    /// Yesterday's date
    Yesterday,
    /// Tomorrow's date
    Tomorrow,
    /// The day before yesterday's date
    DayBeforeYesterday,
    /// Day after tomorrow's date
    DayAfterTomorrow,
    /// A specific weekday
    Weekday {
        /// The day of the week
        day: Weekday,
        /// Optional modifier (next/last)
        modifier: Option<WeekdayModifier>,
    },
    /// The calendar day this many days from today, negative for the past
    /// (e.g. German "heute in einer Woche" = 7, "morgen in einer Woche" = 8).
    /// A result outside the backend's range is an error.
    DaysFromToday(i32),
    /// The calendar day this many days from today, one fewer when said before
    /// 04:00 local time: counted from the day after the current night rather
    /// than from today's date. German "morgen früh" is `AfterNight(1)`, so at
    /// 01:00 it is the coming morning (today's) and at 10:00 tomorrow's;
    /// "morgen Nacht um 1 Uhr" and "morgen um Mitternacht" are `AfterNight(2)`
    /// (the night and the midnight that end that "morgen"), "morgen in einer
    /// Woche um 8 Uhr" is `AfterNight(8)`; "übermorgen früh" is
    /// `AfterNight(2)`. The German parser gives it for a day counted from
    /// "morgen" or "übermorgen" with a time at or after 04:00, a named part of
    /// the day, or a time that rolls into the next day; bare "morgen" and
    /// "morgen" with an earlier time stay on the calendar
    /// ([`Tomorrow`](DayReference::Tomorrow),
    /// [`DayAfterTomorrow`](DayReference::DayAfterTomorrow),
    /// [`DaysFromToday`](DayReference::DaysFromToday)). A result outside the
    /// backend's range is an error.
    AfterNight(i32),
}

/// Represents a time of day.
///
/// Can represent both 12-hour (with AM/PM) and 24-hour formats.
///
/// # Examples
///
/// ```
/// use temps_core::{Time, Meridiem};
///
/// // "3:30 PM"
/// let afternoon = Time {
///     hour: 3,
///     minute: 30,
///     second: 0,
///     meridiem: Some(Meridiem::PM),
/// };
///
/// // "14:30" (24-hour format)
/// let military = Time {
///     hour: 14,
///     minute: 30,
///     second: 0,
///     meridiem: None,
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct Time {
    /// Hour (0-23 for 24-hour format, 1-12 for 12-hour format)
    pub hour: u8,
    /// Minute (0-59)
    pub minute: u8,
    /// Second (0-59)
    pub second: u8,
    /// AM/PM indicator for 12-hour format
    pub meridiem: Option<Meridiem>,
}

/// Represents a calendar date.
///
/// Used for parsing date formats like "15/03/2024" or "31-12-2025".
///
/// # Examples
///
/// ```
/// use temps_core::StandardDate;
///
/// // "15/03/2024"
/// let date = StandardDate {
///     day: 15,
///     month: 3,
///     year: 2024,
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct StandardDate {
    /// Day of month (1-31)
    pub day: u8,
    /// Month (1-12)
    pub month: u8,
    /// Year (e.g., 2024)
    pub year: u16,
}

/// Represents a combination of a day reference and a specific time.
///
/// Used for expressions like "tomorrow at 3:30 pm" or "next Monday at 9:00 am".
///
/// # Examples
///
/// ```
/// use temps_core::{DayTime, DayReference, Time, Meridiem};
///
/// // "tomorrow at 3:30 pm"
/// let tomorrow_afternoon = DayTime {
///     day: DayReference::Tomorrow,
///     time: Time {
///         hour: 3,
///         minute: 30,
///         second: 0,
///         meridiem: Some(Meridiem::PM),
///     },
/// };
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct DayTime {
    /// The day reference
    pub day: DayReference,
    /// The specific time on that day
    pub time: Time,
}

/// Units of time used in relative expressions.
///
/// # Examples
///
/// ```
/// use temps_core::TimeUnit;
///
/// // Used in expressions like:
/// // "5 seconds", "10 minutes", "2 hours", "3 days",
/// // "1 week", "6 months", "2 years"
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum TimeUnit {
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

/// Direction of time relative to now.
///
/// # Examples
///
/// ```
/// use temps_core::Direction;
///
/// // "5 minutes ago" -> Direction::Past
/// // "in 5 minutes" -> Direction::Future
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum Direction {
    Past,
    Future,
}

/// Days of the week.
///
/// Used in expressions like "next Monday" or "last Friday".
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// Modifiers for weekday references.
///
/// # Examples
///
/// ```
/// use temps_core::WeekdayModifier;
///
/// // "last Monday" -> WeekdayModifier::Last
/// // "next Friday" -> WeekdayModifier::Next
/// // "Monday" (no modifier) -> finds the next occurrence
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum WeekdayModifier {
    Last,
    Next,
    /// The occurrence within the current Monday-to-Sunday week, which may be
    /// in the past (e.g. "this weekend" asked on a Sunday).
    This,
    /// The occurrence within the following Monday-to-Sunday week, i.e. the
    /// [`This`](WeekdayModifier::This) occurrence plus seven days (e.g. "next
    /// weekend", which is never the coming Saturday of the current week).
    NextWeek,
    /// The occurrence after the [`Next`](WeekdayModifier::Next) one, i.e. that
    /// one plus seven days (e.g. German "übernächsten Montag").
    AfterNext,
    /// The occurrence within the previous Monday-to-Sunday week, i.e. the
    /// [`This`](WeekdayModifier::This) occurrence minus seven days (e.g.
    /// German "Freitag letzte Woche").
    LastWeek,
    /// The occurrence within the Monday-to-Sunday week after next, i.e. the
    /// [`This`](WeekdayModifier::This) occurrence plus fourteen days (e.g.
    /// German "übernächste Woche Freitag").
    WeekAfterNext,
    /// The occurrence before the [`Last`](WeekdayModifier::Last) one, i.e.
    /// that one minus seven days (e.g. German "vorletzten Freitag").
    BeforeLast,
    /// The unmodified occurrence (the coming one, today included) plus this
    /// many weeks (e.g. German "Freitag in 2 Wochen" = `InWeeks(2)`).
    InWeeks(u8),
    /// The occurrence within the Monday-to-Sunday week before last, i.e. the
    /// [`This`](WeekdayModifier::This) occurrence minus fourteen days (e.g.
    /// German "vorletzte Woche Freitag").
    WeekBeforeLast,
    /// The occurrence within the Monday-to-Sunday week this many weeks
    /// ahead, i.e. the [`This`](WeekdayModifier::This) occurrence plus seven
    /// days that many times (e.g. German "in 3 Wochen am Freitag" =
    /// `WeeksAhead(3)`; one and two weeks are
    /// [`NextWeek`](WeekdayModifier::NextWeek) and
    /// [`WeekAfterNext`](WeekdayModifier::WeekAfterNext)).
    WeeksAhead(u8),
    /// The [`Next`](WeekdayModifier::Next) occurrence counted from the day
    /// after the current night: said before 04:00 local time, today counts
    /// too. German "Freitagnacht um 2 Uhr" is Saturday 02:00 with this
    /// modifier, so said at Saturday 01:30 it is 30 minutes away rather than
    /// a week.
    AfterNight,
}

/// AM/PM indicator for 12-hour time format.
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum Meridiem {
    AM,
    PM,
}

/// Supported languages for parsing time expressions.
///
/// # Examples
///
/// ```
/// use temps_core::{parse, Language};
///
/// // Parse English
/// let expr = parse("in 5 minutes", Language::English);
///
/// // Parse German
/// let expr = parse("in 5 Minuten", Language::German);
/// ```
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[non_exhaustive]
pub enum Language {
    English,
    German,
}

// ===== Traits =====

/// Trait for implementing time parsing with a specific datetime backend.
///
/// This trait should be implemented by datetime libraries (chrono, jiff, etc.)
/// to provide the actual time calculation logic.
///
/// # Examples
///
/// ```
/// use temps_core::{TimeParser, TimeExpression, Result};
///
/// struct MyTimeParser;
///
/// impl TimeParser for MyTimeParser {
///     type DateTime = String; // Your datetime type
///
///     fn now(&self) -> Self::DateTime {
///         "2024-01-15T14:30:00Z".to_string()
///     }
///
///     fn parse_expression(&self, expr: TimeExpression) -> Result<Self::DateTime> {
///         // Implementation here
///         Ok(self.now())
///     }
/// }
/// ```
pub trait TimeParser {
    /// The datetime type used by this implementation
    type DateTime;

    /// Get the current date and time
    fn now(&self) -> Self::DateTime;

    /// Parse a time expression into a concrete datetime
    ///
    /// # Errors
    ///
    /// Returns `TempsError` if:
    /// - Date calculation results in an invalid date
    /// - Arithmetic overflow occurs
    /// - The backend library returns an error
    fn parse_expression(&self, expr: TimeExpression) -> Result<Self::DateTime>;
}

/// Trait for implementing language-specific parsers.
///
/// This trait is implemented by language modules to provide
/// natural language parsing for different languages.
///
/// # Examples
///
/// ```
/// use temps_core::{LanguageParser, TimeExpression, Result};
///
/// struct MyLanguageParser;
///
/// impl LanguageParser for MyLanguageParser {
///     fn parse(&self, input: &str) -> Result<TimeExpression> {
///         // Parse language-specific input
///         Ok(TimeExpression::Now)
///     }
/// }
/// ```
pub trait LanguageParser {
    /// Parse a natural language time expression
    ///
    /// # Errors
    ///
    /// Returns `TempsError::ParseError` if the input cannot be parsed
    fn parse(&self, input: &str) -> Result<TimeExpression>;
}

// ===== Constants Module =====

pub mod constants {
    //! Common constants used across the temps library

    /// Number of seconds in one minute
    pub const SECONDS_PER_MINUTE: i32 = 60;

    /// Number of days in one week
    pub const DAYS_PER_WEEK: i32 = 7;

    /// Number of months in one year
    pub const MONTHS_PER_YEAR: i32 = 12;
}

// ===== Errors Module =====

pub mod errors {
    //! Common error messages and error handling utilities

    /// The `operation` of a
    /// [`TempsError::ArithmeticOverflow`](crate::TempsError::ArithmeticOverflow):
    /// a relative amount larger than the backend's whole range, so it cannot
    /// be applied from any instant.
    pub const ERR_AMOUNT_OUT_OF_RANGE: &str = "Relative amount is too large to represent as a date";

    /// The `message` of a [`TempsError::OutOfRange`](crate::TempsError::OutOfRange)
    /// for a result outside the backend's range, such as `tomorrow` on the
    /// backend's last date. A backend that can name the step that failed may
    /// report a message of its own.
    ///
    /// ```
    /// use temps_core::{TempsError, errors::ERR_RESULT_OUT_OF_RANGE};
    ///
    /// let err = TempsError::out_of_range(ERR_RESULT_OUT_OF_RANGE);
    /// assert_eq!(
    ///     err.to_string(),
    ///     "Out of range: Result is outside the supported date range"
    /// );
    /// ```
    pub const ERR_RESULT_OUT_OF_RANGE: &str = "Result is outside the supported date range";

    /// Format error message for invalid date with components.
    ///
    /// This is the `Display` of [`TempsError::InvalidDate`](crate::TempsError::InvalidDate).
    ///
    /// ```
    /// use temps_core::errors::format_invalid_date;
    ///
    /// assert_eq!(format_invalid_date(2024, 13, 32), "Invalid date: year=2024, month=13, day=32");
    /// ```
    #[must_use]
    pub fn format_invalid_date(year: u16, month: u8, day: u8) -> String {
        format!("Invalid date: year={year}, month={month}, day={day}")
    }

    /// Format error message for invalid time with components, each field
    /// zero-padded to two digits.
    ///
    /// This is the `Display` of [`TempsError::InvalidTime`](crate::TempsError::InvalidTime).
    ///
    /// ```
    /// use temps_core::errors::format_invalid_time;
    ///
    /// assert_eq!(format_invalid_time(9, 5, 3), "Invalid time: 09:05:03");
    /// ```
    #[must_use]
    pub fn format_invalid_time(hour: u8, minute: u8, second: u8) -> String {
        format!("Invalid time: {hour:02}:{minute:02}:{second:02}")
    }

    /// Format error message for invalid timezone offset
    ///
    /// This is the `Display` of
    /// [`TempsError::InvalidTimezoneOffset`](crate::TempsError::InvalidTimezoneOffset).
    #[must_use]
    pub fn format_invalid_timezone_offset(total_minutes: i16) -> String {
        let sign = if total_minutes < 0 { '-' } else { '+' };
        let magnitude = total_minutes.unsigned_abs();
        format!(
            "Invalid timezone offset: {sign}{:02}:{:02}",
            magnitude / 60,
            magnitude % 60
        )
    }
}

// ===== Time Utils Module =====

pub mod time_utils {
    //! Time conversion and calculation utilities

    use crate::{Meridiem, Timezone, WeekdayModifier, constants::SECONDS_PER_MINUTE};

    /// Convert 12-hour time format to 24-hour format
    ///
    /// # Examples
    /// ```
    /// use temps_core::{Meridiem, time_utils::convert_12_to_24_hour};
    ///
    /// assert_eq!(convert_12_to_24_hour(12, Some(&Meridiem::AM)), 0);  // 12 AM -> 0
    /// assert_eq!(convert_12_to_24_hour(12, Some(&Meridiem::PM)), 12); // 12 PM -> 12
    /// assert_eq!(convert_12_to_24_hour(3, Some(&Meridiem::PM)), 15);  // 3 PM -> 15
    /// assert_eq!(convert_12_to_24_hour(14, None), 14);                // 24-hour format
    /// ```
    #[must_use]
    pub fn convert_12_to_24_hour(hour: u8, meridiem: Option<&Meridiem>) -> u8 {
        match meridiem {
            Some(Meridiem::AM) => {
                if hour == 12 {
                    0
                } else {
                    hour
                }
            }
            Some(Meridiem::PM) => {
                if hour >= 12 {
                    // 12 PM is noon; anything above 12 is not a valid 12-hour
                    // clock hour, so pass it through rather than overflowing.
                    hour
                } else {
                    hour + 12
                }
            }
            None => hour,
        }
    }

    /// Calculate total seconds for a timezone offset
    ///
    /// Uses saturating arithmetic to prevent overflow
    #[must_use]
    pub fn calculate_timezone_offset_seconds(total_minutes: i16) -> i32 {
        i32::from(total_minutes).saturating_mul(SECONDS_PER_MINUTE)
    }

    /// Check whether the date components form a real calendar date.
    #[must_use]
    pub fn is_valid_calendar_date(year: u16, month: u8, day: u8) -> bool {
        let days_in_month = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if is_leap_year(year) => 29,
            2 => 28,
            _ => return false,
        };

        (1..=days_in_month).contains(&day)
    }

    /// Check whether the time components form a valid 24-hour clock time.
    #[must_use]
    pub fn is_valid_24_hour_time(hour: u8, minute: u8, second: u8) -> bool {
        hour <= 23 && minute <= 59 && second <= 59
    }

    /// Check whether time components are valid for either 24-hour or AM/PM notation.
    #[must_use]
    pub fn is_valid_time(hour: u8, minute: u8, second: u8, meridiem: Option<Meridiem>) -> bool {
        match meridiem {
            Some(_) => (1..=12).contains(&hour) && minute <= 59 && second <= 59,
            None => is_valid_24_hour_time(hour, minute, second),
        }
    }

    /// Check whether a timezone offset is in the supported UTC-12:00..=UTC+14:00 range.
    #[must_use]
    pub fn is_valid_timezone_offset(offset: Timezone) -> bool {
        match offset {
            Timezone::Utc => true,
            Timezone::Offset { total_minutes } => (-720..=840).contains(&total_minutes),
        }
    }

    /// The modifier [`calculate_weekday_offset`] should count with, given
    /// whether the local time is `before_dawn` (before 04:00):
    /// [`WeekdayModifier::AfterNight`] then counts today too, so it is no
    /// modifier; anything else is unchanged.
    #[must_use]
    pub fn after_night(
        modifier: Option<WeekdayModifier>,
        before_dawn: bool,
    ) -> Option<WeekdayModifier> {
        match modifier {
            Some(WeekdayModifier::AfterNight) if before_dawn => None,
            other => other,
        }
    }

    /// Calculate the day offset for weekday calculations
    ///
    /// Returns the number of days to add/subtract to reach the target weekday
    ///
    /// # Arguments
    /// * `current_day_offset` - Current weekday as offset from Monday (0-6)
    /// * `target_day_offset` - Target weekday as offset from Monday (0-6)
    /// * `modifier` - Whether to get next, last, or closest occurrence
    #[must_use]
    pub fn calculate_weekday_offset(
        current_day_offset: i64,
        target_day_offset: i64,
        modifier: Option<WeekdayModifier>,
    ) -> i64 {
        let days_diff = target_day_offset - current_day_offset;

        match modifier {
            None => {
                // Get the next occurrence (including today if it matches)
                if days_diff >= 0 {
                    days_diff
                } else {
                    7 + days_diff
                }
            }
            Some(WeekdayModifier::Next) => {
                // Next occurrence (not including today)
                if days_diff > 0 {
                    days_diff
                } else {
                    7 + days_diff
                }
            }
            Some(WeekdayModifier::This) => {
                // Same Monday-to-Sunday week, looking backwards if already passed
                days_diff
            }
            Some(WeekdayModifier::NextWeek) => {
                // Same weekday in the following Monday-to-Sunday week
                days_diff + 7
            }
            Some(WeekdayModifier::LastWeek) => days_diff - 7,
            Some(WeekdayModifier::WeekAfterNext) => days_diff + 14,
            Some(WeekdayModifier::AfterNext) => {
                // The occurrence after the next one
                calculate_weekday_offset(
                    current_day_offset,
                    target_day_offset,
                    Some(WeekdayModifier::Next),
                ) + 7
            }
            Some(WeekdayModifier::Last) => {
                // Previous occurrence (not including today)
                if days_diff < 0 {
                    days_diff
                } else {
                    days_diff - 7
                }
            }
            Some(WeekdayModifier::BeforeLast) => {
                calculate_weekday_offset(
                    current_day_offset,
                    target_day_offset,
                    Some(WeekdayModifier::Last),
                ) - 7
            }
            Some(WeekdayModifier::WeekBeforeLast) => days_diff - 14,
            Some(WeekdayModifier::WeeksAhead(weeks)) => days_diff + 7 * i64::from(weeks),
            // The hour is the backend's to check (before 04:00 it passes no
            // modifier instead); on its own this is the next occurrence.
            Some(WeekdayModifier::AfterNight) => calculate_weekday_offset(
                current_day_offset,
                target_day_offset,
                Some(WeekdayModifier::Next),
            ),
            Some(WeekdayModifier::InWeeks(weeks)) => {
                calculate_weekday_offset(current_day_offset, target_day_offset, None)
                    + 7 * i64::from(weeks)
            }
        }
    }

    #[must_use]
    fn is_leap_year(year: u16) -> bool {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    }
}

/// Test helper: lex `$input`, run `$parser` over the whole of it — up to
/// `end()`, as the top-level grammar does — and yield `Option<Output>`.
///
/// A macro rather than a function because the input type
/// [`common::token_stream`] returns is opaque, so a caller cannot name it in a
/// `where` clause. Defined here, ahead of the modules, so that the grammar
/// modules' own tests can run individual rules with it.
#[cfg(test)]
macro_rules! run {
    ($input:expr, $parser:expr) => {{
        let input: &str = $input;
        let tokens = $crate::lexer::lex(input);
        ::chumsky::Parser::parse(
            &::chumsky::Parser::then_ignore($parser, ::chumsky::prelude::end()),
            $crate::common::token_stream(input, &tokens),
        )
        .into_result()
        .ok()
    }};
}

// ===== Common Parsing Module =====

/// Common parsing utilities shared across language implementations.
///
/// Internal: shared with the language parsers and their tests; not covered by semver.
///
/// Every parser here consumes [`Token`](crate::lexer::Token)s produced by
/// [`lex`](crate::lexer::lex) rather than characters. Lexing first is what
/// makes keyword matching *whole-word* matching: `word_ci("day")` compares the
/// entire `Word("days")` slice and fails, where the old character-level
/// `keyword_ci("day")` matched the prefix and needed a hand-rolled word-boundary
/// assertion plus longest-first ordering to stay correct.
///
/// # Writing a parser against this module
///
/// Parsers are generic over the input so they compose with whatever concrete
/// token stream the caller builds:
///
/// ```
/// use chumsky::prelude::*;
/// use temps_core::common::{ParserError, TokenInput, word_ci};
///
/// fn now_expr<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
/// where
///     I: TokenInput<'t, 's>,
/// {
///     word_ci("now")
/// }
/// ```
///
/// and are driven by lexing the source and mapping the token slice into an
/// input:
///
/// ```
/// use chumsky::prelude::*;
/// use temps_core::{common::{token_stream, word_ci}, lexer::lex};
///
/// let input = "now";
/// let tokens = lex(input);
/// let result = word_ci("now")
///     .then_ignore(end())
///     .parse(token_stream(input, &tokens))
///     .into_result();
/// assert!(result.is_ok());
/// ```
#[doc(hidden)]
pub mod common {
    use super::{AbsoluteTime, TimeExpression, Timezone, time_utils};
    use crate::lexer::{Token, lex};
    use chumsky::{input::ValueInput, prelude::*};

    /// The error type used throughout the parsers.
    ///
    /// `'t` is the lifetime of the token slice being parsed; `'s` is the
    /// lifetime of the source string those tokens borrow their slices from.
    /// `'s` always outlives `'t`.
    pub type ParserError<'t, 's> = extra::Err<Rich<'t, Token<'s>>>;

    /// The input bound every parser in this module is generic over.
    ///
    /// This is a blanket-implemented convenience for
    /// `ValueInput<'t, Token = Token<'s>, Span = SimpleSpan>`, which is what
    /// [`token_stream`] produces. Written out in a `where` clause on every
    /// parser function that bound is most of the signature; naming it keeps the
    /// grammar readable.
    pub trait TokenInput<'t, 's>: ValueInput<'t, Token = Token<'s>, Span = SimpleSpan> {}

    impl<'t, 's, I> TokenInput<'t, 's> for I where
        I: ValueInput<'t, Token = Token<'s>, Span = SimpleSpan>
    {
    }

    /// A boxed token parser.
    ///
    /// Needed wherever a homogeneous collection of parsers is required — most
    /// notably when a multi-token phrase (see [`phrase_ci`]) folds a phrase's tokens into a single parser.
    pub type BoxedParser<'t, 's, I, O> = chumsky::Boxed<'t, 't, I, O, ParserError<'t, 's>>;

    /// Turn a source string and its lexed tokens into a parser input.
    ///
    /// The end-of-input span is `source.len()..source.len()` so that an error
    /// at the end of the input still carries a byte offset the diagnostics
    /// layer can translate.
    ///
    /// ```
    /// use temps_core::{common::token_stream, lexer::lex};
    ///
    /// let input = "in 5 minutes";
    /// let tokens = lex(input);
    /// let stream = token_stream(input, &tokens);
    /// ```
    pub fn token_stream<'t, 's: 't>(
        source: &'s str,
        tokens: &'t [(Token<'s>, SimpleSpan)],
    ) -> impl TokenInput<'t, 's> {
        let eoi = SimpleSpan::from(source.len()..source.len());
        tokens.map(eoi, |(token, span)| (token, span))
    }

    // ----- Whitespace and punctuation -----

    /// Match exactly one [`Token::Space`].
    ///
    /// Whitespace is a token rather than something skipped implicitly because
    /// `5 minutes` is a time expression and `5minutes` is not. A `Space` token
    /// stands for a whole run of whitespace, so this also covers the repeated
    /// `one_of(" \t\n\r").at_least(1)` the character-level grammar used.
    pub fn space<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        just(Token::Space).ignored().labelled("whitespace")
    }

    /// Match an optional [`Token::Space`].
    ///
    /// The token-level replacement for `text::whitespace()`. Combine it with
    /// [`Parser::padded_by`] to replace a top-level `.padded()`.
    pub fn opt_space<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        just(Token::Space).labelled("whitespace").or_not().ignored()
    }

    /// Match a single punctuation character, e.g. `punct(':')`.
    ///
    /// The lexer emits every character that is not alphabetic, an ASCII digit
    /// or whitespace as its own [`Token::Punct`], so this is the token-level
    /// `just(':')`. Combining marks are the exception both ways. A mark that
    /// continues a word, such as the U+0308 of a decomposed `u\u{308}`, stays
    /// inside that [`Token::Word`] and never reaches `punct`. A mark that
    /// follows no word is a `Punct` like any other, even one that Unicode
    /// calls alphabetic, such as U+036F.
    pub fn punct<'t, 's: 't, I>(c: char) -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        just(Token::Punct(c)).ignored()
    }

    // ----- Words -----

    /// Match a whole [`Token::Word`] against `target`, case-insensitively.
    ///
    /// The comparison is Unicode-aware (`char::to_lowercase`), not
    /// `eq_ignore_ascii_case`, because German keywords contain umlauts:
    /// `word_ci("nächsten")` must accept `Nächsten`.
    ///
    /// Matching is whole-slice: `word_ci("day")` never matches `days`, and
    /// `word_ci("m")` never matches `min`, whatever order alternatives appear
    /// in. Use [`phrase_ci`] for anything containing a space or punctuation.
    ///
    /// A decomposed (NFD) umlaut — `a`, `o` or `u` (or a capital) followed by
    /// U+0308 COMBINING DIAERESIS — compares equal to its precomposed letter,
    /// so `word_ci("nächsten")` also accepts `na\u{308}chsten`. No other
    /// normalisation is applied; `ß` has no decomposition to fold.
    pub fn word_ci<'t, 's: 't, I>(
        target: &'static str,
    ) -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Word(word) if eq_ignore_case(word, target) => () }.labelled(target)
    }

    /// Match a whole [`Token::Word`] against `target`, case-**sensitively**.
    ///
    /// For languages where capitalisation carries meaning — German nouns
    /// (`Tagen`, `Montag`) and the ISO 8601 `T` and `Z` designators.
    ///
    /// Like [`word_ci`], a decomposed umlaut compares equal to its
    /// precomposed letter: `word_cs("fünf")` accepts `fu\u{308}nf`, and still
    /// rejects `Fünf` however it is encoded.
    pub fn word_cs<'t, 's: 't, I>(
        target: &'static str,
    ) -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Word(word) if composed(word).eq(composed(target)) => () }.labelled(target)
    }

    /// Compare two strings for equality under Unicode simple lowercase folding,
    /// after [`composed`].
    pub(crate) fn eq_ignore_case(a: &str, b: &str) -> bool {
        composed(a)
            .flat_map(char::to_lowercase)
            .eq(composed(b).flat_map(char::to_lowercase))
    }

    /// The characters of `s`, with every decomposed German umlaut composed into
    /// its precomposed letter: `a`/`o`/`u`/`A`/`O`/`U` directly followed by
    /// U+0308 COMBINING DIAERESIS become `ä`/`ö`/`ü`/`Ä`/`Ö`/`Ü`.
    ///
    /// The lexer keeps such a mark inside its word, so this is all it takes for
    /// NFD input to match the keyword tables, whose only non-ASCII letters are
    /// those umlauts. It is deliberately not a general NFC pass, which would
    /// need Unicode tables this crate does not carry.
    pub(crate) fn composed(s: &str) -> impl Iterator<Item = char> + '_ {
        const COMBINING_DIAERESIS: char = '\u{308}';
        let mut chars = s.chars().peekable();
        std::iter::from_fn(move || {
            let c = chars.next()?;
            let umlaut = match c {
                'a' => 'ä',
                'o' => 'ö',
                'u' => 'ü',
                'A' => 'Ä',
                'O' => 'Ö',
                'U' => 'Ü',
                _ => return Some(c),
            };
            Some(if chars.next_if_eq(&COMBINING_DIAERESIS).is_some() {
                umlaut
            } else {
                c
            })
        })
    }

    // ----- Phrases -----

    /// Match a multi-token phrase case-insensitively, e.g.
    /// `phrase_ci("day after tomorrow")` or `phrase_ci("a.m.")`.
    ///
    /// `target` is lexed with the very same [`lex`] the input goes through, and
    /// the resulting tokens are matched in sequence. A space in `target`
    /// therefore requires a [`Token::Space`] in the input (one whitespace run,
    /// of any width), and punctuation matches punctuation.
    ///
    /// A single-word `target` is simply [`word_ci`], so this is always the safe
    /// choice when the phrase is built from a table of keywords.
    ///
    /// # Panics
    ///
    /// Panics, when the parser is built rather than when it runs, if `target`
    /// is empty: it lexes to no tokens, so there is nothing to match. (Unlike
    /// [`word_ci`]`("")`, which builds a parser that simply never matches.) A
    /// whitespace-only `target` is not empty; it lexes to one
    /// [`Token::Space`].
    pub fn phrase_ci<'t, 's: 't, I>(
        target: &'static str,
    ) -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        phrase(target, Case::Insensitive)
    }

    /// Case-sensitive counterpart of [`phrase_ci`].
    ///
    /// # Panics
    ///
    /// Panics, when the parser is built, if `target` is empty, exactly like
    /// [`phrase_ci`].
    pub fn phrase_cs<'t, 's: 't, I>(
        target: &'static str,
    ) -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        phrase(target, Case::Sensitive)
    }

    /// Build a case-insensitive alternation over `(phrase, value)` pairs,
    /// trying the phrase with the most tokens first.
    ///
    /// Tokenising removes *sub-word* shadowing but not *phrase-prefix*
    /// shadowing: `choice` still commits to the first alternative that
    /// succeeds, so `"a"` listed before `"a couple of"` would consume the `a`
    /// of `a couple of days ago`, leave `couple` behind, and doom the enclosing
    /// rule. Sorting here makes the source order of the table irrelevant
    /// instead of load-bearing.
    ///
    /// # Panics
    ///
    /// Panics, when the parser is built, if `pairs` is empty or if any phrase
    /// in it is empty (see [`phrase_ci`]).
    pub fn phrases_ci<'t, 's: 't, I, T>(
        pairs: impl IntoIterator<Item = (&'static str, T)>,
    ) -> impl Parser<'t, I, T, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
        T: Clone + 't,
    {
        phrase_alternation(pairs, Case::Insensitive)
    }

    /// Case-sensitive counterpart of [`phrases_ci`].
    ///
    /// # Panics
    ///
    /// Panics, when the parser is built, if `pairs` is empty or if any phrase
    /// in it is empty (see [`phrase_ci`]).
    pub fn phrases_cs<'t, 's: 't, I, T>(
        pairs: impl IntoIterator<Item = (&'static str, T)>,
    ) -> impl Parser<'t, I, T, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
        T: Clone + 't,
    {
        phrase_alternation(pairs, Case::Sensitive)
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Case {
        Sensitive,
        Insensitive,
    }

    /// Match one token of a lexed phrase pattern.
    fn pattern_token<'t, 's: 't, I>(token: Token<'static>, case: Case) -> BoxedParser<'t, 's, I, ()>
    where
        I: TokenInput<'t, 's>,
    {
        match token {
            Token::Word(word) => match case {
                Case::Sensitive => word_cs(word).boxed(),
                Case::Insensitive => word_ci(word).boxed(),
            },
            Token::Number(digits) => {
                select! { Token::Number(found) if found == digits => () }.boxed()
            }
            Token::Punct(c) => punct(c).boxed(),
            Token::Space => space().boxed(),
        }
    }

    /// Lex `target` and match its tokens in sequence.
    fn phrase<'t, 's: 't, I>(target: &'static str, case: Case) -> BoxedParser<'t, 's, I, ()>
    where
        I: TokenInput<'t, 's>,
    {
        lexed_phrase(target, lex(target), case)
    }

    /// Match `tokens`, the result of `lex(target)`, in sequence.
    fn lexed_phrase<'t, 's: 't, I>(
        target: &'static str,
        tokens: Vec<(Token<'static>, SimpleSpan)>,
        case: Case,
    ) -> BoxedParser<'t, 's, I, ()>
    where
        I: TokenInput<'t, 's>,
    {
        let mut tokens = tokens.into_iter().map(|(token, _)| token);
        let first = tokens.next().expect("phrase must be non-empty");
        let mut parser = pattern_token(first, case);
        for token in tokens {
            parser = parser.then_ignore(pattern_token(token, case)).boxed();
        }
        parser.labelled(target).boxed()
    }

    fn phrase_alternation<'t, 's: 't, I, T>(
        pairs: impl IntoIterator<Item = (&'static str, T)>,
        case: Case,
    ) -> BoxedParser<'t, 's, I, T>
    where
        I: TokenInput<'t, 's>,
        T: Clone + 't,
    {
        // Most tokens first; character count breaks ties so the ordering is
        // total and deterministic. Each phrase is lexed, and its key computed,
        // once per entry rather than once per comparison: this runs on every
        // `parse` call, and lexing inside the sort key used to be over half of
        // a parse's cost.
        let mut pairs: Vec<_> = pairs
            .into_iter()
            .map(|(phrase, value)| {
                let tokens = lex(phrase);
                let key = std::cmp::Reverse((tokens.len(), phrase.chars().count()));
                (key, phrase, tokens, value)
            })
            .collect();
        pairs.sort_by_key(|(key, ..)| *key);

        let mut pairs = pairs
            .into_iter()
            .map(|(_, phrase, tokens, value)| (phrase, tokens, value));
        let (first_phrase, first_tokens, first_value) =
            pairs.next().expect("phrase set must be non-empty");
        let mut parser = lexed_phrase(first_phrase, first_tokens, case)
            .to(first_value)
            .boxed();
        for (pattern, tokens, value) in pairs {
            parser = parser
                .or(lexed_phrase(pattern, tokens, case).to(value))
                .boxed();
        }
        parser
    }

    // ----- Numbers -----

    /// Parse a [`Token::Number`] of any width as an `i64`.
    ///
    /// A number too large for an `i64` is reported through `validate`, so the
    /// message survives the `.labelled(...)` of any enclosing rule: a label
    /// replaces a primary error's reason, and a custom reason has no `found`
    /// token, which would then read as "found end of input".
    pub fn digit_number<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Number(digits) => digits }
            .labelled("number")
            .validate(|digits: &str, extra, emitter| {
                digits.parse::<i64>().unwrap_or_else(|_| {
                    emitter.emit(Rich::custom(extra.span(), "number too large"));
                    0
                })
            })
    }

    /// Parse a 1 or 2 digit [`Token::Number`] as a `u8`.
    ///
    /// For the fields people write with or without a leading zero: a clock
    /// hour (`9:45`, `3 pm`) and the day and month of a dotted or slashed date
    /// (`1.12.2023`, `1/1/2023`). A field that is always two digits wide — a
    /// clock minute or second, any ISO 8601 field — takes
    /// [`exactly_two_digit_number`] instead.
    ///
    /// The width check is what makes `123:45` fail: the lexer produces a single
    /// `Number("123")` token, which cannot be split into `12` plus a leftover
    /// `3`, so no alternative can quietly consume part of it.
    pub fn two_digit_number<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Number(digits) if matches!(digits.len(), 1 | 2) => digits }
            .try_map(|digits: &str, span| {
                digits
                    .parse::<u8>()
                    .map_err(|e| Rich::custom(span, e.to_string()))
            })
            .labelled("number")
    }

    /// Parse an exactly-2-digit [`Token::Number`] as a `u8`.
    ///
    /// For fixed-width fields: the minute and second of a clock time, and the
    /// month, day, hour, minute, second and offset fields of ISO 8601. `10:5`
    /// is rejected rather than read as `10:05` — `10:50` may have been meant —
    /// and `2024-1-5` is not ISO 8601.
    pub fn exactly_two_digit_number<'t, 's: 't, I>()
    -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Number(digits) if digits.len() == 2 => digits }
            .try_map(|digits: &str, span| {
                digits
                    .parse::<u8>()
                    .map_err(|e| Rich::custom(span, e.to_string()))
            })
            .labelled("2-digit number")
    }

    /// Parse an exactly-4-digit [`Token::Number`] as a `u16`.
    pub fn four_digit_number<'t, 's: 't, I>() -> impl Parser<'t, I, u16, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Number(digits) if digits.len() == 4 => digits }
            .try_map(|digits: &str, span| {
                digits
                    .parse::<u16>()
                    .map_err(|e| Rich::custom(span, e.to_string()))
            })
            .labelled("4-digit year")
    }

    // ----- ISO 8601 -----

    fn offset_timezone<'t, 's: 't, I>() -> impl Parser<'t, I, Timezone, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Punct(sign) if sign == '+' || sign == '-' => sign }
            .then(exactly_two_digit_number())
            .then(punct(':').ignore_then(exactly_two_digit_number()).or_not())
            .try_map(|((sign, hours), minutes), span| {
                let minutes = minutes.unwrap_or(0);
                if minutes > 59 {
                    return Err(Rich::custom(span, "timezone minute offset out of range"));
                }
                let magnitude = i16::from(hours)
                    .checked_mul(60)
                    .and_then(|h| h.checked_add(i16::from(minutes)))
                    .ok_or_else(|| Rich::custom(span, "timezone hour offset out of range"))?;
                let total_minutes = if sign == '+' { magnitude } else { -magnitude };
                let offset = Timezone::Offset { total_minutes };

                if time_utils::is_valid_timezone_offset(offset) {
                    Ok(offset)
                } else {
                    Err(Rich::custom(span, "invalid timezone offset"))
                }
            })
    }

    fn timezone<'t, 's: 't, I>() -> impl Parser<'t, I, Timezone, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        // `Z` is a designator, not a word to be case-folded: `z` is not UTC.
        choice((word_cs("Z").to(Timezone::Utc), offset_timezone()))
    }

    fn fractional_seconds<'t, 's: 't, I>() -> impl Parser<'t, I, u32, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        select! { Token::Number(digits) => digits }.try_map(|s: &str, span| {
            let fraction = if s.len() > 9 { &s[..9] } else { s };
            let parsed: u32 = fraction
                .parse()
                .map_err(|e: std::num::ParseIntError| Rich::custom(span, e.to_string()))?;
            let fraction_len =
                u32::try_from(fraction.len()).expect("fraction length is capped at 9 digits");
            Ok(parsed * 10_u32.pow(9 - fraction_len))
        })
    }

    /// Parse ISO 8601 datetime format.
    ///
    /// Supports:
    /// - Date only: `2024-01-15`
    /// - Date and time: `2024-01-15T14:30:00`
    /// - With timezone: `2024-01-15T14:30:00Z`
    /// - With offset: `2024-01-15T14:30:00+02:00`
    /// - With fractional seconds: `2024-01-15T14:30:00.123Z`
    ///
    /// Every field after the year is exactly two digits wide, as ISO 8601
    /// requires: `2024-1-5`, `2024-01-15T9:30` and `+2` are rejected.
    pub fn iso_datetime<'t, 's: 't, I>()
    -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
    where
        I: TokenInput<'t, 's>,
    {
        let date = four_digit_number()
            .then_ignore(punct('-'))
            .then(exactly_two_digit_number())
            .then_ignore(punct('-'))
            .then(exactly_two_digit_number())
            .validate(|((year, month), day), extra, emitter| {
                if !time_utils::is_valid_calendar_date(year, month, day) {
                    emitter.emit(Rich::custom(extra.span(), "invalid calendar date"));
                }
                (year, month, day)
            });

        // The date/time separator is either the ISO `T` designator — lexed as a
        // one-letter word between two numbers — or a space.
        let separator = choice((word_cs("T"), space()));

        let time = separator
            .ignore_then(exactly_two_digit_number())
            .then_ignore(punct(':'))
            .then(exactly_two_digit_number())
            .then(
                punct(':')
                    .ignore_then(exactly_two_digit_number())
                    .then(punct('.').ignore_then(fractional_seconds()).or_not())
                    .or_not(),
            )
            .then(timezone().or_not())
            .validate(|(((hour, minute), sec_part), tz), extra, emitter| {
                let second = sec_part.as_ref().map_or(0, |(s, _)| *s);
                if !time_utils::is_valid_24_hour_time(hour, minute, second) {
                    emitter.emit(Rich::custom(extra.span(), "invalid time"));
                }
                (hour, minute, sec_part, tz)
            });

        date.then(time.or_not())
            .map(|((year, month, day), time_opt)| match time_opt {
                Some((h, m, sec_part, tz)) => {
                    let (second, nanosecond) = match sec_part {
                        Some((s, frac)) => (Some(s), frac),
                        None => (None, None),
                    };
                    TimeExpression::Absolute(AbsoluteTime {
                        year,
                        month,
                        day,
                        hour: Some(h),
                        minute: Some(m),
                        second,
                        nanosecond,
                        timezone: tz,
                    })
                }
                None => TimeExpression::Absolute(AbsoluteTime {
                    year,
                    month,
                    day,
                    hour: None,
                    minute: None,
                    second: None,
                    nanosecond: None,
                    timezone: None,
                }),
            })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn word_ci_matches_whole_words_only() {
            assert!(run!("day", word_ci("day")).is_some());
            assert!(run!("DAY", word_ci("day")).is_some());
            // The bug the lexer exists to prevent: `day` inside `days`.
            assert!(run!("days", word_ci("day")).is_none());
            assert!(run!("min", word_ci("m")).is_none());
        }

        #[test]
        fn word_ci_folds_umlauts() {
            assert!(run!("nächsten", word_ci("nächsten")).is_some());
            assert!(run!("Nächsten", word_ci("nächsten")).is_some());
            assert!(run!("NÄCHSTEN", word_ci("nächsten")).is_some());
        }

        #[test]
        fn word_cs_respects_case() {
            assert!(run!("Montag", word_cs("Montag")).is_some());
            assert!(run!("montag", word_cs("Montag")).is_none());
        }

        /// NFD spells `ä` as `a` + U+0308 COMBINING DIAERESIS; keyword
        /// matching composes it back, in either case mode, without loosening
        /// the case rules or accepting any other mark.
        #[test]
        fn keywords_match_decomposed_umlauts() {
            assert!(run!("na\u{308}chsten", word_ci("nächsten")).is_some());
            assert!(run!("NA\u{308}CHSTEN", word_ci("nächsten")).is_some());
            assert!(run!("u\u{308}bermorgen", word_ci("übermorgen")).is_some());
            assert!(run!("fu\u{308}nf", word_cs("fünf")).is_some());
            assert!(run!("Fu\u{308}nf", word_cs("fünf")).is_none());
            // Only the diaeresis composes into these letters.
            assert!(run!("fu\u{301}nf", word_cs("fünf")).is_none());
            assert!(run!("fu\u{308}\u{308}nf", word_cs("fünf")).is_none());
            // ASCII keywords are untouched by the composition.
            assert!(run!("tomorrow", word_ci("tomorrow")).is_some());
            assert!(run!("o\u{308}", word_ci("o")).is_none());
        }

        #[test]
        fn phrases_span_spaces_and_punctuation() {
            assert!(run!("day after tomorrow", phrase_ci("day after tomorrow")).is_some());
            assert!(run!("A.M.", phrase_ci("a.m.")).is_some());
            assert!(run!("day after", phrase_ci("day after tomorrow")).is_none());
            // No implicit whitespace: the phrase's space is a real token.
            assert!(run!("halfpast", phrase_ci("half past")).is_none());
        }

        #[test]
        fn phrase_alternation_prefers_the_longer_phrase() {
            let pairs = || [("a", 1i64), ("a couple of", 2), ("a few", 3)];
            assert_eq!(run!("a couple of", phrases_ci(pairs())), Some(2));
            assert_eq!(run!("a few", phrases_ci(pairs())), Some(3));
            assert_eq!(run!("a", phrases_ci(pairs())), Some(1));
        }

        #[test]
        fn number_widths_are_enforced() {
            assert_eq!(run!("7", two_digit_number()), Some(7));
            assert_eq!(run!("07", two_digit_number()), Some(7));
            // A 3-digit number is one token and cannot be truncated to two.
            assert_eq!(run!("123", two_digit_number()), None);
            // A fixed-width field takes neither a short nor a long token.
            assert_eq!(run!("07", exactly_two_digit_number()), Some(7));
            assert_eq!(run!("7", exactly_two_digit_number()), None);
            assert_eq!(run!("007", exactly_two_digit_number()), None);
            assert_eq!(run!("2024", four_digit_number()), Some(2024));
            assert_eq!(run!("204", four_digit_number()), None);
            assert_eq!(run!("12345", digit_number()), Some(12345));
        }

        #[test]
        fn iso_datetime_round_trips() {
            let expected = TimeExpression::Absolute(AbsoluteTime {
                year: 2024,
                month: 1,
                day: 15,
                hour: Some(14),
                minute: Some(30),
                second: Some(0),
                nanosecond: None,
                timezone: Some(Timezone::Utc),
            });
            assert_eq!(run!("2024-01-15T14:30:00Z", iso_datetime()), Some(expected));

            assert_eq!(
                run!("2024-01-15T14:30:00-00:30", iso_datetime()),
                Some(TimeExpression::Absolute(AbsoluteTime {
                    year: 2024,
                    month: 1,
                    day: 15,
                    hour: Some(14),
                    minute: Some(30),
                    second: Some(0),
                    nanosecond: None,
                    timezone: Some(Timezone::Offset { total_minutes: -30 }),
                }))
            );

            // Invalid calendar date and invalid clock time are both rejected.
            assert!(run!("2024-02-30", iso_datetime()).is_none());
            assert!(run!("2024-01-15T25:00", iso_datetime()).is_none());
        }

        /// `tomorrow` and `tomorrow morning` as sibling alternatives, the
        /// shorter first — the shape left-factoring replaces.
        fn unfactored_day<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
        where
            I: TokenInput<'t, 's>,
        {
            choice((
                word_ci("tomorrow").to(1),
                word_ci("tomorrow")
                    .then(space())
                    .then(word_ci("morning"))
                    .to(2),
            ))
        }

        /// The same two readings, left-factored: the shared prefix once, the
        /// rest as an optional tail.
        fn factored_day<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
        where
            I: TokenInput<'t, 's>,
        {
            word_ci("tomorrow")
                .ignore_then(space().ignore_then(word_ci("morning")).or_not())
                .map(|morning| if morning.is_some() { 2 } else { 1 })
        }

        /// Why the grammar is left-factored at all: `choice` commits to the
        /// first alternative that succeeds, so the bare `tomorrow` wins,
        /// strands `morning`, and `end()` rejects the input. This pins the
        /// chumsky behaviour on a toy pair; the real left-factored rules are
        /// pinned by the tests in `language::english` and `language::german`,
        /// which fail if any of those rules is un-factored.
        #[test]
        fn choice_commits_to_the_first_success_so_shared_prefixes_are_factored() {
            assert_eq!(run!("tomorrow", unfactored_day()), Some(1));
            assert_eq!(
                run!("tomorrow morning", unfactored_day()),
                None,
                "the shorter sibling shadows the longer one"
            );

            assert_eq!(run!("tomorrow", factored_day()), Some(1));
            assert_eq!(run!("tomorrow morning", factored_day()), Some(2));
        }

        #[test]
        #[should_panic(expected = "phrase must be non-empty")]
        fn phrase_ci_panics_on_an_empty_phrase() {
            let _ = run!("now", phrase_ci(""));
        }

        #[test]
        #[should_panic(expected = "phrase must be non-empty")]
        fn phrase_cs_panics_on_an_empty_phrase() {
            let _ = run!("now", phrase_cs(""));
        }

        #[test]
        #[should_panic(expected = "phrase must be non-empty")]
        fn phrases_ci_panics_on_an_empty_entry() {
            let _ = run!("now", phrases_ci([("now", 1i64), ("", 2)]));
        }

        #[test]
        #[should_panic(expected = "phrase must be non-empty")]
        fn phrases_cs_panics_on_an_empty_entry() {
            let _ = run!("now", phrases_cs([("now", 1i64), ("", 2)]));
        }

        #[test]
        #[should_panic(expected = "phrase set must be non-empty")]
        fn phrases_ci_panics_on_an_empty_table() {
            let _ = run!("now", phrases_ci(Vec::<(&'static str, i64)>::new()));
        }

        /// A whitespace-only phrase is not empty: it lexes to one `Space`.
        #[test]
        fn a_whitespace_phrase_is_not_an_empty_one() {
            assert!(run!(" ", phrase_ci(" ")).is_some());
        }
    }
}

// ===== Language Support =====

/// Language-specific parser implementations.
///
/// Each submodule contains a parser for a specific language.
/// All parsers implement the `LanguageParser` trait.
pub mod language {
    /// English language parser.
    ///
    /// Supports expressions like:
    /// - "in 5 minutes", "3 days ago"
    /// - "tomorrow at 3:30 pm"
    /// - "next Monday", "last Friday"
    pub mod english;

    /// German language parser.
    ///
    /// Supports expressions like:
    /// - "in 5 Minuten", "vor 3 Tagen"
    /// - "morgen um 15:30"
    /// - "nächsten Montag", "letzten Freitag"
    pub mod german;
}

// ===== Main Parsing Function =====

/// Parse a natural language time expression.
///
/// This is the main entry point for parsing time expressions. It takes
/// a string input and a language, and returns a parsed `TimeExpression`.
///
/// # Arguments
///
/// * `input` - The natural language time expression to parse
/// * `language` - The language to use for parsing
///
/// # Returns
///
/// Returns `Ok(TimeExpression)` if parsing succeeds, or `Err(TempsError)`
/// if the input cannot be parsed.
///
/// # Examples
///
/// ```
/// use temps_core::{parse, Language, TimeExpression};
///
/// // Parse English expressions
/// let expr = parse("in 5 minutes", Language::English).unwrap();
/// let expr = parse("tomorrow at 3:30 pm", Language::English).unwrap();
/// let expr = parse("next Monday", Language::English).unwrap();
///
/// // Parse German expressions
/// let expr = parse("in 5 Minuten", Language::German).unwrap();
/// let expr = parse("morgen um 15:30", Language::German).unwrap();
/// let expr = parse("nächsten Montag", Language::German).unwrap();
///
/// // Parse ISO datetime (works in any language)
/// let expr = parse("2024-01-15T14:30:00Z", Language::English).unwrap();
/// ```
///
/// # Supported Formats
///
/// Each language has its own grammar; a format listed for one language is a
/// parse error in the other, except that ISO 8601, bare 24-hour times
/// (`14:30`), dotted day-first dates (`15.03.2024`) and the glued
/// abbreviations (`in 5min`, `in 2h`) work in both.
///
/// ## English
///
/// English is case-insensitive and lenient about form, but a form that could
/// mean two things (`5m`, `03/04/2024`, `friday at midnight`) is rejected
/// with a hint rather than guessed at.
/// - Relative: "in 5 minutes", "5 minutes ago", "an hour ago", "in a week",
///   "in a couple of days", "a week from now", "5 days from now", "2 weeks
///   from today", "in a fortnight". Number words "one" to "nineteen" and
///   the tens, with a hyphenated unit: "in twenty-five minutes". Halves and
///   decimals are re-expressed exactly, as in German: "in half an hour", "in
///   a half hour", "half an hour ago", "in an hour and a half", "in 1.5
///   hours" (90 minutes); "in 1.5 days" is 1 day, then 12 hours
///   ([`TimeExpression::RelativeSum`]); "in 0.1 seconds" is rejected.
///   Abbreviations may touch the digits: "in 5min", "5mins ago", "in 2h",
///   "2hr", "2hrs", "30s", "30sec"; a unit written out may not ("in
///   5minutes" is rejected with a hint), and "m", glued or spaced, could be
///   minutes or months and is rejected with a hint
/// - Days: "today", "yesterday", "tomorrow", "the day after tomorrow",
///   "Monday", the abbreviations "mon", "tue"/"tues", "wed",
///   "thu"/"thur"/"thurs", "fri", "sat", "sun" (with an optional dot), "next
///   Monday", "last Friday", "this Friday"; weeks: "next week friday",
///   "friday next week", "next week on friday", "friday of next week"
///   ([`WeekdayModifier::NextWeek`]), "last week friday", "friday last week"
///   ([`WeekdayModifier::LastWeek`]), "this week friday", "friday this week"
///   ([`WeekdayModifier::This`]); "this weekend" (the Saturday of this
///   Monday-to-Sunday week, perhaps past), "next weekend", "last weekend".
///   Bare "next week" and "last week" are rejected with a hint
/// - Times: "3:30 pm", "10:15 am", "3 pm", "3pm", "3 a.m.", "3 A.M", "14:30",
///   "noon", "midnight", "teatime". "half past 3", "quarter past four",
///   "quarter to 5" are on the 12-hour clock
///   ([`TimeExpression::TwelveHourTime`], whichever reading comes next) unless
///   an am/pm fixes them ("half past 3 pm"); their hour is 1-12, or "noon" or
///   "midnight"
/// - Dates: "15 march 2024", "15th march 2024", "march 15 2024", "march 15th,
///   2024", "the 15th of march 2024", "on march 15th", with month
///   abbreviations ("mar", "sept.", …); an ordinal suffix must fit its number
///   ("2th" is rejected with a hint). Numeric: "15.03.2024" (day first),
///   "2024/03/15", and "13/04/2024" or "04/13/2024", which are read whichever
///   way is a date; when both numbers are 12 or less ("03/04/2024") the date
///   is rejected with a hint. Two-digit years: 00-69 are 2000-2069, 70-99
///   1970-1999. Without a year ("on march 15th", "march 15 at 3pm") a date is
///   a [`TimeExpression::YearlessDate`], its next occurrence. A weekday may
///   come first and must match: "friday, march 15 2024". A date takes a time:
///   "15th march 2024 at 14:30", "march 15 2024 3pm"
/// - Combined: "tomorrow at 3:30 pm", "next Monday at 9:00 am", "tomorrow
///   3pm", "monday 9am" (without "at", a time needs am/pm or a colon),
///   "tomorrow at noon", "noon tomorrow", "tomorrow morning", "tonight",
///   "this evening". After "at" an hour may stand alone: "today at 9" is
///   [`TimeExpression::TwelveHourToday`], as "today at half past 3"; after
///   any other day a 12-hour time is read in the daytime, 7-11 a.m., 12 noon,
///   1-6 p.m. ("tomorrow at 9" is 09:00, "monday at 5" 17:00, "tomorrow at
///   half past 3" 15:30). A part of the day reads the hour: "tonight at 9"
///   (21:00; 5-11 are p.m., 1-4 the coming small hours, 12 midnight), "this
///   evening at 8", "this afternoon at 3", "this morning at 9", "tomorrow
///   evening at 8", "friday night at 1" (Saturday 01:00); an hour the part
///   cannot hold is rejected with a hint
/// - Midnight with a day is the one that ends it: "today at midnight" and
///   "tonight at 12" are tomorrow 00:00, "tomorrow at midnight" and
///   "midnight tomorrow" the day after's; after a weekday or a date it is
///   rejected as ambiguous. Bare "midnight" is the next 00:00
/// - Vague: "later" (in two hours), "later today", "eod"
///
/// ## German
///
/// German is strict: it accepts the forms native speakers write, with
/// capitalised nouns (`Minuten`, `Montag`, `Uhr`, `März`) and correct
/// agreement. Most miscased or wrong forms are rejected with a hint naming
/// the right one; some, such as a lower-case weekday abbreviation (`mo`),
/// are simply not recognised.
/// - Relative: "in 5 Minuten", "vor 2 Stunden", "in einer Woche", "vor 1
///   Tag", "in vierzehn Tagen", "in fünfundvierzig Minuten" (number words up
///   to "hundert"), and the abbreviations "in 5 min", "in 5 Min.", "in 2 Std.",
///   "in 30 Sek.", "in 2 h". The noun agrees with the amount as after
///   `in`/`vor`: singular after "1" and "einer"/"einem" (by gender), the
///   dative plural otherwise, so "in 2 Tage" and "in eine Woche" are
///   rejected. Fractions are re-expressed exactly in smaller units: "in einer
///   halben Stunde" (30 minutes), "vor einem halben Jahr" (6 months), "in
///   einer Viertelstunde", "in einer Dreiviertelstunde", "in anderthalb
///   Stunden" (90 minutes), "in anderthalb Std", "in zweieinhalb Stunden",
///   and decimals with a comma: "in 1,5 Stunden" (90 minutes), "in 1,25
///   Jahren" (15 months). A fraction of a day or week keeps its whole days on
///   the calendar and adds the rest as elapsed time
///   ([`TimeExpression::RelativeSum`]): "vor 2,5 Tagen" is 2 days, then 12
///   hours; "in 1,5 Wochen" 10 days, then 12 hours; "in einem halben Tag" 12
///   hours. Any other fraction becomes the largest unit that holds it
///   exactly, down to seconds (or to months, for years); one that no unit
///   holds exactly, like "in einem halben Monat" or "in 0,1 Sekunden", is
///   rejected. Two whole amounts join with "und", or follow each other, the
///   larger unit first: "in 3 Stunden und 20 Minuten", "in 2 Stunden 20
///   Minuten", "vor 2 Tagen und 3 Stunden"; an exact fraction before a
///   smaller unit adds up: "in einer Viertelstunde und 5 Minuten" is 20
///   minutes, "in anderthalb Stunden 10 Minuten" 100, "in anderthalb Tagen
///   und 3 Stunden" 1 day and 15 hours. Years and months add up to months,
///   weeks and days to days ("in einem Jahr und 6 Monaten" is 18 months). The
///   second amount is a whole number ("in 2 Stunden und 30,5 Minuten" is
///   rejected), less than one of the first unit, and neither is zero: "in 2
///   Stunden und 90 Minuten" is rejected with a hint naming "in 3 Stunden und
///   30 Minuten", and so is a fraction whose sum makes a whole unit ("in
///   einer halben Stunde und 30 Minuten": write "in 1 Stunde"). Where months
///   or years have no exact length, a second part of 28 days or 4 weeks after
///   "Monat", or of 365 days or 52 weeks after "Jahr", is rejected ("in einem
///   Monat und 3 Tagen" is fine). Amounts compare after conversion: "in einem
///   Vierteljahr und 2 Monaten" is 5 months, "in einer Stunde und einer
///   Viertelstunde" 75 minutes. "in einem Vierteljahr" (or "einem viertel
///   Jahr") is 3 months, "in einem Dreivierteljahr" ("einem dreiviertel
///   Jahr") 9; an amount without "in"/"vor" ("5 Minuten") is
///   rejected with a hint. "in ein paar Minuten", "vor ein
///   paar Tagen" are two, like English "a couple of"; "in einer viertel
///   Stunde" and "in einer dreiviertel Stunde" (Duden's two-word spelling)
///   are 15 and 45 minutes; "in einer halben Std." 30 minutes. Digits may
///   touch an abbreviation, "in 5min", "vor 2h", "in 1,5h", but not a noun:
///   "in 5Minuten" is rejected with a hint. The abbreviations are "sek",
///   "Sek.", "min", "Min.", "std", "Std." and "h"; "MIN" and "H" are rejected
/// - Days: "heute", "gestern", "morgen", "übermorgen", "Montag", "Mo",
///   "Mo." (the abbreviations are capitalised: "mo", "SO" and the adverb "so"
///   are no weekdays), "nächsten Montag", "nächster Montag", "letzten
///   Freitag", "vorigen Freitag", "vorletzten Freitag"
///   ([`WeekdayModifier::BeforeLast`]), "diesen Mittwoch", "am kommenden
///   Dienstag", "übernächsten Montag", "nächste Woche Freitag", "nächste
///   Woche am Freitag", "Freitag nächste Woche", "am Freitag nächster Woche",
///   "Freitag kommender Woche", "letzte Woche Freitag", "Freitag voriger
///   Woche", "Freitag vergangener Woche", "diese Woche Freitag", "Freitag
///   dieser Woche" ([`WeekdayModifier::This`]: this Monday-to-Sunday week's,
///   perhaps past), "übernächste Woche Freitag", "Freitag in einer Woche",
///   "Freitag in 2 Wochen" (the coming Friday plus that many weeks,
///   [`WeekdayModifier::InWeeks`]), "in einer Woche am Freitag" and "in 2
///   Wochen am Freitag" (the Friday of next week and of the week after,
///   counting weeks from Monday; from 3 weeks on
///   [`WeekdayModifier::WeeksAhead`]), "vorletzte Woche Freitag", "Freitag
///   vorletzter Woche" ([`WeekdayModifier::WeekBeforeLast`]), "heute in einer Woche", "heute vor einer
///   Woche". `Nacht` is feminine, so its compounds take "nächste
///   Freitagnacht", "diese Freitagnacht", "in der Freitagnacht" ("nächsten
///   Freitagnacht" and "am Freitagnacht", also after a week, are rejected
///   with a hint). Without a week, "Freitagnacht", "diese Freitagnacht" and
///   "in der Freitagnacht" are the night still running or the next one
///   ([`WeekdayModifier::AfterNight`]): at Saturday 01:30 "Freitagnacht um
///   2" is today 02:00, from Saturday 04:00 next week's. A bare
///   weekday, "diesen" and
///   "dieser" mean its next occurrence, today included. "nächsten",
///   "nächster" and "kommenden" mean the next occurrence after today, so on a
///   Friday "nächsten Freitag" is in 7 days but on a Wednesday it is in 2,
///   the same as "Freitag". "letzten", "vergangenen" and "vorigen" mean the
///   last occurrence before today (7 days back on the same weekday).
///   "übernächsten" is the occurrence after the "nächsten" one
///   ([`WeekdayModifier::AfterNext`]). Usage differs by region: many speakers
///   say "nächsten Freitag" for the Friday of next week; temps does not follow
///   that reading, so say "Freitag nächste Woche" (or "nächste Woche Freitag")
///   for the Friday of the next Monday-to-Sunday week
///   ([`WeekdayModifier::NextWeek`]); "letzte"/"vorige Woche" is the previous
///   such week ([`WeekdayModifier::LastWeek`]), "übernächste Woche" the one
///   after next ([`WeekdayModifier::WeekAfterNext`]). "heute", "morgen",
///   "übermorgen", "gestern" and "vorgestern" take `in <n> Tagen|Wochen` or
///   `vor <n> Tagen|Wochen`: "heute in einer Woche" is 7 days from today,
///   "morgen in 14 Tagen" 15, "heute vor einer Woche" 7 days back
///   ([`DayReference::DaysFromToday`]), in one amount and never today itself
///   ("heute in 0 Tagen", "morgen vor 1 Tag" are rejected: write "heute");
///   such a day takes a time but no part of the day ("heute in einer Woche
///   Abend" is rejected)
/// - Times (24-hour): "14:30", "9:45 Uhr", "14.30 Uhr" (the dot needs "Uhr":
///   "14.30" is rejected with a hint), "15 Uhr", "14 Uhr 30", "0 Uhr", "um 15
///   Uhr", "um 15" (digits 0 and 13-23 after "um"), the written hours with
///   "Uhr": "um dreizehn Uhr", "zwanzig Uhr dreißig", "null Uhr"; "mittags",
///   "zu Mittag", "Mitternacht", "um Mitternacht". "24 Uhr" is rejected with
///   a hint to write "0 Uhr" or "um Mitternacht"
/// - Times (12-hour clock, hours 1-12): "halb vier" (half past three),
///   "Viertel nach drei", "Viertel vor vier", "um halb acht" (also with a
///   redundant "Uhr": "um halb acht Uhr", "fünf nach acht Uhr"), the regional
///   "viertel acht" (7:15) and "dreiviertel vier" (3:45), the clock words
///   with "Uhr", "acht Uhr", "um zwölf Uhr", "um ein Uhr" (not "eins Uhr"),
///   with minute words, "acht Uhr dreißig", "um acht Uhr fünfzehn"; after
///   "um" the hour alone, "um acht", "um 8", "um eins", "morgen um 8" (a bare
///   "acht" or "8" is rejected); and minutes before or after the hour or the
///   half: "zehn nach acht", "drei vor acht", "fünfzehn nach acht", "zwanzig
///   vor neun", "fünf vor halb acht" (7:25), "fünf nach halb acht" (7:35), "5
///   nach 8" (1-20 minutes, words from "zwei", 1-10 around the half, so "25
///   nach 8" is rejected in favour of "5 vor halb 9"). German has no a.m./p.m., so on their own
///   these are [`TimeExpression::TwelveHourTime`], whichever reading comes
///   next: "halb acht" at 10:00 is 19:30. "Viertel nach zwölf" is 12:15 or
///   00:15, "halb eins" 12:30 or 00:30
/// - Part of the day after a clock time: "um 8 Uhr abends" (20:00), "15 Uhr
///   nachmittags", "halb acht abends", "um 7 Uhr morgens", "um 7 Uhr früh",
///   "um 2 Uhr nachts" (the next 02:00), "um 10 Uhr vormittags", "um 12 Uhr
///   mittags". Adverbs are lower-case: "um 8 Uhr Abends" is rejected
/// - Dates: "15.03.2024", "am 15.03.2024", "15. März 2024", "am 1. Jänner
///   2025" (month names are capitalised; "Maerz", "Jaenner" also work), the
///   abbreviations "1. Jan. 2025", "3. Sept. 2025" (Jan., Feb., Mär., Apr.,
///   Jun., Jul., Aug., Sep., Sept., Okt., Nov., Dez.), two-digit years
///   "05.03.24" (00-69 are 2000-2069, 70-99 1970-1999; year 0000 is
///   rejected), with a time: "15.03.2024 um 14 Uhr", "am 15. März 2024 um
///   14:30", "15.03.2024 14:30", "15.03.2024, 14:30". A weekday with a comma
///   may come first and must match: "Freitag, 15.03.2024", in letters
///   "Freitag, den 15. März 2024", "Freitag, der 15. März 2024", "am
///   Freitag, dem 15.03.2024", "am Freitag, den 15.03.2024", "am Freitag,
///   15.03.2024" (on "Montag,
///   15.03.2024" the hint names the real
///   weekday; a modifier or a weekday compound before a date is rejected).
///   After a month name the year has four digits ("15. März 24" is rejected
///   with a hint), and the day takes a dot and a space ("15 März", "15.März"
///   are rejected with a hint). A date with "um 12 Uhr nachts" is rejected as
///   ambiguous. A date with a time has no
///   zone and resolves in the local zone; the time is read as after "morgen"
///   (below), on that calendar date. A part-of-day adverb takes its default
///   hour: "am 15. März abends" (18:00), "15.03.2024 morgens" (08:00).
///   Without a year, "am 1. März", "15.03.",
///   "am ersten März", "am 1. März um 14 Uhr" are a
///   [`TimeExpression::YearlessDate`], the date's next occurrence; it takes
///   no weekday
/// - Combined: "morgen um 14:30", "nächsten Montag um 21:00 Uhr",
///   "morgen um 15 Uhr", "morgen 15 Uhr" and "Mo 15:30" (a time with "Uhr" or
///   a colon needs no "um"), "Freitag, 20 Uhr", "morgen um 8 Uhr abends",
///   "heute Abend", "heute zu Mittag",
///   "heute Vormittag", "heute Nacht" (22:00), "heute Mittag", "morgen
///   mittags" (12:00), "morgen früh" (not "morgen Morgen"), "Freitag Abend",
///   and the one-word "Freitagabend", "am Montagmorgen", "Montagvormittag";
///   a part of the day takes a time: "heute Abend um 20 Uhr", "heute Abend 8
///   Uhr", "heute Abend, 20 Uhr", "morgen früh um 7 Uhr", "Montagabend um 20
///   Uhr". The adverbs are
///   not parts of a day: "morgen abends" is rejected with a hint to write
///   "morgen Abend"
/// - A day counted from "morgen" or "übermorgen" with a time at or after
///   04:00, a part of the day, or a time that rolls into the next day is
///   [`DayReference::AfterNight`]: said between 00:00 and 03:59, "morgen" is
///   the day after the current night, today, and "übermorgen" the day after
///   that. So at 01:30 "morgen früh" is
///   today 08:00, "morgen Nacht um 1 Uhr" and "morgen um Mitternacht" are
///   tomorrow's 01:00 and 00:00 (`AfterNight(2)`), and "morgen in einer Woche
///   um 8 Uhr" is a week after "morgen um 8 Uhr" (`AfterNight(8)`). Bare
///   "morgen", "morgen in einer Woche" and "morgen um 2 Uhr" stay on the
///   calendar. After a day other than "heute", or a date, "um 12 Uhr nachts"
///   could be either midnight and is rejected; "um 0 Uhr nachts" and "um halb eins
///   nachts" are clear
/// - How a day reads a clock time: digits stay on the 24-hour clock ("morgen
///   um 8 Uhr" is 08:00). A 12-hour form after "heute" is
///   [`TimeExpression::TwelveHourToday`]: whichever of today's readings has
///   not passed yet, otherwise the evening one ("heute um halb acht" is 19:30
///   at 10:00 and at 21:00);
///   after any other day it is read in the daytime, 7-11 a.m., 12 noon, 1-6
///   p.m. ("morgen um halb vier" is 15:30, "morgen um halb acht" 07:30). A
///   part of the day reads any hour of 1-12, digits included, and an hour it
///   cannot hold is rejected: Morgen/früh 4-11, Vormittag 8-12, Mittag 11-14,
///   Nachmittag 12-18, Abend 17-23, Nacht 20-23 and 0-4 of the next day
///   ("Freitagabend um 8 Uhr" is Friday 20:00, "Freitagnacht um 2 Uhr"
///   Saturday 02:00, "heute Nacht um 1 Uhr" the coming 01:00
///   (tomorrow's, or today's when said at 00:30); "Montagmorgen um
///   20 Uhr" is an error). A night of a named week runs into the next day of
///   that week ("nächste Woche Freitagnacht um 2" is Saturday of next week,
///   and a Sunday's runs into the Monday of the week after); the day after a
///   weekday with "nächsten"/"letzten" has no single name, so a night time
///   that falls there is rejected with a hint to name that day
/// - "`<Tag>` um Mitternacht" is the midnight that ends the day: "heute um
///   Mitternacht" is tomorrow 00:00, "gestern um Mitternacht" today 00:00,
///   "übermorgen um Mitternacht" three days on (`AfterNight(3)`). After a
///   weekday it is rejected, with a hint to write e.g. "Dienstag um 0 Uhr"
/// - Vague: "später" (in two hours), "später am Tag"; "heute später" is a
///   calque and is rejected
/// - Case: nouns keep their capital (an "Abend", a "März"); function words
///   ("in", "vor", "um", "am", "und", "den", "halb", "heute", "nächste", …)
///   are lower-case; the first word of the input may start with a capital,
///   as a sentence does, but is never all-caps. So "Um 8" and "Nächsten
///   Freitag" parse but "IN 5 Minuten", "morgen UM 8" and "Freitag In 2
///   Wochen" are rejected with a hint to write the lower-case word
///
/// ## ISO 8601 (both languages)
/// - "2024-01-15"
/// - "2024-01-15T14:30:00Z"
/// - "2024-01-15T14:30:00+02:00"
/// - "2024-01-15T14:30:00.123Z"
pub fn parse(input: &str, language: Language) -> Result<TimeExpression> {
    match language {
        Language::English => language::english::EnglishParser.parse(input),
        Language::German => language::german::GermanParser.parse(input),
    }
}
