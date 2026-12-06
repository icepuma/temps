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
/// to follow German orthographic rules, and so are the abbreviations, in the
/// spellings German uses ("min" or "Min.", "Mo" or "Mo."). A noun in the wrong case
/// (`montag`, `MINUTEN`) is still rejected, but with a hint naming the
/// correctly capitalised spelling instead of the error an unknown word gets.
/// An abbreviation may follow the digits directly (`in 5min`, `vor 2h`); a
/// noun needs the space.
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
        // Nouns keep their capitalisation.
        phrases_cs(UNIT_NOUNS),
        // The abbreviations, lower-case or capitalised, with or without the
        // dot: `min`, `Min.`, `Std.`.
        phrases_cs(ABBREVIATIONS.map(|(abbreviation, unit, _)| (abbreviation, unit)))
            .then_ignore(punct('.').or_not()),
        // The unit symbol, which takes no dot: `in 2 h`.
        phrases_cs([("h", (TimeUnit::Hour, Form::Abbreviation))]),
        miscased_noun(UNIT_NOUNS),
        // `MIN`, `H`: recognised only to name the spelling.
        phrases_ci(
            ABBREVIATIONS.map(|(abbreviation, unit, canonical)| (abbreviation, (unit, canonical))),
        )
        .then_ignore(punct('.').or_not())
        .or(phrases_ci([(
            "h",
            ((TimeUnit::Hour, Form::Abbreviation), "h"),
        )]))
        .validate(|(unit, canonical), extra, emitter| {
            emitter.emit(Rich::custom(
                extra.span(),
                format!("write the abbreviation `{canonical}`"),
            ));
            unit
        }),
    ))
    .labelled("Zeiteinheit")
}

/// The unit abbreviations as written, and the spelling a miscased one is
/// pointed to.
const ABBREVIATIONS: [(&str, (TimeUnit, Form), &str); 6] = [
    ("sek", (TimeUnit::Second, Form::Abbreviation), "sek"),
    ("Sek", (TimeUnit::Second, Form::Abbreviation), "Sek."),
    ("min", (TimeUnit::Minute, Form::Abbreviation), "min"),
    ("Min", (TimeUnit::Minute, Form::Abbreviation), "Min."),
    ("std", (TimeUnit::Hour, Form::Abbreviation), "Std."),
    ("Std", (TimeUnit::Hour, Form::Abbreviation), "Std."),
];

fn weekday<'t, 's: 't, I>() -> impl Parser<'t, I, Weekday, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        phrases_cs(WEEKDAY_NOUNS),
        // Capitalised like the nouns they shorten: lower-case `so` is the
        // adverb (`so um 8`, "around 8"), so `mo`, `so` and `SO` are no
        // weekdays.
        phrases_cs([
            ("Mo", Weekday::Monday),
            ("Di", Weekday::Tuesday),
            ("Mi", Weekday::Wednesday),
            ("Do", Weekday::Thursday),
            ("Fr", Weekday::Friday),
            ("Sa", Weekday::Saturday),
            ("So", Weekday::Sunday),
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
/// `vergangenen`/`vorigen` the last one before today. `übernächsten` is the
/// occurrence after the `nächsten` one, `vorletzten` the one before the
/// `letzten`. Some speakers read `nächsten Montag` as Monday of next week
/// instead; that reading is not followed (Monday of next week is `Montag
/// nächste Woche`).
///
/// The feminine forms (`nächste`, `diese`) are for `Freitagnacht`, as `Nacht`
/// is feminine; each table entry ending in `e` is one. [`with_modifier`]
/// checks that the form agrees with what follows.
const BARE_MODIFIERS: [(&str, Option<WeekdayModifier>); 30] = [
    ("letzten", Some(WeekdayModifier::Last)),
    ("letzter", Some(WeekdayModifier::Last)),
    ("letzte", Some(WeekdayModifier::Last)),
    ("vergangenen", Some(WeekdayModifier::Last)),
    ("vergangener", Some(WeekdayModifier::Last)),
    ("vergangene", Some(WeekdayModifier::Last)),
    ("vorigen", Some(WeekdayModifier::Last)),
    ("voriger", Some(WeekdayModifier::Last)),
    ("vorige", Some(WeekdayModifier::Last)),
    ("vorletzten", Some(WeekdayModifier::BeforeLast)),
    ("vorletzter", Some(WeekdayModifier::BeforeLast)),
    ("vorletzte", Some(WeekdayModifier::BeforeLast)),
    ("übernächsten", Some(WeekdayModifier::AfterNext)),
    ("übernächster", Some(WeekdayModifier::AfterNext)),
    ("übernächste", Some(WeekdayModifier::AfterNext)),
    ("uebernaechsten", Some(WeekdayModifier::AfterNext)),
    ("uebernaechster", Some(WeekdayModifier::AfterNext)),
    ("uebernaechste", Some(WeekdayModifier::AfterNext)),
    ("nächsten", Some(WeekdayModifier::Next)),
    ("nächster", Some(WeekdayModifier::Next)),
    ("nächste", Some(WeekdayModifier::Next)),
    ("naechsten", Some(WeekdayModifier::Next)),
    ("naechster", Some(WeekdayModifier::Next)),
    ("naechste", Some(WeekdayModifier::Next)),
    ("kommenden", Some(WeekdayModifier::Next)),
    ("kommender", Some(WeekdayModifier::Next)),
    ("kommende", Some(WeekdayModifier::Next)),
    ("diesen", None),
    ("dieser", None),
    ("diese", None),
];

/// The modifiers after `am` (or `in der`), which take the dative: `am
/// nächsten Montag`, `in der nächsten Freitagnacht`. `am diesen Montag` is
/// ungrammatical (that would be `an diesem Montag`).
const AM_MODIFIERS: [(&str, Option<WeekdayModifier>); 9] = [
    ("letzten", Some(WeekdayModifier::Last)),
    ("vergangenen", Some(WeekdayModifier::Last)),
    ("vorigen", Some(WeekdayModifier::Last)),
    ("vorletzten", Some(WeekdayModifier::BeforeLast)),
    ("übernächsten", Some(WeekdayModifier::AfterNext)),
    ("uebernaechsten", Some(WeekdayModifier::AfterNext)),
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

/// `Woche`, a noun, so capitalised.
const WOCHE: [(&str, ()); 1] = [("Woche", ())];

/// The adjectives that name a week before a weekday (`nächste Woche
/// Freitag`, accusative). Feminine, so other words than the weekday
/// modifiers (`nächsten`, `letzten`).
const WEEK_BEFORE: [(&str, WeekdayModifier); 9] = [
    ("nächste", WeekdayModifier::NextWeek),
    ("naechste", WeekdayModifier::NextWeek),
    ("kommende", WeekdayModifier::NextWeek),
    ("diese", WeekdayModifier::This),
    ("letzte", WeekdayModifier::LastWeek),
    ("vorige", WeekdayModifier::LastWeek),
    ("vergangene", WeekdayModifier::LastWeek),
    ("übernächste", WeekdayModifier::WeekAfterNext),
    ("uebernaechste", WeekdayModifier::WeekAfterNext),
];

/// The adjectives that name a week after a weekday: accusative `Freitag
/// nächste Woche` or genitive `Freitag nächster Woche`.
const WEEK_AFTER: [(&str, WeekdayModifier); 18] = [
    ("nächste", WeekdayModifier::NextWeek),
    ("nächster", WeekdayModifier::NextWeek),
    ("naechste", WeekdayModifier::NextWeek),
    ("naechster", WeekdayModifier::NextWeek),
    ("kommende", WeekdayModifier::NextWeek),
    ("kommender", WeekdayModifier::NextWeek),
    ("diese", WeekdayModifier::This),
    ("dieser", WeekdayModifier::This),
    ("letzte", WeekdayModifier::LastWeek),
    ("letzter", WeekdayModifier::LastWeek),
    ("vorige", WeekdayModifier::LastWeek),
    ("voriger", WeekdayModifier::LastWeek),
    ("vergangene", WeekdayModifier::LastWeek),
    ("vergangener", WeekdayModifier::LastWeek),
    ("übernächste", WeekdayModifier::WeekAfterNext),
    ("übernächster", WeekdayModifier::WeekAfterNext),
    ("uebernaechste", WeekdayModifier::WeekAfterNext),
    ("uebernaechster", WeekdayModifier::WeekAfterNext),
];

/// An adjective from `adjectives` and `Woche`: the week of a weekday, such as
/// [`WeekdayModifier::NextWeek`] or [`WeekdayModifier::This`].
fn week<'t, 's: 't, I, const N: usize>(
    adjectives: [(&'static str, WeekdayModifier); N],
) -> impl Parser<'t, I, WeekdayModifier, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci(adjectives)
        .then_ignore(space())
        .then_ignore(choice((phrases_cs(WOCHE), miscased_noun(WOCHE))))
}

/// `in einer Woche`, `in 2 Wochen` after a weekday: that many weeks after its
/// coming occurrence, [`WeekdayModifier::InWeeks`].
fn in_weeks<'t, 's: 't, I>() -> impl Parser<'t, I, WeekdayModifier, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("in")
        .ignore_then(space())
        .ignore_then(amount_and_unit())
        .validate(|((numerator, denominator, unit), span), _, emitter| {
            let weeks = match unit {
                TimeUnit::Week if numerator % denominator == 0 => Ok(numerator / denominator),
                _ => Err("count whole weeks after a weekday: `Freitag in 2 Wochen`"),
            };
            let weeks = weeks.and_then(|weeks| match u8::try_from(weeks) {
                Ok(0) => Err("zero weeks change nothing: write just the weekday"),
                Ok(weeks) => Ok(weeks),
                Err(_) => Err("number too large"),
            });
            WeekdayModifier::InWeeks(weeks.unwrap_or_else(|reason| {
                emitter.emit(Rich::custom(span, reason));
                1
            }))
        })
}

/// What comes before a weekday and its modifier.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    /// Nothing: `nächsten Freitag`, `nächste Freitagnacht`.
    Bare,
    /// `am`: `am nächsten Freitag`.
    Am,
    /// `in der`, which the feminine `Nacht` takes: `in der Freitagnacht`.
    InDer,
}

/// The feminine form of a masculine modifier: `nächsten` and `nächster` give
/// `nächste`.
fn feminine(modifier: &str) -> &str {
    modifier
        .strip_suffix('n')
        .or_else(|| modifier.strip_suffix('r'))
        .unwrap_or(modifier)
}

/// An optional modifier, then a weekday or a weekday compound, then
/// optionally a week, ` nächste Woche`, ` letzter Woche`, or a number of
/// weeks, ` in 2 Wochen` (an optional tail, so the bare weekday cannot commit
/// before it).
///
/// The modifier agrees with what follows: `Nacht` is feminine (`nächste
/// Freitagnacht`, `in der Freitagnacht`), the weekday and the other compounds
/// masculine (`nächsten Freitag`, `am Freitagabend`). The other form is
/// rejected with a hint naming the right one.
fn with_modifier<'t, 's: 't, I>(
    modifier: impl Parser<'t, I, (Option<WeekdayModifier>, &'static str), ParserError<'t, 's>> + Clone,
    before: Before,
) -> impl Parser<'t, I, (DayReference, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let suffix = choice((week(WEEK_AFTER).labelled("nächste Woche"), in_weeks()));
    modifier
        .then_ignore(space())
        .or_not()
        .then(weekday_or_compound())
        .then(space().ignore_then(suffix).or_not())
        .validate(move |((modifier, (day, part)), week), extra, emitter| {
            if week.is_some() && modifier.is_some() {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "the week is already named; drop the word before the weekday",
                ));
            }
            let night = part == Some(Part::Nacht);
            let word = modifier.map(|(_, word)| word);
            let named = format!(
                "{}{}",
                weekday_noun(day),
                part.map_or(String::new(), |part| part.noun().to_lowercase())
            );
            let with = |word: Option<&str>| word.map_or(String::new(), |word| format!("{word} "));
            let reason = match (before, word) {
                (Before::Am, word) if night => Some(format!(
                    "`Nacht` is feminine: write `in der {}{named}`",
                    with(word)
                )),
                (Before::InDer, word) if !night => {
                    Some(format!("write `am {}{named}`", with(word)))
                }
                (Before::Bare, Some(word)) if night && !word.ends_with('e') => Some(format!(
                    "`Nacht` is feminine: write `{} {named}`",
                    feminine(word)
                )),
                (Before::Bare, Some(word)) if !night && word.ends_with('e') => {
                    Some(format!("write `{word}n {named}`"))
                }
                _ => None,
            };
            if let Some(reason) = reason {
                emitter.emit(Rich::custom(extra.span(), reason));
            }
            let modifier = week.or(modifier.and_then(|(modifier, _)| modifier));
            (DayReference::Weekday { day, modifier }, part)
        })
}

/// The days `heute`, `morgen` … count from, in days from today.
fn shortcut_offset(day: DayReference) -> i64 {
    match day {
        DayReference::DayBeforeYesterday => -2,
        DayReference::Yesterday => -1,
        DayReference::Tomorrow => 1,
        DayReference::DayAfterTomorrow => 2,
        _ => 0,
    }
}

/// ` in <n> Tagen|Wochen` or ` vor <n> Tagen|Wochen` after `heute`, `morgen`
/// and the like: `heute in einer Woche` is 7 days from today, `morgen in 14
/// Tagen` 15, `heute vor einer Woche` -7, as [`DayReference::DaysFromToday`].
/// Whole days or weeks only, in one amount, and never zero days in all
/// (`heute in 0 Tagen`, `morgen vor 1 Tag` are `heute`). Also gives whether
/// the day counted from was `morgen` or `übermorgen` (see [`day_expr`]).
fn days_from<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let direction = choice((word_ci("in").to(1), word_ci("vor").to(-1))).labelled("in/vor");
    // A second amount (`heute in 3 Wochen 2 Tagen`), only to reject it.
    let second = space()
        .ignore_then(word_ci("und").then(space()).or_not())
        .ignore_then(amount_and_unit());
    day_shortcuts()
        .then(
            space()
                .ignore_then(direction)
                .then_ignore(space())
                .then(amount_and_unit())
                .then(second.or_not())
                .or_not(),
        )
        .validate(|(day, amount), extra, emitter| {
            let morgen = matches!(day, DayReference::Tomorrow | DayReference::DayAfterTomorrow);
            let Some(((sign, ((numerator, denominator, unit), span)), second)) = amount else {
                return (day, morgen);
            };
            let days = |unit| match unit {
                TimeUnit::Day => Some(1),
                TimeUnit::Week => Some(7),
                _ => None,
            };
            let word = day_word(day);
            let result = match days(unit) {
                None => Err(
                    "count days or weeks here: `heute in 14 Tagen`, `heute vor einer Woche`"
                        .to_owned(),
                ),
                Some(_) if numerator % denominator != 0 => {
                    Err("count whole days or weeks here".to_owned())
                }
                Some(_) if numerator == 0 => {
                    Err(format!("zero days change nothing: write just `{word}`"))
                }
                Some(per_unit) => match second {
                    Some(((numerator2, denominator2, unit2), _)) => {
                        let total = days(unit2)
                            .filter(|_| numerator2 % denominator2 == 0)
                            .and_then(|per_unit2| {
                                (numerator / denominator * per_unit)
                                    .checked_add(numerator2 / denominator2 * per_unit2)
                            });
                        Err(match total {
                            Some(total) => format!(
                                "count the days in one amount: `{word} {} {total} Tagen`",
                                if sign > 0 { "in" } else { "vor" }
                            ),
                            None => {
                                "count days or weeks in one amount: `heute in 14 Tagen`".to_owned()
                            }
                        })
                    }
                    None => (numerator / denominator)
                        .checked_mul(per_unit * sign)
                        .and_then(|days| days.checked_add(i128::from(shortcut_offset(day))))
                        .and_then(|days| i32::try_from(days).ok())
                        .ok_or_else(|| "number too large".to_owned())
                        .and_then(|days| {
                            if days == 0 {
                                Err("that is today: write `heute`".to_owned())
                            } else {
                                Ok(days)
                            }
                        }),
                },
            };
            let day = result
                .map(DayReference::DaysFromToday)
                .unwrap_or_else(|reason| {
                    emitter.emit(Rich::custom(
                        if days(unit).is_none() {
                            span
                        } else {
                            extra.span()
                        },
                        reason,
                    ));
                    day
                });
            (day, morgen)
        })
}

/// The word for one of the days [`day_shortcuts`] names.
fn day_word(day: DayReference) -> &'static str {
    match day {
        DayReference::Yesterday => "gestern",
        DayReference::Tomorrow => "morgen",
        DayReference::DayAfterTomorrow => "übermorgen",
        DayReference::DayBeforeYesterday => "vorgestern",
        _ => "heute",
    }
}

/// A day, the part of the day if it was a weekday compound like
/// `Montagabend`, and whether it was counted from `morgen` or `übermorgen`.
fn day_reference<'t, 's: 't, I>()
-> impl Parser<'t, I, (DayReference, Option<Part>, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let am_table = AM_MODIFIERS.map(|(word, modifier)| (word, (modifier, word)));
    let bare_table = BARE_MODIFIERS.map(|(word, modifier)| (word, (modifier, word)));
    // `am diesen Montag` is ungrammatical (that is `an diesem Montag`); it is
    // recognised only to say what to write instead.
    let am_modifier = choice((
        phrases_ci(am_table),
        phrases_ci([
            ("diesen", (None, "diesen")),
            ("dieser", (None, "dieser")),
            ("diesem", (None, "diesem")),
        ])
        .validate(|modifier, extra, emitter| {
            emitter.emit(Rich::custom(
                extra.span(),
                "`am` takes `nächsten`, `letzten`, `vergangenen` or `kommenden`; \
                 for this week's day write `diesen Montag` without `am`",
            ));
            modifier
        }),
    ))
    .labelled("nächsten/letzten");
    // The alternatives start on disjoint words (`heute`/`gestern`/`morgen`,
    // `am`, `in der`, a modifier or a weekday), so none can succeed on a
    // proper prefix of another's match. `am` also starts a date (`am
    // 15.03.2024`, see [`date_expr`]), which fails on the weekday rather than
    // succeeding on a prefix; `nächste Woche Freitag` fails on `Woche` in
    // the modifier rule, and `nächste Freitagnacht` on `Freitagnacht` in the
    // week rule.
    let weekday = |(day, part)| (day, part, false);
    choice((
        days_from().map(|(day, morgen)| (day, None, morgen)),
        // `nächste Woche Freitag`, `nächste Woche am Freitag`.
        week(WEEK_BEFORE)
            .then(
                space()
                    .ignore_then(word_ci("am").then(space()).or_not())
                    .ignore_then(weekday_or_compound())
                    .or_not(),
            )
            .validate(|(modifier, day), extra, emitter| {
                let (day, part) = day.unwrap_or_else(|| {
                    emitter.emit(Rich::custom(
                        extra.span(),
                        "name the weekday after the week: `nächste Woche Freitag`",
                    ));
                    (Weekday::Monday, None)
                });
                let modifier = Some(modifier);
                (DayReference::Weekday { day, modifier }, part, false)
            }),
        word_ci("am")
            .ignore_then(space())
            .ignore_then(with_modifier(am_modifier.clone(), Before::Am))
            .map(weekday),
        phrases_ci([("in der", ())])
            .ignore_then(space())
            .ignore_then(with_modifier(am_modifier, Before::InDer))
            .map(weekday),
        with_modifier(
            phrases_ci(bare_table).labelled("nächsten/letzten/diesen"),
            Before::Bare,
        )
        .map(weekday),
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
///
/// `why` says, in the error for an hour outside 1-12, which form counts on
/// the 12-hour clock.
fn clock_hour<'t, 's: 't, I>(
    why: &'static str,
) -> impl Parser<'t, I, u8, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        two_digit_number().validate(move |hour, extra, emitter| {
            if !(1..=12).contains(&hour) {
                emitter.emit(Rich::custom(
                    extra.span(),
                    format!("hour must be 1-12: {why} on the 12-hour clock"),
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
    let hour = || clock_hour(FRACTIONS_COUNT);
    let then_hour = || space().ignore_then(hour());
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
            hour().map(move |hour| (before(hour), 15, false)),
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
    // `um halb acht Uhr`: a redundant `Uhr`, common in the south.
    choice((half, quarter, three_quarters))
        .then_ignore(space().then(uhr_word()).or_not())
        .map(|(hour, minute)| Time {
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

/// The value of a lower-case clock word: `null`, `ein`/`eins`, and the
/// number words up to 59 (`zwei`, `zwanzig`, `fünfundvierzig`; see
/// [`number_word_value`]). Each use checks which it takes: `ein Uhr` but `um
/// eins`, hours 0-23 before `Uhr`, minutes after it, 2-20 before
/// `nach`/`vor`.
fn clock_word_value(word: &str) -> Option<u8> {
    match word {
        "null" => Some(0),
        "ein" | "eins" => Some(1),
        _ => number_word_value(word)
            .filter(|value| *value <= 59)
            .and_then(|value| u8::try_from(value).ok()),
    }
}

/// A clock word (see [`clock_word_value`]): the word and its value.
fn clock_word<'t, 's: 't, I>() -> impl Parser<'t, I, (&'s str, u8), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        select! { Token::Word(word) if clock_word_value(word).is_some() => word }
            .map(|word| (word, clock_word_value(word).unwrap_or(0))),
        // `um Acht`: recognised only to name the lower-case word. (At the
        // start of the input a capital is the sentence's and is lowered
        // before parsing.)
        select! {
            Token::Word(word) if clock_word_value(&word.to_lowercase()).is_some() => word
        }
        .validate(|word, extra, emitter| {
            let lower = word.to_lowercase();
            emitter.emit(Rich::custom(
                extra.span(),
                format!("number words are lower-case; write `{lower}`"),
            ));
            (word, clock_word_value(&lower).unwrap_or(0))
        }),
    ))
    .labelled("Zahlwort")
}

/// ` nach <Stunde>`, ` vor <Stunde>`, ` nach halb <Stunde>` or ` vor halb
/// <Stunde>` after a number of minutes: whether it was `nach`, whether
/// `halb` came, and the hour named.
///
/// A redundant `Uhr` may follow the hour (`fünf nach acht Uhr`).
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
        .then(choice((
            clock_hour("minutes before `nach`/`vor` count towards an hour")
                .then_ignore(space().then(uhr_word()).or_not())
                .map(Ok),
            wrong_hour().map(Err),
        )))
        .validate(|((after, half), hour), _, emitter| {
            let hour = hour.unwrap_or_else(|(token, span): (Token<'s>, SimpleSpan)| {
                let toward = format!(
                    "{}{}",
                    if after { "nach" } else { "vor" },
                    if half { " halb" } else { "" }
                );
                let reason = match token {
                    Token::Word(word) if word.to_lowercase().contains("viertel") => {
                        "count minutes from a whole hour or from `halb`: `fünf vor acht`, `fünf \
                         vor halb acht`"
                            .to_owned()
                    }
                    Token::Word("ein") => format!("the hour is `eins` here: `{toward} eins`"),
                    Token::Word(word) if word.eq_ignore_ascii_case("halb") => {
                        format!("the hour after `{toward} halb` is missing: `{toward} halb acht`")
                    }
                    _ => format!("after `{toward}` comes an hour 1-12: `{toward} acht`"),
                };
                emitter.emit(Rich::custom(span, reason));
                12
            });
            (after, half, hour)
        })
}

/// Why `halb`, `Viertel` and `dreiviertel` need an hour of 1-12.
const FRACTIONS_COUNT: &str = "`halb`, `Viertel` and `dreiviertel` count";

/// Anything else where the hour after `nach`/`vor` belongs (`fünf vor
/// viertel acht`, `zehn nach null`, `fünf vor halb` with no hour): that word
/// and its span, for [`toward_hour`] to report as one error. It takes the
/// rest of the input with it so nothing else is reported.
fn wrong_hour<'t, 's: 't, I>()
-> impl Parser<'t, I, (Token<'s>, SimpleSpan), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    any()
        .filter(|token: &Token<'s>| !matches!(token, Token::Space))
        .map_with(|token, extra| (token, extra.span()))
        .then_ignore(any().repeated())
}

/// `zehn nach acht` (8:10), `zwanzig vor neun` (8:40), `fünf vor halb acht`
/// (7:25), `fünf nach halb acht` (7:35), on the 12-hour clock. Minutes count
/// up to 20 towards or from the hour and up to 10 around the half, as natives
/// say them, in digits or words (`drei vor acht`, `fünfzehn nach acht`): 8:25
/// is `fünf vor halb neun`, not `25 nach 8`, and the hint says so.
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
///   `14.30 Uhr`, `15 Uhr` and `14 Uhr 30`; in words with `Uhr`: `zwanzig Uhr`,
///   `zwanzig Uhr dreißig`, `null Uhr`. `14.30` without `Uhr` (perhaps a
///   date) is rejected with a hint, and `24 Uhr` with one naming `0 Uhr`.
/// - On the 12-hour clock: `acht Uhr`, `ein Uhr`, `acht Uhr dreißig`; minutes
///   before or after the hour, `zehn nach acht`, `5 vor 8`, `fünf vor halb
///   acht`; and the fractions of [`fractional_time`].
/// - With `bare_hour` (after `um`), an hour alone: `um acht`, `um 8`, `um
///   eins`. Words and digits 1-12 are the 12-hour clock, digits 0 and 13-23
///   the 24-hour one. Without `um`, `8` and `acht` are not times.
///
/// Left-factored on the leading number or word: what follows it is `:<mm>`,
/// `.<mm>`, or a space and then `Uhr` or `nach`/`vor`, all starting on
/// disjoint tokens, and the bare hour is that tail left out. Against the date
/// rule `15.03.2024` neither succeeds on a token-prefix of the other: the
/// dotted time refuses a second `.`, the date needs it.
fn clock<'t, 's: 't, I>(
    bare_hour: bool,
) -> impl Parser<'t, I, (Clock, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    #[derive(Clone, Copy)]
    enum After {
        /// `:<mm>[:<ss>]`, ` Uhr [<mm>]`
        Minutes(u8, u8),
        /// `.<mm>` without ` Uhr`, only to reject it
        Dotted(u8),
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
    // `14.30` with no second dot: recognised to say it needs `Uhr`.
    let dotted = punct('.')
        .ignore_then(exactly_two_digit_number())
        .then(choice((
            uhr().to(true),
            punct('.').not().labelled("Uhr").to(false),
        )))
        .map(|(minute, uhr)| {
            if uhr {
                After::Minutes(minute, 0)
            } else {
                After::Dotted(minute)
            }
        });
    let spaced = space().ignore_then(choice((
        // `15 Uhr`, `14 Uhr 30`
        uhr_word()
            .ignore_then(space().ignore_then(two_digit_number()).or_not())
            .map(|minute| After::Minutes(minute.unwrap_or(0), 0)),
        toward_hour().map(After::Toward),
    )));
    // Without `um` the tail is required: a bare `8` is no time, and is
    // rejected with the forms that are.
    let digits = two_digit_number()
        .then(
            choice((colon, dotted, spaced))
                .map(Some)
                .or(no_tail().to(None)),
        )
        .validate(move |(number, after), extra, emitter| {
            let mut fail = |reason: String| {
                emitter.emit(Rich::custom(extra.span(), reason));
                (Clock::TwelveHour(at_hour(12)), true)
            };
            let digits = |minute, second| Time {
                hour: number,
                minute,
                second,
                meridiem: None,
            };
            match after {
                Some(After::Minutes(minute, second))
                    if number == 24 && minute == 0 && second == 0 =>
                {
                    fail(MIDNIGHT_IS_ZERO.to_owned())
                }
                Some(After::Minutes(minute, second))
                    if !time_utils::is_valid_24_hour_time(number, minute, second) =>
                {
                    fail("invalid time".to_owned())
                }
                Some(After::Minutes(minute, second)) => {
                    (Clock::Digits(digits(minute, second)), true)
                }
                Some(After::Dotted(minute)) => fail(format!(
                    "write `{number}.{minute:02} Uhr` or `{number}:{minute:02}`"
                )),
                Some(After::Toward(toward)) => match spoken_minutes(number, toward) {
                    Ok(time) => (Clock::TwelveHour(time), false),
                    Err(reason) => fail(reason),
                },
                None if !bare_hour => fail(format!("write `um {number}` or `{number} Uhr`")),
                None => match number {
                    1..=12 => (Clock::TwelveHour(at_hour(number)), false),
                    0 | 13..=23 => (Clock::Digits(at_hour(number)), false),
                    24 => fail(MIDNIGHT_IS_ZERO.to_owned()),
                    _ => fail("invalid time".to_owned()),
                },
            }
        });
    #[derive(Clone, Copy)]
    enum WordAfter {
        /// ` Uhr [<Minutenwort>]`
        Uhr(Option<u8>),
        /// ` nach|vor [halb] <Stunde>`
        Toward((bool, bool, u8)),
    }
    // A minute after `Uhr`: `eins` … `neunundfünfzig` (not `ein`, not `null`).
    // Any number word is recognised here, so a wrong one gets its reason.
    let minute_word = select! {
        Token::Word(word) if word == "null" || number_word_value(word).is_some()
            || clock_word_value(word).is_some() => word
    }
    .labelled("Minuten")
    .validate(|word, extra, emitter| {
        let value = clock_word_value(word);
        let reason = match (word, value) {
            ("ein", _) => "write `eins` for one minute past",
            ("null", _) => "for the full hour write just `Uhr`: `acht Uhr`",
            (_, Some(1..=59)) => return value.unwrap_or(0),
            _ => "minutes after `Uhr` are 1-59",
        };
        emitter.emit(Rich::custom(extra.span(), reason));
        0
    });
    let words = clock_word()
        .then(
            choice((
                uhr()
                    .ignore_then(space().ignore_then(minute_word).or_not())
                    .map(WordAfter::Uhr),
                space().ignore_then(toward_hour()).map(WordAfter::Toward),
            ))
            .map(Some)
            .or(no_tail().to(None)),
        )
        .validate(move |((word, value), after), extra, emitter| {
            let mut fail = |reason: String| {
                emitter.emit(Rich::custom(extra.span(), reason));
                (Clock::TwelveHour(at_hour(12)), true)
            };
            match after {
                Some(WordAfter::Uhr(_)) if word == "eins" => {
                    fail("one o'clock is `ein Uhr`".to_owned())
                }
                Some(WordAfter::Uhr(_)) if value > 24 => fail("invalid time".to_owned()),
                Some(WordAfter::Uhr(_)) if value == 24 => fail(MIDNIGHT_IS_ZERO.to_owned()),
                Some(WordAfter::Uhr(minute)) => {
                    let time = Time {
                        minute: minute.unwrap_or(0),
                        ..at_hour(value)
                    };
                    if (1..=12).contains(&value) {
                        (Clock::TwelveHour(time), true)
                    } else {
                        (Clock::Digits(time), true)
                    }
                }
                Some(WordAfter::Toward(_)) if value < 2 => fail(
                    "count 2-20 minutes in words before `nach`/`vor`, or 1-20 in digits".to_owned(),
                ),
                Some(WordAfter::Toward(toward)) => match spoken_minutes(value, toward) {
                    Ok(time) => (Clock::TwelveHour(time), false),
                    Err(reason) => fail(reason),
                },
                None if !bare_hour && word == "ein" => fail("write `ein Uhr`".to_owned()),
                None if !bare_hour => fail(format!("write `um {word}` or `{word} Uhr`")),
                None if word == "ein" => fail("write `um eins` or `um ein Uhr`".to_owned()),
                None if (1..=12).contains(&value) => (Clock::TwelveHour(at_hour(value)), false),
                None if value <= 23 => {
                    fail(format!("a 24-hour time takes `Uhr`: write `{word} Uhr`"))
                }
                None => fail("invalid time".to_owned()),
            }
        });
    choice((
        digits,
        fractional_time().map(|time| (Clock::TwelveHour(time), false)),
        words,
    ))
}

/// Nothing more of this word: the end of the input or a space follows. A
/// bare hour (`um 8`) must end there; `8x` fails where it is.
fn no_tail<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((end(), space())).rewind()
}

/// The hint for `24 Uhr`, which German writes as the next day's `0 Uhr`.
const MIDNIGHT_IS_ZERO: &str = "24 Uhr is the next day's 0:00: write `0 Uhr` or `um Mitternacht`";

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
    choice((word_ci("mittags"), zu_mittag())).to(at_hour(12))
}

/// `Mittag`, a noun, so capitalised.
const MITTAG: [(&str, ()); 1] = [("Mittag", ())];

/// `zu Mittag`: noon, on its own or after a day (`heute zu Mittag`).
fn zu_mittag<'t, 's: 't, I>() -> impl Parser<'t, I, (), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("zu")
        .ignore_then(space())
        .ignore_then(choice((phrases_cs(MITTAG), miscased_noun(MITTAG))))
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
fn timed_clock<'t, 's: 't, I>(
    bare_hour: bool,
) -> impl Parser<'t, I, (Clock, bool, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    clock(bare_hour)
        .then(space().ignore_then(part_adverb()).or_not())
        .map(|((clock, written), adverb)| (clock, written, adverb))
}

/// `um` and a clock time: `um 15 Uhr`, `um halb acht`, `um 8 Uhr abends`, `um
/// Mitternacht`, and after `um` an hour alone, `um acht`, `um 8 abends` (see
/// [`clock`]). The alternatives start on disjoint tokens (a number or clock
/// word, `halb`/`Viertel`/`dreiviertel`, `Mitternacht`).
fn um_time<'t, 's: 't, I>() -> impl Parser<'t, I, (Clock, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    word_ci("um").ignore_then(space()).ignore_then(
        choice((
            timed_clock(true).map(|(clock, _, adverb)| (clock, adverb)),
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
/// [`WeekdayModifier::Next`]. A weekday of a named week is followed by the
/// next weekday of that week, and its Sunday by the Monday of the week after
/// (`nächste Woche Sonntag` by `übernächste Woche Montag`). The day after
/// `übermorgen` or `heute in einer Woche` is one more day from today. A
/// weekday counted by occurrence (`nächsten`, `letzten`, `in 2 Wochen`), and
/// the Sunday of `übernächste Woche`, have no such name.
fn day_after(day: DayReference) -> Option<DayReference> {
    use WeekdayModifier::{LastWeek, NextWeek, This, WeekAfterNext};
    match day {
        DayReference::DayBeforeYesterday => Some(DayReference::Yesterday),
        DayReference::Yesterday => Some(DayReference::Today),
        DayReference::Today => Some(DayReference::Tomorrow),
        DayReference::Tomorrow => Some(DayReference::DayAfterTomorrow),
        DayReference::DayAfterTomorrow => Some(DayReference::DaysFromToday(3)),
        DayReference::DaysFromToday(days) => days.checked_add(1).map(DayReference::DaysFromToday),
        DayReference::Weekday {
            day,
            modifier: None,
        } => Some(DayReference::Weekday {
            day: weekday_after(day),
            modifier: Some(WeekdayModifier::Next),
        }),
        DayReference::Weekday {
            day: Weekday::Sunday,
            modifier: Some(week),
        } => {
            let following = match week {
                LastWeek => This,
                This => NextWeek,
                NextWeek => WeekAfterNext,
                _ => return None,
            };
            Some(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: Some(following),
            })
        }
        DayReference::Weekday {
            day,
            modifier: Some(week @ (LastWeek | This | NextWeek | WeekAfterNext)),
        } => Some(DayReference::Weekday {
            day: weekday_after(day),
            modifier: Some(week),
        }),
        _ => None,
    }
}

/// Why `what`, which falls on the day after `day`, cannot be said this way.
fn no_day_after(day: DayReference, what: &str) -> String {
    match day {
        DayReference::Weekday {
            modifier: Some(WeekdayModifier::WeekAfterNext),
            ..
        } => format!(
            "{what} falls on the Montag three weeks from now, which no week word names; write \
             its date instead"
        ),
        DayReference::Weekday { day, .. } => format!(
            "{what} falls on the {} after that {}; write that day instead, for example by its \
             date",
            weekday_noun(weekday_after(day)),
            weekday_noun(day)
        ),
        _ => format!("{what} falls on the following day; write that day instead"),
    }
}

/// The error for `12 Uhr nachts` read as 00:00 of the next day: either
/// midnight of the day named could be meant. `next` names the other way to
/// say the later one.
fn twelve_at_night(clock: Clock, time: Time, next_day: bool, next: &str) -> Option<String> {
    (next_day && clock.time().hour == 12 && time.hour == 0 && time.minute == 0).then(|| {
        format!(
            "`12 Uhr nachts` could be either end of the day; write `0 Uhr` for the midnight \
             that starts it, or {next}"
        )
    })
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
        // A bare time rolls to its next occurrence, so whether it falls
        // after midnight (`um 1 Uhr nachts`) needs no day: it is the coming
        // one either way.
        (clock, Some(part)) => {
            in_part(part, clock.time()).map(|(time, _next_day)| TimeExpression::Time(time))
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
/// Mitternacht` is tomorrow 00:00, `übermorgen um Mitternacht` three days
/// from today's. A weekday's is ambiguous and is rejected with a hint.
fn day_at(
    day: DayReference,
    part: Option<Part>,
    noun: bool,
    clock: Clock,
) -> std::result::Result<TimeExpression, String> {
    let (day, time) = match (clock, part) {
        (Clock::Midnight, None) => {
            let next = day_after(day).filter(|_| !matches!(day, DayReference::Weekday { .. }));
            let next = next.ok_or_else(|| match day {
                DayReference::Weekday {
                    day,
                    modifier: None,
                } => format!(
                    "`{this} um Mitternacht` could be either end of {this}; write `{} um 0 \
                         Uhr` for the midnight that ends it, or `{this} um 0 Uhr`",
                    weekday_noun(weekday_after(day)),
                    this = weekday_noun(day),
                ),
                DayReference::Weekday { day, .. } => format!(
                    "midnight could be either end of that {this}; write `um 0 Uhr` with the \
                         {} after it for the midnight that ends it, or with this {this}",
                    weekday_noun(weekday_after(day)),
                    this = weekday_noun(day),
                ),
                _ => no_day_after(day, "the midnight that ends this day") + ", with `um 0 Uhr`",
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
                // `um 12 Uhr nachts`, `um zwölf Uhr nachts`: exactly 00:00
                // from a 12. `um halb eins nachts` (00:30) and `um 0 Uhr
                // nachts` are clear, and the adverb keeps them on the day.
                if let Some(reason) = twelve_at_night(clock, time, next_day, "name the next day") {
                    return Err(reason);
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
        // `heute zu Mittag`
        zu_mittag().to((Part::Mittag, false, None)),
        phrases_ci(nouns).map(|(part, morgen, noun)| (part, morgen, Some(noun))),
    ))
}

/// The part-of-day adverbs a day does not take (`morgen abends`): recognised
/// only to name the noun (`morgen Abend`). `mittags` and `früh` are fine
/// after a day (see [`part_of_day`]).
const DAY_ADVERBS: [(&str, Part); 5] = [
    ("morgens", Part::Morgen),
    ("vormittags", Part::Vormittag),
    ("nachmittags", Part::Nachmittag),
    ("abends", Part::Abend),
    ("nachts", Part::Nacht),
];

/// Why `day` cannot take the adverb for `part`: the form to write instead.
fn day_adverb_hint(day: DayReference, part: Part) -> String {
    let word = match day {
        DayReference::Today => "heute",
        DayReference::Yesterday => "gestern",
        DayReference::Tomorrow if part == Part::Morgen => {
            return "tomorrow morning is `morgen früh`".to_owned();
        }
        DayReference::Tomorrow => "morgen",
        DayReference::DayAfterTomorrow => "übermorgen",
        DayReference::DayBeforeYesterday => "vorgestern",
        DayReference::Weekday { day, .. } => {
            return format!(
                "after a day write the noun: `{}{}`",
                weekday_noun(day),
                part.noun().to_lowercase()
            );
        }
        _ => return format!("after a day write the noun: `{}`", part.noun()),
    };
    format!("after a day write the noun: `{word} {}`", part.noun())
}

/// What may follow a day.
#[derive(Clone, Copy)]
enum DayTail {
    /// `um 15 Uhr`, `um 8 Uhr abends`, and `15 Uhr` or `14:30` without `um`
    /// (whether it was written with `Uhr`, a colon or `um`)
    At(Clock, bool, Option<Part>),
    /// `Abend`, `früh`, `Abend um 20 Uhr`, `Abend 20 Uhr`: see
    /// [`part_of_day`], and the clock time as in `At`.
    Part(
        Part,
        bool,
        Option<&'static str>,
        Option<(Clock, bool, Option<Part>)>,
    ),
    /// `abends`, only to reject it with the noun.
    Adverb(Part),
    /// `später`, only to reject it.
    Later,
    /// A date (`Freitagabend, 15.03.2024`), only to reject it: the day is
    /// named twice. Whether a part of the day came before it (`Freitag
    /// Abend, 15.03.2024`).
    Date(bool),
}

/// A clock time after a day or a part of the day: `um` and a time (see
/// [`um_time`]), or a time with `Uhr` or a colon; whether it was written
/// either way (else it needs `um`), and the adverb after it.
fn day_clock<'t, 's: 't, I>()
-> impl Parser<'t, I, (Clock, bool, Option<Part>), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    choice((
        um_time()
            .map(|(clock, adverb)| (clock, true, adverb))
            .labelled("um <Uhrzeit>"),
        timed_clock(false).labelled("Uhrzeit"),
    ))
}

/// A day reference, optionally qualified by `um <Uhrzeit>` (or a time with
/// `Uhr` or a colon, without `um`: `morgen 15 Uhr`, `Mo 15:30`, also after a
/// comma: `Freitag, 20 Uhr`) or by a part of the day, itself optionally
/// followed by such a time.
///
/// The left-factored form of `morgen`, `morgen um 15:30`, `morgen Abend` and
/// `morgen Abend um 20 Uhr`, which all share the same [`day_reference`]
/// prefix; likewise the part of the day takes its time as a tail. Under an
/// ordered `choice` of siblings the shorter form would commit and leave the
/// rest for `end()` to reject. This is also why `heute Abend` and `morgen
/// früh` live here and not as standalone rules.
///
/// A part of the day, from a compound, a noun or an adverb after the time,
/// reads the clock time (see [`in_part`]); without one a 12-hour time is read
/// in the daytime (see [`in_daytime`]).
///
/// A day counted from `morgen` is [`DayReference::AfterNight`] when the
/// time is at or after 04:00, a named part of the day, or rolls into the
/// next day (`morgen Nacht um 1 Uhr`, `morgen um Mitternacht`): said before
/// 04:00, `morgen` is the day after the current night, which is today.
fn day_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let tail = choice((
        day_clock().map(|(clock, written, adverb)| DayTail::At(clock, written, adverb)),
        choice((
            // `Abend um 20 Uhr`, `Abend, 20 Uhr`; a date after it only to
            // reject it.
            part_of_day()
                .then(
                    punct(',')
                        .or_not()
                        .ignore_then(space())
                        .ignore_then(choice((
                            day_clock().map(Some),
                            date_body().to(None).labelled("Datum"),
                        )))
                        .or_not(),
                )
                .map(|((part, morgen, miscased), at)| match at {
                    Some(None) => DayTail::Date(true),
                    Some(at) => DayTail::Part(part, morgen, miscased, at),
                    None => DayTail::Part(part, morgen, miscased, None),
                }),
            phrases_cs(DAY_ADVERBS).map(DayTail::Adverb),
            phrases_ci([("später", ()), ("spaeter", ())]).to(DayTail::Later),
        ))
        .labelled("Tageszeit"),
        date_body().to(DayTail::Date(false)).labelled("Datum"),
    ));
    const NAMED_TWICE: &str = "the part of the day is already named";
    day_reference()
        .then(punct(',').or_not().then_ignore(space()).then(tail).or_not())
        .validate(|((day, compound, morgen), tail), extra, emitter| {
            let named = |part: Part| Ok(day_time(day, at_hour(part.default_hour())));
            let comma = matches!(tail, Some((Some(()), _)));
            let tail = tail.map(|(_, tail)| tail);
            let counted = matches!(day, DayReference::DaysFromToday(_));
            let result = match (compound, tail) {
                (None, None) => Ok(TimeExpression::Day(day)),
                (Some(part), None) => named(part),
                (_, Some(DayTail::Date(after_part))) => Err(match (day, compound) {
                    (DayReference::Weekday { day, .. }, _) if compound.is_some() || after_part => {
                        format!(
                            "a date takes the weekday without the part of the day: write `{}, \
                             15.03.2024` and a time such as `um 20 Uhr`",
                            weekday_noun(day)
                        )
                    }
                    (
                        DayReference::Weekday {
                            day,
                            modifier: Some(_),
                        },
                        None,
                    ) => format!(
                        "the date names the week already: drop the modifier and write `{}, \
                         15.03.2024`",
                        weekday_noun(day)
                    ),
                    (
                        DayReference::Weekday {
                            day,
                            modifier: None,
                        },
                        None,
                    ) => format!(
                        "write a comma after the weekday: `{}, 15.03.2024`",
                        weekday_noun(day)
                    ),
                    _ => "the date names the day already: write only the date".to_owned(),
                }),
                (None, Some(DayTail::Part(part, ..) | DayTail::Adverb(part))) if counted => {
                    Err(format!(
                        "after a day counted with `in`/`vor`, give a time, not a part of the \
                         day: `um {} Uhr`",
                        part.default_hour()
                    ))
                }
                (_, Some(DayTail::Part(..) | DayTail::Adverb(_) | DayTail::Later)) if comma => {
                    Err("a comma after the day comes only before a time".to_owned())
                }
                (_, Some(DayTail::Later)) => {
                    Err("`später` takes no day; write `später` or `später am Tag`".to_owned())
                }
                (None, Some(DayTail::Adverb(part))) => Err(day_adverb_hint(day, part)),
                (Some(_), Some(DayTail::Adverb(_))) => Err(NAMED_TWICE.to_owned()),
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
                (None, Some(DayTail::Part(_, _, None, Some((_, false, _))))) => {
                    Err("write `um` before this time".to_owned())
                }
                (None, Some(DayTail::Part(_, _, None, Some((_, _, Some(_)))))) => {
                    Err(NAMED_TWICE.to_owned())
                }
                (None, Some(DayTail::Part(part, _, None, Some((clock, true, None))))) => {
                    day_at(day, Some(part), true, clock)
                }
            };
            match result {
                // Said before 04:00, `morgen` is the day after the current
                // night: `morgen früh`, and `morgen Nacht um 1 Uhr` which rolls
                // into the day after it. Bare `morgen` and `morgen um 2 Uhr`
                // stay on the calendar.
                Ok(TimeExpression::DayTime(DayTime {
                    day: resolved,
                    time,
                })) if morgen && (time.hour >= 4 || resolved != day) => {
                    let days = match resolved {
                        DayReference::Tomorrow => Some(1),
                        DayReference::DayAfterTomorrow => Some(2),
                        DayReference::DaysFromToday(days) => Some(days),
                        _ => None,
                    };
                    days.map_or(day_time(resolved, time), |days| {
                        day_time(DayReference::AfterNight(days), time)
                    })
                }
                Ok(expression) => expression,
                Err(reason) => {
                    emitter.emit(Rich::custom(extra.span(), reason));
                    TimeExpression::Day(day)
                }
            }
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
    // `einer halben Std.`: the abbreviation, case-insensitive as elsewhere.
    let half_hour_abbreviation = phrases_cs([("einer halben", ())])
        .ignore_then(space())
        .ignore_then(phrases_cs([
            ("std", TimeUnit::Hour),
            ("Std", TimeUnit::Hour),
        ]))
        .then_ignore(punct('.').or_not());
    let halves = choice((
        phrases_cs(HALF_UNITS).map(|unit| (1, unit)),
        half_hour_abbreviation.map(|unit| (1, unit)),
        miscased_noun(HALF_UNITS).map(|unit| (1, unit)),
        and_a_half,
    ))
    .map_with(|(halves, unit), extra| ((i128::from(halves), 2, unit), extra.span()));
    // Also as two words, with the lower-case fraction (Duden): `einer viertel
    // Stunde`.
    const QUARTER_HOURS: [(&str, i128); 4] = [
        ("einer Viertelstunde", 1),
        ("einer Dreiviertelstunde", 3),
        ("einer viertel Stunde", 1),
        ("einer dreiviertel Stunde", 3),
    ];
    // `einer Viertel Stunde`: the fraction is lower-case as two words, the
    // noun capitalised; the hint names both spellings.
    let miscased_quarter = phrases_ci(
        QUARTER_HOURS.map(|(phrase, quarters)| (phrase, (phrase, quarters))),
    )
    .validate(|(phrase, quarters), extra, emitter| {
        let reason = if phrase.contains("viertel Stunde") {
            format!("write `{phrase}` (the fraction lower-case) or `einer Viertelstunde`")
        } else {
            format!("German nouns are capitalised; write `{phrase}`")
        };
        emitter.emit(Rich::custom(extra.span(), reason));
        quarters
    });
    // As quarters of an hour, so that `und 5 Minuten` can follow (see
    // [`relative`]). `einem Vierteljahr` is three months, `einem
    // Dreivierteljahr` nine.
    let quarter_hours = choice((phrases_cs(QUARTER_HOURS), miscased_quarter))
        .map_with(|quarters, extra| ((quarters, 4, TimeUnit::Hour), extra.span()));
    const QUARTER_YEARS: [(&str, i128); 2] =
        [("einem Vierteljahr", 3), ("einem Dreivierteljahr", 9)];
    let quarter_year = choice((phrases_cs(QUARTER_YEARS), miscased_noun(QUARTER_YEARS)))
        .map_with(|months, extra| ((months, 1, TimeUnit::Month), extra.span()));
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
    //
    // An abbreviation may follow the digits with no space (`5min`, `2h`,
    // `1,5h`), as German commonly writes it; a noun needs the space, and
    // `5Minuten` gets a hint. Only here: the space stays a real token
    // everywhere else.
    type Fraction = Option<((i128, i128), SimpleSpan)>;
    let spaced = || space().or_not().map(|space| space.is_some());
    let decimal = punct(',')
        .ignore_then(decimal_places)
        .map_with(|fraction, extra| Some((fraction, extra.span())))
        .then(spaced())
        .then(unit())
        .map(|((fraction, spaced), unit)| (fraction, spaced, unit));
    let whole = spaced()
        .then(unit())
        .map(|(spaced, unit)| (None, spaced, unit));
    let digits = digit_number()
        .map_with(|whole, extra| (whole, extra.span()))
        .then(choice((decimal, whole)))
        .validate(
            |((whole, span), (fraction, spaced, ((unit, form), unit_span))): (
                (i64, SimpleSpan),
                (Fraction, bool, _),
            ),
             _,
             emitter| {
                if !spaced && form != Form::Abbreviation {
                    emitter.emit(Rich::custom(
                        unit_span,
                        format!(
                            "put a space before `{}`; only abbreviations like `min` may \
                             follow the number directly",
                            unit_noun(unit, form)
                        ),
                    ));
                }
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
    const ARTICLES: [(&str, &str); 5] = [
        ("einer", "einer"),
        ("einem", "einem"),
        ("eine", "eine"),
        ("ein", "ein"),
        ("einen", "einen"),
    ];
    // `In Einer Woche`: the article is lower-case; the hint points at it.
    let one = choice((
        phrases_cs(ARTICLES),
        phrases_ci(ARTICLES).validate(|article, extra, emitter| {
            emitter.emit(Rich::custom(
                extra.span(),
                format!("articles are lower-case; write `{article}`"),
            ));
            article
        }),
    ))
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
    // `ein paar Tagen`: two, as English `a couple of days`; the plural noun.
    let couple = phrases_cs([("ein paar", ())])
        .ignore_then(space())
        .ignore_then(unit())
        .validate(|((unit, form), unit_span), _, emitter| {
            if let Some(reason) = agreement_error(true, unit, form) {
                emitter.emit(Rich::custom(unit_span, reason));
            }
            ((2, 1, unit), unit_span)
        });
    choice((
        halves,
        quarter_hours,
        quarter_year,
        couple,
        digits,
        word,
        one,
    ))
    .labelled("Zahl")
}

/// How many `small` make one `big`, where that is fixed: along week → day →
/// hour → minute → second, and year → month.
fn units_in(big: TimeUnit, small: TimeUnit) -> Option<i64> {
    let (mut unit, mut factor) = (big, 1i64);
    while unit != small {
        let (step, smaller) = match unit {
            TimeUnit::Year => (12, TimeUnit::Month),
            TimeUnit::Week => (7, TimeUnit::Day),
            TimeUnit::Day => (24, TimeUnit::Hour),
            TimeUnit::Hour => (60, TimeUnit::Minute),
            TimeUnit::Minute => (60, TimeUnit::Second),
            TimeUnit::Second | TimeUnit::Month => return None,
        };
        factor *= step;
        unit = smaller;
    }
    Some(factor)
}

/// The exact amounts of a sum as at most two, the larger unit first.
///
/// Years join months as months, and weeks join days as days, so `einem Jahr
/// und 6 Monaten` is 18 months and clamps once, like `18 Monaten`. Amounts of
/// one unit add up (`einer Viertelstunde und 5 Minuten` is 20 minutes). If
/// three units are left, the two smallest are elapsed time and fold into the
/// smaller (`2,5 Tagen und 30 Minuten` is 2 days and 750 minutes); days are
/// never folded into hours, which would turn calendar days into elapsed time.
fn sum_amounts(parts: &[Amount]) -> std::result::Result<(Amount, Option<Amount>), &'static str> {
    const TOO_LARGE: &str = "number too large";
    let has = |unit| parts.iter().any(|&(_, other)| other == unit);
    let mut amounts: Vec<Amount> = Vec::new();
    for &(amount, unit) in parts {
        let (amount, unit) = match unit {
            TimeUnit::Year if has(TimeUnit::Month) => {
                (amount.checked_mul(12).ok_or(TOO_LARGE)?, TimeUnit::Month)
            }
            TimeUnit::Week if has(TimeUnit::Day) => {
                (amount.checked_mul(7).ok_or(TOO_LARGE)?, TimeUnit::Day)
            }
            _ => (amount, unit),
        };
        match amounts.iter_mut().find(|(_, other)| *other == unit) {
            Some(existing) => existing.0 = existing.0.checked_add(amount).ok_or(TOO_LARGE)?,
            None => amounts.push((amount, unit)),
        }
    }
    amounts.sort_by_key(|&(_, unit)| std::cmp::Reverse(unit_rank(unit)));
    while amounts.len() > 2 {
        let (small, big) = (amounts.remove(2), amounts.remove(1));
        let per = units_in(big.1, small.1)
            .filter(|_| unit_rank(big.1) <= unit_rank(TimeUnit::Hour))
            .ok_or("these amounts do not fit two units; write them with fewer units")?;
        let folded = big
            .0
            .checked_mul(per)
            .and_then(|amount| amount.checked_add(small.0))
            .ok_or(TOO_LARGE)?;
        amounts.push((folded, small.1));
    }
    Ok((amounts[0], amounts.get(1).copied()))
}

fn relative<'t, 's: 't, I>(
    preposition: &'static str,
    direction: Direction,
) -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    // `in 3 Stunden und 20 Minuten`, also without `und` (`in 2 Stunden 20
    // Minuten`): the second amount is a tail of the first, so the single
    // amount cannot commit before it.
    //
    // The written units go from larger to smaller, the second amount is less
    // than one of the first unit (`2 Stunden und 90 Minuten` is `3 Stunden
    // und 30 Minuten`), and neither is zero. Each amount is then made exact
    // (see [`exact_amount`]) and the parts summed (see [`sum_amounts`]).
    let and = space()
        .ignore_then(
            word_ci("und")
                .then(space())
                .or_not()
                .map(|und| und.is_some()),
        )
        .then(amount_and_unit());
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
                    Some((_, ((_, _, unit2), span2))) if unit_rank(unit2) >= unit_rank(unit) => {
                        fail(
                            span2,
                            "give the second amount a smaller unit than the first",
                        )
                    }
                    Some((_, ((numerator2, _, _), span2))) if numerator == 0 || numerator2 == 0 => {
                        fail(
                            if numerator == 0 { span } else { span2 },
                            "drop the zero amount",
                        )
                    }
                    Some((und, ((numerator2, denominator2, unit2), span2)))
                        if units_in(unit, unit2)
                            .is_some_and(|per| numerator2 >= i128::from(per) * denominator2) =>
                    {
                        let per = i128::from(units_in(unit, unit2).unwrap_or(1));
                        let noun = |amount: i128, unit| {
                            let form = if amount == 1 {
                                Form::Singular
                            } else {
                                Form::DativePlural
                            };
                            format!("{amount} {}", unit_noun(unit, form))
                        };
                        let reason = if denominator == 1 && numerator2 % denominator2 == 0 {
                            let total = numerator * per + numerator2 / denominator2;
                            let (whole, rest) = (total / per, total % per);
                            let rest = if rest == 0 {
                                String::new()
                            } else {
                                format!("{}{}", if und { " und " } else { " " }, noun(rest, unit2))
                            };
                            format!(
                                "the second amount makes a whole {}: write `{preposition} {}{rest}`",
                                unit_noun(unit, Form::Singular),
                                noun(whole, unit),
                            )
                        } else {
                            format!(
                                "the second amount must be less than one {}",
                                unit_noun(unit, Form::Singular)
                            )
                        };
                        fail(span2, &reason)
                    }
                    Some((_, ((numerator2, denominator2, unit2), span2))) => {
                        match (
                            exact_amount(numerator, denominator, unit),
                            exact_amount(numerator2, denominator2, unit2),
                        ) {
                            (Err(reason), _) => fail(span, reason),
                            (_, Err(reason)) => fail(span2, reason),
                            (Ok((first, rest)), Ok((second, rest2))) => {
                                let parts: Vec<Amount> =
                                    [Some(first), rest, Some(second), rest2].into_iter().flatten().collect();
                                sum_amounts(&parts).unwrap_or_else(|reason| fail(extra.span(), reason))
                            }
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

/// The month names, capitalised nouns (`Jänner` is the Austrian January),
/// and their abbreviations with the dot (`Jan.`, `Sept.`; `Mai` has none).
const MONTHS: [(&str, u8); 27] = [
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
    ("Jan.", 1),
    ("Feb.", 2),
    ("Mär.", 3),
    ("Apr.", 4),
    ("Jun.", 6),
    ("Jul.", 7),
    ("Aug.", 8),
    ("Sep.", 9),
    ("Sept.", 9),
    ("Okt.", 10),
    ("Nov.", 11),
    ("Dez.", 12),
];

/// The day an ordinal word after `am` names, in the dative: `ersten` …
/// `einunddreißigsten`. Lower-case, like the number words.
fn ordinal_value(word: &str) -> Option<u8> {
    let value = match word {
        "ersten" => 1,
        "dritten" => 3,
        "siebten" | "siebenten" => 7,
        "achten" => 8,
        _ => {
            if let Some(tens) = word.strip_suffix("sten") {
                number_word_value(tens).filter(|value| (20..=31).contains(value))
            } else {
                word.strip_suffix("ten")
                    .and_then(number_word_value)
                    .filter(|value| (2..=19).contains(value))
            }?
        }
    };
    u8::try_from(value).ok()
}

/// The weekday of a valid Gregorian date (Sakamoto's method).
fn weekday_of(year: u16, month: u8, day: u8) -> Weekday {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = i32::from(year) - i32::from(month < 3);
    let index = usize::from(month.clamp(1, 12) - 1);
    let sunday_based =
        (year + year / 4 - year / 100 + year / 400 + OFFSETS[index] + i32::from(day)).rem_euclid(7);
    match sunday_based {
        0 => Weekday::Sunday,
        1 => Weekday::Monday,
        2 => Weekday::Tuesday,
        3 => Weekday::Wednesday,
        4 => Weekday::Thursday,
        5 => Weekday::Friday,
        _ => Weekday::Saturday,
    }
}

/// A year after a numeric date: four digits, or two (`05.03.24`), where
/// 00-69 are 2000-2069 and 70-99 are 1970-1999.
fn date_year<'t, 's: 't, I>() -> impl Parser<'t, I, u16, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    select! { Token::Number(digits) if matches!(digits.len(), 2 | 4) => digits }
        .labelled("Jahr")
        .map(|digits: &str| {
            let year = digits.parse::<u16>().unwrap_or(0);
            match (digits.len(), year) {
                (2, 0..=69) => 2000 + year,
                (2, _) => 1900 + year,
                _ => year,
            }
        })
}

/// A date, optionally after `am` and optionally followed by a time: `15.03.2024`,
/// `am 15.03.2024`, `15.03.24`, `15. März 2024`, `1. Jan. 2025`, `am
/// 15.03.2024 um 14:30`, `15.03.2024 14:30`, `15.03.2024, 14:30`.
///
/// Without a year (`am 1. März`, `15.03.`, `am ersten März`) it is a
/// [`TimeExpression::YearlessDate`], the date's next occurrence. A weekday
/// with a comma may come first (`Montag, 15.03.2024`) and must be the date's
/// own; a date without a year cannot be checked, so it takes none.
///
/// With a time it is an [`AbsoluteTime`](crate::AbsoluteTime) without a zone,
/// so it resolves in the local zone like an ISO local datetime. The time is
/// read as after a day: a 12-hour form in the daytime (`um halb vier` is
/// 15:30), a part of the day by its adverb, and the date is the calendar day
/// the time falls on (`um 2 Uhr nachts` is 02:00 of that date). `um
/// Mitternacht` is rejected: write `um 0 Uhr`, or the next day's date. As
/// after a day, a time needs `um` unless it has `Uhr` or a colon.
///
/// Left-factored on the day and its dot: the numeric month (`.03.`) and the
/// month name (` März`) start on disjoint tokens, and each takes the year
/// and the time as optional tails. Neither form succeeds on a token-prefix of
/// a clock time: `14.30` has no second dot, and a clock needs `Uhr` or `:`.
fn date_expr<'t, 's: 't, I>() -> impl Parser<'t, I, TimeExpression, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let prefix = choice((
        // `am Freitag, 15.03.2024`, `am Freitag, dem 15.03.2024`, `am
        // Freitag, den 15.03.2024` (Duden allows both)
        word_ci("am")
            .ignore_then(space())
            .ignore_then(weekday())
            .then_ignore(punct(','))
            .then_ignore(space())
            .then(article(true))
            .map(|(day, article)| (Some(day), article)),
        // `Freitag, 15.03.2024`, `Freitag, den 15. März 2024`
        weekday()
            .then_ignore(punct(','))
            .then_ignore(space())
            .then(article(false))
            .map(|(day, article)| (Some(day), article)),
        word_ci("am").then(space()).to((None, true)),
    ))
    .or_not()
    .map(|prefix| prefix.unwrap_or((None, false)));
    prefix
        .then(date_body())
        .then(
            punct(',')
                .or_not()
                .ignore_then(space())
                .ignore_then(day_clock())
                .or_not(),
        )
        .validate(
            |(((weekday, article), (day, month, year, ordinal)), time), extra, emitter| {
                let mut fail = |reason: String| {
                    emitter.emit(Rich::custom(extra.span(), reason));
                };
                if ordinal && !article {
                    fail("an ordinal day takes `am`: `am ersten März`".to_owned());
                }
                match year {
                    Some(0) => fail("there is no year 0000".to_owned()),
                    Some(year) if !time_utils::is_valid_calendar_date(year, month, day) => {
                        fail("invalid calendar date".to_owned());
                    }
                    Some(year) => {
                        let real = weekday_of(year, month, day);
                        if weekday.is_some_and(|given| given != real) {
                            fail(format!(
                                "{day:02}.{month:02}.{year} is a {real}; write `{real}`",
                                real = weekday_noun(real)
                            ));
                        }
                    }
                    // Any year: 29 February recurs.
                    None if !time_utils::is_valid_calendar_date(2000, month, day) => {
                        fail("invalid calendar date".to_owned());
                    }
                    None if weekday.is_some() => fail(
                        "a weekday before a date needs the year, to check it: add the year"
                            .to_owned(),
                    ),
                    None => {}
                }
                let time = time.map(|(clock, written, adverb)| {
                    let time = match (clock, adverb) {
                        _ if !written => Err("write `um` before this time".to_owned()),
                        (Clock::Midnight, _) => Err(
                            "a date's midnight is ambiguous: write `um 0 Uhr`, or the next day's \
                             date"
                                .to_owned(),
                        ),
                        (Clock::Digits(time), None) => Ok(time),
                        (Clock::TwelveHour(time), None) => Ok(in_daytime(time)),
                        // The adverb only picks the reading and keeps the
                        // date (`um 2 Uhr nachts` is 02:00 of it), except
                        // for a 12 that could be either midnight.
                        (clock, Some(part)) => {
                            in_part(part, clock.time()).and_then(|(time, next_day)| {
                                twelve_at_night(clock, time, next_day, "the next day's date")
                                    .map_or(Ok(time), Err)
                            })
                        }
                    };
                    time.unwrap_or_else(|reason| {
                        fail(reason);
                        at_hour(0)
                    })
                });
                match (year, time) {
                    (None, time) => TimeExpression::YearlessDate { day, month, time },
                    (Some(year), None) => TimeExpression::Date(StandardDate { day, month, year }),
                    (Some(year), Some(time)) => TimeExpression::Absolute(crate::AbsoluteTime {
                        year,
                        month,
                        day,
                        hour: Some(time.hour),
                        minute: Some(time.minute),
                        second: Some(time.second),
                        nanosecond: None,
                        timezone: None,
                    }),
                }
            },
        )
}

/// The optional article between a weekday and its date: `den` (accusative)
/// after a bare weekday; after `am` (`dative`) also `dem`, which Duden
/// allows there besides `den`. `dem` after a bare weekday is recognised to
/// name `den`. Gives whether an article came.
fn article<'t, 's: 't, I>(after_am: bool) -> impl Parser<'t, I, bool, ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    phrases_ci([("den", "den"), ("dem", "dem")])
        .then_ignore(space())
        .validate(move |found, extra, emitter| {
            if found == "dem" && !after_am {
                emitter.emit(Rich::custom(
                    extra.span(),
                    "write `den` here: `Freitag, den 15.03.2024`, `am Freitag, dem 15.03.2024`",
                ));
            }
            true
        })
        .or_not()
        .map(|article| article.is_some())
}

/// A date's day, month and year (`15.03.2024`, `15.03.`, `15. März 2024`,
/// `ersten März`), and whether the day was an ordinal word.
fn date_body<'t, 's: 't, I>()
-> impl Parser<'t, I, (u8, u8, Option<u16>, bool), ParserError<'t, 's>> + Clone
where
    I: TokenInput<'t, 's>,
{
    let month = || choice((phrases_cs(MONTHS), miscased_noun(MONTHS))).labelled("Monat");
    // After a month name the year has four digits; two digits are recognised
    // (when no time follows) only to ask for four.
    let named_year = || {
        space()
            .ignore_then(
                choice((
                    four_digit_number(),
                    exactly_two_digit_number()
                        .then_ignore(
                            choice((end(), space().ignore_then(uhr_word().not()))).rewind(),
                        )
                        .validate(|year, extra, emitter| {
                            let year = if year < 70 {
                                2000 + u16::from(year)
                            } else {
                                1900 + u16::from(year)
                            };
                            emitter.emit(Rich::custom(
                                extra.span(),
                                format!("write the year with four digits: `{year}`"),
                            ));
                            year
                        }),
                ))
                .labelled("Jahr"),
            )
            .or_not()
    };
    // `15.März`, `15 März`: recognised only to ask for `15. März`.
    let spaced_wrong = |reason: &'static str| {
        month()
            .then(named_year())
            .validate(move |date, extra, emitter| {
                emitter.emit(Rich::custom(extra.span(), reason));
                date
            })
    };
    // `(day, month, year, ordinal)`
    let numbered = two_digit_number()
        .then(choice((
            punct('.').ignore_then(choice((
                two_digit_number()
                    .then_ignore(punct('.'))
                    .then(date_year().or_not()),
                space().ignore_then(month()).then(named_year()),
                spaced_wrong("put a space after the dot: `15. März`"),
            ))),
            space().ignore_then(spaced_wrong("the day takes a dot: `15. März`")),
        )))
        .map(|(day, (month, year))| (day, month, year, false));
    let ordinal = select! { Token::Word(word) if ordinal_value(word).is_some() => word }
        .labelled("Ordinalzahl")
        .map(|word| ordinal_value(word).unwrap_or(0))
        .then_ignore(space())
        .then(month())
        .then(named_year())
        .map(|((day, month), year)| (day, month, year, true));
    choice((numbered, ordinal))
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
        // `5 Minuten`, `Ein paar Minuten`: an amount with no `in`/`vor`, only
        // to say so. Before the clock, which would otherwise ask for `um 5`;
        // an amount needs a unit, which no clock time has.
        amount_and_unit().validate(|_, extra, emitter| {
            emitter.emit(Rich::custom(
                extra.span(),
                "an amount of time needs `in` or `vor` before it: `in 5 Minuten`, `vor ein \
                 paar Tagen`",
            ));
            TimeExpression::Now
        }),
        bare(timed_clock(false).map(|(clock, _, adverb)| (clock, adverb))).labelled("Uhrzeit"),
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
            if title && clock_word_value(&lower).is_some() {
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
        // `morgen` with a time at or after 04:00 is `AfterNight(1)`,
        // `übermorgen` `AfterNight(2)`.
        use DayReference::{AfterNight, DayAfterTomorrow, Tomorrow};
        use TimeExpression::{Day, DayTime as At};
        let with = |day, time| At(DayTime { day, time });
        let next_monday = DayReference::Weekday {
            day: Weekday::Monday,
            modifier: Some(WeekdayModifier::Next),
        };

        for (input, expected) in [
            ("morgen", Day(Tomorrow)),
            ("morgen um 15:30", with(AfterNight(1), at(15, 30))),
            ("morgen um 15:30 Uhr", with(AfterNight(1), at(15, 30))),
            ("nächsten Montag", Day(next_monday)),
            ("nächsten Montag um 9:45 Uhr", with(next_monday, at(9, 45))),
            ("übermorgen", Day(DayAfterTomorrow)),
            ("übermorgen um 08:00", with(AfterNight(2), at(8, 0))),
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
            ("morgen früh", with(AfterNight(1), at(8, 0))),
            ("morgen um halb vier", with(AfterNight(1), at(15, 30))),
            ("morgen um Mitternacht", with(AfterNight(2), at(0, 0))),
            // A time with `Uhr` or a colon needs no `um`.
            ("morgen 15 Uhr", with(AfterNight(1), at(15, 0))),
            ("morgen 15:30", with(AfterNight(1), at(15, 30))),
            ("morgen mittags", with(AfterNight(1), at(12, 0))),
            ("morgen mittags um 1 Uhr", with(AfterNight(1), at(13, 0))),
            // The part of the day takes `um` as its own tail.
            ("morgen früh", with(AfterNight(1), at(8, 0))),
            ("morgen früh um 7 Uhr", with(AfterNight(1), at(7, 0))),
            ("heute Abend um 8 Uhr", with(DayReference::Today, at(20, 0))),
            ("morgen um 8 Uhr", with(AfterNight(1), at(8, 0))),
            ("morgen um 8 Uhr abends", with(AfterNight(1), at(20, 0))),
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
                run!(input, clock(false).map(|(clock, _)| clock.time())),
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
