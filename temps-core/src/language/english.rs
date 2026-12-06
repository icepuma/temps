use chumsky::{error::Rich, prelude::*};

use crate::{
    AbsoluteTime, DayReference, DayTime, Direction, LanguageParser, Meridiem, RelativeTime, Result,
    StandardDate, Time, TimeExpression, TimeUnit, Weekday, WeekdayModifier,
    common::{
        BoxedParser, ParserError, TokenInput, exactly_two_digit_number, four_digit_number,
        iso_datetime, opt_space, phrase_ci, phrases_ci, punct, space, token_stream,
        two_digit_number, word_ci,
    },
    error::rich_errors_to_temps_error_with_empty_hint,
    language::german::{day_after, exact_amount, in_daytime, weekday_of},
    lexer::{Token, lex},
    time_utils,
};

/// Parser for English natural language time expressions.
///
/// English is matched case-insensitively and is lenient about form, but a
/// form that could mean two things (`5m`, `03/04/2024`, `friday at
/// midnight`) is rejected with a hint rather than guessed at.
pub struct EnglishParser;

fn at(hour: u8, minute: u8) -> Time {
    Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    }
}

// ===== Numbers and amounts =====

/// The number words, `one` … `nineteen` and the tens; `twenty-five` is a
/// tens word, a hyphen and a unit word.
const NUMBER_WORDS: [(&str, i64); 27] = [
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
];

fn number_word_value(word: &str) -> Option<i64> {
    NUMBER_WORDS
        .iter()
        .find(|(entry, _)| entry.eq_ignore_ascii_case(word))
        .map(|&(_, value)| value)
}

/// `three`, `twelve`, `forty`, `twenty-five`.
fn number_word<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let value = select! {
        Token::Word(word) if number_word_value(word).is_some() => number_word_value(word).unwrap_or(0)
    };
    let unit = select! {
        Token::Word(word) if number_word_value(word).is_some_and(|value| value < 10) =>
            number_word_value(word).unwrap_or(0)
    };
    value
        .then(punct('-').ignore_then(unit).or_not())
        .validate(|(value, unit), extra, emitter| match unit {
            Some(unit) if value >= 20 && value % 10 == 0 => value + unit,
            Some(_) => {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "only a tens word takes a hyphenated unit: `twenty-five`",
                ));
                value
            }
            None => value,
        })
        .labelled("number")
}

/// Counts written as words, other than the plain number words.
const COUNT_PHRASES: [(&str, i64); 7] = [
    ("a", 1),
    ("an", 1),
    ("a couple", 2),
    ("a couple of", 2),
    ("couple of", 2),
    ("a few", 3),
    ("a dozen", 12),
];

/// A unit as written, how many of its [`TimeUnit`] one of it is (a
/// fortnight is two weeks), and whether it is an abbreviation, which alone
/// may touch the digits before it (`5min`).
const UNITS: [(&str, (TimeUnit, i128, bool)); 33] = [
    ("second", (TimeUnit::Second, 1, false)),
    ("seconds", (TimeUnit::Second, 1, false)),
    ("sec", (TimeUnit::Second, 1, true)),
    ("secs", (TimeUnit::Second, 1, true)),
    ("s", (TimeUnit::Second, 1, true)),
    ("minute", (TimeUnit::Minute, 1, false)),
    ("minutes", (TimeUnit::Minute, 1, false)),
    ("min", (TimeUnit::Minute, 1, true)),
    ("mins", (TimeUnit::Minute, 1, true)),
    ("hour", (TimeUnit::Hour, 1, false)),
    ("hours", (TimeUnit::Hour, 1, false)),
    ("hr", (TimeUnit::Hour, 1, true)),
    ("hrs", (TimeUnit::Hour, 1, true)),
    ("h", (TimeUnit::Hour, 1, true)),
    ("day", (TimeUnit::Day, 1, false)),
    ("days", (TimeUnit::Day, 1, false)),
    ("d", (TimeUnit::Day, 1, true)),
    ("week", (TimeUnit::Week, 1, false)),
    ("weeks", (TimeUnit::Week, 1, false)),
    ("wk", (TimeUnit::Week, 1, true)),
    ("wks", (TimeUnit::Week, 1, true)),
    ("w", (TimeUnit::Week, 1, true)),
    ("fortnight", (TimeUnit::Week, 2, false)),
    ("fortnights", (TimeUnit::Week, 2, false)),
    ("month", (TimeUnit::Month, 1, false)),
    ("months", (TimeUnit::Month, 1, false)),
    ("mo", (TimeUnit::Month, 1, true)),
    ("mos", (TimeUnit::Month, 1, true)),
    ("year", (TimeUnit::Year, 1, false)),
    ("years", (TimeUnit::Year, 1, false)),
    ("yr", (TimeUnit::Year, 1, true)),
    ("yrs", (TimeUnit::Year, 1, true)),
    ("y", (TimeUnit::Year, 1, true)),
];

/// A time unit, as `(unit, how many of it one is)`. `glued` is for a unit
/// that touches the digits before it, which only an abbreviation may do.
/// `m` could be minutes or months and is rejected either way.
fn time_unit<'t, 's: 't, I>(
    glued: bool,
) -> impl Parser<'t, I, (TimeUnit, i128), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let ambiguous = word_ci("m").validate(|(), extra, emitter| {
        emitter.emit(Rich::custom(
            extra.span(),
            "`m` could be minutes or months: write `min` or `months`",
        ));
        (TimeUnit::Minute, 1)
    });
    phrases_ci(UNITS)
        .validate(move |(unit, per, abbreviation), extra, emitter| {
            if glued && !abbreviation {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "a unit written out takes a space after the number: `in 5 minutes`; only \
                     an abbreviation may touch it (`5min`, `2h`)",
                ));
            }
            (unit, per)
        })
        .or(ambiguous)
        .labelled("time unit")
}

/// An amount as `(numerator, denominator, unit)` and the span of the count.
type Written = ((i128, i128, TimeUnit), SimpleSpan);

/// An amount and its unit: `5 minutes`, `5min`, `1.5 hours`, `an hour and a
/// half`, `half an hour`, `a half hour`, `twenty-five minutes`.
fn amount<'t, 's: 't, I>() -> BoxedParser<'t, 's, I, Written>
where
    I: TokenInput<'t, 's>,
{
    let digits = select! { Token::Number(digits) => digits };
    let and_a_half = space().ignore_then(phrase_ci("and a half")).or_not();
    // `1.5`: the digits and a decimal tail, as a fraction.
    let decimal = digits
        .then(punct('.').ignore_then(digits).or_not())
        .try_map(|(whole, fraction): (&str, Option<&str>), span| {
            let places = fraction.map_or(0, str::len);
            if places > 9 {
                return Err(Rich::custom(span, "at most 9 decimal places"));
            }
            let numerator = format!("{whole}{}", fraction.unwrap_or(""))
                .parse::<i128>()
                .map_err(|_| Rich::custom(span, "number too large"))?;
            Ok((numerator, 10i128.pow(places as u32), fraction.is_some()))
        })
        .map_with(|count, extra| (count, extra.span()));
    let digit_amount = decimal
        .then(choice((
            space().ignore_then(time_unit(false)),
            time_unit(true),
        )))
        .then(and_a_half.clone())
        .validate(
            |((((numerator, denominator, decimal), span), (unit, per)), half), _, emitter| {
                let (numerator, denominator) = match half {
                    Some(()) if decimal => {
                        emitter.emit(Rich::custom(
                            span,
                            "write `1.5 hours` or `an hour and a half`, not both",
                        ));
                        (numerator, denominator)
                    }
                    Some(()) => (numerator.saturating_mul(2).saturating_add(1), 2),
                    None => (numerator, denominator),
                };
                ((numerator.saturating_mul(per), denominator, unit), span)
            },
        );
    let word_amount = choice((phrases_ci(COUNT_PHRASES), number_word()))
        .map_with(|count, extra| (count, extra.span()))
        .then_ignore(space())
        .then(time_unit(false))
        .then(and_a_half)
        .map(|(((count, span), (unit, per)), half)| {
            let count = i128::from(count);
            let (numerator, denominator) = match half {
                Some(()) => (count * 2 + 1, 2),
                None => (count, 1),
            };
            ((numerator * per, denominator, unit), span)
        });
    // `half an hour`, `half a day`, and `a half hour`.
    let half = choice((
        word_ci("half")
            .then(space())
            .then(choice((word_ci("a"), word_ci("an"))))
            .ignored(),
        phrase_ci("a half"),
    ))
    .map_with(|(), extra| extra.span())
    .then_ignore(space())
    .then(time_unit(false))
    .map(|(span, (unit, per))| ((per, 2, unit), span));
    choice((digit_amount, word_amount, half)).boxed()
}

/// A relative expression for `written` in `direction`, in whole amounts:
/// `1.5 hours` is 90 minutes, `1.5 days` a day and 12 hours.
fn relative_expression(
    ((numerator, denominator, unit), span): Written,
    direction: Direction,
    emitter: &mut chumsky::input::Emitter<Rich<'_, Token<'_>>>,
) -> TimeExpression {
    let relative = |(amount, unit)| RelativeTime {
        amount,
        unit,
        direction,
    };
    match exact_amount(numerator, denominator, unit) {
        Ok((first, None)) => TimeExpression::Relative(relative(first)),
        Ok((first, Some(second))) => {
            TimeExpression::RelativeSum([relative(first), relative(second)])
        }
        Err(reason) => {
            emitter.emit(Rich::custom(span, reason));
            TimeExpression::Now
        }
    }
}

// ===== Clock times =====

/// A clock time as written, before the context reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clock {
    /// A time that needs no reading: digits (`15:30`, `3:30 pm`), or a
    /// fraction of noon or midnight.
    Exact(Time),
    /// A time on the 12-hour clock with no morning or afternoon given:
    /// `half past 3`, and after `at` an hour alone (`at 9`).
    Twelve(Time),
    /// `midnight`, which ends one day and starts the next.
    Midnight,
}

fn meridiem<'t, 's: 't, I>() -> impl Parser<'t, I, Meridiem, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([
        ("am", Meridiem::AM),
        ("pm", Meridiem::PM),
        ("a.m.", Meridiem::AM),
        ("p.m.", Meridiem::PM),
        ("a.m", Meridiem::AM),
        ("p.m", Meridiem::PM),
    ])
    .labelled("am/pm")
}

/// After the hour: `:<mm>[:<ss>] [am|pm]`, or `am`/`pm`.
fn hour_tail<'t, 's: 't, I>()
-> impl Parser<'t, I, (u8, u8, Option<Meridiem>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // The minute and second are fixed-width, so `10:5` is rejected rather
    // than guessed at.
    let colon = punct(':')
        .ignore_then(exactly_two_digit_number())
        .then(punct(':').ignore_then(exactly_two_digit_number()).or_not())
        .then(opt_space().ignore_then(meridiem()).or_not())
        .map(|((minute, second), meridiem)| (minute, second.unwrap_or(0), meridiem));
    choice((
        colon,
        opt_space()
            .ignore_then(meridiem())
            .map(|meridiem| (0, 0, Some(meridiem))),
    ))
}

/// Check a digit time and make it a [`Clock::Exact`].
fn exact(hour: u8, (minute, second, meridiem): (u8, u8, Option<Meridiem>)) -> Option<Clock> {
    time_utils::is_valid_time(hour, minute, second, meridiem).then_some(Clock::Exact(Time {
        hour,
        minute,
        second,
        meridiem,
    }))
}

/// An hour of 1-12 written as a word: `three`, `twelve`.
fn hour_word<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    select! {
        Token::Word(word) if number_word_value(word).is_some_and(|value| value <= 12) =>
            number_word_value(word).and_then(|value| u8::try_from(value).ok()).unwrap_or(0)
    }
}

/// `half past 3`, `quarter past four`, `quarter to 5 pm`, `half past noon`.
/// The hour is 1-12, or `noon` or `midnight`; an `am`/`pm` after it fixes
/// the reading, else it is a [`Clock::Twelve`].
fn fractional_time<'t, 's: 't, I>() -> impl Parser<'t, I, Clock, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    #[derive(Clone, Copy)]
    enum Hour {
        Count(u8),
        Noon,
        Midnight,
    }
    let offset = phrases_ci([
        ("half past", 30i32),
        ("quarter past", 15),
        ("quarter to", -15),
    ]);
    let hour = choice((
        two_digit_number().validate(|hour, extra, emitter| {
            if hour > 23 {
                emitter.emit(Rich::custom(extra.span(), "hour must be 0-23"));
            }
            Hour::Count(hour.min(23))
        }),
        hour_word().map(Hour::Count),
        word_ci("noon").to(Hour::Noon),
        word_ci("midnight").to(Hour::Midnight),
    ));
    offset
        .then_ignore(space())
        .then(hour)
        .then(opt_space().ignore_then(meridiem()).or_not())
        .validate(|((offset, hour), meridiem), extra, emitter| {
            let mut fail = |reason: String| {
                emitter.emit(Rich::custom(extra.span(), reason));
                Clock::Exact(at(0, 0))
            };
            let minutes = |base: i32| (base + offset).rem_euclid(24 * 60);
            let time = |total: i32| at((total / 60) as u8, (total % 60) as u8);
            match (hour, meridiem) {
                (Hour::Noon | Hour::Midnight, Some(_)) => {
                    fail("`noon` and `midnight` take no am/pm".to_owned())
                }
                (Hour::Noon, None) => Clock::Exact(time(minutes(12 * 60))),
                (Hour::Midnight, None) => Clock::Exact(time(minutes(0))),
                (Hour::Count(hour), _) if !(1..=12).contains(&hour) => {
                    let total = minutes(i32::from(hour) * 60);
                    fail(format!(
                        "the hour here is 1-12; write `{}:{:02}`",
                        total / 60,
                        total % 60
                    ))
                }
                (Hour::Count(hour), Some(meridiem)) => {
                    let hour = time_utils::convert_12_to_24_hour(hour, Some(&meridiem));
                    Clock::Exact(time(minutes(i32::from(hour) * 60)))
                }
                (Hour::Count(hour), None) => {
                    let total = minutes(i32::from(hour) * 60);
                    let hour = match (total / 60) as u8 {
                        0 => 12,
                        hour => hour,
                    };
                    Clock::Twelve(at(hour, (total % 60) as u8))
                }
            }
        })
}

/// `noon`, `midnight`, `teatime`.
fn named_time<'t, 's: 't, I>() -> impl Parser<'t, I, Clock, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([
        ("noon", Clock::Exact(at(12, 0))),
        ("midnight", Clock::Midnight),
        ("teatime", Clock::Exact(at(16, 0))),
    ])
}

/// A clock time that stands on its own: digits with a colon or am/pm, or a
/// fraction of the hour. An hour alone is not a time here.
fn strict_clock<'t, 's: 't, I>() -> BoxedParser<'t, 's, I, Clock>
where
    I: TokenInput<'t, 's>,
{
    let digits = two_digit_number()
        .then(hour_tail())
        .validate(|(hour, tail), extra, emitter| {
            exact(hour, tail).unwrap_or_else(|| {
                emitter.emit(Rich::custom(extra.span(), "invalid time"));
                Clock::Exact(at(0, 0))
            })
        });
    choice((digits, fractional_time()))
        .labelled("time of day")
        .boxed()
}

/// A clock time after `at`: also an hour alone, in digits or a word (`at 9`,
/// `at nine pm`), which is read on the 12-hour clock; and `noon`,
/// `midnight`, `teatime`.
fn at_clock<'t, 's: 't, I>() -> BoxedParser<'t, 's, I, Clock>
where
    I: TokenInput<'t, 's>,
{
    let digits =
        two_digit_number()
            .then(hour_tail().or_not())
            .validate(|(hour, tail), extra, emitter| {
                let mut fail = |reason: String| {
                    emitter.emit(Rich::custom(extra.span(), reason));
                    Clock::Exact(at(0, 0))
                };
                match tail {
                    Some(tail) => {
                        exact(hour, tail).unwrap_or_else(|| fail("invalid time".to_owned()))
                    }
                    None if (1..=12).contains(&hour) => Clock::Twelve(at(hour, 0)),
                    None if hour <= 23 => fail(format!("write `{hour}:00`")),
                    None => fail("invalid time".to_owned()),
                }
            });
    let word = hour_word()
        .then(opt_space().ignore_then(meridiem()).or_not())
        .map(|(hour, meridiem)| match meridiem {
            Some(meridiem) => Clock::Exact(Time {
                meridiem: Some(meridiem),
                ..at(hour, 0)
            }),
            None => Clock::Twelve(at(hour, 0)),
        });
    choice((digits, fractional_time(), word, named_time()))
        .labelled("time of day")
        .boxed()
}

// ===== Parts of the day =====

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Morning => "morning",
            Part::Afternoon => "afternoon",
            Part::Evening => "evening",
            Part::Night => "night",
        }
    }

    fn default_hour(self) -> u8 {
        match self {
            Part::Morning => 8,
            Part::Afternoon => 13,
            Part::Evening => 18,
            Part::Night => 20,
        }
    }

    /// Whether the 24-hour `hour` is in this part of the day. The night runs
    /// into the next day's small hours, 0-4.
    fn holds(self, hour: u8) -> bool {
        match self {
            Part::Morning => (4..=11).contains(&hour),
            Part::Afternoon => (12..=18).contains(&hour),
            Part::Evening => (17..=23).contains(&hour),
            Part::Night => (17..=23).contains(&hour) || hour <= 4,
        }
    }

    /// The 24-hour hour that an hour of the 12-hour clock is in this part:
    /// `this evening at 8` is 20:00, `tonight at 2` the coming 02:00.
    fn read(self, hour: u8) -> Option<u8> {
        match (self, hour) {
            (Part::Morning, 4..=11) | (Part::Afternoon, 12) => Some(hour),
            (Part::Afternoon, 1..=6) | (Part::Evening | Part::Night, 5..=11) => Some(hour + 12),
            (Part::Night, 12) => Some(0),
            (Part::Night, 1..=4) => Some(hour),
            _ => None,
        }
    }
}

fn part_of_day<'t, 's: 't, I>() -> impl Parser<'t, I, Part, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([
        ("morning", Part::Morning),
        ("afternoon", Part::Afternoon),
        ("evening", Part::Evening),
        ("night", Part::Night),
    ])
    .labelled("part of the day")
}

/// `clock` on `day`. A 12-hour time is read as `today` reads it
/// ([`TimeExpression::TwelveHourToday`]), after any other day in the
/// daytime (7-11 a.m., 12 noon, 1-6 p.m.); `midnight` is the one that ends
/// the day.
fn on_day(day: DayReference, clock: Clock) -> std::result::Result<TimeExpression, String> {
    match clock {
        Clock::Exact(time) => Ok(day_time(day, time)),
        Clock::Twelve(time) if day == DayReference::Today => {
            Ok(TimeExpression::TwelveHourToday(time))
        }
        Clock::Twelve(time) => Ok(day_time(day, in_daytime(time))),
        Clock::Midnight => midnight_after(day),
    }
}

/// The midnight that ends `day`: `today at midnight` is tomorrow's 00:00.
/// After a weekday that is ambiguous, so it is rejected.
fn midnight_after(day: DayReference) -> std::result::Result<TimeExpression, String> {
    match day {
        DayReference::Weekday { .. } => Err("`midnight` after a weekday could start or end \
                                             the day: write `at 0:00` on the day it starts, or \
                                             `at 23:59`"
            .to_owned()),
        day => day_after(day)
            .map(|next| day_time(next, at(0, 0)))
            .ok_or_else(|| "number too large".to_owned()),
    }
}

/// `clock` in `part` of `day`: `this evening at 8` is 20:00, `tonight at 2`
/// the coming 02:00, `friday night at 1` Saturday's 01:00.
fn in_part(
    day: DayReference,
    part: Part,
    clock: Clock,
) -> std::result::Result<TimeExpression, String> {
    let not_in = |shown: String| format!("{shown} is not in the {}", part.name());
    let time = match clock {
        // The midnight in a weekday's night ends that day, so it is not
        // ambiguous the way `friday at midnight` is.
        Clock::Midnight if part == Part::Night && day == DayReference::Today => {
            return midnight_after(day);
        }
        Clock::Midnight if part == Part::Night => at(0, 0),
        Clock::Midnight => return Err(not_in("midnight".to_owned())),
        Clock::Exact(time) => {
            let hour = time_utils::convert_12_to_24_hour(time.hour, time.meridiem.as_ref());
            if !part.holds(hour) {
                return Err(not_in(format!("`{}:{:02}`", hour, time.minute)));
            }
            if part != Part::Night || hour > 4 {
                return Ok(day_time(day, time));
            }
            Time {
                hour,
                meridiem: None,
                ..time
            }
        }
        Clock::Twelve(time) => match part.read(time.hour) {
            None => return Err(not_in(format!("`at {}`", time.hour))),
            Some(hour) if part != Part::Night || hour > 4 => {
                return Ok(day_time(day, Time { hour, ..time }));
            }
            Some(0) if time.minute == 0 && day == DayReference::Today => {
                return midnight_after(day);
            }
            Some(hour) => Time { hour, ..time },
        },
    };
    // The night's small hours: today's are the coming ones, another day's
    // fall on the day after it.
    if day == DayReference::Today {
        return Ok(TimeExpression::Time(time));
    }
    day_after(day)
        .filter(|_| {
            !matches!(
                day,
                DayReference::Weekday {
                    modifier: Some(WeekdayModifier::Next | WeekdayModifier::Last),
                    ..
                }
            )
        })
        .map(|next| day_time(next, time))
        .ok_or_else(|| {
            format!(
                "{}:{:02} in this night falls on the next day: name that day instead",
                time.hour, time.minute
            )
        })
}

fn day_time(day: DayReference, time: Time) -> TimeExpression {
    TimeExpression::DayTime(DayTime { day, time })
}

// ===== Days =====

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

const WEEKDAY_ABBREVIATIONS: [(&str, Weekday); 10] = [
    ("mon", Weekday::Monday),
    ("tue", Weekday::Tuesday),
    ("tues", Weekday::Tuesday),
    ("wed", Weekday::Wednesday),
    ("thu", Weekday::Thursday),
    ("thur", Weekday::Thursday),
    ("thurs", Weekday::Thursday),
    ("fri", Weekday::Friday),
    ("sat", Weekday::Saturday),
    ("sun", Weekday::Sunday),
];

/// A weekday, or its abbreviation with an optional dot: `friday`, `fri`,
/// `Thurs.`.
fn weekday<'t, 's: 't, I>() -> impl Parser<'t, I, Weekday, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_ci(WEEKDAYS),
        phrases_ci(WEEKDAY_ABBREVIATIONS).then_ignore(punct('.').or_not()),
    ))
    .labelled("weekday")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    Next,
    Last,
    This,
}

fn lead<'t, 's: 't, I>() -> impl Parser<'t, I, Lead, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([
        ("next", Lead::Next),
        ("last", Lead::Last),
        ("this", Lead::This),
    ])
}

/// The week modifier `next`, `last` or `this` gives with `week`.
fn week_modifier(lead: Lead) -> WeekdayModifier {
    match lead {
        Lead::Next => WeekdayModifier::NextWeek,
        Lead::Last => WeekdayModifier::LastWeek,
        Lead::This => WeekdayModifier::This,
    }
}

/// A day, and the part of the day it names (`tonight`, `this evening`).
///
/// The alternatives start on disjoint tokens: a day word, `the`, `tonight`,
/// `next`/`last`/`this`, or a weekday. The `next`/`last`/`this` family is
/// left-factored: `next friday`, `next week friday`, `next weekend` and
/// `this evening` share the first word and diverge on the second.
fn day_reference<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    #[derive(Clone, Copy)]
    enum Target {
        Weekday(Weekday),
        Weekend,
        Week(Option<Weekday>),
        Part(Part),
    }
    let weekday_of_week = |day| DayReference::Weekday {
        day,
        modifier: None,
    };
    let shortcuts = phrases_ci([
        ("today", (DayReference::Today, None)),
        ("yesterday", (DayReference::Yesterday, None)),
        ("tomorrow", (DayReference::Tomorrow, None)),
        ("day after tomorrow", (DayReference::DayAfterTomorrow, None)),
        (
            "day before yesterday",
            (DayReference::DayBeforeYesterday, None),
        ),
        (
            "the day after tomorrow",
            (DayReference::DayAfterTomorrow, None),
        ),
        (
            "the day before yesterday",
            (DayReference::DayBeforeYesterday, None),
        ),
        ("tonight", (DayReference::Today, Some(Part::Night))),
    ]);
    let led = lead()
        .then_ignore(space())
        .then(choice((
            weekday().map(Target::Weekday),
            word_ci("weekend").to(Target::Weekend),
            word_ci("week")
                .ignore_then(
                    space()
                        .ignore_then(word_ci("on").then(space()).or_not())
                        .ignore_then(weekday())
                        .or_not(),
                )
                .map(Target::Week),
            part_of_day().map(Target::Part),
        )))
        .validate(move |(lead, target), extra, emitter| {
            let mut fail = |reason: &str| {
                emitter.emit(Rich::custom(extra.span(), reason));
                (DayReference::Today, None)
            };
            let weekday = |day, modifier| (DayReference::Weekday { day, modifier }, None);
            match (lead, target) {
                (Lead::Next, Target::Weekday(day)) => weekday(day, Some(WeekdayModifier::Next)),
                (Lead::Last, Target::Weekday(day)) => weekday(day, Some(WeekdayModifier::Last)),
                (Lead::This, Target::Weekday(day)) => (weekday_of_week(day), None),
                (lead, Target::Weekend) => weekday(Weekday::Saturday, Some(week_modifier(lead))),
                (lead, Target::Week(Some(day))) => weekday(day, Some(week_modifier(lead))),
                (_, Target::Week(None)) => {
                    fail("name a weekday after the week (`next week friday`), or write `in a week`")
                }
                (Lead::This, Target::Part(part)) => (DayReference::Today, Some(part)),
                (_, Target::Part(_)) => {
                    fail("write `tomorrow morning`, `yesterday evening` or `this morning`")
                }
            }
        });
    // `friday next week`, `friday of next week`, `friday this week`.
    let week_after = space()
        .ignore_then(word_ci("of").then(space()).or_not())
        .ignore_then(lead())
        .then_ignore(space())
        .then_ignore(word_ci("week"));
    let plain = weekday().then(week_after.or_not()).map(|(day, lead)| {
        (
            DayReference::Weekday {
                day,
                modifier: lead.map(week_modifier),
            },
            None,
        )
    });
    choice((shortcuts, led, plain))
}

// ===== Dates =====

const MONTHS: [(&str, u8); 12] = [
    ("january", 1),
    ("february", 2),
    ("march", 3),
    ("april", 4),
    ("may", 5),
    ("june", 6),
    ("july", 7),
    ("august", 8),
    ("september", 9),
    ("october", 10),
    ("november", 11),
    ("december", 12),
];

const MONTH_ABBREVIATIONS: [(&str, u8); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("sept", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];

/// A month name or its abbreviation with an optional dot: `march`, `mar`,
/// `Sept.`.
fn month<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_ci(MONTHS),
        phrases_ci(MONTH_ABBREVIATIONS).then_ignore(punct('.').or_not()),
    ))
    .labelled("month")
}

/// The suffix an ordinal of `day` takes: `1st`, `2nd`, `3rd`, `11th`, `21st`.
fn ordinal_suffix(day: u8) -> &'static str {
    match (day % 100, day % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

/// A day of the month in digits, with or without an ordinal suffix: `15`,
/// `15th`. The suffix must match the number.
fn month_day<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let suffix = select! {
        Token::Word(word) if ["st", "nd", "rd", "th"].iter().any(|s| s.eq_ignore_ascii_case(word)) => word
    };
    two_digit_number()
        .then(suffix.or_not())
        .validate(|(day, suffix), extra, emitter| {
            if let Some(suffix) = suffix
                && !suffix.eq_ignore_ascii_case(ordinal_suffix(day))
            {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("write `{day}{}`", ordinal_suffix(day)),
                ));
            }
            day
        })
        .labelled("day of the month")
}

/// A year after a day and month: four digits.
fn year<'t, 's: 't, I>() -> impl Parser<'t, I, u16, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    four_digit_number().labelled("year")
}

/// A four-digit year, or two digits on the pivot German uses too: 00-69 are
/// 2000-2069, 70-99 are 1970-1999.
fn short_or_long_year<'t, 's: 't, I>() -> impl Parser<'t, I, u16, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        four_digit_number(),
        exactly_two_digit_number().map(|year| match year {
            0..=69 => 2000 + u16::from(year),
            _ => 1900 + u16::from(year),
        }),
    ))
    .labelled("year")
}

/// A calendar date as `(day, month, year)`; the year may be left out where a
/// month is named.
fn date_body<'t, 's: 't, I>() -> BoxedParser<'t, 's, I, (u8, u8, Option<u16>)>
where
    I: TokenInput<'t, 's>,
{
    let year_after = punct(',').or_not().ignore_then(space()).ignore_then(year());
    // `15th march 2024`, `15 march`.
    let day_month = month_day()
        .then_ignore(space())
        .then(month())
        .then(year_after.clone().or_not())
        .map(|((day, month), year)| (day, month, year));
    // `march 15 2024`, `march 15th, 2024`, `march 15`.
    let month_day_year = month()
        .then_ignore(space())
        .then(month_day())
        .then(year_after.clone().or_not())
        .map(|((month, day), year)| (day, month, year));
    // `the 15th of march 2024`.
    let the_day_of = word_ci("the")
        .ignore_then(space())
        .ignore_then(month_day())
        .then_ignore(space())
        .then_ignore(word_ci("of"))
        .then_ignore(space())
        .then(month())
        .then(year_after.or_not())
        .map(|((day, month), year)| (day, month, year));
    // `15.03.2024`, `15/03/2024`, `03/15/2024`, `15-03-24`.
    let separator = choice((punct('.').to('.'), punct('/').to('/'), punct('-').to('-')));
    let numeric = two_digit_number()
        .then(separator.clone())
        .then(two_digit_number())
        .then(separator)
        .then(short_or_long_year())
        .validate(|((((first, sep), second), sep2), year), extra, emitter| {
            let mut fail = |reason: String| emitter.emit(Rich::custom(extra.span(), reason));
            if sep != sep2 {
                fail("mixed date separators; use `.`, `/` or `-` throughout".to_owned());
                return (1, 1, Some(year));
            }
            // Day first after dots; with `/` or `-` the order is only clear
            // when one side cannot be a month.
            let (day, month) = match sep {
                '.' => (first, second),
                _ if first == second || first > 12 => (first, second),
                _ if second > 12 => (second, first),
                _ => {
                    fail(format!(
                        "`{first}{sep}{second}` could be either day first or month first: name \
                         the month (`{first} {}`) or write `{year}-{second:02}-{first:02}`",
                        MONTHS[usize::from(second.clamp(1, 12) - 1)].0
                    ));
                    (first, second)
                }
            };
            (day, month, Some(year))
        });
    // `2024/03/15`.
    let year_first = four_digit_number()
        .then_ignore(punct('/'))
        .then(two_digit_number())
        .then_ignore(punct('/'))
        .then(two_digit_number())
        .map(|((year, month), day)| (day, month, Some(year)));
    choice((day_month, month_day_year, the_day_of, numeric, year_first))
        .validate(|(day, month, year), extra, emitter| {
            let valid = time_utils::is_valid_calendar_date(year.unwrap_or(2000), month, day);
            if !valid {
                emitter.emit(Rich::custom(extra.span(), "invalid calendar date"));
            }
            (day, month, year)
        })
        .labelled("date")
        .boxed()
}

/// A time after a date: `at 3pm`, `at half past 3`, or a time with a colon
/// or am/pm. A 12-hour time is read in the daytime; `midnight` is rejected,
/// as it could start or end the date.
fn date_time<'t, 's: 't, I>(
    at_clock: BoxedParser<'t, 's, I, Clock>,
    strict_clock: BoxedParser<'t, 's, I, Clock>,
) -> BoxedParser<'t, 's, I, Time>
where
    I: TokenInput<'t, 's>,
{
    space()
        .ignore_then(choice((
            word_ci("at").ignore_then(space()).ignore_then(at_clock),
            strict_clock,
        )))
        .validate(|clock, extra, emitter| match clock {
            Clock::Exact(time) => time,
            Clock::Twelve(time) => in_daytime(time),
            Clock::Midnight => {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "`midnight` on a date could start or end it: write `at 0:00` or `at 23:59`",
                ));
                at(0, 0)
            }
        })
        .boxed()
}

/// The expression for a date and an optional time.
fn date_expression(
    (day, month, year): (u8, u8, Option<u16>),
    time: Option<Time>,
) -> TimeExpression {
    let time = time.map(|time| Time {
        hour: time_utils::convert_12_to_24_hour(time.hour, time.meridiem.as_ref()),
        meridiem: None,
        ..time
    });
    match (year, time) {
        (Some(year), None) => TimeExpression::Date(StandardDate { day, month, year }),
        (Some(year), Some(time)) => TimeExpression::Absolute(AbsoluteTime {
            year,
            month,
            day,
            hour: Some(time.hour),
            minute: Some(time.minute),
            second: Some(time.second),
            nanosecond: None,
            timezone: None,
        }),
        (None, time) => TimeExpression::YearlessDate { day, month, time },
    }
}

/// A date, optionally after `on` and with a time: `15th march 2024`, `on
/// march 15th`, `15/03/2024 at 14:30`. Without a year it is a
/// [`TimeExpression::YearlessDate`], the date's next occurrence.
fn date_expr<'t, 's: 't, I>(
    shared: &Shared<'t, 's, I>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone + use<'t, 's, I>
where
    I: TokenInput<'t, 's>,
{
    word_ci("on")
        .then(space())
        .or_not()
        .ignore_then(shared.date_body.clone())
        .then(shared.date_time.clone().or_not())
        .map(|(date, time)| date_expression(date, time))
}

// ===== Expressions =====

/// The sub-parsers several rules use, built once per [`parser`] and shared
/// as cheap clones: building them anew for every use made each parse several
/// times slower.
struct Shared<'t, 's, I: TokenInput<'t, 's>> {
    strict_clock: BoxedParser<'t, 's, I, Clock>,
    at_clock: BoxedParser<'t, 's, I, Clock>,
    date_body: BoxedParser<'t, 's, I, (u8, u8, Option<u16>)>,
    date_time: BoxedParser<'t, 's, I, Time>,
    day_reference: BoxedParser<'t, 's, I, (DayReference, Option<Part>)>,
}

impl<'t, 's: 't, I: TokenInput<'t, 's>> Shared<'t, 's, I> {
    fn new() -> Self {
        let (strict_clock, at_clock) = (strict_clock(), at_clock());
        Self {
            date_time: date_time(at_clock.clone(), strict_clock.clone()),
            strict_clock,
            at_clock,
            date_body: date_body(),
            day_reference: day_reference().boxed(),
        }
    }
}

/// A day, and an optional tail: a time, a part of the day, or a date after a
/// weekday.
///
/// This is the left-factored form of `tomorrow`, `tomorrow morning`,
/// `tomorrow at 3:30 pm`, `tomorrow 3pm`, `tomorrow noon`, `tomorrow evening
/// at 8` and `friday, march 15 2024`: they share [`day_reference`], so under
/// an ordered `choice` the bare form would commit on `tomorrow` and strand
/// the rest. Parsing the day once and the rest as an optional tail removes
/// the ambiguity.
fn day_expr<'t, 's: 't, I>(
    shared: &Shared<'t, 's, I>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone + use<'t, 's, I>
where
    I: TokenInput<'t, 's>,
{
    #[derive(Clone)]
    enum Tail {
        At(Clock),
        Part(Part, Option<Clock>),
        Date((u8, u8, Option<u16>), Option<Time>),
    }
    let at_time = word_ci("at")
        .ignore_then(space())
        .ignore_then(shared.at_clock.clone());
    let tail = choice((
        punct(',')
            .then(space())
            .ignore_then(shared.date_body.clone())
            .then(shared.date_time.clone().or_not())
            .map(|(date, time)| Tail::Date(date, time)),
        space().ignore_then(choice((
            at_time.clone().map(Tail::At),
            part_of_day()
                .then(space().ignore_then(at_time).or_not())
                .map(|(part, clock)| Tail::Part(part, clock)),
            shared.strict_clock.clone().map(Tail::At),
            named_time().map(Tail::At),
        ))),
    ));
    shared.day_reference.clone().then(tail.or_not()).validate(
        |((day, part), tail), extra, emitter| {
            let result = match (part, tail) {
                (None, None) => Ok(TimeExpression::Day(day)),
                (Some(part), None) | (None, Some(Tail::Part(part, None))) => {
                    Ok(day_time(day, at(part.default_hour(), 0)))
                }
                (None, Some(Tail::At(clock))) => on_day(day, clock),
                (Some(part), Some(Tail::At(clock)))
                | (None, Some(Tail::Part(part, Some(clock)))) => in_part(day, part, clock),
                (Some(_), Some(Tail::Part(..))) => {
                    Err("the part of the day is already named".to_owned())
                }
                (_, Some(Tail::Date(date, time))) => weekday_date(day, part, date, time),
            };
            result.unwrap_or_else(|reason| {
                emitter.emit(Rich::custom(extra.span(), reason));
                TimeExpression::Day(day)
            })
        },
    )
}

/// `friday, march 15 2024`: the weekday must be the date's.
fn weekday_date(
    day: DayReference,
    part: Option<Part>,
    date: (u8, u8, Option<u16>),
    time: Option<Time>,
) -> std::result::Result<TimeExpression, String> {
    let DayReference::Weekday {
        day: weekday,
        modifier: None,
    } = day
    else {
        return Err("only a weekday may come before a date".to_owned());
    };
    if part.is_some() {
        return Err("only a weekday may come before a date".to_owned());
    }
    let (month_day, month, year) = date;
    let Some(year) = year else {
        return Err("a weekday before a date needs the year: `friday, march 15 2024`".to_owned());
    };
    let actual = weekday_of(year, month, month_day);
    if actual != weekday {
        let name = WEEKDAYS
            .iter()
            .find(|(_, day)| *day == actual)
            .map_or("", |(name, _)| name);
        return Err(format!("that date is a {name}"));
    }
    Ok(date_expression(date, time))
}

/// `noon`, `midnight`, `teatime`, optionally followed by a day: `noon
/// tomorrow`, `midnight tomorrow` (the midnight that ends tomorrow). Alone,
/// `midnight` is the next 00:00.
fn named_expr<'t, 's: 't, I>(
    shared: &Shared<'t, 's, I>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone + use<'t, 's, I>
where
    I: TokenInput<'t, 's>,
{
    named_time()
        .then(space().ignore_then(shared.day_reference.clone()).or_not())
        .validate(|(clock, day), extra, emitter| {
            let result = match (clock, day) {
                (Clock::Exact(time) | Clock::Twelve(time), None) => Ok(TimeExpression::Time(time)),
                (Clock::Midnight, None) => Ok(TimeExpression::Time(at(0, 0))),
                (clock, Some((day, None))) => on_day(day, clock),
                (_, Some((_, Some(_)))) => Err("name a day, not a part of it".to_owned()),
            };
            result.unwrap_or_else(|reason| {
                emitter.emit(Rich::custom(extra.span(), reason));
                TimeExpression::Now
            })
        })
}

/// A clock time on its own: `15:30` and `3 pm` as written, `half past 3`
/// on the 12-hour clock ([`TimeExpression::TwelveHourTime`]).
fn clock_expr<'t, 's: 't, I>(
    shared: &Shared<'t, 's, I>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone + use<'t, 's, I>
where
    I: TokenInput<'t, 's>,
{
    shared.strict_clock.clone().map(|clock| match clock {
        Clock::Exact(time) => TimeExpression::Time(time),
        Clock::Twelve(time) => TimeExpression::TwelveHourTime(time),
        Clock::Midnight => TimeExpression::Time(at(0, 0)),
    })
}

/// "eod", "end of day", "end of the day": today at 17:00.
fn end_of_day<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([("eod", ()), ("end of day", ()), ("end of the day", ())])
        .to(day_time(DayReference::Today, at(17, 0)))
}

/// Bare "fortnight" = 2 weeks (future direction assumed for scheduling).
///
/// This is only the standalone reading. As a *unit* (`in a fortnight`, `three
/// fortnights ago`) a fortnight is handled by [`time_unit`], which those
/// rules reach after their own leading token (`in`) or count, so neither can
/// succeed on a prefix of the other.
fn fortnight<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("fortnight").to(TimeExpression::Relative(RelativeTime {
        amount: 2,
        unit: TimeUnit::Week,
        direction: Direction::Future,
    }))
}

/// "later" / "later today" — vague future (~2 hours).
fn later_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // Left-factored on the shared `later`, so the bare form can no longer
    // shadow `later today` and the order of the two readings is irrelevant.
    word_ci("later")
        .ignore_then(space().ignore_then(word_ci("today")).or_not())
        .map(|today| match today {
            Some(()) => TimeExpression::LaterToday,
            None => TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        })
}

/// `in <amount>`.
fn relative_future<'t, 's: 't, I>(
    amount: BoxedParser<'t, 's, I, Written>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("in")
        .ignore_then(space())
        .ignore_then(amount)
        .validate(|written, _, emitter| relative_expression(written, Direction::Future, emitter))
}

/// `<amount> ago`, `<amount> from now`, `<amount> from today`: one rule, as
/// all three start with the amount.
fn amount_then<'t, 's: 't, I>(
    amount: BoxedParser<'t, 's, I, Written>,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    amount
        .then_ignore(space())
        .then(choice((
            word_ci("ago").to(Direction::Past),
            phrases_ci([("from now", ()), ("from today", ())]).to(Direction::Future),
        )))
        .validate(|(written, direction), _, emitter| {
            relative_expression(written, direction, emitter)
        })
}

fn parser<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>>
where
    I: TokenInput<'t, 's>,
{
    // An ordered `choice`, which is only safe because the grammar is
    // left-factored: every family of expressions sharing a leading token is
    // parsed by a single alternative that treats the rest as an optional tail
    // (see [`day_expr`], [`date_body`], [`named_expr`], [`amount_then`],
    // [`later_expr`], [`iso_datetime`]). What remains are alternatives that
    // either start on different tokens or fail without committing (`15
    // march` and `15 minutes ago` diverge on the second token, `15:30` on
    // the first punctuation), so none can succeed on a proper prefix of
    // another's match and strand the rest of the input against `end()`. The
    // order below is therefore documentation, not semantics.
    let amount = amount();
    let shared = Shared::new();
    choice((
        iso_datetime().labelled("ISO 8601 datetime"),
        date_expr(&shared).labelled("calendar date"),
        day_expr(&shared).labelled("day, optionally with a time"),
        word_ci("now").to(TimeExpression::Now).labelled("`now`"),
        end_of_day().labelled("end of day"),
        named_expr(&shared).labelled("noon/midnight"),
        clock_expr(&shared).labelled("time of day"),
        relative_future(amount.clone()).labelled("`in <n> <unit>`"),
        amount_then(amount).labelled("`<n> <unit> ago`"),
        fortnight().labelled("fortnight"),
        later_expr().labelled("later/later today"),
    ))
    .padded_by(opt_space())
    .then_ignore(end())
}

/// What empty (or whitespace-only) input is told to try instead; every
/// backticked example must parse in English, which a regression test checks.
const EMPTY_INPUT_HINT: &str =
    "input is empty; expected a time expression like `now`, `in 5 minutes`, or an ISO date";

impl LanguageParser for EnglishParser {
    fn parse(&self, input: &str) -> Result<TimeExpression> {
        let tokens = lex(input);
        parser()
            .parse(token_stream(input, &tokens))
            .into_result()
            .map_err(|errs| {
                rich_errors_to_temps_error_with_empty_hint(input, errs, EMPTY_INPUT_HINT)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: u8, minute: u8, meridiem: Option<Meridiem>) -> Time {
        Time {
            hour,
            minute,
            second: 0,
            meridiem,
        }
    }

    fn weekday_ref(day: Weekday, modifier: Option<WeekdayModifier>) -> DayReference {
        DayReference::Weekday { day, modifier }
    }

    /// Each left-factored rule, run on its own up to `end()`, must parse the
    /// bare form *and* every extension of it to the right value. Un-factoring
    /// a rule into sibling alternatives lets the bare form commit first and
    /// strand the tail, which turns the extended rows here into `None`.
    #[test]
    fn left_factored_rules_parse_the_bare_and_the_extended_form() {
        use DayReference::{DayAfterTomorrow, Today, Tomorrow};
        use TimeExpression::{Day, DayTime as At};
        let with = |day, time| At(DayTime { day, time });
        let next_monday = weekday_ref(Weekday::Monday, Some(WeekdayModifier::Next));
        let friday = weekday_ref(Weekday::Friday, None);

        for (input, expected) in [
            ("tomorrow", Day(Tomorrow)),
            ("tomorrow morning", with(Tomorrow, time(8, 0, None))),
            (
                "tomorrow at 3:30 pm",
                with(Tomorrow, time(3, 30, Some(Meridiem::PM))),
            ),
            (
                "tomorrow at 3 pm",
                with(Tomorrow, time(3, 0, Some(Meridiem::PM))),
            ),
            (
                "tomorrow 3pm",
                with(Tomorrow, time(3, 0, Some(Meridiem::PM))),
            ),
            ("tomorrow evening at 8", with(Tomorrow, time(20, 0, None))),
            ("today", Day(Today)),
            ("today afternoon", with(Today, time(13, 0, None))),
            ("next Monday", Day(next_monday)),
            (
                "next Monday at 9:00 am",
                with(next_monday, time(9, 0, Some(Meridiem::AM))),
            ),
            ("friday", Day(friday)),
            ("friday evening", with(friday, time(18, 0, None))),
            ("the day after tomorrow", Day(DayAfterTomorrow)),
            (
                "the day after tomorrow at 10:00",
                with(DayAfterTomorrow, time(10, 0, None)),
            ),
        ] {
            assert_eq!(
                run!(input, day_expr(&Shared::new())),
                Some(expected),
                "day_expr on {input:?}"
            );
        }

        for (input, expected) in [
            (
                "later",
                TimeExpression::Relative(RelativeTime {
                    amount: 2,
                    unit: TimeUnit::Hour,
                    direction: Direction::Future,
                }),
            ),
            ("later today", TimeExpression::LaterToday),
        ] {
            assert_eq!(
                run!(input, later_expr()),
                Some(expected),
                "later_expr on {input:?}"
            );
        }
    }
}
