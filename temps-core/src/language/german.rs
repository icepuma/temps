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
    lexer::lex,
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

fn number<'t, 's: 't, I>() -> impl Parser<'t, I, i64, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        digit_number(),
        phrases_cs([
            ("ein", 1i64),
            ("eine", 1),
            ("einem", 1),
            ("einen", 1),
            ("einer", 1),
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
        ]),
    ))
    .labelled("Zahl")
}

/// The unit nouns, capitalised as German writes them.
const UNIT_NOUNS: [(&str, TimeUnit); 17] = [
    ("Sekunde", TimeUnit::Second),
    ("Sekunden", TimeUnit::Second),
    ("Minute", TimeUnit::Minute),
    ("Minuten", TimeUnit::Minute),
    ("Stunde", TimeUnit::Hour),
    ("Stunden", TimeUnit::Hour),
    ("Tag", TimeUnit::Day),
    ("Tage", TimeUnit::Day),
    ("Tagen", TimeUnit::Day),
    ("Woche", TimeUnit::Week),
    ("Wochen", TimeUnit::Week),
    ("Monat", TimeUnit::Month),
    ("Monate", TimeUnit::Month),
    ("Monaten", TimeUnit::Month),
    ("Jahr", TimeUnit::Year),
    ("Jahre", TimeUnit::Year),
    ("Jahren", TimeUnit::Year),
];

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

fn time_unit<'t, 's: 't, I>() -> impl Parser<'t, I, TimeUnit, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        // Nouns keep their capitalisation; abbreviations stay case-insensitive.
        phrases_cs(UNIT_NOUNS),
        phrases_ci([
            ("sek", TimeUnit::Second),
            ("min", TimeUnit::Minute),
            ("std", TimeUnit::Hour),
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

fn weekday_modifier<'t, 's: 't, I>()
-> impl Parser<'t, I, Option<WeekdayModifier>, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // The inflections a masculine weekday can take, one token each, so the
    // table's order is irrelevant. `diesen Montag` means the coming Monday,
    // like English `this Monday`, so it carries no modifier.
    const FORMS: [([&str; 4], Option<WeekdayModifier>); 6] = [
        (
            ["letzte", "letzten", "letzter", "letztem"],
            Some(WeekdayModifier::Last),
        ),
        (
            ["vergangene", "vergangenen", "vergangener", "vergangenem"],
            Some(WeekdayModifier::Last),
        ),
        (
            ["nächste", "nächsten", "nächster", "nächstem"],
            Some(WeekdayModifier::Next),
        ),
        (
            ["naechste", "naechsten", "naechster", "naechstem"],
            Some(WeekdayModifier::Next),
        ),
        (
            ["kommende", "kommenden", "kommender", "kommendem"],
            Some(WeekdayModifier::Next),
        ),
        (["diese", "diesen", "dieser", "diesem"], None),
    ];
    phrases_ci(
        FORMS
            .into_iter()
            .flat_map(|(words, modifier)| words.map(|word| (word, modifier))),
    )
    .labelled("nächsten/letzten/diesen")
}

fn modified_weekday<'t, 's: 't, I>() -> impl Parser<'t, I, DayReference, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    weekday_modifier()
        .then_ignore(space())
        .then(weekday())
        .map(|(modifier, day)| DayReference::Weekday { day, modifier })
}

fn simple_weekday<'t, 's: 't, I>() -> impl Parser<'t, I, DayReference, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    weekday().map(|day| DayReference::Weekday {
        day,
        modifier: None,
    })
}

fn day_reference<'t, 's: 't, I>() -> impl Parser<'t, I, DayReference, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // Plain `choice`s: the alternatives start on disjoint words
    // (`heute`/`gestern`/`morgen`, `am`, a modifier, a weekday), so none can
    // succeed on a proper prefix of another's match.
    // `am Montag`, `am nächsten Montag`: the optional `am` is its own token
    // and starts nothing else in the German grammar.
    let weekday_ref = word_ci("am")
        .then_ignore(space())
        .or_not()
        .ignore_then(choice((modified_weekday(), simple_weekday())));
    choice((day_shortcuts(), weekday_ref))
}

/// A clock time on the 24-hour clock: `14:30`, `9:45 Uhr`, `14:30:05`, or a
/// whole hour, which German only writes with `Uhr`: `15 Uhr`.
///
/// Left-factored on the shared hour: what follows it is either `:<mm>`, with
/// an optional `Uhr` after the minutes, or ` Uhr` directly, so the bare
/// `15` (no time at all) is rejected rather than guessed at.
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
    two_digit_number()
        .then(choice((minutes, uhr().to((0, 0)))))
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

/// The hour a fraction is counted against: `0`–`23` in digits, or the clock
/// words `eins`–`zwölf` (`eins`, not the numeral `ein`: `halb eins`).
fn clock_hour<'t, 's: 't, I>() -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        two_digit_number().validate(|hour, extra, emitter| {
            if hour > 23 {
                emitter.emit(Rich::custom(extra.span(), "hour must be 0-23"));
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
fn fractional_time<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // The hour before `hour`, wrapping `halb 0`, `Viertel vor 0`,
    // `viertel 0` and `dreiviertel 0` to 23.
    let before = |hour: u8| hour.checked_sub(1).unwrap_or(23);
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
    // `clock_hour` has already rejected an hour past 23, which is all that
    // could make these times invalid.
    choice((half, quarter, three_quarters)).map(|(hour, minute)| Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    })
}

/// `Mittag` and `Mitternacht`, the counterparts of English `noon`/`midnight`.
const NAMED_TIME_NOUNS: [(&str, u8); 2] = [("Mittag", 12), ("Mitternacht", 0)];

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

fn part_of_day<'t, 's: 't, I>() -> impl Parser<'t, I, Time, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(PART_OF_DAY_NOUNS),
        // `morgen früh`, `heute früh`: an adverb, so case-insensitive.
        phrases_ci([("früh", 8), ("frueh", 8)]),
        miscased_noun(PART_OF_DAY_NOUNS),
    ))
    .map(at_hour)
}

/// A day reference, optionally qualified by `um <Uhrzeit>` or a part of the
/// day.
///
/// The left-factored form of `morgen`, `morgen um 15:30` and `morgen Abend`,
/// which all share the same [`day_reference`] prefix. Under an ordered
/// `choice` of siblings the bare form would commit on `morgen` and leave the
/// rest for `end()` to reject. This is also why `heute Abend` and `morgen
/// früh` live here and not as standalone rules.
fn day_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // Every standalone clock time may follow `um`. The alternatives start on
    // disjoint tokens (a number, `halb`/`Viertel`/`dreiviertel`,
    // `Mittag`/`Mitternacht`).
    let um_time = word_ci("um")
        .ignore_then(space())
        .ignore_then(choice((clock_time(), fractional_time(), named_time())).labelled("Uhrzeit"));

    day_reference()
        .then(
            space()
                .ignore_then(choice((um_time, part_of_day())))
                .or_not(),
        )
        .map(|(day, time)| match time {
            Some(time) => TimeExpression::DayTime(DayTime { day, time }),
            None => TimeExpression::Day(day),
        })
}

/// `später` / `später heute`, mirroring English `later` / `later today`.
///
/// Left-factored on the shared `später`, so the bare form cannot shadow the
/// extended one.
fn later_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([("später", ()), ("spaeter", ())])
        .ignore_then(space().ignore_then(word_ci("heute")).or_not())
        .map(|today| match today {
            Some(()) => TimeExpression::LaterToday,
            None => TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        })
}

/// Half of `unit`, `halves` times over, in the next smaller unit that holds
/// it exactly: `RelativeTime` only carries whole amounts. Half a second or
/// half a month has no such unit, so it gets `None`.
fn halves_of(halves: i64, unit: TimeUnit) -> Option<(i64, TimeUnit)> {
    let (per_half, smaller) = match unit {
        TimeUnit::Minute => (30, TimeUnit::Second),
        TimeUnit::Hour => (30, TimeUnit::Minute),
        TimeUnit::Day => (12, TimeUnit::Hour),
        TimeUnit::Week => (84, TimeUnit::Hour),
        TimeUnit::Year => (6, TimeUnit::Month),
        TimeUnit::Second | TimeUnit::Month => return None,
    };
    Some((halves * per_half, smaller))
}

/// `einer halben Stunde`, `einem halben Jahr`: dative, as `in` and `vor`
/// require. Second and month are listed only so `halves_of` can reject them
/// with a reason.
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

/// The amount and unit after `in` / `vor`: `5 Minuten`, `einer Woche`, or a
/// fraction, re-expressed exactly in a smaller unit — `einer halben Stunde`
/// is 30 minutes, `anderthalb Tagen` 36 hours, `einer Viertelstunde` 15
/// minutes.
///
/// The fractions share their leading `einer`/`einem` with the whole-number
/// form, but that form fails on `halben` / `Viertelstunde` rather than
/// succeeding on a prefix, so the alternatives cannot shadow each other.
fn amount_and_unit<'t, 's: 't, I>()
-> impl Parser<'t, I, (i64, TimeUnit), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let halves = choice((
        phrases_cs(HALF_UNITS).map(|unit| (1, unit)),
        phrases_cs(AND_A_HALF)
            .then_ignore(space())
            .then(phrases_cs(DATIVE_PLURAL_UNITS)),
    ))
    .validate(|(halves, unit), extra, emitter| {
        halves_of(halves, unit).unwrap_or_else(|| {
            emitter.emit(Rich::custom(
                extra.span(),
                "half a second or month is not a whole number of any smaller unit",
            ));
            (0, unit)
        })
    });
    let quarter_hours = phrases_cs([("einer Viertelstunde", 15), ("einer Dreiviertelstunde", 45)])
        .map(|minutes| (minutes, TimeUnit::Minute));
    choice((
        halves,
        quarter_hours,
        number().then_ignore(space()).then(time_unit()),
    ))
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
            .labelled("`Mittag`/`Mitternacht`"),
        relative("vor", Direction::Past).labelled("`vor <n> <Einheit>`"),
        relative("in", Direction::Future).labelled("`in <n> <Einheit>`"),
        later_expr().labelled("`später`/`später heute`"),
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
            ("später heute", TimeExpression::LaterToday),
        ] {
            assert_eq!(
                run!(input, later_expr()),
                Some(expected),
                "later_expr on {input:?}"
            );
        }
    }
}
