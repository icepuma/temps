use chumsky::{error::Rich, prelude::*};

use crate::{
    DayReference, DayTime, Direction, LanguageParser, RelativeTime, Result, StandardDate, Time,
    TimeExpression, TimeUnit, Weekday, WeekdayModifier,
    common::{
        ParserError, TokenInput, digit_number, exactly_two_digit_number, four_digit_number,
        iso_datetime, opt_space, phrases_ci, phrases_cs, punct, space, token_stream,
        two_digit_number, word_ci, word_cs,
    },
    error::rich_errors_to_temps_error_with_empty_hint,
    lexer::{Token, lex},
    time_utils,
};

/// Parser for German natural language time expressions.
///
/// German nouns (e.g., "Sekunden", "Minuten") are matched case-sensitively
/// to follow German orthographic rules, while abbreviations (e.g., "sek", "min")
/// are matched case-insensitively for convenience. A noun in the wrong case
/// (`montag`, `MINUTEN`) is still rejected, but with a hint naming the
/// correctly capitalised spelling instead of the error an unknown word gets.
pub struct GermanParser;

/// `zwei` … `zwölf`: a count written as a word, which takes the plural.
/// One is the article `einer`/`einem` instead, agreeing with the noun (see
/// [`amount_and_unit`]); digits are parsed there too, where they may take a
/// decimal tail.
fn number_word<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_cs([
        ("zwei", 2i64),
        ("drei", 3),
        ("vier", 4),
        ("fünf", 5),
        ("fuenf", 5),
        ("sechs", 6),
        ("sieben", 7),
        ("acht", 8),
        ("neun", 9),
        ("zehn", 10),
        ("elf", 11),
        ("zwölf", 12),
        ("zwoelf", 12),
    ])
}

/// Which form a unit word takes after `in` / `vor`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    /// `Stunde`, after `einer` or `1`.
    Singular,
    /// `Stunden`, `Tagen`: the dative plural, after any other amount.
    DativePlural,
    /// `Tage`, `Monate`, `Jahre`: plural, but not dative, so never right
    /// after `in` / `vor`. Recognised only to name the right form.
    OtherPlural,
    /// `sek`, `min`, `std`: fit any amount.
    Abbreviation,
}

/// The unit nouns, capitalised as German writes them.
const UNIT_NOUNS: [(&str, (TimeUnit, Form)); 17] = [
    ("Sekunde", (TimeUnit::Second, Form::Singular)),
    ("Sekunden", (TimeUnit::Second, Form::DativePlural)),
    ("Minute", (TimeUnit::Minute, Form::Singular)),
    ("Minuten", (TimeUnit::Minute, Form::DativePlural)),
    ("Stunde", (TimeUnit::Hour, Form::Singular)),
    ("Stunden", (TimeUnit::Hour, Form::DativePlural)),
    ("Tag", (TimeUnit::Day, Form::Singular)),
    ("Tage", (TimeUnit::Day, Form::OtherPlural)),
    ("Tagen", (TimeUnit::Day, Form::DativePlural)),
    ("Woche", (TimeUnit::Week, Form::Singular)),
    ("Wochen", (TimeUnit::Week, Form::DativePlural)),
    ("Monat", (TimeUnit::Month, Form::Singular)),
    ("Monate", (TimeUnit::Month, Form::OtherPlural)),
    ("Monaten", (TimeUnit::Month, Form::DativePlural)),
    ("Jahr", (TimeUnit::Year, Form::Singular)),
    ("Jahre", (TimeUnit::Year, Form::OtherPlural)),
    ("Jahren", (TimeUnit::Year, Form::DativePlural)),
];

/// The noun `unit` takes in `form`.
fn unit_noun(unit: TimeUnit, form: Form) -> &'static str {
    UNIT_NOUNS
        .iter()
        .find(|(_, entry)| *entry == (unit, form))
        .map_or("", |(noun, _)| noun)
}

/// `einer` for the feminine units (and their abbreviations), `einem` for
/// `Tag`, `Monat` and `Jahr`.
fn dative_article(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Day | TimeUnit::Month | TimeUnit::Year => "einem",
        TimeUnit::Second | TimeUnit::Minute | TimeUnit::Hour | TimeUnit::Week => "einer",
    }
}

/// Why a unit word in `form` cannot follow the amount, if it cannot: `in 1
/// Stunden`, `in 5 Minute` and `vor 2 Tage` name the form German uses.
fn agreement_error(plural: bool, unit: TimeUnit, form: Form) -> Option<String> {
    let expected = if plural {
        Form::DativePlural
    } else {
        Form::Singular
    };
    (form != expected && form != Form::Abbreviation)
        .then(|| format!("write `{}` here", unit_noun(unit, expected)))
}

/// The weekday nouns, capitalised as German writes them.
const WEEKDAY_NOUNS: [(&str, Weekday); 8] = [
    ("Montag", Weekday::Monday),
    ("Dienstag", Weekday::Tuesday),
    ("Mittwoch", Weekday::Wednesday),
    ("Donnerstag", Weekday::Thursday),
    ("Freitag", Weekday::Friday),
    ("Samstag", Weekday::Saturday),
    ("Sonnabend", Weekday::Saturday),
    ("Sonntag", Weekday::Sunday),
];

/// Recognise one of `nouns` written in the wrong case — `montag`, `MINUTEN` —
/// only to reject it with a hint naming the correct spelling.
///
/// The noun tables match case-sensitively, so without this a miscased noun
/// got the same "expected Wochentag, found `montag`" a nonsense word gets.
/// It must come after the case-sensitive table in a `choice`, which then
/// claims every correctly cased noun first.
///
/// The hint is emitted through `validate`, which records a secondary error
/// but lets the parse carry on: any emitted error still fails the parse as a
/// whole, so this accepts nothing new, but the message survives. A `try_map`
/// failure would be a primary error instead, and the enclosing category
/// `.labelled(...)` would replace it with just the category name.
fn miscased_noun<'t, 's: 't, I, T, const N: usize>(
    nouns: [(&'static str, T); N],
) -> impl Parser<'t, I, T, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
    T: Clone + 't,
{
    phrases_ci(nouns.map(|(noun, value)| (noun, (value, noun)))).validate(
        |(value, noun), extra, emitter| {
            emitter.emit(Rich::custom(
                extra.span(),
                format!("German nouns are capitalised; write `{noun}`"),
            ));
            value
        },
    )
}

fn time_unit<'t, 's: 't, I>() -> impl Parser<'t, I, (TimeUnit, Form), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        // Nouns keep their capitalisation; abbreviations stay case-insensitive.
        phrases_cs(UNIT_NOUNS),
        phrases_ci([
            ("sek", (TimeUnit::Second, Form::Abbreviation)),
            ("min", (TimeUnit::Minute, Form::Abbreviation)),
            ("std", (TimeUnit::Hour, Form::Abbreviation)),
        ]),
        miscased_noun(UNIT_NOUNS),
    ))
    .labelled("Zeiteinheit")
}

fn weekday<'t, 's: 't, I>() -> impl Parser<'t, I, Weekday, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(WEEKDAY_NOUNS),
        phrases_ci([
            ("mo", Weekday::Monday),
            ("di", Weekday::Tuesday),
            ("mi", Weekday::Wednesday),
            ("do", Weekday::Thursday),
            ("fr", Weekday::Friday),
            ("sa", Weekday::Saturday),
            ("so", Weekday::Sunday),
        ]),
        miscased_noun(WEEKDAY_NOUNS),
    ))
    .labelled("Wochentag")
}

fn day_shortcuts<'t, 's: 't, I>() -> impl Parser<'t, I, DayReference, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // All five are adverbs, not nouns, so they stay case-insensitive: a
    // sentence-initial `Übermorgen` reads the same as `übermorgen`.
    //
    // `übermorgen` and `vorgestern` are single words rather than the phrases
    // English needs ("the day after tomorrow"), and matching is per whole
    // token, so neither can shadow `morgen`/`gestern` nor be shadowed by them,
    // and `vorgestern` cannot be mistaken for the `vor <n> <Einheit>`
    // preposition. `german_lexicon.rs` pins that.
    phrases_ci([
        ("heute", DayReference::Today),
        ("gestern", DayReference::Yesterday),
        ("morgen", DayReference::Tomorrow),
        ("übermorgen", DayReference::DayAfterTomorrow),
        ("uebermorgen", DayReference::DayAfterTomorrow),
        ("vorgestern", DayReference::DayBeforeYesterday),
    ])
}

/// The modifiers a masculine weekday takes without an article: accusative
/// `nächsten Montag` (the usual form) or nominative `nächster Montag`.
/// `diesen Montag` means the coming Monday, like English `this Monday`, so it
/// carries no modifier.
const BARE_MODIFIERS: [(&str, Option<WeekdayModifier>); 12] = [
    ("letzten", Some(WeekdayModifier::Last)),
    ("letzter", Some(WeekdayModifier::Last)),
    ("vergangenen", Some(WeekdayModifier::Last)),
    ("vergangener", Some(WeekdayModifier::Last)),
    ("nächsten", Some(WeekdayModifier::Next)),
    ("nächster", Some(WeekdayModifier::Next)),
    ("naechsten", Some(WeekdayModifier::Next)),
    ("naechster", Some(WeekdayModifier::Next)),
    ("kommenden", Some(WeekdayModifier::Next)),
    ("kommender", Some(WeekdayModifier::Next)),
    ("diesen", None),
    ("dieser", None),
];

/// The modifiers after `am`, which takes the dative: `am nächsten Montag`.
/// `am diesen Montag` is ungrammatical (that would be `an diesem Montag`).
const AM_MODIFIERS: [(&str, Option<WeekdayModifier>); 5] = [
    ("letzten", Some(WeekdayModifier::Last)),
    ("vergangenen", Some(WeekdayModifier::Last)),
    ("nächsten", Some(WeekdayModifier::Next)),
    ("naechsten", Some(WeekdayModifier::Next)),
    ("kommenden", Some(WeekdayModifier::Next)),
];

/// `Montagabend`, `Freitagmorgen`: a weekday and a part of the day written as
/// one word, which is the standard spelling. Gives the weekday and the part
/// of the day.
fn weekday_compound(word: &str) -> Option<(Weekday, Part)> {
    WEEKDAY_NOUNS.iter().find_map(|&(noun, day)| {
        let part = word.strip_prefix(noun)?;
        PART_OF_DAY_NOUNS
            .iter()
            .find(|(noun, _)| {
                part.chars().all(char::is_lowercase) && part.eq_ignore_ascii_case(noun)
            })
            .map(|&(_, part)| (day, part))
    })
}

/// A weekday, or a weekday compound with its part of the day.
fn weekday_or_compound<'t, 's: 't, I>()
-> impl Parser<'t, I, (Weekday, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        weekday().map(|day| (day, None)),
        select! { Token::Word(word) if weekday_compound(word).is_some() => word }.map(|word| {
            let (day, part) = weekday_compound(word).expect("guarded by the select");
            (day, Some(part))
        }),
    ))
}

/// A day, and the part of the day if it was a weekday compound like
/// `Montagabend`.
fn day_reference<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let weekday_with = |modifiers: &'static [(&'static str, Option<WeekdayModifier>)]| {
        phrases_ci(modifiers.iter().copied())
            .labelled("nächsten/letzten/diesen")
            .then_ignore(space())
            .or_not()
            .then(weekday_or_compound())
            .map(|(modifier, (day, part))| {
                let modifier = modifier.flatten();
                (DayReference::Weekday { day, modifier }, part)
            })
    };
    // The alternatives start on disjoint words (`heute`/`gestern`/`morgen`,
    // `am`, a modifier or a weekday), so none can succeed on a proper prefix
    // of another's match. `am` is its own token and starts nothing else in
    // the German grammar.
    choice((
        day_shortcuts().map(|day| (day, None)),
        word_ci("am")
            .ignore_then(space())
            .ignore_then(weekday_with(&AM_MODIFIERS)),
        weekday_with(&BARE_MODIFIERS),
    ))
}

/// A clock time on the 24-hour clock: `14:30`, `9:45 Uhr`, `14:30:05`,
/// `14.30 Uhr`, or a whole hour, which German only writes with `Uhr`: `15 Uhr`.
///
/// Left-factored on the shared hour: what follows it is `:<mm>`, with an
/// optional `Uhr` after the minutes, `.<mm> Uhr`, or ` Uhr` directly; the
/// three start on disjoint tokens. The bare `15` (no time at all) and `14.30`
/// (perhaps a date) are rejected rather than guessed at.
fn clock_time<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let uhr = || space().ignore_then(word_ci("uhr"));
    // The hour may drop its leading zero (`9:45 Uhr`); the minute and second
    // are fixed-width, so `14:5` is rejected rather than guessed at.
    let minutes = punct(':')
        .ignore_then(exactly_two_digit_number())
        .then(punct(':').ignore_then(exactly_two_digit_number()).or_not())
        .then_ignore(uhr().or_not())
        .map(|(minute, second)| (minute, second.unwrap_or(0)));
    // `14.30 Uhr`, the dotted form German also writes. `Uhr` is required: a
    // bare `14.30` could be a truncated date. Against the date rule
    // `15.03.2024` neither form succeeds on a token-prefix of the other: the
    // time fails on the second `.` where it needs ` Uhr`, the date on ` Uhr`
    // where it needs `.`.
    let dotted = punct('.')
        .ignore_then(exactly_two_digit_number())
        .then_ignore(uhr())
        .map(|minute| (minute, 0));
    two_digit_number()
        .then(choice((minutes, dotted, uhr().to((0, 0)))))
        .validate(|(hour, (minute, second)), extra, emitter| {
            if !time_utils::is_valid_24_hour_time(hour, minute, second) {
                emitter.emit(Rich::custom(extra.span(), "invalid time"));
            }
            Time {
                hour,
                minute,
                second,
                meridiem: None,
            }
        })
}

/// A whole-hour [`Time`].
fn at_hour(hour: u8) -> Time {
    Time {
        hour,
        minute: 0,
        second: 0,
        meridiem: None,
    }
}

/// The hour a fraction is counted against, on the 12-hour clock these forms
/// use: `1`–`12` in digits, or the clock words `eins`–`zwölf` (`eins`, not
/// the numeral `ein`: `halb eins`). Nobody says `halb 0` or `Viertel nach 15`.
fn clock_hour<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        two_digit_number().validate(|hour, extra, emitter| {
            if !(1..=12).contains(&hour) {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "hour must be 1-12: `halb`, `Viertel` and `dreiviertel` count on the 12-hour clock",
                ));
            }
            hour
        }),
        phrases_cs([
            ("eins", 1u8),
            ("zwei", 2),
            ("drei", 3),
            ("vier", 4),
            ("fünf", 5),
            ("fuenf", 5),
            ("sechs", 6),
            ("sieben", 7),
            ("acht", 8),
            ("neun", 9),
            ("zehn", 10),
            ("elf", 11),
            ("zwölf", 12),
            ("zwoelf", 12),
        ]),
    ))
    .labelled("Stunde")
}

/// `halb vier` (3:30 — German counts the half towards the *coming* hour),
/// `Viertel nach drei` (3:15) and `Viertel vor vier` (3:45); the German
/// counterparts of English `half past` / `quarter past` / `quarter to`. Also
/// the East and South German `viertel acht` (7:15, a quarter of the way to
/// eight) and `dreiviertel vier` / `drei viertel vier` (3:45).
///
/// Both the hour named and the one before it are read on the 12-hour clock
/// (1–12), with no morning or afternoon: `Viertel nach zwölf` is 12:15 and
/// `halb eins` 12:30 (half past twelve, like English `half past 12`), so
/// `viertel eins`, `dreiviertel eins` and `Viertel vor eins` are 12:15, 12:45
/// and 12:45. German has no a.m./p.m. marker, so on its own such a time is
/// [`TimeExpression::TwelveHourTime`] (whichever reading comes next); after a
/// day it is read in the daytime, and a part of the day picks the reading
/// (see [`day_at`]).
fn fractional_time<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // The hour before `hour` on the 12-hour clock: twelve comes before one.
    // A wrong hour (`halb 0`) has already been reported by `clock_hour`, so
    // saturating only keeps it from panicking.
    let before = |hour: u8| {
        if hour == 1 {
            12
        } else {
            hour.saturating_sub(1)
        }
    };
    let then_hour = || space().ignore_then(clock_hour());
    let half = word_ci("halb")
        .ignore_then(then_hour())
        .map(move |hour| (before(hour), 30));
    // Left-factored on `Viertel`, with a tail `nach X` | `vor X` | `X` that
    // starts on disjoint tokens; as siblings, the bare `viertel X` could not
    // shadow the others (`nach` is no hour), but one rule keeps it that way.
    // The regional `viertel acht` is commonly written lower-case, so the word
    // is matched in any case; before `nach`/`vor` it is the noun, and a
    // lower-case `viertel` there gets the capitalisation hint, as `montag`
    // does.
    let quarter = choice((word_cs("Viertel").to(true), word_ci("viertel").to(false)))
        .then_ignore(space())
        .then(choice((
            word_ci("nach")
                .ignore_then(then_hour())
                .map(|hour| (hour, 15, true)),
            word_ci("vor")
                .ignore_then(then_hour())
                .map(move |hour| (before(hour), 45, true)),
            clock_hour().map(move |hour| (before(hour), 15, false)),
        )))
        .validate(|(capitalised, (hour, minute, noun)), extra, emitter| {
            if noun && !capitalised {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "German nouns are capitalised; write `Viertel`",
                ));
            }
            (hour, minute)
        });
    let three_quarters = phrases_ci([("dreiviertel", ()), ("drei viertel", ())])
        .ignore_then(then_hour())
        .map(move |hour| (before(hour), 45));
    choice((half, quarter, three_quarters)).map(|(hour, minute)| Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    })
}

/// `Mitternacht`, the counterpart of English `midnight`. Noon is not a named
/// time on its own: German says `mittags` or `zu Mittag` (see
/// [`midday`]), and `heute Mittag` after a day.
const NAMED_TIME_NOUNS: [(&str, ()); 1] = [("Mitternacht", ())];

fn named_time<'t, 's: 't, I>() -> impl Parser<'t, I, Clock, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(NAMED_TIME_NOUNS),
        miscased_noun(NAMED_TIME_NOUNS),
    ))
    .to(Clock::Midnight)
}

/// `mittags` and `zu Mittag`: noon, as German says it on its own.
fn midday<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    const MITTAG: [(&str, ()); 1] = [("Mittag", ())];
    choice((
        word_ci("mittags"),
        word_ci("zu")
            .ignore_then(space())
            .ignore_then(choice((phrases_cs(MITTAG), miscased_noun(MITTAG)))),
    ))
    .to(at_hour(12))
}

/// A clock time as written, before a day or a part of the day reads it.
#[derive(Clone, Copy)]
enum Clock {
    /// `15 Uhr`, `9:45`: the 24-hour clock, unless a part of the day reads an
    /// hour of 1-12 on the 12-hour clock (`heute Abend um 9:00` is 21:00).
    Digits(Time),
    /// `halb acht`, `Viertel nach zwölf`: always the 12-hour clock, hour 1-12.
    TwelveHour(Time),
    /// `Mitternacht`.
    Midnight,
}

impl Clock {
    /// The time as written, with no reading applied.
    fn time(self) -> Time {
        match self {
            Clock::Digits(time) | Clock::TwelveHour(time) => time,
            Clock::Midnight => at_hour(0),
        }
    }
}

/// A part of the day: a noun after a day (`heute Abend`), the second half of
/// a weekday compound (`Freitagabend`), or an adverb after a clock time (`um
/// 8 Uhr abends`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Morgen,
    Vormittag,
    Mittag,
    Nachmittag,
    Abend,
    Nacht,
}

impl Part {
    /// The hour the part stands for when no clock time is given. `Nacht` is
    /// 22:00 of the same day: 20:00 is still `Abend`.
    fn default_hour(self) -> u8 {
        match self {
            Part::Morgen => 8,
            Part::Vormittag => 10,
            Part::Mittag => 12,
            Part::Nachmittag => 13,
            Part::Abend => 18,
            Part::Nacht => 22,
        }
    }

    /// The first and last hour (24-hour clock) a clock time in this part may
    /// fall on. `Nacht` runs past midnight: 20-23 of the day named, then 0-4
    /// of the next.
    fn hours(self) -> (u8, u8) {
        match self {
            Part::Morgen => (4, 11),
            Part::Vormittag => (8, 12),
            Part::Mittag => (11, 14),
            Part::Nachmittag => (12, 18),
            Part::Abend => (17, 23),
            Part::Nacht => (20, 4),
        }
    }

    fn noun(self) -> &'static str {
        PART_OF_DAY_NOUNS
            .iter()
            .find(|(_, part)| *part == self)
            .map_or("", |(noun, _)| noun)
    }
}

/// The adverbs that put a clock time in a part of the day: `um 8 Uhr abends`,
/// `15 Uhr nachmittags`, `halb acht abends`. Lower-case, as adverbs are.
const PART_ADVERBS: [(&str, Part); 6] = [
    ("morgens", Part::Morgen),
    ("vormittags", Part::Vormittag),
    ("mittags", Part::Mittag),
    ("nachmittags", Part::Nachmittag),
    ("abends", Part::Abend),
    ("nachts", Part::Nacht),
];

/// A clock time on its own (digits or a fraction, not `Mitternacht`), and the
/// adverb that may follow it. The adverb is an optional tail, so the bare
/// time cannot commit before it.
fn clock_with_adverb<'t, 's: 't, I>(
    clock: impl Parser<'t, I, Clock, ParserError<'t, 's>> + Clone,
) -> impl Parser<'t, I, (Clock, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    clock.then(space().ignore_then(phrases_cs(PART_ADVERBS)).or_not())
}

/// `um` and a clock time: `um 15 Uhr`, `um halb acht`, `um 8 Uhr abends`, `um
/// Mitternacht`. The alternatives start on disjoint tokens (a number,
/// `halb`/`Viertel`/`dreiviertel`, `Mitternacht`).
fn um_time<'t, 's: 't, I>() -> impl Parser<'t, I, (Clock, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("um").ignore_then(space()).ignore_then(
        choice((
            clock_with_adverb(clock_time().map(Clock::Digits)),
            clock_with_adverb(fractional_time().map(Clock::TwelveHour)),
            named_time().map(|clock| (clock, None)),
        ))
        .labelled("Uhrzeit"),
    )
}

/// `<hour>` or `<hour>:<mm>` and `Uhr`, for a diagnostic.
fn uhr(time: Time) -> String {
    if time.minute == 0 {
        format!("{} Uhr", time.hour)
    } else {
        format!("{}:{:02} Uhr", time.hour, time.minute)
    }
}

/// `time` in `part`: the 24-hour time, and whether it falls on the day after
/// the one named (`heute Nacht um 1 Uhr`).
///
/// An hour of 1-12 may be read either way, and the part picks the reading:
/// `Abend um 8 Uhr` is 20:00, `Nachmittag um halb drei` 14:30, `Nacht um 12
/// Uhr` 00:00. Any other hour is already on the 24-hour clock and must fall
/// in the part: `Morgen um 20 Uhr` is an error.
fn in_part(part: Part, time: Time) -> std::result::Result<(Time, bool), String> {
    let (first, last) = part.hours();
    let wraps = first > last;
    let fits = |hour: u8| {
        if wraps {
            hour >= first || hour <= last
        } else {
            (first..=last).contains(&hour)
        }
    };
    let readings = if (1..=12).contains(&time.hour) {
        [time.hour % 12, time.hour % 12 + 12]
    } else {
        [time.hour; 2]
    };
    readings
        .into_iter()
        .find(|&hour| fits(hour))
        .map(|hour| (Time { hour, ..time }, wraps && hour <= last))
        .ok_or_else(|| {
            format!(
                "{} is not in the {} ({first}-{last} Uhr)",
                uhr(time),
                part.noun()
            )
        })
}

/// A 12-hour clock time after a day with no part of the day, read in the
/// daytime: 7-11 are the morning, 12 is noon and 1-6 the afternoon, so
/// `morgen um halb vier` is 15:30, `morgen um halb acht` 07:30 and `morgen um
/// halb eins` 12:30.
fn in_daytime(time: Time) -> Time {
    let hour = if (1..=6).contains(&time.hour) {
        time.hour + 12
    } else {
        time.hour
    };
    Time { hour, ..time }
}

fn weekday_after(day: Weekday) -> Weekday {
    match day {
        Weekday::Monday => Weekday::Tuesday,
        Weekday::Tuesday => Weekday::Wednesday,
        Weekday::Wednesday => Weekday::Thursday,
        Weekday::Thursday => Weekday::Friday,
        Weekday::Friday => Weekday::Saturday,
        Weekday::Saturday => Weekday::Sunday,
        Weekday::Sunday => Weekday::Monday,
    }
}

fn weekday_noun(day: Weekday) -> &'static str {
    WEEKDAY_NOUNS
        .iter()
        .find(|(_, weekday)| *weekday == day)
        .map_or("", |(noun, _)| noun)
}

/// The day after `day`, where a [`DayReference`] can name it.
///
/// A bare weekday's next occurrence is 0-6 days away, so the day after it is
/// the following weekday 1-7 days away, which is that weekday with
/// [`WeekdayModifier::Next`]. The day after `übermorgen`, and after a weekday
/// with `nächsten`/`letzten`, has no such name.
fn day_after(day: DayReference) -> Option<DayReference> {
    match day {
        DayReference::DayBeforeYesterday => Some(DayReference::Yesterday),
        DayReference::Yesterday => Some(DayReference::Today),
        DayReference::Today => Some(DayReference::Tomorrow),
        DayReference::Tomorrow => Some(DayReference::DayAfterTomorrow),
        DayReference::Weekday {
            day,
            modifier: None,
        } => Some(DayReference::Weekday {
            day: weekday_after(day),
            modifier: Some(WeekdayModifier::Next),
        }),
        _ => None,
    }
}

/// Why `what`, which falls on the day after `day`, cannot be said this way.
fn no_day_after(day: DayReference, what: &str) -> String {
    let following = match day {
        DayReference::Weekday { day, .. } => {
            format!("the {} after it", weekday_noun(weekday_after(day)))
        }
        _ => "the day after `übermorgen`".to_owned(),
    };
    format!("{what} falls on {following}, which cannot be named from here; write that day instead")
}

/// A bare clock time, with the adverb that may follow it. A 12-hour time
/// with no adverb is [`TimeExpression::TwelveHourTime`]; an adverb picks the
/// reading, and the time then rolls to its next occurrence like any bare time
/// (`um 2 Uhr nachts` is the next 02:00).
fn bare_time(
    (clock, adverb): (Clock, Option<Part>),
) -> std::result::Result<TimeExpression, String> {
    match (clock, adverb) {
        (Clock::TwelveHour(time), None) => Ok(TimeExpression::TwelveHourTime(time)),
        (clock, None) => Ok(TimeExpression::Time(clock.time())),
        (clock, Some(part)) => {
            in_part(part, clock.time()).map(|(time, _)| TimeExpression::Time(time))
        }
    }
}

/// A clock time on `day`, read in `part` if one was named.
///
/// `<Tag> um Mitternacht` is the midnight that ends the day: `heute um
/// Mitternacht` is tomorrow 00:00. A weekday's is ambiguous and is rejected
/// with a hint, as is `übermorgen`'s, which has no name.
fn day_at(
    day: DayReference,
    part: Option<Part>,
    clock: Clock,
) -> std::result::Result<TimeExpression, String> {
    let (day, time) =
        match (clock, part) {
            (Clock::Midnight, None) => {
                let next = day_after(day).filter(|_| !matches!(day, DayReference::Weekday { .. }));
                let next = next.ok_or_else(|| match day {
                DayReference::Weekday { day, modifier: None } => format!(
                    "`{this} um Mitternacht` could be either end of {this}; write `{} um 0 Uhr` \
                     for the midnight that ends it, or `{this} um 0 Uhr`",
                    weekday_noun(weekday_after(day)),
                    this = weekday_noun(day),
                ),
                _ => no_day_after(day, "the midnight that ends this day")
                    + ", with `um 0 Uhr`",
            })?;
                (next, at_hour(0))
            }
            (Clock::Digits(time), None) => (day, time),
            (Clock::TwelveHour(time), None) => (day, in_daytime(time)),
            (clock, Some(part)) => {
                let (time, next_day) = in_part(part, clock.time())?;
                if next_day {
                    let what = format!("{} in this {}", uhr(time), part.noun());
                    (
                        day_after(day).ok_or_else(|| no_day_after(day, &what))?,
                        time,
                    )
                } else {
                    (day, time)
                }
            }
        };
    Ok(day_time(day, time))
}

/// The parts of the day as nouns. `Mittag` is here too because German says
/// `heute Mittag` where English says `today at noon`.
///
/// Capitalised nouns: `heute Morgen` is this morning, while the lower-case
/// `morgen` is the day adverb "tomorrow", so `heute morgen` is rejected with
/// the capitalisation hint rather than read either way.
const PART_OF_DAY_NOUNS: [(&str, Part); 6] = [
    ("Morgen", Part::Morgen),
    ("Vormittag", Part::Vormittag),
    ("Mittag", Part::Mittag),
    ("Nachmittag", Part::Nachmittag),
    ("Abend", Part::Abend),
    ("Nacht", Part::Nacht),
];

/// A part of the day after a day, and whether it was the noun `Morgen`
/// (which `morgen` does not take: that is `morgen früh`).
fn part_of_day<'t, 's: 't, I>() -> impl Parser<'t, I, (Part, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let nouns = PART_OF_DAY_NOUNS.map(|(noun, part)| (noun, (part, noun == "Morgen")));
    choice((
        phrases_cs(nouns),
        // `morgen früh`, `heute früh`: an adverb, so case-insensitive.
        phrases_ci([
            ("früh", (Part::Morgen, false)),
            ("frueh", (Part::Morgen, false)),
        ]),
        miscased_noun(nouns),
    ))
}

/// What may follow a day.
#[derive(Clone, Copy)]
enum DayTail {
    /// `um 15 Uhr`, `um 8 Uhr abends`
    At(Clock, Option<Part>),
    /// `Abend`, `früh`, `Abend um 20 Uhr`: the part, whether it was the noun
    /// `Morgen`, and the clock time.
    Part(Part, bool, Option<(Clock, Option<Part>)>),
    /// `heute später`
    Later,
}

/// A day reference, optionally qualified by `um <Uhrzeit>`, a part of the
/// day (itself optionally followed by `um <Uhrzeit>`), or — after `heute` —
/// `später`.
///
/// The left-factored form of `morgen`, `morgen um 15:30`, `morgen Abend`,
/// `morgen Abend um 20 Uhr` and `heute später`, which all share the same
/// [`day_reference`] prefix; likewise the part of the day takes its `um` as a
/// tail. Under an ordered `choice` of siblings the shorter form would commit
/// and leave the rest for `end()` to reject. This is also why `heute Abend`
/// and `morgen früh` live here and not as standalone rules.
///
/// A part of the day, from a compound, a noun or an adverb after the time,
/// reads the clock time (see [`in_part`]); without one a 12-hour time is read
/// in the daytime (see [`in_daytime`]).
fn day_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let tail = choice((
        um_time().map(|(clock, adverb)| DayTail::At(clock, adverb)),
        part_of_day()
            .then(space().ignore_then(um_time()).or_not())
            .map(|((part, morgen), at)| DayTail::Part(part, morgen, at)),
        phrases_ci([("später", ()), ("spaeter", ())]).to(DayTail::Later),
    ));
    const NAMED_TWICE: &str = "the part of the day is already named";
    day_reference()
        .then(space().ignore_then(tail).or_not())
        .validate(|((day, compound), tail), extra, emitter| {
            let named = |part: Part| Ok(day_time(day, at_hour(part.default_hour())));
            let result = match (compound, tail) {
                (None, None) => Ok(TimeExpression::Day(day)),
                (Some(part), None) => named(part),
                (_, Some(DayTail::Later)) if compound.is_none() && day == DayReference::Today => {
                    Ok(TimeExpression::LaterToday)
                }
                (_, Some(DayTail::Later)) => Err("only `heute später` takes `später`".to_owned()),
                (Some(_), Some(DayTail::At(_, Some(_)) | DayTail::Part(..))) => {
                    Err(NAMED_TWICE.to_owned())
                }
                (part, Some(DayTail::At(clock, adverb))) => day_at(day, part.or(adverb), clock),
                (None, Some(DayTail::Part(_, true, _))) if day == DayReference::Tomorrow => {
                    Err("tomorrow morning is `morgen früh`".to_owned())
                }
                (None, Some(DayTail::Part(part, _, None))) => named(part),
                (None, Some(DayTail::Part(_, _, Some((_, Some(_)))))) => {
                    Err(NAMED_TWICE.to_owned())
                }
                (None, Some(DayTail::Part(part, _, Some((clock, None))))) => {
                    day_at(day, Some(part), clock)
                }
            };
            result.unwrap_or_else(|reason| {
                emitter.emit(Rich::custom(extra.span(), reason));
                TimeExpression::Day(day)
            })
        })
}

fn day_time(day: DayReference, time: Time) -> TimeExpression {
    TimeExpression::DayTime(DayTime { day, time })
}

/// `später` (in two hours), and `später am Tag` for English `later today`.
///
/// Left-factored on the shared `später`, so the bare form cannot shadow the
/// extended one. `heute später` is a tail of [`day_expr`].
fn later_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([("später", ()), ("spaeter", ())])
        .ignore_then(
            space()
                .ignore_then(word_ci("am"))
                .ignore_then(space())
                .ignore_then(word_cs("Tag"))
                .or_not(),
        )
        .map(|today| match today {
            Some(()) => TimeExpression::LaterToday,
            None => TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        })
}

/// An amount of one unit, as a [`RelativeTime`] carries it.
type Amount = (i64, TimeUnit);

/// `numerator / denominator` of `unit` as exact whole amounts, which is all
/// [`RelativeTime`] carries. Worked in `i128`, so only the result has to fit
/// an `i64`.
///
/// A whole amount keeps its unit. A fraction of a day or a week keeps its
/// whole days on the calendar, like any day amount, and only the rest of a
/// day becomes elapsed time: `2,5 Tage` is 2 days and 12 hours, `1,5 Wochen`
/// 10 days and 12 hours (the weeks become days), `einem halben Tag` 12 hours.
/// Any other fraction becomes the largest smaller unit that holds it
/// exactly, cascading hour → minute → second, or year → month. Months have no
/// fixed length, so a fraction of a month, like one of a second, has no exact
/// smaller unit and is an error.
fn exact_amount(
    numerator: i128,
    denominator: i128,
    unit: TimeUnit,
) -> std::result::Result<(Amount, Option<Amount>), &'static str> {
    let fit = |amount: i128| i64::try_from(amount).map_err(|_| "number too large");
    if matches!(unit, TimeUnit::Day | TimeUnit::Week) && numerator % denominator != 0 {
        let days = if unit == TimeUnit::Week {
            numerator * 7
        } else {
            numerator
        };
        let (whole, rest) = (days / denominator, days % denominator);
        let whole = (fit(whole)?, TimeUnit::Day);
        return Ok(match rest {
            0 => (whole, None),
            _ if whole.0 == 0 => (smallest_exact(rest, denominator, TimeUnit::Day)?, None),
            _ => (
                whole,
                Some(smallest_exact(rest, denominator, TimeUnit::Day)?),
            ),
        });
    }
    Ok((smallest_exact(numerator, denominator, unit)?, None))
}

/// `numerator / denominator` of `unit` as a whole amount of the largest unit
/// that holds it exactly; see [`exact_amount`].
fn smallest_exact(
    numerator: i128,
    denominator: i128,
    unit: TimeUnit,
) -> std::result::Result<Amount, &'static str> {
    fn gcd(a: i128, b: i128) -> i128 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let (mut numerator, mut denominator, mut unit) = (numerator, denominator, unit);
    loop {
        let divisor = gcd(numerator, denominator);
        (numerator, denominator) = (numerator / divisor, denominator / divisor);
        if denominator == 1 {
            let amount = i64::try_from(numerator).map_err(|_| "number too large")?;
            return Ok((amount, unit));
        }
        let (factor, smaller) = match unit {
            TimeUnit::Week => (7, TimeUnit::Day),
            TimeUnit::Day => (24, TimeUnit::Hour),
            TimeUnit::Hour => (60, TimeUnit::Minute),
            TimeUnit::Minute => (60, TimeUnit::Second),
            TimeUnit::Year => (12, TimeUnit::Month),
            TimeUnit::Second => return Err("not a whole number of seconds, the smallest unit"),
            TimeUnit::Month => {
                return Err("not a whole number of months, and months have no exact smaller unit");
            }
        };
        numerator = numerator.checked_mul(factor).ok_or("number too large")?;
        unit = smaller;
    }
}

/// How large a unit is, for checking that `und` goes from larger to smaller.
fn unit_rank(unit: TimeUnit) -> u8 {
    match unit {
        TimeUnit::Second => 0,
        TimeUnit::Minute => 1,
        TimeUnit::Hour => 2,
        TimeUnit::Day => 3,
        TimeUnit::Week => 4,
        TimeUnit::Month => 5,
        TimeUnit::Year => 6,
    }
}

/// `einer halben Stunde`, `einem halben Jahr`: dative, as `in` and `vor`
/// require. Second and month are listed only so `exact_amount` can reject
/// them with a reason.
const HALF_UNITS: [(&str, TimeUnit); 7] = [
    ("einer halben Sekunde", TimeUnit::Second),
    ("einer halben Minute", TimeUnit::Minute),
    ("einer halben Stunde", TimeUnit::Hour),
    ("einem halben Tag", TimeUnit::Day),
    ("einer halben Woche", TimeUnit::Week),
    ("einem halben Monat", TimeUnit::Month),
    ("einem halben Jahr", TimeUnit::Year),
];

/// `anderthalb`, `eineinhalb` and `zweieinhalb` … `zwölfeinhalb`, counted in
/// halves.
const AND_A_HALF: [(&str, i64); 15] = [
    ("anderthalb", 3),
    ("eineinhalb", 3),
    ("zweieinhalb", 5),
    ("dreieinhalb", 7),
    ("viereinhalb", 9),
    ("fünfeinhalb", 11),
    ("fuenfeinhalb", 11),
    ("sechseinhalb", 13),
    ("siebeneinhalb", 15),
    ("achteinhalb", 17),
    ("neuneinhalb", 19),
    ("zehneinhalb", 21),
    ("elfeinhalb", 23),
    ("zwölfeinhalb", 25),
    ("zwoelfeinhalb", 25),
];

/// The dative plurals `in anderthalb Stunden` / `vor zweieinhalb Tagen` take.
const DATIVE_PLURAL_UNITS: [(&str, TimeUnit); 7] = [
    ("Sekunden", TimeUnit::Second),
    ("Minuten", TimeUnit::Minute),
    ("Stunden", TimeUnit::Hour),
    ("Tagen", TimeUnit::Day),
    ("Wochen", TimeUnit::Week),
    ("Monaten", TimeUnit::Month),
    ("Jahren", TimeUnit::Year),
];

/// At most this many digits after a decimal comma, so `10^k` fits an `i64`
/// with room to spare.
const MAX_DECIMAL_PLACES: usize = 9;

/// The amount and unit after `in` / `vor`: `5 Minuten`, `einer Woche`, or a
/// fraction such as `einer halben Stunde`, `anderthalb Tagen`, `einer
/// Viertelstunde` or `1,25 Stunden`, as `(numerator, denominator, unit)` and
/// the span of the amount; [`exact_amount`] turns it into whole amounts.
///
/// The noun agrees with the amount as `in` / `vor` require: the singular
/// after `1` and after `einer`/`einem` (whose gender must match, `einer
/// Stunde` but `einem Tag`), the dative plural after anything else (`in 2
/// Tagen`, not `in 2 Tage`). The abbreviations fit any amount.
///
/// The fractions share their leading `einer`/`einem` with the whole-number
/// form, but that form fails on `halben` / `Viertelstunde` rather than
/// succeeding on a prefix, so the alternatives cannot shadow each other. A
/// decimal comma is a tail of the digit amount, not a sibling rule, so `1`
/// cannot commit before `,5`.
fn amount_and_unit<'t, 's: 't, I>()
-> impl Parser<'t, I, ((i128, i128, TimeUnit), SimpleSpan), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // Each alternative yields `(numerator, denominator, unit)` and the span
    // of its amount, which is where an inexact fraction's diagnostic points.
    let halves = choice((
        phrases_cs(HALF_UNITS).map(|unit| (1, unit)),
        phrases_cs(AND_A_HALF)
            .then_ignore(space())
            .then(phrases_cs(DATIVE_PLURAL_UNITS)),
    ))
    .map_with(|(halves, unit), extra| ((i128::from(halves), 2, unit), extra.span()));
    let quarter_hours = phrases_cs([("einer Viertelstunde", 15), ("einer Dreiviertelstunde", 45)])
        .map_with(|minutes, extra| ((minutes, 1, TimeUnit::Minute), extra.span()));
    let decimal_places = select! { Token::Number(digits) => digits }
        .labelled("Nachkommastellen")
        .validate(|digits: &str, extra, emitter| {
            if digits.len() > MAX_DECIMAL_PLACES {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("at most {MAX_DECIMAL_PLACES} decimal places"),
                ));
                return (0, 1);
            }
            // Trailing zeros change nothing: `1,50` is `1,5`.
            let digits = digits.trim_end_matches('0');
            let places = u32::try_from(digits.len()).unwrap_or(0);
            (digits.parse::<i128>().unwrap_or(0), 10i128.pow(places))
        });
    // The unit with its span, for a diagnostic that points at the noun.
    let unit = || time_unit().map_with(|unit, extra| (unit, extra.span()));
    // `1,5 Stunden`: the decimal comma is a tail of the digits. The fraction
    // is `(numerator, 10^places)` and the span of `,5`.
    type Fraction = Option<((i128, i128), SimpleSpan)>;
    let decimal = punct(',')
        .ignore_then(decimal_places)
        .map_with(|fraction, extra| Some((fraction, extra.span())))
        .then_ignore(space())
        .then(unit());
    let whole = space().ignore_then(unit()).map(|unit| (None, unit));
    let digits = digit_number()
        .map_with(|whole, extra| (whole, extra.span()))
        .then(choice((decimal, whole)))
        .validate(
            |((whole, span), (fraction, ((unit, form), unit_span))): (
                (i64, SimpleSpan),
                (Fraction, _),
            ),
             _,
             emitter| {
                // A decimal takes the plural, even `1,0 Stunden`.
                if let Some(reason) = agreement_error(fraction.is_some() || whole != 1, unit, form)
                {
                    emitter.emit(Rich::custom(unit_span, reason));
                }
                let whole = i128::from(whole);
                let Some(((numerator, denominator), fraction_span)) = fraction else {
                    return ((whole, 1, unit), span);
                };
                let span = SimpleSpan::from(span.start..fraction_span.end);
                // At most an i64 times 10^9: no overflow in an i128.
                ((whole * denominator + numerator, denominator, unit), span)
            },
        );
    let word = number_word()
        .map_with(|amount, extra| (amount, extra.span()))
        .then_ignore(space())
        .then(unit())
        .validate(|((amount, span), ((unit, form), unit_span)), _, emitter| {
            if let Some(reason) = agreement_error(true, unit, form) {
                emitter.emit(Rich::custom(unit_span, reason));
            }
            ((i128::from(amount), 1, unit), span)
        });
    // `einer Stunde`, `einem Tag`: the article is the amount, so it agrees
    // with the noun in number and gender.
    let one = phrases_cs([("einer", "einer"), ("einem", "einem")])
        .then_ignore(space())
        .then(unit())
        .validate(|(article, ((unit, form), unit_span)), extra, emitter| {
            if article != dative_article(unit) || agreement_error(false, unit, form).is_some() {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!(
                        "write `{} {}` here",
                        dative_article(unit),
                        unit_noun(unit, Form::Singular)
                    ),
                ));
            }
            ((1, 1, unit), unit_span)
        });
    choice((
        halves,
        quarter_hours,
        choice((digits, word, one)).labelled("Zahl"),
    ))
}

fn relative<'t, 's: 't, I>(
    preposition: &'static str,
    direction: Direction,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // `in 3 Stunden und 20 Minuten`: the second amount is a tail of the
    // first, so the single amount cannot commit before `und`.
    let and = space()
        .ignore_then(word_ci("und"))
        .ignore_then(space())
        .ignore_then(amount_and_unit());
    word_ci(preposition)
        .ignore_then(space())
        .ignore_then(amount_and_unit().then(and.or_not()))
        .validate(
            move |(((numerator, denominator, unit), span), and), extra, emitter| {
                let mut fail = |span, reason: &str| {
                    emitter.emit(Rich::custom(span, reason));
                    ((0, unit), None)
                };
                let (first, second) = match and {
                    None => exact_amount(numerator, denominator, unit)
                        .unwrap_or_else(|reason| fail(span, reason)),
                    Some(((numerator2, denominator2, unit2), span2)) => {
                        let whole = |numerator: i128, denominator: i128| {
                            (numerator % denominator == 0)
                                .then(|| i64::try_from(numerator / denominator).ok())
                        };
                        match (
                            whole(numerator, denominator),
                            whole(numerator2, denominator2),
                        ) {
                            (Some(Some(amount)), Some(Some(amount2)))
                                if unit_rank(unit2) < unit_rank(unit) =>
                            {
                                ((amount, unit), Some((amount2, unit2)))
                            }
                            (Some(Some(_)), Some(Some(_))) => {
                                fail(span2, "after `und`, give a smaller unit than before it")
                            }
                            (Some(None), _) | (_, Some(None)) => {
                                fail(extra.span(), "number too large")
                            }
                            _ => fail(extra.span(), "write whole amounts on both sides of `und`"),
                        }
                    }
                };
                let relative = |(amount, unit)| RelativeTime {
                    amount,
                    unit,
                    direction,
                };
                match second {
                    None => TimeExpression::Relative(relative(first)),
                    Some(second) => {
                        TimeExpression::RelativeSum([relative(first), relative(second)])
                    }
                }
            },
        )
}

fn now_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("jetzt").to(TimeExpression::Now)
}

fn date_format<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    two_digit_number()
        .then_ignore(punct('.'))
        .then(two_digit_number())
        .then_ignore(punct('.'))
        .then(four_digit_number())
        .validate(|((day, month), year), extra, emitter| {
            if !time_utils::is_valid_calendar_date(year, month, day) {
                emitter.emit(Rich::custom(extra.span(), "invalid calendar date"));
            }
            TimeExpression::Date(StandardDate { day, month, year })
        })
}

/// A clock time with no day; see [`bare_time`].
fn bare<'t, 's: 't, I>(
    time: impl Parser<'t, I, (Clock, Option<Part>), ParserError<'t, 's>> + Clone,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    time.validate(|time, extra, emitter| {
        bare_time(time).unwrap_or_else(|reason| {
            emitter.emit(Rich::custom(extra.span(), reason));
            TimeExpression::Now
        })
    })
}

fn parser<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>>
where
    I: TokenInput<'t, 's>,
{
    // An ordered `choice`, safe for the same reason as in the English parser:
    // the one family that shared a leading token — a day with and without a
    // time — is left-factored into [`day_expr`], and what is left starts on
    // disjoint tokens or fails without committing, so the order below is
    // documentation rather than semantics.
    choice((
        iso_datetime().labelled("ISO 8601 datetime"),
        date_format().labelled("Datum (TT.MM.JJJJ)"),
        day_expr().labelled("Tagesangabe, optional mit Uhrzeit"),
        now_expr().labelled("`jetzt`"),
        bare(clock_with_adverb(clock_time().map(Clock::Digits))).labelled("Uhrzeit"),
        bare(clock_with_adverb(fractional_time().map(Clock::TwelveHour)))
            .labelled("`halb`/`Viertel`/`dreiviertel`"),
        named_time()
            .map(|clock| TimeExpression::Time(clock.time()))
            .labelled("`Mitternacht`"),
        midday()
            .map(TimeExpression::Time)
            .labelled("`mittags`/`zu Mittag`"),
        bare(um_time()),
        relative("vor", Direction::Past).labelled("`vor <n> <Einheit>`"),
        relative("in", Direction::Future).labelled("`in <n> <Einheit>`"),
        later_expr().labelled("`später`/`später am Tag`"),
    ))
    .padded_by(opt_space())
    .then_ignore(end())
}

/// What empty (or whitespace-only) input is told to try instead; every
/// backticked example must parse in German, which a regression test checks.
const EMPTY_INPUT_HINT: &str = "Eingabe ist leer; erwartet wird ein Zeitausdruck wie `jetzt`, \
                                `in 5 Minuten` oder ein ISO-Datum";

impl LanguageParser for GermanParser {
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

    fn at(hour: u8, minute: u8) -> Time {
        Time {
            hour,
            minute,
            second: 0,
            meridiem: None,
        }
    }

    /// Each left-factored rule, run on its own up to `end()`, must parse the
    /// bare form *and* every extension of it to the right value. Un-factoring
    /// a rule into sibling alternatives lets the bare form commit first and
    /// strand the tail, which turns the extended rows here into `None`.
    #[test]
    fn left_factored_rules_parse_the_bare_and_the_extended_form() {
        use DayReference::{DayAfterTomorrow, Tomorrow};
        use TimeExpression::{Day, DayTime as At};
        let with = |day, time| At(DayTime { day, time });
        let next_monday = DayReference::Weekday {
            day: Weekday::Monday,
            modifier: Some(WeekdayModifier::Next),
        };

        for (input, expected) in [
            ("morgen", Day(Tomorrow)),
            ("morgen um 15:30", with(Tomorrow, at(15, 30))),
            ("morgen um 15:30 Uhr", with(Tomorrow, at(15, 30))),
            ("nächsten Montag", Day(next_monday)),
            ("nächsten Montag um 9:45 Uhr", with(next_monday, at(9, 45))),
            ("übermorgen", Day(DayAfterTomorrow)),
            ("übermorgen um 08:00", with(DayAfterTomorrow, at(8, 0))),
        ] {
            assert_eq!(
                run!(input, day_expr()),
                Some(expected),
                "day_expr on {input:?}"
            );
        }

        for (input, expected) in [
            ("heute", Day(DayReference::Today)),
            ("heute Abend", with(DayReference::Today, at(18, 0))),
            ("morgen früh", with(Tomorrow, at(8, 0))),
            ("morgen um halb vier", with(Tomorrow, at(15, 30))),
            ("morgen um Mitternacht", with(DayAfterTomorrow, at(0, 0))),
            ("heute später", TimeExpression::LaterToday),
            // The part of the day takes `um` as its own tail.
            ("morgen früh", with(Tomorrow, at(8, 0))),
            ("morgen früh um 7 Uhr", with(Tomorrow, at(7, 0))),
            ("heute Abend um 8 Uhr", with(DayReference::Today, at(20, 0))),
            ("morgen um 8 Uhr", with(Tomorrow, at(8, 0))),
            ("morgen um 8 Uhr abends", with(Tomorrow, at(20, 0))),
        ] {
            assert_eq!(
                run!(input, day_expr()),
                Some(expected),
                "day_expr on {input:?}"
            );
        }

        // The hour is shared by `14:30`, `14:30 Uhr` and `14 Uhr`.
        for (input, expected) in [
            ("14:30", at(14, 30)),
            ("14:30 Uhr", at(14, 30)),
            ("14 Uhr", at(14, 0)),
        ] {
            assert_eq!(
                run!(input, clock_time()),
                Some(expected),
                "clock_time on {input:?}"
            );
        }

        for (input, expected) in [
            (
                "später",
                TimeExpression::Relative(RelativeTime {
                    amount: 2,
                    unit: TimeUnit::Hour,
                    direction: Direction::Future,
                }),
            ),
            ("später am Tag", TimeExpression::LaterToday),
        ] {
            assert_eq!(
                run!(input, later_expr()),
                Some(expected),
                "later_expr on {input:?}"
            );
        }

        let hours = |amount| RelativeTime {
            amount,
            unit: TimeUnit::Hour,
            direction: Direction::Future,
        };
        for (input, expected) in [
            ("in 3 Stunden", TimeExpression::Relative(hours(3))),
            (
                "in 3 Stunden und 20 Minuten",
                TimeExpression::RelativeSum([
                    hours(3),
                    RelativeTime {
                        amount: 20,
                        unit: TimeUnit::Minute,
                        direction: Direction::Future,
                    },
                ]),
            ),
        ] {
            assert_eq!(
                run!(input, relative("in", Direction::Future)),
                Some(expected),
                "relative on {input:?}"
            );
        }
    }
}
