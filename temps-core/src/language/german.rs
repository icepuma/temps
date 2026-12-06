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

/// The number words up to `neunzehn`, and `hundert`; the tens are in
/// [`TENS`]. One is
/// the article `einer`/`einem` instead, agreeing with the noun (see
/// [`amount_and_unit`]).
const NUMBER_WORDS: [(&str, i64); 22] = [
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
    ("dreizehn", 13),
    ("vierzehn", 14),
    ("fünfzehn", 15),
    ("fuenfzehn", 15),
    ("sechzehn", 16),
    ("siebzehn", 17),
    ("achtzehn", 18),
    ("neunzehn", 19),
    ("hundert", 100),
];

/// The tens a unit joins with `und`: `einundzwanzig` … `neunundneunzig`.
const TENS: [(&str, i64); 10] = [
    ("zwanzig", 20),
    ("dreißig", 30),
    ("dreissig", 30),
    ("vierzig", 40),
    ("fünfzig", 50),
    ("fuenfzig", 50),
    ("sechzig", 60),
    ("siebzig", 70),
    ("achtzig", 80),
    ("neunzig", 90),
];

/// The units before `und` in a compound number: `ein` (not `eins`), `zwei`
/// … `neun`.
const COMPOUND_UNITS: [(&str, i64); 10] = [
    ("ein", 1),
    ("zwei", 2),
    ("drei", 3),
    ("vier", 4),
    ("fünf", 5),
    ("fuenf", 5),
    ("sechs", 6),
    ("sieben", 7),
    ("acht", 8),
    ("neun", 9),
];

/// The value of a lower-case number word: `vierzehn` is 14, `dreißig` 30,
/// `einundzwanzig` 21. A compound is one word, so it is worked out from the
/// word rather than listed.
fn number_word_value(word: &str) -> Option<i64> {
    let word: String = crate::common::composed(word).collect();
    let word = word.as_str();
    let find = |table: &[(&str, i64)], word: &str| {
        table
            .iter()
            .find(|(entry, _)| *entry == word)
            .map(|&(_, value)| value)
    };
    find(&NUMBER_WORDS, word)
        .or_else(|| find(&TENS, word))
        .or_else(|| {
            let (unit, tens) = word.split_once("und")?;
            Some(find(&COMPOUND_UNITS, unit)? + find(&TENS, tens)?)
        })
}

/// A count written as a word, `zwei` … `hundert` (see
/// [`number_word_value`]), which takes the plural. Digits are parsed in
/// [`amount_and_unit`], where they may take a decimal tail.
fn number_word<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    select! { Token::Word(word) if number_word_value(word).is_some() => word }
        .map(|word| number_word_value(word).unwrap_or(0))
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
        // With or without the abbreviation's dot: `Min.`, `Std.`.
        phrases_ci([
            ("sek", (TimeUnit::Second, Form::Abbreviation)),
            ("min", (TimeUnit::Minute, Form::Abbreviation)),
            ("std", (TimeUnit::Hour, Form::Abbreviation)),
        ])
        .then_ignore(punct('.').or_not()),
        // The unit symbol, which takes no dot: `in 2 h`.
        phrases_ci([("h", (TimeUnit::Hour, Form::Abbreviation))]),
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
        ])
        .then_ignore(punct('.').or_not()),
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
/// `diesen Montag` means the coming Monday, today included, like a bare
/// `Montag`, so it carries no modifier. `nächsten`/`kommenden` are the next
/// occurrence after today (on a Monday, in 7 days) and `letzten`/
/// `vergangenen` the last one before today. Some speakers read `nächsten
/// Montag` as Monday of next week instead; that reading is not followed.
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

/// A weekday compound in the wrong case (`montagabend`, `MontagAbend`):
/// the weekday, the part and the correct spelling.
fn miscased_compound(word: &str) -> Option<(Weekday, Part, String)> {
    let lower = word.to_lowercase();
    WEEKDAY_NOUNS.iter().find_map(|&(noun, day)| {
        PART_OF_DAY_NOUNS.iter().find_map(|&(part_noun, part)| {
            let correct = format!("{noun}{}", part_noun.to_lowercase());
            (lower == correct.to_lowercase() && word != correct).then_some((day, part, correct))
        })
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
        // Recognised only to reject it with the spelling that parses.
        select! { Token::Word(word) if miscased_compound(word).is_some() => word }.validate(
            |word, extra, emitter| {
                let (day, part, correct) = miscased_compound(word).expect("guarded by the select");
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("German nouns are capitalised; write `{correct}`"),
                ));
                (day, Some(part))
            },
        ),
    ))
    .labelled("Wochentag")
}

/// An optional modifier, then a weekday or a weekday compound.
fn with_modifier<'t, 's: 't, I>(
    modifier: impl Parser<'t, I, Option<WeekdayModifier>, ParserError<'t, 's>> + Clone,
) -> impl Parser<'t, I, (DayReference, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    modifier
        .then_ignore(space())
        .or_not()
        .then(weekday_or_compound())
        .map(|(modifier, (day, part))| {
            let modifier = modifier.flatten();
            (DayReference::Weekday { day, modifier }, part)
        })
}

/// A day, and the part of the day if it was a weekday compound like
/// `Montagabend`.
fn day_reference<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // `am diesen Montag` is ungrammatical (that is `an diesem Montag`); it is
    // recognised only to say what to write instead.
    let am_modifier = choice((
        phrases_ci(AM_MODIFIERS),
        phrases_ci([("diesen", None), ("dieser", None), ("diesem", None)]).validate(
            |modifier, extra, emitter| {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "`am` takes `nächsten`, `letzten`, `vergangenen` or `kommenden`; \
                     for this week's day write `diesen Montag` without `am`",
                ));
                modifier
            },
        ),
    ))
    .labelled("nächsten/letzten")
    .labelled("nächsten/letzten");
    // The alternatives start on disjoint words (`heute`/`gestern`/`morgen`,
    // `am`, a modifier or a weekday), so none can succeed on a proper prefix
    // of another's match. `am` also starts a date (`am 15.03.2024`, see
    // [`date_expr`]), which fails on the weekday rather than succeeding on a
    // prefix.
    choice((
        day_shortcuts().map(|day| (day, None)),
        word_ci("am")
            .ignore_then(space())
            .ignore_then(with_modifier(am_modifier)),
        with_modifier(phrases_ci(BARE_MODIFIERS).labelled("nächsten/letzten/diesen")),
    ))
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

/// The clock words for the hours, `eins` … `zwölf`.
const HOUR_WORDS: [(&str, u8); 14] = [
    ("eins", 1),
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
];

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
        phrases_cs(HOUR_WORDS),
        // `halb Eins`: recognised only to name the lower-case word.
        phrases_ci(HOUR_WORDS.map(|(word, hour)| (word, (word, hour)))).validate(
            |(word, hour), extra, emitter| {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("number words are lower-case; write `{word}`"),
                ));
                hour
            },
        ),
    ))
    .labelled("Stundenzahl (1-12)")
}

/// The hour before `hour` on the 12-hour clock: twelve comes before one. A
/// wrong hour (`halb 0`) has already been reported by [`clock_hour`], so
/// saturating only keeps it from panicking.
fn hour_before(hour: u8) -> u8 {
    if hour == 1 {
        12
    } else {
        hour.saturating_sub(1)
    }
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
    let before = hour_before;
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

/// `Uhr`, a noun, so capitalised; `uhr` is rejected with the hint.
fn uhr_word<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    const UHR: [(&str, ()); 1] = [("Uhr", ())];
    choice((phrases_cs(UHR), miscased_noun(UHR)))
}

/// The clock words that come before `Uhr` (`acht Uhr`, `ein Uhr` — not
/// `eins Uhr`) or before `nach`/`vor` as minutes (`fünf`, `zehn`,
/// `zwanzig`). Each is checked against its use in [`clock`].
const CLOCK_WORDS: [(&str, u8); 16] = [
    ("ein", 1),
    ("eins", 1),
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
    ("zwanzig", 20),
];

/// ` nach <Stunde>`, ` vor <Stunde>`, ` nach halb <Stunde>` or ` vor halb
/// <Stunde>` after a number of minutes: whether it was `nach`, whether
/// `halb` came, and the hour named.
fn toward_hour<'t, 's: 't, I>() -> impl Parser<'t, I, (bool, bool, u8), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((word_ci("nach").to(true), word_ci("vor").to(false)))
        .then_ignore(space())
        .then(
            word_ci("halb")
                .then_ignore(space())
                .or_not()
                .map(|half| half.is_some()),
        )
        .then(clock_hour())
        .map(|((after, half), hour)| (after, half, hour))
}

/// `zehn nach acht` (8:10), `zwanzig vor neun` (8:40), `fünf vor halb acht`
/// (7:25), `fünf nach halb acht` (7:35), on the 12-hour clock. Minutes count
/// up to 20 towards or from the hour and up to 10 around the half, as natives
/// say them: 8:25 is `fünf vor halb neun`, not `25 nach 8`, and the hint says
/// so.
fn spoken_minutes(
    minute: u8,
    (after, half, hour): (bool, bool, u8),
) -> std::result::Result<Time, String> {
    if half && !(1..=10).contains(&minute) {
        return Err("count 1-10 minutes around `halb`".to_owned());
    }
    if !half && (21..=29).contains(&minute) {
        let next = if hour == 12 { 1 } else { hour + 1 };
        return Err(if after {
            format!("say `{} vor halb {next}`", 30 - minute)
        } else {
            format!("say `{} nach halb {hour}`", 30 - minute)
        });
    }
    if !half && !(1..=20).contains(&minute) {
        return Err("count 1-20 minutes before `nach`/`vor`".to_owned());
    }
    let (hour, minute) = match (after, half) {
        (true, false) => (hour, minute),
        (false, false) => (hour_before(hour), 60 - minute),
        (false, true) => (hour_before(hour), 30 - minute),
        (true, true) => (hour_before(hour), 30 + minute),
    };
    Ok(Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    })
}

/// A clock time, and whether it is written with `Uhr` or a colon, which
/// lets it follow a day without `um` (`morgen 15 Uhr`, `Mo 15:30`).
///
/// - On the 24-hour clock, in digits: `14:30`, `9:45 Uhr`, `14:30:05`,
///   `14.30 Uhr`, `15 Uhr` and `14 Uhr 30`. A whole hour takes `Uhr`; the bare
///   `15` (no time at all) and `14.30` (perhaps a date) are rejected rather
///   than guessed at.
/// - On the 12-hour clock: `acht Uhr`, `ein Uhr`; minutes before or after the
///   hour, `zehn nach acht`, `5 vor 8`, `fünf vor halb acht`; and the
///   fractions of [`fractional_time`].
///
/// Left-factored on the leading number or word: what follows it is `:<mm>`,
/// `.<mm> Uhr`, or a space and then `Uhr` or `nach`/`vor`, all starting on
/// disjoint tokens. Against the date rule `15.03.2024` neither succeeds on a
/// token-prefix of the other: the dotted time fails on the second `.` where it
/// needs ` Uhr`, the date on ` Uhr` where it needs `.`.
fn clock<'t, 's: 't, I>() -> impl Parser<'t, I, (Clock, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    #[derive(Clone, Copy)]
    enum After {
        /// `:<mm>[:<ss>]`, `.<mm> Uhr`, ` Uhr [<mm>]`
        Minutes(u8, u8),
        /// ` nach|vor [halb] <Stunde>`
        Toward((bool, bool, u8)),
    }
    let uhr = || space().ignore_then(uhr_word());
    // The hour may drop its leading zero (`9:45 Uhr`); the minute and second
    // are fixed-width, so `14:5` is rejected rather than guessed at.
    let colon = punct(':')
        .ignore_then(exactly_two_digit_number())
        .then(punct(':').ignore_then(exactly_two_digit_number()).or_not())
        .then_ignore(uhr().or_not())
        .map(|(minute, second)| After::Minutes(minute, second.unwrap_or(0)));
    let dotted = punct('.')
        .ignore_then(exactly_two_digit_number())
        .then_ignore(uhr())
        .map(|minute| After::Minutes(minute, 0));
    let spaced = space().ignore_then(choice((
        // `15 Uhr`, `14 Uhr 30`
        uhr_word()
            .ignore_then(space().ignore_then(two_digit_number()).or_not())
            .map(|minute| After::Minutes(minute.unwrap_or(0), 0)),
        toward_hour().map(After::Toward),
    )));
    let digits = two_digit_number()
        .then(choice((colon, dotted, spaced)))
        .validate(|(number, after), extra, emitter| match after {
            After::Minutes(minute, second) => {
                if !time_utils::is_valid_24_hour_time(number, minute, second) {
                    emitter.emit(Rich::custom(extra.span(), "invalid time"));
                }
                let time = Time {
                    hour: number,
                    minute,
                    second,
                    meridiem: None,
                };
                (Clock::Digits(time), true)
            }
            After::Toward(toward) => {
                let time = spoken_minutes(number, toward).unwrap_or_else(|reason| {
                    emitter.emit(Rich::custom(extra.span(), reason));
                    at_hour(12)
                });
                (Clock::TwelveHour(time), false)
            }
        });
    let words = phrases_cs(CLOCK_WORDS.map(|(word, value)| (word, (word, value))))
        .then_ignore(space())
        .then(choice((uhr_word().to(None), toward_hour().map(Some))))
        .validate(|((word, value), toward), extra, emitter| {
            let mut fail = |reason: &str| {
                emitter.emit(Rich::custom(extra.span(), reason));
                (Clock::TwelveHour(at_hour(12)), true)
            };
            match toward {
                None if word == "eins" => fail("one o'clock is `ein Uhr`"),
                None if value > 12 => fail("write a 24-hour time in digits: `20 Uhr`"),
                None => (Clock::TwelveHour(at_hour(value)), true),
                Some(toward) if matches!(value, 5 | 10 | 20) => {
                    match spoken_minutes(value, toward) {
                        Ok(time) => (Clock::TwelveHour(time), false),
                        Err(reason) => fail(&reason),
                    }
                }
                Some(_) => {
                    fail("minutes before `nach`/`vor` are `fünf`, `zehn`, `zwanzig` or digits")
                }
            }
        });
    choice((
        digits,
        fractional_time().map(|time| (Clock::TwelveHour(time), false)),
        words,
    ))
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
/// `15 Uhr nachmittags`, `halb acht abends`, `um 7 Uhr früh`. Lower-case, as
/// adverbs are.
const PART_ADVERBS: [(&str, Part); 8] = [
    ("früh", Part::Morgen),
    ("frueh", Part::Morgen),
    ("morgens", Part::Morgen),
    ("vormittags", Part::Vormittag),
    ("mittags", Part::Mittag),
    ("nachmittags", Part::Nachmittag),
    ("abends", Part::Abend),
    ("nachts", Part::Nacht),
];

/// An adverb after a clock time; a capitalised one (`um 8 Uhr Abends`) is
/// rejected with a hint.
fn part_adverb<'t, 's: 't, I>() -> impl Parser<'t, I, Part, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(PART_ADVERBS),
        phrases_ci(PART_ADVERBS.map(|(adverb, part)| (adverb, (adverb, part)))).validate(
            |(adverb, part), extra, emitter| {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("adverbs are lower-case; write `{adverb}`"),
                ));
                part
            },
        ),
    ))
}

/// A clock time (not `Mitternacht`), whether it has `Uhr` or a colon (see
/// [`clock`]), and the adverb that may follow it. The adverb is an optional
/// tail, so the bare time cannot commit before it.
fn timed_clock<'t, 's: 't, I>()
-> impl Parser<'t, I, (Clock, bool, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    clock()
        .then(space().ignore_then(part_adverb()).or_not())
        .map(|((clock, written), adverb)| (clock, written, adverb))
}

/// `um` and a clock time: `um 15 Uhr`, `um halb acht`, `um 8 Uhr abends`, `um
/// Mitternacht`. The alternatives start on disjoint tokens (a number or clock
/// word, `halb`/`Viertel`/`dreiviertel`, `Mitternacht`).
fn um_time<'t, 's: 't, I>() -> impl Parser<'t, I, (Clock, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("um").ignore_then(space()).ignore_then(
        choice((
            timed_clock().map(|(clock, _, adverb)| (clock, adverb)),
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

/// A 12-hour clock time after a day other than `heute` with no part of the
/// day, read in the daytime: 7-11 are the morning, 12 is noon and 1-6 the
/// afternoon, so `morgen um halb vier` is 15:30, `morgen um halb acht` 07:30
/// and `morgen um halb eins` 12:30. After `heute` it is
/// [`TimeExpression::TwelveHourToday`], which stays on today.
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
/// Only the noun moves the date: `Montagnacht um 2 Uhr` is Tuesday 02:00,
/// while the adverb in `Montag um 2 Uhr nachts` only picks the reading and
/// stays on Monday. After `heute` either form is the coming time.
///
/// `<Tag> um Mitternacht` is the midnight that ends the day: `heute um
/// Mitternacht` is tomorrow 00:00. A weekday's is ambiguous and is rejected
/// with a hint, as is `übermorgen`'s, which has no name.
fn day_at(
    day: DayReference,
    part: Option<Part>,
    noun: bool,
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
            // Today: the reading that has not passed yet, else the evening one.
            (Clock::TwelveHour(time), None) if day == DayReference::Today => {
                return Ok(TimeExpression::TwelveHourToday(time));
            }
            (Clock::TwelveHour(time), None) => (day, in_daytime(time)),
            (clock, Some(part)) => {
                let (time, next_day) = in_part(part, clock.time())?;
                if next_day && day == DayReference::Today {
                    // `heute Nacht um 1 Uhr` is the coming 01:00: tomorrow's
                    // in the evening, but today's when said at 00:30.
                    return Ok(TimeExpression::Time(time));
                }
                if next_day && !noun {
                    if matches!(clock, Clock::TwelveHour(_)) && time.hour == 0 {
                        return Err("`zwölf Uhr nachts` could be either end of the day; write \
                                    `0 Uhr` for the midnight that starts it, or name the next \
                                    day"
                        .to_owned());
                    }
                    (day, time)
                } else if next_day {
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

/// A part of the day after a day: the part, whether it was the noun `Morgen`
/// (which `morgen` does not take: that is `morgen früh`), and the correct
/// spelling if it was a miscased noun (`heute abend`), which [`day_expr`]
/// reports unless it has a better reason to reject.
fn part_of_day<'t, 's: 't, I>()
-> impl Parser<'t, I, (Part, bool, Option<&'static str>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let nouns = PART_OF_DAY_NOUNS.map(|(noun, part)| (noun, (part, noun == "Morgen", noun)));
    choice((
        phrases_cs(nouns).map(|(part, morgen, _)| (part, morgen, None)),
        // `morgen früh`, `heute früh`: an adverb, so case-insensitive.
        // `morgen mittags`: noon, as on its own.
        phrases_ci([
            ("früh", (Part::Morgen, false, None)),
            ("frueh", (Part::Morgen, false, None)),
        ]),
        phrases_cs([("mittags", (Part::Mittag, false, None))]),
        phrases_ci(nouns).map(|(part, morgen, noun)| (part, morgen, Some(noun))),
    ))
}

/// What may follow a day.
#[derive(Clone, Copy)]
enum DayTail {
    /// `um 15 Uhr`, `um 8 Uhr abends`, and `15 Uhr` or `14:30` without `um`
    /// (whether it was written with `Uhr` or a colon)
    At(Clock, bool, Option<Part>),
    /// `Abend`, `früh`, `Abend um 20 Uhr`: see [`part_of_day`], and the clock
    /// time.
    Part(
        Part,
        bool,
        Option<&'static str>,
        Option<(Clock, Option<Part>)>,
    ),
    /// `später`, only to reject it.
    Later,
}

/// A day reference, optionally qualified by `um <Uhrzeit>` (or a time with
/// `Uhr` or a colon, without `um`: `morgen 15 Uhr`, `Mo 15:30`) or by a part of
/// the day, itself optionally followed by `um <Uhrzeit>`.
///
/// The left-factored form of `morgen`, `morgen um 15:30`, `morgen Abend` and
/// `morgen Abend um 20 Uhr`, which all share the same [`day_reference`]
/// prefix; likewise the part of the day takes its `um` as a tail. Under an
/// ordered `choice` of siblings the shorter form would commit and leave the
/// rest for `end()` to reject. This is also why `heute Abend` and `morgen
/// früh` live here and not as standalone rules.
///
/// A part of the day, from a compound, a noun or an adverb after the time,
/// reads the clock time (see [`in_part`]); without one a 12-hour time is read
/// in the daytime (see [`in_daytime`]).
fn day_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let tail = choice((
        um_time().map(|(clock, adverb)| DayTail::At(clock, true, adverb)),
        timed_clock().map(|(clock, written, adverb)| DayTail::At(clock, written, adverb)),
        part_of_day()
            .then(space().ignore_then(um_time()).or_not())
            .map(|((part, morgen, miscased), at)| DayTail::Part(part, morgen, miscased, at)),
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
                (_, Some(DayTail::Later)) => {
                    Err("`später` takes no day; write `später` or `später am Tag`".to_owned())
                }
                (_, Some(DayTail::At(_, false, _))) => {
                    Err("write `um` before this time".to_owned())
                }
                (Some(_), Some(DayTail::At(_, _, Some(_)) | DayTail::Part(..))) => {
                    Err(NAMED_TWICE.to_owned())
                }
                (part, Some(DayTail::At(clock, true, adverb))) => {
                    day_at(day, part.or(adverb), part.is_some(), clock)
                }
                (None, Some(DayTail::Part(_, _, Some(noun), _))) => {
                    Err(format!("German nouns are capitalised; write `{noun}`"))
                }
                (None, Some(DayTail::Part(_, true, _, _))) if day == DayReference::Tomorrow => {
                    Err("tomorrow morning is `morgen früh`".to_owned())
                }
                (None, Some(DayTail::Part(part, _, None, None))) => named(part),
                (None, Some(DayTail::Part(_, _, None, Some((_, Some(_)))))) => {
                    Err(NAMED_TWICE.to_owned())
                }
                (None, Some(DayTail::Part(part, _, None, Some((clock, None))))) => {
                    day_at(day, Some(part), true, clock)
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
/// extended one. `heute später` is a calque and is rejected (see
/// [`day_expr`]).
fn later_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([("später", ()), ("spaeter", ())])
        .ignore_then(
            space()
                .ignore_then(word_ci("am"))
                .ignore_then(space())
                .ignore_then(choice((
                    phrases_cs([("Tag", ())]),
                    miscased_noun([("Tag", ())]),
                )))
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
    // `anderthalb Stunden`, `anderthalb Std`: the dative plural or an
    // abbreviation, with the usual hints for any other form or case.
    let and_a_half = phrases_cs(AND_A_HALF)
        .then_ignore(space())
        .then(time_unit().map_with(|unit, extra| (unit, extra.span())))
        .validate(|(halves, ((unit, form), unit_span)), _, emitter| {
            if !matches!(form, Form::DativePlural | Form::Abbreviation) {
                emitter.emit(Rich::custom(
                    unit_span,
                    format!("write `{}` here", unit_noun(unit, Form::DativePlural)),
                ));
            }
            (halves, unit)
        });
    let halves = choice((
        phrases_cs(HALF_UNITS).map(|unit| (1, unit)),
        miscased_noun(HALF_UNITS).map(|unit| (1, unit)),
        and_a_half,
    ))
    .map_with(|(halves, unit), extra| ((i128::from(halves), 2, unit), extra.span()));
    const QUARTER_HOURS: [(&str, i128); 2] =
        [("einer Viertelstunde", 15), ("einer Dreiviertelstunde", 45)];
    let quarter_hours = choice((phrases_cs(QUARTER_HOURS), miscased_noun(QUARTER_HOURS)))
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
    // with the noun in number and gender. `eine`, `ein` and `einen` are not
    // dative and are recognised only to name the right form.
    let one = phrases_cs([
        ("einer", "einer"),
        ("einem", "einem"),
        ("eine", "eine"),
        ("ein", "ein"),
        ("einen", "einen"),
    ])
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
    choice((halves, quarter_hours, digits, word, one)).labelled("Zahl")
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

/// The month names, capitalised nouns; `Jänner` is the Austrian January.
const MONTH_NOUNS: [(&str, u8); 15] = [
    ("Januar", 1),
    ("Jänner", 1),
    ("Jaenner", 1),
    ("Februar", 2),
    ("März", 3),
    ("Maerz", 3),
    ("April", 4),
    ("Mai", 5),
    ("Juni", 6),
    ("Juli", 7),
    ("August", 8),
    ("September", 9),
    ("Oktober", 10),
    ("November", 11),
    ("Dezember", 12),
];

/// A date, optionally after `am` and optionally followed by `um <Uhrzeit>`:
/// `15.03.2024`, `am 15.03.2024`, `15. März 2024`, `am 15.03.2024 um 14:30`.
///
/// With a time it is an [`AbsoluteTime`](crate::AbsoluteTime) without a zone,
/// so it resolves in the local zone like an ISO local datetime. The time is
/// read as after a day: a 12-hour form in the daytime (`um halb vier` is
/// 15:30), a part of the day by its adverb, and the date is the calendar day
/// the time falls on (`um 2 Uhr nachts` is 02:00 of that date). `um
/// Mitternacht` is rejected: write `um 0 Uhr`, or the next day's date.
///
/// Left-factored on the day and its dot: the numeric month (`.03.2024`) and
/// the month name (` März 2024`) start on disjoint tokens. Neither form
/// succeeds on a token-prefix of a clock time, which needs `Uhr` or `:`.
fn date_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let month = choice((phrases_cs(MONTH_NOUNS), miscased_noun(MONTH_NOUNS))).labelled("Monat");
    let date = two_digit_number()
        .then_ignore(punct('.'))
        .then(choice((
            two_digit_number().then_ignore(punct('.')),
            space().ignore_then(month).then_ignore(space()),
        )))
        .then(four_digit_number())
        .validate(|((day, month), year), extra, emitter| {
            if !time_utils::is_valid_calendar_date(year, month, day) {
                emitter.emit(Rich::custom(extra.span(), "invalid calendar date"));
            }
            StandardDate { day, month, year }
        });
    word_ci("am")
        .then(space())
        .or_not()
        .ignore_then(date)
        .then(space().ignore_then(um_time()).or_not())
        .validate(|(date, time), extra, emitter| {
            let Some((clock, adverb)) = time else {
                return TimeExpression::Date(date);
            };
            let time = match (clock, adverb) {
                (Clock::Midnight, _) => Err(
                    "a date's midnight is ambiguous: write `um 0 Uhr`, or the next day's date"
                        .to_owned(),
                ),
                (Clock::Digits(time), None) => Ok(time),
                (Clock::TwelveHour(time), None) => Ok(in_daytime(time)),
                (clock, Some(part)) => in_part(part, clock.time()).map(|(time, _)| time),
            };
            let time = time.unwrap_or_else(|reason| {
                emitter.emit(Rich::custom(extra.span(), reason));
                at_hour(0)
            });
            TimeExpression::Absolute(crate::AbsoluteTime {
                year: date.year,
                month: date.month,
                day: date.day,
                hour: Some(time.hour),
                minute: Some(time.minute),
                second: Some(time.second),
                nanosecond: None,
                timezone: None,
            })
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
        date_expr().labelled("Datum (TT.MM.JJJJ)"),
        day_expr().labelled("Tagesangabe, optional mit Uhrzeit"),
        now_expr().labelled("`jetzt`"),
        bare(timed_clock().map(|(clock, _, adverb)| (clock, adverb))).labelled("Uhrzeit"),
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
        let mut tokens = lex(input);
        // A sentence starts with a capital, so `Zehn nach acht` is the
        // lower-case number word; elsewhere number words stay lower-case.
        let lowered;
        if let Some((Token::Word(word), _)) = tokens.first_mut() {
            let mut chars = word.chars();
            let title =
                chars.next().is_some_and(char::is_uppercase) && !chars.any(char::is_uppercase);
            let lower = word.to_lowercase();
            let mut numbers = CLOCK_WORDS.iter().chain(&HOUR_WORDS).map(|(w, _)| *w);
            if title && numbers.any(|w| w == lower) {
                lowered = lower;
                *word = &lowered;
            }
        }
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
            // A time with `Uhr` or a colon needs no `um`.
            ("morgen 15 Uhr", with(Tomorrow, at(15, 0))),
            ("morgen 15:30", with(Tomorrow, at(15, 30))),
            ("morgen mittags", with(Tomorrow, at(12, 0))),
            ("morgen mittags um 1 Uhr", with(Tomorrow, at(13, 0))),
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

        // The leading number is shared by `14:30`, `14:30 Uhr`, `14 Uhr`,
        // `14 Uhr 30` and `5 nach 8`; the clock word by `acht Uhr` and
        // `zehn nach acht`, and `drei` with `drei viertel vier`.
        for (input, expected) in [
            ("14:30", at(14, 30)),
            ("14:30 Uhr", at(14, 30)),
            ("14 Uhr", at(14, 0)),
            ("14 Uhr 30", at(14, 30)),
            ("5 nach 8", at(8, 5)),
            ("5 vor halb 8", at(7, 25)),
            ("acht Uhr", at(8, 0)),
            ("zehn Uhr", at(10, 0)),
            ("zehn nach acht", at(8, 10)),
            ("drei Uhr", at(3, 0)),
            ("drei viertel vier", at(3, 45)),
        ] {
            assert_eq!(
                run!(input, clock().map(|(clock, _)| clock.time())),
                Some(expected),
                "clock on {input:?}"
            );
        }

        // `in 3 Stunden`, `in anderthalb Stunden` and `in 2,5 Tagen` share
        // nothing past `in`; a number word is one token however long.
        for (input, expected) in [
            ("vierzehn", 14),
            ("einundzwanzig", 21),
            ("neunundneunzig", 99),
        ] {
            assert_eq!(run!(input, number_word()), Some(expected), "{input:?}");
        }
        for input in [
            "eins",
            "einsundzwanzig",
            "zehnundzwanzig",
            "Vierzehn",
            "zwanzigund",
        ] {
            assert_eq!(run!(input, number_word()), None, "{input:?}");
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
