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
/// one word, which is the standard spelling. Gives the weekday and the hour
/// of the part of the day.
fn weekday_compound(word: &str) -> Option<(Weekday, u8)> {
    WEEKDAY_NOUNS.iter().find_map(|&(noun, day)| {
        let part = word.strip_prefix(noun)?;
        PART_OF_DAY_NOUNS
            .iter()
            .find(|(noun, _)| {
                part.chars().all(char::is_lowercase) && part.eq_ignore_ascii_case(noun)
            })
            .map(|&(_, hour)| (day, hour))
    })
}

/// A weekday, or a weekday compound with the hour of its part of the day.
fn weekday_or_compound<'t, 's: 't, I>()
-> impl Parser<'t, I, (Weekday, Option<u8>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        weekday().map(|day| (day, None)),
        select! { Token::Word(word) if weekday_compound(word).is_some() => word }.map(|word| {
            let (day, hour) = weekday_compound(word).expect("guarded by the select");
            (day, Some(hour))
        }),
    ))
}

/// A day, and the hour if it was a weekday compound like `Montagabend`.
fn day_reference<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, Option<u8>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let weekday_with = |modifiers: &'static [(&'static str, Option<WeekdayModifier>)]| {
        phrases_ci(modifiers.iter().copied())
            .labelled("nächsten/letzten/diesen")
            .then_ignore(space())
            .or_not()
            .then(weekday_or_compound())
            .map(|(modifier, (day, hour))| {
                let modifier = modifier.flatten();
                (DayReference::Weekday { day, modifier }, hour)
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
/// and 12:45. Like any bare time, each resolves to its next occurrence.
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
const NAMED_TIME_NOUNS: [(&str, u8); 1] = [("Mitternacht", 0)];

fn named_time<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(NAMED_TIME_NOUNS),
        miscased_noun(NAMED_TIME_NOUNS),
    ))
    .map(at_hour)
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

/// `um` and a clock time: `um 15 Uhr`, `um halb acht`, `um Mitternacht`.
/// The alternatives start on disjoint tokens (a number,
/// `halb`/`Viertel`/`dreiviertel`, `Mitternacht`).
fn um_time<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("um")
        .ignore_then(space())
        .ignore_then(choice((clock_time(), fractional_time(), named_time())).labelled("Uhrzeit"))
}

/// The parts of the day, at the hours English gives `morning`, `afternoon`,
/// `evening` and `night`. `Mittag` is here too because German says
/// `heute Mittag` where English says `today at noon`.
///
/// Capitalised nouns: `heute Morgen` is this morning, while the lower-case
/// `morgen` is the day adverb "tomorrow", so `heute morgen` is rejected with
/// the capitalisation hint rather than read either way.
const PART_OF_DAY_NOUNS: [(&str, u8); 5] = [
    ("Morgen", 8),
    ("Mittag", 12),
    ("Nachmittag", 13),
    ("Abend", 18),
    ("Nacht", 20),
];

/// A part of the day after a day: the hour, and whether it was the noun
/// `Morgen` (which `morgen` does not take: that is `morgen früh`).
fn part_of_day<'t, 's: 't, I>() -> impl Parser<'t, I, (u8, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let nouns = PART_OF_DAY_NOUNS.map(|(noun, hour)| (noun, (hour, noun == "Morgen")));
    choice((
        phrases_cs(nouns),
        // `morgen früh`, `heute früh`: an adverb, so case-insensitive.
        phrases_ci([("früh", (8, false)), ("frueh", (8, false))]),
        miscased_noun(nouns),
    ))
}

/// What may follow a day.
#[derive(Clone, Copy)]
enum DayTail {
    /// `um 15 Uhr`
    At(Time),
    /// `Abend`, `früh`; the hour, and whether it was the noun `Morgen`.
    Part(u8, bool),
    /// `heute später`
    Later,
}

/// A day reference, optionally qualified by `um <Uhrzeit>`, a part of the
/// day, or — after `heute` — `später`.
///
/// The left-factored form of `morgen`, `morgen um 15:30`, `morgen Abend` and
/// `heute später`, which all share the same [`day_reference`] prefix. Under an
/// ordered `choice` of siblings the bare form would commit on `morgen` and
/// leave the rest for `end()` to reject. This is also why `heute Abend` and
/// `morgen früh` live here and not as standalone rules.
fn day_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let tail = choice((
        um_time().map(DayTail::At),
        part_of_day().map(|(hour, morgen)| DayTail::Part(hour, morgen)),
        phrases_ci([("später", ()), ("spaeter", ())]).to(DayTail::Later),
    ));
    day_reference()
        .then(space().ignore_then(tail).or_not())
        .validate(|((day, compound), tail), extra, emitter| {
            let mut reject = |reason: &str| emitter.emit(Rich::custom(extra.span(), reason));
            match (compound, tail) {
                (None, None) => return TimeExpression::Day(day),
                (Some(hour), None) => return day_time(day, at_hour(hour)),
                // `Montagabend um 20 Uhr`: the clock time is the precise one.
                (_, Some(DayTail::At(time))) => return day_time(day, time),
                (Some(_), Some(_)) => reject("the compound already names the part of the day"),
                (None, Some(DayTail::Part(_, true))) if day == DayReference::Tomorrow => {
                    reject("tomorrow morning is `morgen früh`");
                }
                (None, Some(DayTail::Part(hour, _))) => return day_time(day, at_hour(hour)),
                (None, Some(DayTail::Later)) if day == DayReference::Today => {
                    return TimeExpression::LaterToday;
                }
                (None, Some(DayTail::Later)) => reject("only `heute später` takes `später`"),
            }
            TimeExpression::Day(day)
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

/// `numerator / denominator` of `unit` as a whole amount of the largest unit
/// that holds it exactly — `RelativeTime` only carries whole amounts. A whole
/// amount keeps its unit; otherwise it cascades week → day → hour → minute →
/// second, or year → month. Months have no fixed length, so a fraction of a
/// month, like one of a second, has no exact smaller unit and is an error.
fn exact_amount(
    numerator: i64,
    denominator: i64,
    unit: TimeUnit,
) -> std::result::Result<(i64, TimeUnit), &'static str> {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let (mut numerator, mut denominator, mut unit) = (numerator, denominator, unit);
    loop {
        let divisor = gcd(numerator, denominator);
        (numerator, denominator) = (numerator / divisor, denominator / divisor);
        if denominator == 1 {
            return Ok((numerator, unit));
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
/// fraction, re-expressed exactly in a smaller unit — `einer halben Stunde`
/// is 30 minutes, `anderthalb Tagen` 36 hours, `einer Viertelstunde` 15
/// minutes, `1,25 Stunden` 75 minutes.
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
-> impl Parser<'t, I, (i64, TimeUnit), ParserError<'t, 's>> + Clone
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
    .map_with(|(halves, unit), extra| ((halves, 2, unit), extra.span()));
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
            // At most nine digits: both parses and the power fit an i64.
            let places = u32::try_from(digits.len()).unwrap_or(0);
            (digits.parse::<i64>().unwrap_or(0), 10i64.pow(places))
        });
    // The unit with its span, for a diagnostic that points at the noun.
    let unit = || time_unit().map_with(|unit, extra| (unit, extra.span()));
    // `1,5 Stunden`: the decimal comma is a tail of the digits. The fraction
    // is `(numerator, 10^places)` and the span of `,5`.
    type Fraction = Option<((i64, i64), SimpleSpan)>;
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
                let Some(((numerator, denominator), fraction_span)) = fraction else {
                    return ((whole, 1, unit), span);
                };
                let span = SimpleSpan::from(span.start..fraction_span.end);
                let amount = whole
                    .checked_mul(denominator)
                    .and_then(|scaled| scaled.checked_add(numerator))
                    .unwrap_or_else(|| {
                        emitter.emit(Rich::custom(span, "number too large"));
                        0
                    });
                ((amount, denominator, unit), span)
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
            ((amount, 1, unit), span)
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
    .validate(|((numerator, denominator, unit), span), _, emitter| {
        exact_amount(numerator, denominator, unit).unwrap_or_else(|reason| {
            emitter.emit(Rich::custom(span, reason));
            (0, unit)
        })
    })
}

fn relative<'t, 's: 't, I>(
    preposition: &'static str,
    direction: Direction,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci(preposition)
        .ignore_then(space())
        .ignore_then(amount_and_unit())
        .map(move |(amount, unit)| {
            TimeExpression::Relative(RelativeTime {
                amount,
                unit,
                direction,
            })
        })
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
        clock_time().map(TimeExpression::Time).labelled("Uhrzeit"),
        fractional_time()
            .map(TimeExpression::Time)
            .labelled("`halb`/`Viertel`/`dreiviertel`"),
        named_time()
            .map(TimeExpression::Time)
            .labelled("`Mitternacht`"),
        midday()
            .map(TimeExpression::Time)
            .labelled("`mittags`/`zu Mittag`"),
        um_time().map(TimeExpression::Time),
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
            ("morgen um halb vier", with(Tomorrow, at(3, 30))),
            ("morgen um Mitternacht", with(Tomorrow, at(0, 0))),
            ("heute später", TimeExpression::LaterToday),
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
    }
}
