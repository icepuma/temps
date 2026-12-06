//! German day adverbs beyond heute/gestern/morgen.
//!
//! `DayReference::DayAfterTomorrow` and `DayReference::DayBeforeYesterday` were
//! reachable from English ("the day after tomorrow", "day before yesterday")
//! long before German had words for them. German says each in a single word,
//! `übermorgen` and `vorgestern`, and those two words sit uncomfortably close
//! to three keywords the grammar already uses: `morgen`, `gestern`, and the
//! `vor <n> <Einheit>` preposition. Matching is per whole token, so no
//! collision is possible — these tests exist to keep that true.

use temps_core::{
    DayReference, DayTime, Direction, Language, RelativeTime, TempsError, Time, TimeExpression,
    TimeUnit, parse,
};

fn parse_de(input: &str) -> TimeExpression {
    parse(input, Language::German).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"))
}

fn day(input: &str) -> DayReference {
    match parse_de(input) {
        TimeExpression::Day(day) => day,
        other => panic!("expected a bare day for {input:?}, got {other:?}"),
    }
}

// ===== The two new words =====

#[test]
fn uebermorgen_is_the_day_after_tomorrow() {
    assert_eq!(day("übermorgen"), DayReference::DayAfterTomorrow);
}

#[test]
fn vorgestern_is_the_day_before_yesterday() {
    assert_eq!(day("vorgestern"), DayReference::DayBeforeYesterday);
}

/// Both are adverbs rather than nouns: lower-case, or capitalised to start a
/// sentence, but never all-caps.
#[test]
fn the_new_adverbs_take_a_sentence_initial_capital() {
    for (input, expected) in [
        ("Übermorgen", DayReference::DayAfterTomorrow),
        ("Vorgestern", DayReference::DayBeforeYesterday),
    ] {
        assert_eq!(day(input), expected, "mismatch for {input:?}");
    }
    for input in ["ÜBERMORGEN", "VORGESTERN"] {
        assert!(parse(input, Language::German).is_err(), "{input:?}");
    }
}

// ===== No shadowing in either direction =====

/// `morgen` is a suffix of `übermorgen` and `gestern` a suffix of `vorgestern`.
/// Were keywords matched against character prefixes rather than whole tokens,
/// one of each pair would eat the other; whichever way the alternation happened
/// to be ordered, one of these four assertions would fail.
#[test]
fn the_new_words_neither_shadow_nor_are_shadowed_by_the_old_ones() {
    assert_eq!(day("morgen"), DayReference::Tomorrow);
    assert_eq!(day("übermorgen"), DayReference::DayAfterTomorrow);
    assert_eq!(day("gestern"), DayReference::Yesterday);
    assert_eq!(day("vorgestern"), DayReference::DayBeforeYesterday);
}

/// The nearest miss: `vorgestern` starts with the letters of `vor`, the
/// preposition that introduces a past relative time. The lexer hands the
/// grammar one word, not two, so `vor` cannot be peeled off the front.
#[test]
fn vor_the_preposition_still_introduces_a_past_relative_time() {
    assert_eq!(
        parse_de("vor zwei Tagen"),
        TimeExpression::Relative(RelativeTime {
            amount: 2,
            unit: TimeUnit::Day,
            direction: Direction::Past,
        })
    );
}

/// The converse of the above: `vorgestern` is not `vor` with a stray tail, so
/// it must not be readable as a relative time missing its unit.
#[test]
fn vorgestern_is_not_a_truncated_relative_time() {
    assert!(
        parse("vorgestern zwei Tagen", Language::German).is_err(),
        "`vorgestern` must not act as the `vor` preposition"
    );
    assert!(
        parse("vor gestern", Language::German).is_err(),
        "split across two tokens, neither reading applies"
    );
}

// ===== Composition with a time =====

/// `day_expr` left-factors the bare day and the `um <Uhrzeit>` form, so the new
/// words get the qualified form for free — provided they really are day
/// references and not a separate top-level alternative.
#[test]
fn the_new_words_take_a_time_like_any_other_day() {
    let at = |hour, minute| Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    };

    for (input, expected) in [
        (
            "übermorgen um 15:30",
            DayTime {
                day: DayReference::AfterNight(2),
                time: at(15, 30),
            },
        ),
        (
            "Übermorgen um 08:00 Uhr",
            DayTime {
                day: DayReference::AfterNight(2),
                time: at(8, 0),
            },
        ),
        (
            "vorgestern um 23:59",
            DayTime {
                day: DayReference::DayBeforeYesterday,
                time: at(23, 59),
            },
        ),
    ] {
        assert_eq!(
            parse_de(input),
            TimeExpression::DayTime(expected),
            "mismatch for {input:?}"
        );
    }
}

/// Time validation is shared, and stays shared: an out-of-range hour is
/// rejected after `übermorgen` exactly as it is after `morgen`.
#[test]
fn an_invalid_clock_time_is_still_rejected_after_the_new_words() {
    assert!(parse("übermorgen um 24:00", Language::German).is_err());
}

// ===== These words stay German =====

#[test]
fn the_english_parser_does_not_learn_them() {
    assert!(parse("übermorgen", Language::English).is_err());
    assert!(parse("vorgestern", Language::English).is_err());
}

// ===== Decomposed (NFD) spellings =====

/// An umlaut can reach the parser precomposed (`ü`, U+00FC — NFC) or as its
/// base vowel followed by U+0308 COMBINING DIAERESIS (NFD), which is what
/// macOS file names, `normalize('NFD')` and some PDF copy-paste produce. The
/// two render identically, so they must parse identically. The lexer used to
/// end the word at the combining mark, so every NFD keyword was rejected.
#[test]
fn decomposed_umlauts_parse_like_precomposed_ones() {
    for (nfd, nfc) in [
        ("u\u{308}bermorgen", "übermorgen"),
        ("U\u{308}bermorgen", "Übermorgen"),
        ("u\u{308}bermorgen um 15:30", "übermorgen um 15:30"),
        ("na\u{308}chsten Montag", "nächsten Montag"),
        ("Na\u{308}chsten Mo", "Nächsten Mo"),
        ("in fu\u{308}nf Tagen", "in fünf Tagen"),
        ("vor fu\u{308}nf Tagen", "vor fünf Tagen"),
    ] {
        assert_ne!(nfd, nfc, "the NFD spelling must really be decomposed");
        assert_eq!(parse_de(nfd), parse_de(nfc), "mismatch for {nfd:?}");
    }
}

/// Composing the diaeresis does not loosen case sensitivity: `fünf` is
/// matched case-sensitively, decomposed or not.
#[test]
fn decomposed_umlauts_keep_the_keywords_case_rules() {
    assert!(parse("in Fu\u{308}nf Tagen", Language::German).is_err());
    assert!(parse("U\u{308}BERMORGEN", Language::German).is_err());
    assert!(parse("in Fünf Tagen", Language::German).is_err());
}

/// Only a combining mark that composes into a keyword's letter is folded. Any
/// other accent makes a different word, which is rejected — and, because the
/// mark no longer splits the word, the diagnostic names the whole word rather
/// than the fragment before the mark.
#[test]
fn another_combining_mark_is_a_different_word() {
    let input = "mo\u{301}rgen";
    match parse(input, Language::German) {
        Err(temps_core::TempsError::ParseError { message, .. }) => {
            assert!(message.contains(&format!("`{input}`")), "{message}");
        }
        other => panic!("{input:?} must not parse, got {other:?}"),
    }
}

#[test]
fn weekday_modifiers_accept_every_inflection_and_an_optional_am() {
    use temps_core::{Weekday, WeekdayModifier};
    let monday = |modifier| DayReference::Weekday {
        day: Weekday::Monday,
        modifier,
    };
    for (input, modifier) in [
        ("nächster Montag", Some(WeekdayModifier::Next)),
        ("naechsten Montag", Some(WeekdayModifier::Next)),
        ("kommenden Montag", Some(WeekdayModifier::Next)),
        ("letzter Montag", Some(WeekdayModifier::Last)),
        ("vergangenen Montag", Some(WeekdayModifier::Last)),
        ("diesen Montag", None),
        ("am Montag", None),
        ("am nächsten Montag", Some(WeekdayModifier::Next)),
    ] {
        assert_eq!(day(input), monday(modifier), "{input:?}");
    }
    assert!(temps_core::parse("am morgen", temps_core::Language::German).is_err());
    assert!(temps_core::parse("dieses Montag", temps_core::Language::German).is_err());
}

#[test]
fn weekday_modifiers_take_only_grammatical_inflections() {
    use temps_core::{Weekday, WeekdayModifier};
    let monday = |modifier| DayReference::Weekday {
        day: Weekday::Monday,
        modifier,
    };
    let (next, last) = (Some(WeekdayModifier::Next), Some(WeekdayModifier::Last));
    for (input, modifier) in [
        // Without an article: accusative, or nominative.
        ("nächsten Montag", next),
        ("nächster Montag", next),
        ("naechsten Montag", next),
        ("naechster Montag", next),
        ("kommenden Montag", next),
        ("kommender Montag", next),
        ("letzten Montag", last),
        ("letzter Montag", last),
        ("vergangenen Montag", last),
        ("vergangener Montag", last),
        ("diesen Montag", None),
        ("dieser Montag", None),
        // After `am`: the dative.
        ("am Montag", None),
        ("am nächsten Montag", next),
        ("am naechsten Montag", next),
        ("am kommenden Montag", next),
        ("am letzten Montag", last),
        ("am vergangenen Montag", last),
    ] {
        assert_eq!(day(input), monday(modifier), "{input:?}");
    }
    for input in [
        // A bare `-e` or `-em` form needs an article German has not got here.
        "nächste Montag",
        "naechste Montag",
        "letzte Montag",
        "diese Montag",
        "kommende Montag",
        "vergangene Montag",
        "nächstem Montag",
        "letztem Montag",
        "diesem Montag",
        "kommendem Montag",
        "vergangenem Montag",
        // `am` takes the dative, and not `diesen` (that is `an diesem`).
        "am nächster Montag",
        "am letzter Montag",
        "am diesen Montag",
        "am diese Montag",
        "am dieser Montag",
        "am nächste Montag",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

// ===== Clock times, parts of the day and `später` =====
//
// Each German form must produce exactly the `TimeExpression` its English
// counterpart does, so the expectations below are written as the English
// phrase rather than as a hand-built value.

fn en(input: &str) -> TimeExpression {
    parse(input, Language::English).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"))
}

fn at(hour: u8, minute: u8) -> Time {
    Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    }
}

#[test]
fn german_forms_mean_what_their_english_counterparts_mean() {
    for (german, english) in [
        // Named times, standalone and after `um`. Noon on its own is
        // `mittags` / `zu Mittag`; after a day it is a part of the day.
        ("mittags", "noon"),
        ("Mittags", "noon"),
        ("zu Mittag", "noon"),
        ("Mitternacht", "midnight"),
        ("um Mitternacht", "midnight"),
        // Parts of the day are tails of the day rule, for any day.
        ("heute Morgen", "this morning"),
        ("heute früh", "this morning"),
        ("heute Mittag", "today at noon"),
        ("heute Nachmittag", "this afternoon"),
        ("heute Abend", "this evening"),
        ("Freitag Abend", "friday evening"),
        // Written as one word, the standard spelling.
        ("Freitagabend", "friday evening"),
        ("am Freitagabend", "friday evening"),
        ("Montagmorgen", "monday morning"),
        ("Sonntagnachmittag", "sunday afternoon"),
        ("Montagabend um 20 Uhr", "monday at 20:00"),
        // A 12-hour time after a day, read in the daytime: 9:15 is a.m.
        ("Montag um Viertel nach 9", "Monday at quarter past 9"),
        ("Montag um Viertel nach 4", "Monday at 16:15"),
        // `später`.
        ("später", "later"),
        ("spaeter", "later"),
        ("später am Tag", "later today"),
        // Alternate spellings.
        ("uebermorgen", "the day after tomorrow"),
        ("Sonnabend", "Saturday"),
        ("nächsten Sonnabend", "next Saturday"),
        ("in fuenf Tagen", "in 5 days"),
    ] {
        assert_eq!(parse_de(german), en(english), "{german:?} vs {english:?}");
    }
    // `morgen` with a time from 04:00 is the morning after the coming night,
    // which said before 04:00 is today: `AfterNight(1)`.
    for (german, english) in [
        ("morgen Mittag", "tomorrow at noon"),
        ("morgen früh", "tomorrow morning"),
        ("morgen frueh", "tomorrow morning"),
        ("morgen Abend", "tomorrow evening"),
    ] {
        let TimeExpression::DayTime(DayTime {
            day: DayReference::Tomorrow,
            time,
        }) = en(english)
        else {
            panic!("{english:?} is tomorrow at a time");
        };
        let expected = TimeExpression::DayTime(DayTime {
            day: DayReference::AfterNight(1),
            time,
        });
        assert_eq!(parse_de(german), expected, "{german:?} vs {english:?}");
    }
    // `übermorgen` counts from the same night: `AfterNight(2)`.
    assert_eq!(
        parse_de("Uebermorgen um 08:00"),
        TimeExpression::DayTime(DayTime {
            day: DayReference::AfterNight(2),
            time: at(8, 0),
        })
    );
}

/// English has no 24-hour whole-hour form; `15 Uhr` is the German way of
/// writing what English writes `3 pm`, so it gets the plain 24-hour value.
#[test]
fn a_whole_hour_takes_uhr() {
    for (input, expected) in [
        ("15 Uhr", TimeExpression::Time(at(15, 0))),
        ("0 Uhr", TimeExpression::Time(at(0, 0))),
        ("um 15 Uhr", TimeExpression::Time(at(15, 0))),
        ("um 3 Uhr", TimeExpression::Time(at(3, 0))),
        ("um 0 Uhr", TimeExpression::Time(at(0, 0))),
        ("um 14:30", TimeExpression::Time(at(14, 30))),
        (
            "morgen um 15 Uhr",
            TimeExpression::DayTime(DayTime {
                day: DayReference::AfterNight(1),
                time: at(15, 0),
            }),
        ),
        (
            "heute um 9 Uhr",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: at(9, 0),
            }),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

#[test]
fn malformed_clock_and_day_part_forms_are_rejected() {
    for input in [
        // The hour is 0-23, with or without minutes.
        "24 Uhr",
        "morgen um 24 Uhr",
        "halb 24",
        "Viertel nach 24",
        // `halb`, `Viertel` and `dreiviertel` count on the 12-hour clock.
        "halb 0",
        "halb 13",
        "halb 23",
        "Viertel nach 0",
        "Viertel nach 15",
        "Viertel vor 0",
        "Viertel vor 13",
        "um halb 0",
        "morgen um Viertel nach 15",
        // A bare number is not a time without `um`, and an hour is 0-23.
        "15",
        "morgen 15",
        "um 24",
        "um 25",
        // Fractions take no `Uhr`, and the clock word is `eins`, not `ein`.
        "halb ein",
        // `Viertel` is a noun and number words are lower-case.
        "viertel nach drei",
        "halb Vier",
        // Neither `halb` nor `Viertel` counts towards a named time.
        "halb Mittag",
        // A part of the day needs a day; `Mitternacht` is not one.
        "Abend",
        "heute Mitternacht",
        "später morgen",
        // Noon on its own is `mittags` / `zu Mittag`, not `Mittag`.
        "Mittag",
        "um Mittag",
        "morgen um Mittag",
        "zu Mittags",
        // Tomorrow morning is `morgen früh`.
        "morgen Morgen",
        // `später heute` and `heute später` are calques; `später` takes no
        // day.
        "später heute",
        "heute später",
        "Heute später",
        "morgen später",
        "Montag später",
        "später am tag",
        // A compound already names the part of the day, and is one
        // correctly cased word.
        "Montagabend Abend",
        "Montagabend früh",
        "montagabend",
        "MontagAbend",
        "Montagmitternacht",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

/// `heute morgen` (old spelling) is ambiguous between "this morning" and
/// nonsense "today tomorrow"; like any miscased noun it is rejected with the
/// spelling that parses.
#[test]
fn a_miscased_part_of_day_names_the_capitalised_noun() {
    for (input, noun) in [
        ("heute morgen", "Morgen"),
        ("heute abend", "Abend"),
        ("mitternacht", "Mitternacht"),
        ("sonnabend", "Sonnabend"),
        // `Uhr` is a noun too.
        ("9 uhr", "Uhr"),
        ("09.45 uhr", "Uhr"),
        ("um 15 UHR", "Uhr"),
        // Lower-case `viertel` is the regional `viertel acht`; before
        // `nach`/`vor` it is the noun.
        ("viertel nach drei", "Viertel"),
        ("morgen um viertel vor vier", "Viertel"),
    ] {
        match parse(input, Language::German) {
            Err(temps_core::TempsError::ParseError { message, .. }) => assert!(
                message.contains(&format!("write `{noun}`")),
                "{input:?}: {message}"
            ),
            other => panic!("{input:?} must not parse, got {other:?}"),
        }
    }
}

#[test]
fn the_english_parser_does_not_learn_the_clock_words() {
    for input in ["15 Uhr", "halb vier", "später", "mittags", "Sonnabend"] {
        assert!(parse(input, Language::English).is_err(), "{input:?}");
    }
}

// ===== Regional clock times: `viertel acht`, `dreiviertel vier` =====

#[test]
fn regional_quarter_times_count_towards_the_coming_hour() {
    for (input, expected) in [
        ("viertel acht", at(7, 15)),
        ("Viertel acht", at(7, 15)),
        ("VIERTEL 8", at(7, 15)),
        ("dreiviertel vier", at(3, 45)),
        ("Dreiviertel 4", at(3, 45)),
        ("drei viertel vier", at(3, 45)),
        // Hour 1 counts back to 12, like `halb eins` (12:30).
        ("viertel 1", at(12, 15)),
        ("viertel eins", at(12, 15)),
        ("dreiviertel 1", at(12, 45)),
        ("viertel zwölf", at(11, 15)),
        ("dreiviertel 12", at(11, 45)),
        // The noun forms keep working beside them.
        ("Viertel nach drei", at(3, 15)),
        ("Viertel vor vier", at(3, 45)),
    ] {
        assert_eq!(
            parse_de(input),
            TimeExpression::TwelveHourTime(expected),
            "{input:?}"
        );
    }
    for (input, expected) in [
        ("morgen um viertel acht", at(7, 15)),
        ("Montag um drei viertel zwölf", at(11, 45)),
    ] {
        let TimeExpression::DayTime(DayTime { time, .. }) = parse_de(input) else {
            panic!("{input:?} must be a day with a time");
        };
        assert_eq!(time, expected, "{input:?}");
    }
}

#[test]
fn malformed_regional_quarter_times_are_rejected() {
    for input in [
        "viertel 24",
        // The 12-hour clock only.
        "viertel 0",
        "viertel 13",
        "viertel 20",
        "dreiviertel 0",
        "dreiviertel 13",
        "drei viertel 20",
        "dreiviertel",
        "viertel",
        "dreiviertel nach drei",
        "dreiviertel ein",
        "drei Viertel",
        "viertel Mittag",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
    assert!(parse("viertel acht", Language::English).is_err());
}

// ===== Fractional relative amounts =====
//
// `RelativeTime` carries a whole amount, so a fraction is re-expressed
// exactly in the next smaller unit.

fn relative(amount: i64, unit: TimeUnit, direction: Direction) -> TimeExpression {
    TimeExpression::Relative(RelativeTime {
        amount,
        unit,
        direction,
    })
}

/// Two amounts applied in turn: a fraction of a day or week keeps its whole
/// days on the calendar, and only the rest becomes elapsed time.
fn sum(
    (amount, unit): (i64, TimeUnit),
    (amount2, unit2): (i64, TimeUnit),
    direction: Direction,
) -> TimeExpression {
    let part = |amount, unit| RelativeTime {
        amount,
        unit,
        direction,
    };
    TimeExpression::RelativeSum([part(amount, unit), part(amount2, unit2)])
}

#[test]
fn fractional_amounts_become_whole_amounts_of_a_smaller_unit() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute, Month, Second};
    for (input, expected) in [
        ("in einer halben Stunde", relative(30, Minute, Future)),
        ("vor einer halben Stunde", relative(30, Minute, Past)),
        ("in einer halben Minute", relative(30, Second, Future)),
        ("in einem halben Tag", relative(12, Hour, Future)),
        ("vor einem halben Tag", relative(12, Hour, Past)),
        ("in einer halben Woche", sum((3, Day), (12, Hour), Future)),
        ("in einem halben Jahr", relative(6, Month, Future)),
        ("vor einem halben Jahr", relative(6, Month, Past)),
        ("in einer Viertelstunde", relative(15, Minute, Future)),
        ("vor einer Viertelstunde", relative(15, Minute, Past)),
        ("in einer Dreiviertelstunde", relative(45, Minute, Future)),
        ("vor einer Dreiviertelstunde", relative(45, Minute, Past)),
        ("in anderthalb Stunden", relative(90, Minute, Future)),
        ("in eineinhalb Stunden", relative(90, Minute, Future)),
        ("vor eineinhalb Tagen", sum((1, Day), (12, Hour), Past)),
        ("in anderthalb Minuten", relative(90, Second, Future)),
        ("in anderthalb Wochen", sum((10, Day), (12, Hour), Future)),
        ("in anderthalb Jahren", relative(18, Month, Future)),
        ("in zweieinhalb Stunden", relative(150, Minute, Future)),
        ("vor dreieinhalb Wochen", sum((24, Day), (12, Hour), Past)),
        ("in fünfeinhalb Tagen", sum((5, Day), (12, Hour), Future)),
        ("in fuenfeinhalb Tagen", sum((5, Day), (12, Hour), Future)),
        ("in zwölfeinhalb Jahren", relative(150, Month, Future)),
        // Whole amounts sharing the leading `einer`/`einem` still parse.
        ("in einer Stunde", relative(1, Hour, Future)),
        ("vor einem Jahr", relative(1, TimeUnit::Year, Past)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

#[test]
fn inexact_or_ungrammatical_fractions_are_rejected() {
    for input in [
        // No smaller unit holds half a month or half a second exactly.
        "in einem halben Monat",
        "in anderthalb Monaten",
        "in einer halben Sekunde",
        "vor anderthalb Sekunden",
        // `in`/`vor` take the dative, with the article agreeing in gender.
        "in eine halbe Stunde",
        "in einem halben Stunde",
        "in einer halben Tag",
        "in ein halbes Jahr",
        "in anderthalb Stunde",
        "in anderthalb Tage",
        // Nouns are capitalised, number words are not.
        "in einer halben stunde",
        "in einer viertelstunde",
        "in Anderthalb Stunden",
        // A fraction needs `in` or `vor`.
        "einer halben Stunde",
        "anderthalb Stunden",
        "in einer halben",
        "in einer Viertelstunden",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

// ===== Decimal relative amounts =====

#[test]
fn decimal_amounts_become_whole_amounts_of_the_largest_exact_unit() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute, Month, Second, Week, Year};
    for (input, expected) in [
        ("in 1,5 Stunden", relative(90, Minute, Future)),
        ("vor 2,5 Tagen", sum((2, Day), (12, Hour), Past)),
        ("in 0,5 Minuten", relative(30, Second, Future)),
        ("in 0,5 Stunden", relative(30, Minute, Future)),
        ("in 1,25 Stunden", relative(75, Minute, Future)),
        ("in 1,33 Stunden", relative(4788, Second, Future)),
        ("in 2,75 Wochen", sum((19, Day), (6, Hour), Future)),
        ("in 1,5 Wochen", sum((10, Day), (12, Hour), Future)),
        ("in 0,5 Wochen", sum((3, Day), (12, Hour), Future)),
        ("in 0,1 Wochen", relative(1008, Minute, Future)),
        ("in 0,5 Tagen", relative(12, Hour, Future)),
        ("in 1,25 Tagen", sum((1, Day), (6, Hour), Future)),
        ("vor 1,5 Jahren", relative(18, Month, Past)),
        ("in 1,25 Jahren", relative(15, Month, Future)),
        // A whole amount keeps its unit, however many zeros follow the comma.
        ("in 1,0 Stunden", relative(1, Hour, Future)),
        ("in 3,000 Tagen", relative(3, Day, Future)),
        ("in 2,0 Wochen", relative(2, Week, Future)),
        ("in 2,0 Jahren", relative(2, Year, Future)),
        ("in 1,05 Stunden", relative(63, Minute, Future)),
        ("in 1,5 std", relative(90, Minute, Future)),
        ("in 1,5 min", relative(90, Second, Future)),
        // Nine decimal places are allowed.
        ("in 1,000000000 Stunden", relative(1, Hour, Future)),
        // Trailing zeros are dropped before anything is scaled, so an
        // amount that fits stays in range however it is written.
        (
            "in 10000000000,000000000 Sekunden",
            relative(10_000_000_000, Second, Future),
        ),
        ("in 1,50 Stunden", relative(90, Minute, Future)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

#[test]
fn inexact_or_malformed_decimals_are_rejected() {
    for input in [
        // No whole number of seconds, or of months.
        "in 0,1 Sekunden",
        "in 2,5 Sekunden",
        "in 1,1 Jahren",
        "in 1,5 Monaten",
        "in 0,001 Minuten",
        // A decimal takes the dative plural.
        "in 2,5 Tage",
        "in 1,25 Jahre",
        "in 1,0 Stunde",
        "in 1,5 Stunde",
        "in 0,5 Stunde",
        "vor 2,5 Tag",
        "in 1,5 stunden",
        // The comma is not spaced, and it needs digits on both sides.
        "in 1 ,5 Stunden",
        "in 1, 5 Stunden",
        "in 1,Stunden",
        "in ,5 Stunden",
        "in 1,5,5 Stunden",
        "in 1,5Stunden",
        // Number words take no decimal places.
        "in zwei,5 Stunden",
        // Too many decimal places, or too large.
        "in 1,0000000000 Stunden",
        "in 9223372036854775807,5 Stunden",
        "in 9223372036854775807,5 Wochen",
        // A decimal still needs `in` or `vor`.
        "1,5 Stunden",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
    // English writes a decimal amount with a point, never a comma.
    for input in ["in 1,5 hours", "1,5 hours ago"] {
        assert!(
            parse(input, Language::English).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn inexact_decimal_errors_point_at_the_amount() {
    for (input, amount, reason) in [
        ("in 0,1 Sekunden", "0,1", "seconds"),
        ("vor 1,1 Jahren", "1,1", "months"),
        ("in 1,0000000000 Stunden", "0000000000", "decimal places"),
        (
            "in 9223372036854775807,5 Stunden",
            "9223372036854775807,5",
            "too large",
        ),
    ] {
        let Err(TempsError::ParseError {
            message, position, ..
        }) = parse(input, Language::German)
        else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains(reason), "{input:?}: {message}");
        assert_eq!(position, input.find(amount), "{input:?}: {message}");
    }
}

// ===== Agreement between the amount and the unit =====

#[test]
fn the_unit_agrees_with_the_amount() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute, Month, Second, Week, Year};
    for (input, expected) in [
        ("in 1 Stunde", relative(1, Hour, Future)),
        ("vor 1 Tag", relative(1, Day, Past)),
        ("in 1 Jahr", relative(1, Year, Future)),
        ("in 0 Minuten", relative(0, Minute, Future)),
        ("in 2 Wochen", relative(2, Week, Future)),
        ("vor 3 Monaten", relative(3, Month, Past)),
        ("in einer Sekunde", relative(1, Second, Future)),
        ("in einer Woche", relative(1, Week, Future)),
        ("in einem Monat", relative(1, Month, Future)),
        ("in zwei Tagen", relative(2, Day, Future)),
        ("vor elf Jahren", relative(11, Year, Past)),
        ("in zwölf Stunden", relative(12, Hour, Future)),
        // Abbreviations fit any amount.
        ("in 1 min", relative(1, Minute, Future)),
        ("in 5 min", relative(5, Minute, Future)),
        ("in einer std", relative(1, Hour, Future)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("in 1 Stunden", "write `Stunde`"),
        ("in 5 Minute", "write `Minuten`"),
        ("vor 2 Tage", "write `Tagen`"),
        ("vor 3 Jahre", "write `Jahren`"),
        ("in 2 Monate", "write `Monaten`"),
        ("in 1 Tage", "write `Tag`"),
        ("in zwei Tage", "write `Tagen`"),
        ("in zwei Stunde", "write `Stunden`"),
        ("in einem Stunde", "write `einer Stunde`"),
        ("in einer Tag", "write `einem Tag`"),
        ("in einer Stunden", "write `einer Stunde`"),
        ("in einem min", "write `einer Minute`"),
        ("in 2,5 Tage", "write `Tagen`"),
        ("in 1,0 Stunde", "write `Stunden`"),
        ("morgen Morgen", "morgen früh"),
    ] {
        let Err(TempsError::ParseError { message, .. }) = parse(input, Language::German) else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains(reason), "{input:?}: {message}");
    }
    // `ein`, `eine` and `einen` are not dative.
    for input in [
        "in ein Jahr",
        "in eine Woche",
        "in einen Tag",
        "vor eine Stunde",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

// ===== Dotted clock times: `14.30 Uhr` =====

#[test]
fn a_dotted_clock_time_takes_uhr() {
    let on = |day, time| TimeExpression::DayTime(DayTime { day, time });
    for (input, expected) in [
        ("14.30 Uhr", TimeExpression::Time(at(14, 30))),
        ("9.45 Uhr", TimeExpression::Time(at(9, 45))),
        ("0.00 Uhr", TimeExpression::Time(at(0, 0))),
        ("23.59 Uhr", TimeExpression::Time(at(23, 59))),
        ("um 14.30 Uhr", TimeExpression::Time(at(14, 30))),
        (
            "morgen um 8.15 Uhr",
            on(DayReference::AfterNight(1), at(8, 15)),
        ),
        ("heute um 18.00 Uhr", on(DayReference::Today, at(18, 0))),
        // Dates share the leading `<digits>.<digits>` and still parse.
        (
            "15.03.2024",
            TimeExpression::Date(temps_core::StandardDate {
                day: 15,
                month: 3,
                year: 2024,
            }),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for input in [
        // Without `Uhr` it could be a date.
        "14.30",
        "um 14.30",
        "morgen um 8.15",
        // Two-digit minutes, no space around the dot, no seconds.
        "14.5 Uhr",
        "14.300 Uhr",
        "14 .30 Uhr",
        "14. 30 Uhr",
        "14.30Uhr",
        "14.30.15 Uhr",
        "15.03.2024 Uhr",
        "14.30 Uhr Uhr",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
    for input in ["25.00 Uhr", "24.00 Uhr", "14.60 Uhr", "morgen um 14.60 Uhr"] {
        let Err(TempsError::ParseError {
            message, position, ..
        }) = parse(input, Language::German)
        else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains("invalid time"), "{input:?}: {message}");
        assert_eq!(
            position,
            input.find(|c: char| c.is_ascii_digit()),
            "{input:?}: {message}"
        );
    }
    assert!(parse("14.30 Uhr", Language::English).is_err());
}

// ===== The 12-hour clock: `halb acht` has no a.m. or p.m. =====

fn on(day: DayReference, time: Time) -> TimeExpression {
    TimeExpression::DayTime(DayTime { day, time })
}

/// On its own, a 12-hour form is left to the backend, which takes whichever
/// reading comes next; after a day it is read in the daytime (7-11 a.m., 12
/// noon, 1-6 p.m.).
#[test]
fn a_twelve_hour_time_is_read_by_what_surrounds_it() {
    use DayReference::{AfterNight, Tomorrow};
    let monday = DayReference::Weekday {
        day: temps_core::Weekday::Monday,
        modifier: None,
    };
    for (input, expected) in [
        ("halb acht", TimeExpression::TwelveHourTime(at(7, 30))),
        ("um halb acht", TimeExpression::TwelveHourTime(at(7, 30))),
        ("halb eins", TimeExpression::TwelveHourTime(at(12, 30))),
        ("halb 12", TimeExpression::TwelveHourTime(at(11, 30))),
        (
            "Viertel nach zwölf",
            TimeExpression::TwelveHourTime(at(12, 15)),
        ),
        (
            "Viertel vor eins",
            TimeExpression::TwelveHourTime(at(12, 45)),
        ),
        (
            "Viertel nach drei",
            TimeExpression::TwelveHourTime(at(3, 15)),
        ),
        // After a day: the daytime reading.
        ("morgen um halb vier", on(AfterNight(1), at(15, 30))),
        ("morgen um halb acht", on(AfterNight(1), at(7, 30))),
        ("morgen um halb eins", on(AfterNight(1), at(12, 30))),
        ("morgen um halb sieben", on(AfterNight(1), at(18, 30))),
        ("morgen um halb zwölf", on(AfterNight(1), at(11, 30))),
        ("Montag um Viertel nach acht", on(monday, at(8, 15))),
        // After `heute`, the reading still ahead today, else the evening one.
        (
            "heute um Viertel vor sieben",
            TimeExpression::TwelveHourToday(at(6, 45)),
        ),
        // Digits after a day stay on the 24-hour clock.
        ("morgen um 3 Uhr", on(Tomorrow, at(3, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

// ===== Parts of the day with a clock time =====

#[test]
fn a_part_of_the_day_takes_a_clock_time_and_reads_it() {
    use DayReference::{AfterNight, Today, Yesterday};
    let weekday = |day, modifier| DayReference::Weekday { day, modifier };
    use temps_core::Weekday::{Friday, Monday, Saturday};
    for (input, expected) in [
        // The part of the day takes `um` as its own tail.
        ("heute Abend um 20 Uhr", on(Today, at(20, 0))),
        ("morgen früh um 7 Uhr", on(AfterNight(1), at(7, 0))),
        ("morgen früh um halb acht", on(AfterNight(1), at(7, 30))),
        (
            "Freitag Abend um 20 Uhr",
            on(weekday(Friday, None), at(20, 0)),
        ),
        (
            "am Montag Abend um 20 Uhr",
            on(weekday(Monday, None), at(20, 0)),
        ),
        ("heute Nachmittag um 15 Uhr", on(Today, at(15, 0))),
        ("heute Nacht um 23 Uhr", on(Today, at(23, 0))),
        // An hour of 1-12 is read in the part, digits included.
        (
            "Freitagabend um 8 Uhr",
            on(weekday(Friday, None), at(20, 0)),
        ),
        ("heute Abend um 9:00", on(Today, at(21, 0))),
        ("heute Abend um halb acht", on(Today, at(19, 30))),
        (
            "Montagabend um halb neun",
            on(weekday(Monday, None), at(20, 30)),
        ),
        ("heute Nachmittag um 3 Uhr", on(Today, at(15, 0))),
        ("heute Nachmittag um 12 Uhr", on(Today, at(12, 0))),
        ("heute Mittag um 1 Uhr", on(Today, at(13, 0))),
        ("heute Mittag um 11 Uhr", on(Today, at(11, 0))),
        ("heute Morgen um 9 Uhr", on(Today, at(9, 0))),
        ("heute Vormittag um 12 Uhr", on(Today, at(12, 0))),
        ("heute Nacht um 11 Uhr", on(Today, at(23, 0))),
        // After midnight, the night has moved on to the next day.
        ("heute Nacht um 1 Uhr", TimeExpression::Time(at(1, 0))),
        ("heute Nacht um 12 Uhr", TimeExpression::Time(at(0, 0))),
        ("heute Nacht um 0 Uhr", TimeExpression::Time(at(0, 0))),
        ("heute Nacht um Mitternacht", TimeExpression::Time(at(0, 0))),
        ("morgen Nacht um 2 Uhr", on(AfterNight(2), at(2, 0))),
        ("gestern Nacht um 3 Uhr", on(Today, at(3, 0))),
        ("vorgestern Nacht um 3 Uhr", on(Yesterday, at(3, 0))),
        (
            "Freitagnacht um 2 Uhr",
            on(
                weekday(Saturday, Some(temps_core::WeekdayModifier::AfterNight)),
                at(2, 0),
            ),
        ),
        // `Vormittag`, standalone and as a compound.
        ("heute Vormittag", on(Today, at(10, 0))),
        ("morgen Vormittag", on(AfterNight(1), at(10, 0))),
        ("Montagvormittag", on(weekday(Monday, None), at(10, 0))),
        // `Nacht` alone is 22:00 of the day named.
        ("heute Nacht", on(Today, at(22, 0))),
        ("gestern Nacht", on(Yesterday, at(22, 0))),
        ("Samstagnacht", on(weekday(Saturday, None), at(22, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

#[test]
fn an_adverb_after_the_clock_time_reads_it() {
    use DayReference::{AfterNight, Tomorrow};
    for (input, expected) in [
        ("um 8 Uhr abends", TimeExpression::Time(at(20, 0))),
        ("8 Uhr abends", TimeExpression::Time(at(20, 0))),
        ("15 Uhr nachmittags", TimeExpression::Time(at(15, 0))),
        ("halb acht abends", TimeExpression::Time(at(19, 30))),
        ("um 7 Uhr morgens", TimeExpression::Time(at(7, 0))),
        ("um 2 Uhr nachts", TimeExpression::Time(at(2, 0))),
        ("um 10 Uhr vormittags", TimeExpression::Time(at(10, 0))),
        ("um 12 Uhr mittags", TimeExpression::Time(at(12, 0))),
        ("morgen um 8 Uhr abends", on(AfterNight(1), at(20, 0))),
        // The adverb picks the reading; only the noun `Nacht` moves the date.
        ("morgen um 2 Uhr nachts", on(Tomorrow, at(2, 0))),
        ("morgen um 4 Uhr nachts", on(AfterNight(1), at(4, 0))),
        ("morgen um 0 Uhr nachts", on(Tomorrow, at(0, 0))),
        ("heute um 2 Uhr nachts", TimeExpression::Time(at(2, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
}

#[test]
fn a_clock_time_outside_its_part_of_the_day_is_rejected() {
    for (input, reason) in [
        ("Montagmorgen um 20 Uhr", "not in the Morgen"),
        ("heute Abend um 15 Uhr", "not in the Abend"),
        ("heute Abend um 0 Uhr", "not in the Abend"),
        ("heute Nacht um 5 Uhr", "not in the Nacht"),
        ("heute Vormittag um 7 Uhr", "not in the Vormittag"),
        ("heute früh um halb vier", "not in the Morgen"),
        ("Freitag um zwölf Uhr nachts", "either end of the day"),
        ("um 15 Uhr morgens", "not in the Morgen"),
        ("halb drei abends", "not in the Abend"),
        // Named twice.
        ("heute Abend um 8 Uhr abends", "already named"),
        ("Montagabend um 8 Uhr abends", "already named"),
        // The day after has no name.
        (
            "nächste Freitagnacht um 2 Uhr",
            "Samstag after that Freitag",
        ),
    ] {
        let Err(TempsError::ParseError { message, .. }) = parse(input, Language::German) else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains(reason), "{input:?}: {message}");
    }
    // Adverbs are lower-case, and need a clock time.
    for input in ["um 8 Uhr Abends", "abends", "um Mitternacht nachts"] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

// ===== `<Tag> um Mitternacht` =====

/// The midnight a day is named with is the one that ends it.
#[test]
fn a_days_midnight_is_the_one_that_ends_it() {
    use DayReference::{AfterNight, Today, Tomorrow, Yesterday};
    for (input, expected) in [
        ("heute um Mitternacht", on(Tomorrow, at(0, 0))),
        ("morgen um Mitternacht", on(AfterNight(2), at(0, 0))),
        ("gestern um Mitternacht", on(Today, at(0, 0))),
        ("vorgestern um Mitternacht", on(Yesterday, at(0, 0))),
        ("übermorgen um Mitternacht", on(AfterNight(3), at(0, 0))),
        // Bare, it is the next 00:00.
        ("Mitternacht", TimeExpression::Time(at(0, 0))),
        ("um Mitternacht", TimeExpression::Time(at(0, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("Montag um Mitternacht", "write `Dienstag um 0 Uhr`"),
        ("nächsten Montag um Mitternacht", "um 0 Uhr"),
    ] {
        let Err(TempsError::ParseError { message, .. }) = parse(input, Language::German) else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains(reason), "{input:?}: {message}");
    }
}

// ===== `und`: two amounts =====

#[test]
fn two_amounts_join_with_und() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute, Second};
    for (input, expected) in [
        (
            "in 3 Stunden und 20 Minuten",
            sum((3, Hour), (20, Minute), Future),
        ),
        ("vor 2 Tagen und 3 Stunden", sum((2, Day), (3, Hour), Past)),
        (
            "in einer Stunde und 30 Minuten",
            sum((1, Hour), (30, Minute), Future),
        ),
        // Weeks and days add up to days, as one amount.
        (
            "in zwei Wochen und einem Tag",
            TimeExpression::Relative(RelativeTime {
                amount: 15,
                unit: Day,
                direction: Future,
            }),
        ),
        (
            "in 1 Minute und 1 Sekunde",
            sum((1, Minute), (1, Second), Future),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("in 20 Minuten und 3 Stunden", "smaller unit"),
        ("in 3 Stunden und 3 Stunden", "smaller unit"),
        ("in 3 Stunden und 1 Minuten", "write `Minute`"),
        ("in 2 Tage und 3 Stunden", "write `Tagen`"),
    ] {
        let Err(TempsError::ParseError { message, .. }) = parse(input, Language::German) else {
            panic!("{input:?} must fail with a parse error");
        };
        assert!(message.contains(reason), "{input:?}: {message}");
    }
    for input in [
        "in 3 Stunden und",
        "in 3 Stunden und vor 2 Minuten",
        "3 Stunden und 20 Minuten",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

// ===== Pass 2: more forms natives use, and sharper diagnostics =====

fn rejects_with(input: &str, reason: &str) {
    let Err(TempsError::ParseError { message, .. }) = parse(input, Language::German) else {
        panic!("{input:?} must fail with a parse error");
    };
    assert!(message.contains(reason), "{input:?}: {message}");
}

/// `heute um halb acht` is today's 7:30 that has not passed, else this evening's.
#[test]
fn heute_keeps_a_twelve_hour_time_on_today() {
    for (input, expected) in [
        ("heute um halb acht", at(7, 30)),
        ("heute um acht Uhr", at(8, 0)),
        ("heute um zehn nach acht", at(8, 10)),
    ] {
        assert_eq!(
            parse_de(input),
            TimeExpression::TwelveHourToday(expected),
            "{input:?}"
        );
    }
    // Other days keep the daytime reading; digits stay on the 24-hour clock.
    assert_eq!(
        parse_de("morgen um halb acht"),
        on(DayReference::AfterNight(1), at(7, 30))
    );
    assert_eq!(
        parse_de("heute um 8 Uhr"),
        on(DayReference::Today, at(8, 0))
    );
}

#[test]
fn spoken_minutes_and_clock_words_are_twelve_hour_times() {
    let twelve = |hour, minute| TimeExpression::TwelveHourTime(at(hour, minute));
    for (input, expected) in [
        ("acht Uhr", twelve(8, 0)),
        ("um acht Uhr", twelve(8, 0)),
        ("um zwölf Uhr", twelve(12, 0)),
        ("um ein Uhr", twelve(1, 0)),
        ("zehn nach acht", twelve(8, 10)),
        ("zwanzig vor neun", twelve(8, 40)),
        ("fünf vor halb acht", twelve(7, 25)),
        ("fünf nach halb acht", twelve(7, 35)),
        ("zehn vor halb eins", twelve(12, 20)),
        ("5 nach 8", twelve(8, 5)),
        ("20 vor 9", twelve(8, 40)),
        ("10 nach halb 8", twelve(7, 40)),
        ("5 vor halb 8", twelve(7, 25)),
        ("um 10 vor 12", twelve(11, 50)),
        ("fünf vor eins", twelve(12, 55)),
        // With a part of the day or an adverb, that decides.
        ("um acht Uhr abends", TimeExpression::Time(at(20, 0))),
        ("zehn nach acht abends", TimeExpression::Time(at(20, 10))),
        (
            "heute Abend um acht Uhr",
            on(DayReference::Today, at(20, 0)),
        ),
        // After a day other than `heute`, the daytime reading.
        (
            "morgen um acht Uhr",
            on(DayReference::AfterNight(1), at(8, 0)),
        ),
        (
            "morgen um zwei Uhr",
            on(DayReference::AfterNight(1), at(14, 0)),
        ),
        (
            "morgen um zehn nach acht",
            on(DayReference::AfterNight(1), at(8, 10)),
        ),
        // `14 Uhr 30` is a 24-hour time.
        ("14 Uhr 30", TimeExpression::Time(at(14, 30))),
        ("um 8 Uhr 15", TimeExpression::Time(at(8, 15))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("um eins Uhr", "`ein Uhr`"),
        ("um zwanzig", "write `zwanzig Uhr`"),
        ("zwanzig vor halb acht", "1-10 minutes"),
        ("14 vor halb 8", "1-10 minutes"),
        ("11 nach halb 8", "1-10 minutes"),
        ("25 vor 8", "say `5 nach halb 8`"),
        ("21 vor 9", "say `9 nach halb 9`"),
        ("25 nach 8", "say `5 vor halb 9`"),
        ("29 nach 12", "say `1 vor halb 1`"),
        ("30 nach 8", "1-20 minutes"),
        ("eins nach acht", "2-20 minutes in words"),
        ("dreißig nach acht", "1-20 minutes"),
        ("fünfundzwanzig nach acht", "say `5 vor halb 9`"),
        ("einundzwanzig nach acht", "say `9 vor halb 9`"),
        ("elf vor halb neun", "1-10 minutes"),
        ("um ein", "write `um eins`"),
        ("acht", "write `um acht` or `acht Uhr`"),
        ("halb Eins", "write `eins`"),
        ("14 Uhr 60", "invalid time"),
    ] {
        rejects_with(input, reason);
    }
    for input in ["8", "zehn nach", "kurz nach acht", "um acht nach"] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn a_day_takes_a_time_with_uhr_or_a_colon_without_um() {
    let monday = DayReference::Weekday {
        day: temps_core::Weekday::Monday,
        modifier: None,
    };
    for (input, expected) in [
        ("morgen 15 Uhr", on(DayReference::AfterNight(1), at(15, 0))),
        ("Mo 15:30", on(monday, at(15, 30))),
        ("Montag 14:30", on(monday, at(14, 30))),
        ("Mo. 15:30", on(monday, at(15, 30))),
        ("morgen acht Uhr", on(DayReference::AfterNight(1), at(8, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("morgen halb acht", "write `um`");
    rejects_with("morgen zehn nach acht", "write `um`");
}

#[test]
fn mittags_after_a_day_and_frueh_after_a_time() {
    let monday = DayReference::Weekday {
        day: temps_core::Weekday::Monday,
        modifier: None,
    };
    for (input, expected) in [
        ("morgen mittags", on(DayReference::AfterNight(1), at(12, 0))),
        ("heute mittags", on(DayReference::Today, at(12, 0))),
        ("Montag mittags", on(monday, at(12, 0))),
        ("um 7 Uhr früh", TimeExpression::Time(at(7, 0))),
        (
            "morgen um 7 Uhr frueh",
            on(DayReference::AfterNight(1), at(7, 0)),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("um 8 Uhr Abends", "write `abends`");
    rejects_with("um 7 Uhr Früh", "write `früh`");
}

#[test]
fn abbreviations_take_their_dot_and_h_means_hours() {
    use Direction::Future;
    use TimeUnit::{Hour, Minute, Second};
    for (input, expected) in [
        ("in 5 Min.", relative(5, Minute, Future)),
        ("in 2 Std.", relative(2, Hour, Future)),
        ("in 30 Sek.", relative(30, Second, Future)),
        ("in 2 h", relative(2, Hour, Future)),
        ("in 1,5 h", relative(90, Minute, Future)),
        ("in anderthalb Std", relative(90, Minute, Future)),
        ("in anderthalb Std.", relative(90, Minute, Future)),
        ("in zweieinhalb Min.", relative(150, Second, Future)),
        // An abbreviation may follow the digits directly.
        ("in 2h", relative(2, Hour, Future)),
        ("in 5min", relative(5, Minute, Future)),
        ("in 5Min.", relative(5, Minute, Future)),
        ("in 2Std.", relative(2, Hour, Future)),
        ("in 30sek", relative(30, Second, Future)),
        ("vor 2h", relative(2, Hour, Direction::Past)),
        ("in 1,5h", relative(90, Minute, Future)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    let monday = DayReference::Weekday {
        day: temps_core::Weekday::Monday,
        modifier: None,
    };
    assert_eq!(parse_de("Mo. um 15 Uhr"), on(monday, at(15, 0)));
    rejects_with("in 5Minuten", "put a space before `Minuten`");
    for input in [
        "in 2 h.",
        "in 5 Min..",
        "in 5 Min .",
        "in fünfmin",
        "in 5MINUTEN",
        "in 5 MINUTEN",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn number_words_go_up_to_hundert() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Minute, Week, Year};
    for (input, expected) in [
        ("in vierzehn Tagen", relative(14, Day, Future)),
        ("in zwanzig Minuten", relative(20, Minute, Future)),
        ("in fünfzehn Minuten", relative(15, Minute, Future)),
        ("in fuenfzehn Minuten", relative(15, Minute, Future)),
        ("in dreißig Minuten", relative(30, Minute, Future)),
        ("in dreissig Minuten", relative(30, Minute, Future)),
        ("vor einundzwanzig Tagen", relative(21, Day, Past)),
        ("in fünfundvierzig Minuten", relative(45, Minute, Future)),
        ("in fuenfundfuenfzig Minuten", relative(55, Minute, Future)),
        ("in sechzehn Wochen", relative(16, Week, Future)),
        ("vor siebzehn Jahren", relative(17, Year, Past)),
        ("in hundert Jahren", relative(100, Year, Future)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("in vierzehn Tag", "write `Tagen`");
    for input in [
        "in Vierzehn Tagen",
        "in sechszehn Tagen",
        "in siebenzehn Tagen",
        "in einsundzwanzig Tagen",
        "in zwanzigeins Tagen",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn dates_take_am_month_names_and_a_time() {
    use temps_core::{AbsoluteTime, StandardDate};
    let date = |day, month, year| TimeExpression::Date(StandardDate { day, month, year });
    let at_date = |day, month, year, hour, minute| {
        TimeExpression::Absolute(AbsoluteTime {
            year,
            month,
            day,
            hour: Some(hour),
            minute: Some(minute),
            second: Some(0),
            nanosecond: None,
            timezone: None,
        })
    };
    for (input, expected) in [
        ("am 15.03.2024", date(15, 3, 2024)),
        ("15. März 2024", date(15, 3, 2024)),
        ("am 15. März 2024", date(15, 3, 2024)),
        ("15. Maerz 2024", date(15, 3, 2024)),
        ("1. Jänner 2025", date(1, 1, 2025)),
        ("1. Jaenner 2025", date(1, 1, 2025)),
        ("31. Dezember 2025", date(31, 12, 2025)),
        ("29. Februar 2024", date(29, 2, 2024)),
        ("15.03.2024 um 14 Uhr", at_date(15, 3, 2024, 14, 0)),
        ("am 15.03.2024 um 14:30", at_date(15, 3, 2024, 14, 30)),
        ("am 15. März 2024 um 9:45 Uhr", at_date(15, 3, 2024, 9, 45)),
        ("am 15.03.2024 um halb vier", at_date(15, 3, 2024, 15, 30)),
        ("am 15.03.2024 um 8 Uhr abends", at_date(15, 3, 2024, 20, 0)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("15. märz 2024", "write `März`"),
        ("31. Februar 2024", "invalid calendar date"),
        ("29. Februar 2023", "invalid calendar date"),
        ("am 15.03.2024 um Mitternacht", "um 0 Uhr"),
    ] {
        rejects_with(input, reason);
    }
    for input in [
        "15.03",
        "15.03.202",
        "März 2024",
        "15 März 2024",
        "15. Mai. 2024",
        "15. Jan 2024",
        "am 15.03.2024 15",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn diagnostics_are_short_and_name_the_fix() {
    for (input, reason) in [
        ("in eine Woche", "write `einer Woche`"),
        ("in ein Jahr", "write `einem Jahr`"),
        ("in einen Tag", "write `einem Tag`"),
        ("in einer halben stunde", "write `einer halben Stunde`"),
        ("in einer viertelstunde", "write `einer Viertelstunde`"),
        ("in zweieinhalb tagen", "write `Tagen`"),
        ("in anderthalb Stunde", "write `Stunden`"),
        ("in eineinhalb Tage", "write `Tagen`"),
        ("später am tag", "write `Tag`"),
        ("montagabend", "write `Montagabend`"),
        ("MontagAbend", "write `Montagabend`"),
        ("am diesen Montag", "without `am`"),
        ("heute später", "später am Tag"),
    ] {
        rejects_with(input, reason);
    }
    // Short: one message, no list of every fraction.
    let Err(TempsError::ParseError { message, .. }) = parse("in eine Woche", Language::German)
    else {
        panic!("must not parse");
    };
    assert!(!message.contains("halben"), "{message}");
    // `am diesen` does not suggest `diesen`.
    let Err(TempsError::ParseError { message, .. }) = parse("am diesen Montag", Language::German)
    else {
        panic!("must not parse");
    };
    assert!(!message.contains("nächsten/letzten/diesen"), "{message}");
    // A compound and a part of the day: one reason, not a useless spelling
    // hint for `morgen` on top.
    let Err(TempsError::ParseError { message, .. }) = parse("Montagabend morgen", Language::German)
    else {
        panic!("must not parse");
    };
    assert!(message.contains("already named"), "{message}");
    assert!(!message.contains("write `Morgen`"), "{message}");
    // The clock-hour label no longer reads like the unit noun.
    let Err(TempsError::ParseError { message, .. }) = parse("halb x", Language::German) else {
        panic!("must not parse");
    };
    assert!(message.contains("Stundenzahl"), "{message}");
}

/// A sentence starts with a capital, so a leading number word may be
/// capitalised; elsewhere number words stay lower-case.
#[test]
fn a_sentence_initial_number_word_may_be_capitalised() {
    for (input, lower) in [
        ("Zehn nach acht", "zehn nach acht"),
        ("Fünf vor halb acht", "fünf vor halb acht"),
        ("Acht Uhr abends", "acht Uhr abends"),
        ("Zwölf Uhr", "zwölf Uhr"),
    ] {
        assert_eq!(parse_de(input), parse_de(lower), "{input:?}");
    }
    assert!(parse("ZEHN nach acht", Language::German).is_err());
    assert!(parse("zehn nach Acht", Language::German).is_err());
}

/// The errors after `am` name what was expected, not chumsky's placeholder.
#[test]
fn errors_after_am_name_every_expected_form() {
    for input in ["am Wochenende", "am erste März", "am 1. Märzen"] {
        let message = parse(input, Language::German).unwrap_err().to_string();
        assert!(!message.contains("something else"), "{input:?}: {message}");
    }
}

// ===== Round 6: bare hours, dates, weekdays, amounts, messages =====

fn weekday(
    day: temps_core::Weekday,
    modifier: Option<temps_core::WeekdayModifier>,
) -> DayReference {
    DayReference::Weekday { day, modifier }
}

/// After `um` an hour may stand alone: 1-12 on the 12-hour clock, digits 0
/// and 13-23 on the 24-hour one. Without `um` it is no time.
#[test]
fn um_takes_a_bare_hour() {
    use DayReference::{AfterNight, Today};
    use temps_core::Weekday::Friday;
    let twelve = |hour, minute| TimeExpression::TwelveHourTime(at(hour, minute));
    for (input, expected) in [
        ("um acht", twelve(8, 0)),
        ("um 8", twelve(8, 0)),
        ("um zwölf", twelve(12, 0)),
        ("um eins", twelve(1, 0)),
        ("um 15", TimeExpression::Time(at(15, 0))),
        ("um 0", TimeExpression::Time(at(0, 0))),
        ("um 8 abends", TimeExpression::Time(at(20, 0))),
        ("morgen um 8", on(AfterNight(1), at(8, 0))),
        ("morgen um zwei", on(AfterNight(1), at(14, 0))),
        ("heute um acht", TimeExpression::TwelveHourToday(at(8, 0))),
        ("heute Abend um 8", on(Today, at(20, 0))),
        ("Freitagabend um acht", on(weekday(Friday, None), at(20, 0))),
        ("morgen früh um 7", on(AfterNight(1), at(7, 0))),
        // The longer forms still win.
        ("um 8 Uhr", TimeExpression::Time(at(8, 0))),
        ("um 8:30", TimeExpression::Time(at(8, 30))),
        ("um 8.15 Uhr", TimeExpression::Time(at(8, 15))),
        ("um 8 Uhr 30", TimeExpression::Time(at(8, 30))),
        ("um zehn nach acht", twelve(8, 10)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("acht", "write `um acht` or `acht Uhr`");
    rejects_with("8", "write `um 8` or `8 Uhr`");
    rejects_with("um ein", "write `um eins`");
    rejects_with("um dreizehn", "write `dreizehn Uhr`");
    rejects_with("um 24", "`0 Uhr`");
    rejects_with("morgen acht", "write `um acht`");
}

#[test]
fn minute_words_two_to_twenty_count_before_nach_and_vor() {
    let twelve = |hour, minute| TimeExpression::TwelveHourTime(at(hour, minute));
    for (input, expected) in [
        ("zwei nach acht", twelve(8, 2)),
        ("drei vor acht", twelve(7, 57)),
        ("fünfzehn nach acht", twelve(8, 15)),
        ("neunzehn vor neun", twelve(8, 41)),
        ("drei vor halb neun", twelve(8, 27)),
        ("sieben nach halb neun", twelve(8, 37)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("fünfundzwanzig nach acht", "say `5 vor halb 9`");
    rejects_with("elf nach halb acht", "1-10 minutes");
}

#[test]
fn clock_words_take_minute_words_and_twenty_four_hours() {
    let twelve = |hour, minute| TimeExpression::TwelveHourTime(at(hour, minute));
    for (input, expected) in [
        ("acht Uhr dreißig", twelve(8, 30)),
        ("um acht Uhr fünfzehn", twelve(8, 15)),
        ("um acht Uhr fünfundvierzig", twelve(8, 45)),
        ("um acht Uhr eins", twelve(8, 1)),
        (
            "um acht Uhr dreißig abends",
            TimeExpression::Time(at(20, 30)),
        ),
        ("um dreizehn Uhr", TimeExpression::Time(at(13, 0))),
        ("um dreiundzwanzig Uhr", TimeExpression::Time(at(23, 0))),
        ("zwanzig Uhr", TimeExpression::Time(at(20, 0))),
        ("zwanzig Uhr dreißig", TimeExpression::Time(at(20, 30))),
        ("null Uhr", TimeExpression::Time(at(0, 0))),
        ("Zwanzig Uhr dreißig", TimeExpression::Time(at(20, 30))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("vierundzwanzig Uhr", "`0 Uhr`");
    rejects_with("dreißig Uhr", "invalid time");
    assert!(parse("acht Uhr Dreißig", Language::German).is_err());
}

#[test]
fn weekdays_take_next_week_vorigen_and_uebernaechsten() {
    use temps_core::Weekday::{Friday, Monday};
    use temps_core::WeekdayModifier::{AfterNext, Last, NextWeek};
    for (input, expected) in [
        ("nächste Woche Freitag", weekday(Friday, Some(NextWeek))),
        ("Freitag nächste Woche", weekday(Friday, Some(NextWeek))),
        ("Freitag nächster Woche", weekday(Friday, Some(NextWeek))),
        ("am Freitag nächster Woche", weekday(Friday, Some(NextWeek))),
        ("vorigen Freitag", weekday(Friday, Some(Last))),
        ("voriger Freitag", weekday(Friday, Some(Last))),
        ("am vorigen Freitag", weekday(Friday, Some(Last))),
        ("übernächsten Montag", weekday(Monday, Some(AfterNext))),
        ("übernächster Montag", weekday(Monday, Some(AfterNext))),
        ("am übernächsten Montag", weekday(Monday, Some(AfterNext))),
        ("uebernaechsten Montag", weekday(Monday, Some(AfterNext))),
        ("heute in einer Woche", DayReference::DaysFromToday(7)),
        ("morgen in einer Woche", DayReference::DaysFromToday(8)),
        ("heute in zwei Wochen", DayReference::DaysFromToday(14)),
        ("heute in 14 Tagen", DayReference::DaysFromToday(14)),
        ("gestern in einer Woche", DayReference::DaysFromToday(6)),
    ] {
        assert_eq!(day(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("Freitag nächste Woche um 8 Uhr"),
        on(weekday(Friday, Some(NextWeek)), at(8, 0))
    );
    assert_eq!(
        parse_de("heute in einer Woche um 15 Uhr"),
        on(DayReference::DaysFromToday(7), at(15, 0))
    );
    // The night after it is one more day on.
    assert_eq!(
        parse_de("heute in einer Woche um Mitternacht"),
        on(DayReference::DaysFromToday(8), at(0, 0))
    );
    rejects_with(
        "nächsten Freitag nächste Woche",
        "the week is already named",
    );
    rejects_with("heute in 3 Stunden", "count days or weeks");
    rejects_with("heute in anderthalb Wochen", "whole days or weeks");
    rejects_with("heute in 2 Tage", "write `Tagen`");
    rejects_with("morgen in 2147483647 Tagen", "number too large");
    for input in ["nächster Woche Freitag", "Freitag nächste woche"] {
        assert!(parse(input, Language::German).is_err(), "{input:?}");
    }
}

#[test]
fn dates_without_a_year_abbreviated_months_commas_and_two_digit_years() {
    use temps_core::{AbsoluteTime, StandardDate};
    let yearless = |day, month, time| TimeExpression::YearlessDate { day, month, time };
    let date = |day, month, year| TimeExpression::Date(StandardDate { day, month, year });
    let at_date = |day, month, year, hour, minute| {
        TimeExpression::Absolute(AbsoluteTime {
            year,
            month,
            day,
            hour: Some(hour),
            minute: Some(minute),
            second: Some(0),
            nanosecond: None,
            timezone: None,
        })
    };
    for (input, expected) in [
        ("am 1. März", yearless(1, 3, None)),
        ("1. März", yearless(1, 3, None)),
        ("15. März", yearless(15, 3, None)),
        ("15.03.", yearless(15, 3, None)),
        ("am 15.03.", yearless(15, 3, None)),
        ("am ersten März", yearless(1, 3, None)),
        ("am dritten Mai", yearless(3, 5, None)),
        ("am siebten Juli", yearless(7, 7, None)),
        ("am zwanzigsten Juni", yearless(20, 6, None)),
        ("am einunddreißigsten Dezember", yearless(31, 12, None)),
        ("am 29. Februar", yearless(29, 2, None)),
        ("am 1. März um 14 Uhr", yearless(1, 3, Some(at(14, 0)))),
        (
            "am ersten März um halb vier",
            yearless(1, 3, Some(at(15, 30))),
        ),
        ("15.03. 14:30", yearless(15, 3, Some(at(14, 30)))),
        ("1. Jan. 2025", date(1, 1, 2025)),
        ("3. Sept. 2025", date(3, 9, 2025)),
        ("3. Sep. 2025", date(3, 9, 2025)),
        ("10. Mär. 2025", date(10, 3, 2025)),
        ("24. Dez.", yearless(24, 12, None)),
        ("05.03.24", date(5, 3, 2024)),
        ("05.03.69", date(5, 3, 2069)),
        ("05.03.70", date(5, 3, 1970)),
        ("15.03.2024 14:30", at_date(15, 3, 2024, 14, 30)),
        ("am 15.03.2024 15 Uhr", at_date(15, 3, 2024, 15, 0)),
        ("15.03.2024, 14:30", at_date(15, 3, 2024, 14, 30)),
        ("Freitag, 15.03.2024", date(15, 3, 2024)),
        ("Fr., 15.03.2024", date(15, 3, 2024)),
        ("Freitag, 15. März 2024", date(15, 3, 2024)),
        ("Freitag, 15.03.2024 um 14 Uhr", at_date(15, 3, 2024, 14, 0)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    use DayReference::AfterNight;
    use temps_core::Weekday::Friday;
    assert_eq!(
        parse_de("Freitag, 20 Uhr"),
        on(weekday(Friday, None), at(20, 0))
    );
    assert_eq!(parse_de("morgen, 8 Uhr"), on(AfterNight(1), at(8, 0)));
    for (input, reason) in [
        ("Montag, 15.03.2024", "is a Freitag"),
        ("Montag, 15. März 2024", "is a Freitag"),
        ("Montag, 15. März", "needs the year"),
        ("15.03.0000", "no year 0000"),
        ("30.02.", "invalid calendar date"),
        ("ersten März", "takes `am`"),
        ("15.03.2024 halb vier", "write `um`"),
        ("1. jan. 2025", "write `Jan.`"),
        ("Freitag, Abend", "comma"),
    ] {
        rejects_with(input, reason);
    }
    for input in [
        "am Ersten März",
        "am erster März",
        "Montag 15.03.2024",
        "15.03.123",
    ] {
        assert!(
            parse(input, Language::German).is_err(),
            "{input:?} must not parse"
        );
    }
}

#[test]
fn amounts_take_ein_paar_quarter_words_std_and_no_und() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute};
    for (input, expected) in [
        ("in ein paar Minuten", en("in a couple of minutes")),
        ("in ein paar Stunden", en("in a couple of hours")),
        ("vor ein paar Tagen", en("a couple of days ago")),
        ("in einer viertel Stunde", relative(15, Minute, Future)),
        ("in einer dreiviertel Stunde", relative(45, Minute, Future)),
        ("in einer halben Std.", relative(30, Minute, Future)),
        ("in einer halben Std", relative(30, Minute, Future)),
        (
            "in 2 Stunden 20 Minuten",
            sum((2, Hour), (20, Minute), Future),
        ),
        (
            "in 1 Stunde 30 Minuten",
            sum((1, Hour), (30, Minute), Future),
        ),
        ("vor 2 Tagen 3 Stunden", sum((2, Day), (3, Hour), Past)),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("vor ein paar Tage", "write `Tagen`");
    rejects_with("in einer Viertel Stunde", "write `einer viertel Stunde`");
    rejects_with("in 20 Minuten 2 Stunden", "smaller unit");
    rejects_with("In Einer Woche", "write `einer`");
}

#[test]
fn a_day_takes_zu_mittag_and_a_time_after_its_part() {
    use DayReference::{AfterNight, Today};
    use temps_core::Weekday::Monday;
    for (input, expected) in [
        ("heute zu Mittag", on(Today, at(12, 0))),
        ("morgen zu Mittag", on(AfterNight(1), at(12, 0))),
        ("Montag zu Mittag", on(weekday(Monday, None), at(12, 0))),
        ("heute Abend 8 Uhr", on(Today, at(20, 0))),
        ("morgen früh 7 Uhr", on(AfterNight(1), at(7, 0))),
        ("heute Abend 20:30", on(Today, at(20, 30))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("morgen abends", "`morgen Abend`"),
        ("morgen nachmittags", "`morgen Nachmittag`"),
        ("morgen vormittags", "`morgen Vormittag`"),
        ("morgen morgens", "`morgen früh`"),
        ("heute abends", "`heute Abend`"),
        ("Montag abends", "`Montagabend`"),
        ("heute Abend halb acht", "write `um`"),
        ("heute zu mittag", "write `Mittag`"),
    ] {
        rejects_with(input, reason);
    }
    // One short hint, not the list of every form a day takes.
    let message = parse("morgen abends", Language::German)
        .unwrap_err()
        .to_string();
    assert!(!message.contains("expected"), "{message}");
}

/// `morgen` with a time at or after 04:00 is `AfterNight(1)`; bare
/// `morgen` and earlier times stay `Tomorrow`.
#[test]
fn morgen_with_a_daytime_is_tomorrow_after_the_night() {
    use DayReference::{AfterNight, Tomorrow};
    assert_eq!(day("morgen"), Tomorrow);
    for (input, expected) in [
        ("morgen um 4 Uhr", on(AfterNight(1), at(4, 0))),
        ("morgen um 3:59", on(Tomorrow, at(3, 59))),
        ("morgen um 0 Uhr", on(Tomorrow, at(0, 0))),
        ("morgen Abend", on(AfterNight(1), at(18, 0))),
        ("morgen um halb acht", on(AfterNight(1), at(7, 30))),
        // `übermorgen` counts from the same night; English never says it.
        ("übermorgen um 8 Uhr", on(AfterNight(2), at(8, 0))),
        (
            "übermorgen um 2 Uhr",
            on(DayReference::DayAfterTomorrow, at(2, 0)),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    assert_eq!(en("tomorrow at 8:00"), on(Tomorrow, at(8, 0)));
}

#[test]
fn diagnostics_name_the_fix_for_round_six() {
    for (input, reason) in [
        ("14.30", "write `14.30 Uhr` or `14:30`"),
        ("Mittwoch 8.00", "write `8.00 Uhr` or `8:00`"),
        ("24 Uhr", "write `0 Uhr` or `um Mitternacht`"),
        ("24:00", "write `0 Uhr` or `um Mitternacht`"),
        ("morgen um 24 Uhr", "`0 Uhr`"),
        ("in 5Minuten", "put a space"),
    ] {
        rejects_with(input, reason);
    }
    // `In Einer Woche` points at `Einer`.
    let Err(TempsError::ParseError { position, .. }) = parse("In Einer Woche", Language::German)
    else {
        panic!("must not parse");
    };
    assert_eq!(position, Some(3));
    // The expected list after a day is short and has no transliterations.
    for input in ["morgen xyz", "Freitag xyz", "heute Abend xyz"] {
        let message = parse(input, Language::German).unwrap_err().to_string();
        for raw in ["zwoelf", "fuenf", "frueh", "spaeter", "naechste"] {
            assert!(!message.contains(raw), "{input:?}: {message}");
        }
    }
}

// ===== Round 7 =====

/// A day counted from `morgen` reads after the night when the time is a
/// daytime one, a part of the day, or rolls into the next day.
#[test]
fn days_counted_from_morgen_read_after_the_night() {
    use DayReference::{AfterNight, DaysFromToday, Tomorrow};
    for (input, expected) in [
        ("morgen Nacht", on(AfterNight(1), at(22, 0))),
        ("morgen Nacht um 1 Uhr", on(AfterNight(2), at(1, 0))),
        ("morgen Nacht um 12", on(AfterNight(2), at(0, 0))),
        ("morgen um Mitternacht", on(AfterNight(2), at(0, 0))),
        (
            "morgen in einer Woche um 8 Uhr",
            on(AfterNight(8), at(8, 0)),
        ),
        (
            "morgen in einer Woche um Mitternacht",
            on(AfterNight(9), at(0, 0)),
        ),
        // On the calendar: no time, or a digit time before 04:00.
        ("morgen um 2 Uhr", on(Tomorrow, at(2, 0))),
        ("morgen um 0 Uhr nachts", on(Tomorrow, at(0, 0))),
        ("morgen um halb eins nachts", on(Tomorrow, at(0, 30))),
        (
            "morgen in einer Woche um 2 Uhr",
            on(DaysFromToday(8), at(2, 0)),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    assert_eq!(day("morgen in einer Woche"), DaysFromToday(8));
}

/// `12 Uhr nachts` after a day other than `heute` could be either midnight.
#[test]
fn twelve_at_night_after_a_day_is_ambiguous() {
    for input in [
        "morgen um 12 Uhr nachts",
        "morgen um zwölf Uhr nachts",
        "Freitag um 12 Uhr nachts",
    ] {
        rejects_with(input, "`12 Uhr nachts` could be either end of the day");
    }
}

#[test]
fn letter_style_weekdays_before_a_date() {
    use temps_core::{AbsoluteTime, StandardDate};
    let date = TimeExpression::Date(StandardDate {
        day: 15,
        month: 3,
        year: 2024,
    });
    for input in [
        "Freitag, den 15. März 2024",
        "Freitag, den 15.03.2024",
        "am Freitag, dem 15.03.2024",
        "am Freitag, 15.03.2024",
        "am Freitag, dem ersten März 2024",
    ] {
        let expected = if input.contains("ersten") {
            TimeExpression::Date(StandardDate {
                day: 1,
                month: 3,
                year: 2024,
            })
        } else {
            date
        };
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("Freitag, den 15.03.2024 um 14 Uhr"),
        TimeExpression::Absolute(AbsoluteTime {
            year: 2024,
            month: 3,
            day: 15,
            hour: Some(14),
            minute: Some(0),
            second: Some(0),
            nanosecond: None,
            timezone: None,
        })
    );
    for (input, reason) in [
        ("Freitag, dem 15.03.2024", "write `den`"),
        ("Montag, den 15.03.2024", "is a Freitag"),
        ("nächsten Freitag, 15.03.2024", "drop the modifier"),
        ("Freitagabend, 15.03.2024", "without the part of the day"),
        ("morgen, 15.03.2024", "write only the date"),
        ("Freitag 15.03.2024", "write a comma"),
    ] {
        rejects_with(input, reason);
    }
}

#[test]
fn last_week_week_after_next_and_days_before_today() {
    use temps_core::Weekday::Friday;
    use temps_core::WeekdayModifier::{LastWeek, WeekAfterNext};
    for (input, expected) in [
        ("letzte Woche Freitag", weekday(Friday, Some(LastWeek))),
        ("vorige Woche Freitag", weekday(Friday, Some(LastWeek))),
        ("Freitag letzte Woche", weekday(Friday, Some(LastWeek))),
        ("Freitag vorige Woche", weekday(Friday, Some(LastWeek))),
        ("Freitag voriger Woche", weekday(Friday, Some(LastWeek))),
        ("Freitag letzter Woche", weekday(Friday, Some(LastWeek))),
        (
            "übernächste Woche Freitag",
            weekday(Friday, Some(WeekAfterNext)),
        ),
        (
            "Freitag übernächster Woche",
            weekday(Friday, Some(WeekAfterNext)),
        ),
        ("heute vor einer Woche", DayReference::DaysFromToday(-7)),
        ("gestern vor einer Woche", DayReference::DaysFromToday(-8)),
        ("heute vor 14 Tagen", DayReference::DaysFromToday(-14)),
    ] {
        assert_eq!(day(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("in einem Vierteljahr"),
        relative(3, TimeUnit::Month, Direction::Future)
    );
    assert_eq!(
        parse_de("vor einem Vierteljahr"),
        relative(3, TimeUnit::Month, Direction::Past)
    );
    rejects_with("letzten Freitag letzte Woche", "the week is already named");
    rejects_with("in einem vierteljahr", "write `einem Vierteljahr`");
    for (input, reason) in [
        (
            "heute in einer Woche Abend",
            "give a time, not a part of the day",
        ),
        (
            "heute in 2 Wochen Abend",
            "give a time, not a part of the day",
        ),
        (
            "heute vor einer Woche abends",
            "give a time, not a part of the day",
        ),
    ] {
        rejects_with(input, reason);
    }
}

#[test]
fn round_seven_diagnostics_name_the_fix() {
    for (input, reason) in [
        ("15. März 24", "write the year with four digits: `2024`"),
        ("in einer Viertel Stunde", "the fraction lower-case"),
        ("fünf vor viertel acht", "from a whole hour or from `halb`"),
        (
            "fünf nach dreiviertel acht",
            "from a whole hour or from `halb`",
        ),
        ("zehn nach null", "comes an hour 1-12"),
        ("fünf vor ein", "the hour is `eins` here"),
        (
            "fünf nach 13",
            "minutes before `nach`/`vor` count towards an hour",
        ),
        ("acht Uhr sechzig", "minutes after `Uhr` are 1-59"),
        ("acht Uhr null", "write just `Uhr`"),
        ("in 5MIN", "write the abbreviation `min`"),
        ("in 5 MIN", "write the abbreviation `min`"),
        ("in 5H", "write the abbreviation `h`"),
        ("in 5 H", "write the abbreviation `h`"),
        ("in 3 STD.", "write the abbreviation `Std.`"),
    ] {
        rejects_with(input, reason);
    }
    // One error, at the hour word.
    for (input, at_word) in [("fünf vor viertel acht", 9), ("zehn nach null", 10)] {
        let Err(TempsError::ParseError {
            message, position, ..
        }) = parse(input, Language::German)
        else {
            panic!("{input:?} must not parse");
        };
        assert_eq!(position, Some(at_word), "{input:?}: {message}");
        assert!(!message.contains("um fünf"), "{input:?}: {message}");
    }
    // `15. März` with a time is not a two-digit year.
    for input in ["15. März 14 Uhr", "15. März 14:30"] {
        assert!(matches!(
            parse_de(input),
            TimeExpression::YearlessDate {
                day: 15,
                month: 3,
                time: Some(_)
            }
        ));
    }
    // The abbreviations as written.
    for input in [
        "in 5 min",
        "in 5 Min.",
        "in 5 Sek.",
        "in 2 Std",
        "in 2 h",
        "in 2Std.",
    ] {
        assert!(parse(input, Language::German).is_ok(), "{input:?}");
    }
}

/// Exact fractions combine with a smaller unit: a quarter of an hour and 5
/// minutes are 20 minutes; amounts that do not combine say so without
/// naming an `und` that is not there.
#[test]
fn sums_combine_exact_fractions() {
    use Direction::Future;
    use TimeUnit::{Minute, Second};
    for (input, expected) in [
        (
            "in einer Viertelstunde und 5 Minuten",
            relative(20, Minute, Future),
        ),
        (
            "in einer halben Stunde und 5 Minuten",
            relative(35, Minute, Future),
        ),
        (
            "in anderthalb Stunden 10 Minuten",
            relative(100, Minute, Future),
        ),
        (
            "in 1,5 Stunden und 10 Minuten",
            relative(100, Minute, Future),
        ),
        (
            "in einer halben Stunde und 20 Sekunden",
            sum((30, Minute), (20, Second), Future),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    let message = parse("in einem Jahr einer halben Woche", Language::German)
        .unwrap_err()
        .to_string();
    assert!(!message.contains("`und`"), "{message}");
    assert!(message.contains("fewer units"), "{message}");
}

/// chumsky's placeholder "something else" never reaches the user.
#[test]
fn no_error_says_something_else() {
    for input in [
        "acht Uhr sechzig",
        "acht Uhr null",
        "morgen, 15.03.2024",
        "am Freitag, 15.03.",
        "nächsten Freitag, 15.03.2024",
        "Freitagabend, 15.03.2024",
        "am Wochenende",
        "morgen xyz",
        "Freitag xyz",
        "um xyz",
        "zehn nach xyz",
        "8",
        "15.03",
        "in einer xyz",
        "heute in xyz",
        "Freitag, den xyz",
        "am erste März",
    ] {
        let message = parse(input, Language::German).unwrap_err().to_string();
        assert!(!message.contains("something else"), "{input:?}: {message}");
    }
}

// ===== Round 8 =====

/// The weekday abbreviations are capitalised like their nouns; lower-case
/// `so` is the adverb "around".
#[test]
fn weekday_abbreviations_are_capitalised() {
    use temps_core::Weekday::{Monday, Sunday};
    assert_eq!(day("Mo"), weekday(Monday, None));
    assert_eq!(day("So."), weekday(Sunday, None));
    assert_eq!(parse_de("So um 8"), on(weekday(Sunday, None), at(8, 0)));
    for input in ["so um 8", "mo", "fr", "SO", "MO.", "nächsten FR"] {
        assert!(parse(input, Language::German).is_err(), "{input:?}");
    }
}

/// A date with `12 Uhr nachts` could mean either midnight of it.
#[test]
fn a_date_at_twelve_at_night_is_ambiguous() {
    for input in [
        "15.03.2024 um 12 Uhr nachts",
        "am 15. März um 12 Uhr nachts",
        "Freitag, den 15. März 2024 um 12 Uhr nachts",
        "15.03.2024 um zwölf Uhr nachts",
        "15.03. um 12 Uhr nachts",
    ] {
        rejects_with(input, "either end of the day");
    }
    // Any other night time stays on the date.
    assert!(matches!(
        parse_de("15.03.2024 um 2 Uhr nachts"),
        TimeExpression::Absolute(temps_core::AbsoluteTime {
            day: 15,
            hour: Some(2),
            ..
        })
    ));
}

/// `am Freitag, den …` and `am Freitag, dem …` are both standard; without
/// `am` only `den` is.
#[test]
fn am_takes_den_or_dem_before_a_date() {
    let date = TimeExpression::Date(temps_core::StandardDate {
        day: 15,
        month: 3,
        year: 2024,
    });
    for input in [
        "am Freitag, den 15. März 2024",
        "am Freitag, dem 15. März 2024",
    ] {
        assert_eq!(parse_de(input), date, "{input:?}");
    }
    rejects_with("Freitag, dem 15. März 2024", "write `den`");
}

/// `Nacht` is feminine: `nächste Freitagnacht`, `in der Freitagnacht`; the
/// other compounds and the weekday are masculine.
#[test]
fn night_compounds_take_feminine_modifiers() {
    use temps_core::Weekday::{Friday, Monday};
    use temps_core::WeekdayModifier::{Last, Next};
    for (input, expected) in [
        (
            "nächste Freitagnacht",
            on(weekday(Friday, Some(Next)), at(22, 0)),
        ),
        (
            "letzte Freitagnacht um 11",
            on(weekday(Friday, Some(Last)), at(23, 0)),
        ),
        ("diese Freitagnacht", on(weekday(Friday, None), at(22, 0))),
        (
            "kommende Freitagnacht",
            on(weekday(Friday, Some(Next)), at(22, 0)),
        ),
        (
            "vergangene Freitagnacht",
            on(weekday(Friday, Some(Last)), at(22, 0)),
        ),
        ("in der Freitagnacht", on(weekday(Friday, None), at(22, 0))),
        (
            "in der nächsten Freitagnacht",
            on(weekday(Friday, Some(Next)), at(22, 0)),
        ),
        // A bare night's small hours fall on the next weekday.
        (
            "diese Sonntagnacht um 2",
            on(
                weekday(Monday, Some(temps_core::WeekdayModifier::AfterNight)),
                at(2, 0),
            ),
        ),
        (
            "nächsten Freitagabend",
            on(weekday(Friday, Some(Next)), at(18, 0)),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("nächsten Freitagnacht", "write `nächste Freitagnacht`"),
        ("diesen Sonntagnacht um 2", "write `diese Sonntagnacht`"),
        ("am Freitagnacht", "write `in der Freitagnacht`"),
        (
            "am nächsten Freitagnacht",
            "write `in der nächsten Freitagnacht`",
        ),
        ("nächste Freitag", "write `nächsten Freitag`"),
        ("nächste Freitagabend", "write `nächsten Freitagabend`"),
        ("in der Freitagabend", "write `am Freitagabend`"),
    ] {
        rejects_with(input, reason);
    }
}

/// The day after a weekday of a named week is the next weekday of that week,
/// and after its Sunday the Monday of the week after.
#[test]
fn a_night_of_a_named_week_runs_into_its_next_day() {
    use temps_core::Weekday::{Monday, Saturday};
    use temps_core::WeekdayModifier::{LastWeek, NextWeek, This, WeekAfterNext};
    for (input, expected) in [
        (
            "nächste Woche Freitagnacht um 2",
            on(weekday(Saturday, Some(NextWeek)), at(2, 0)),
        ),
        (
            "letzte Woche Freitagnacht um 2",
            on(weekday(Saturday, Some(LastWeek)), at(2, 0)),
        ),
        (
            "vorige Woche Freitagnacht um 2",
            on(weekday(Saturday, Some(LastWeek)), at(2, 0)),
        ),
        (
            "Freitagnacht letzter Woche um 2",
            on(weekday(Saturday, Some(LastWeek)), at(2, 0)),
        ),
        (
            "diese Woche Freitagnacht um 2",
            on(weekday(Saturday, Some(This)), at(2, 0)),
        ),
        (
            "nächste Woche Sonntagnacht um 2",
            on(weekday(Monday, Some(WeekAfterNext)), at(2, 0)),
        ),
        (
            "letzte Woche Sonntagnacht um 2",
            on(weekday(Monday, Some(This)), at(2, 0)),
        ),
        (
            "diese Woche Sonntagnacht um 2",
            on(weekday(Monday, Some(NextWeek)), at(2, 0)),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    for (input, reason) in [
        ("nächste Freitagnacht um 2", "Samstag after that Freitag"),
        (
            "übernächsten Freitag um Mitternacht",
            "either end of that Freitag",
        ),
        (
            "nächste Woche Freitag um Mitternacht",
            "either end of that Freitag",
        ),
    ] {
        rejects_with(input, reason);
    }
    let message = parse("nächste Freitagnacht um 2", Language::German)
        .unwrap_err()
        .to_string();
    assert!(!message.contains("cannot be named"), "{message}");
}

#[test]
fn more_week_forms() {
    use temps_core::Weekday::Friday;
    use temps_core::WeekdayModifier::{BeforeLast, InWeeks, LastWeek, NextWeek, This};
    for (input, expected) in [
        ("diese Woche Freitag", weekday(Friday, Some(This))),
        ("Freitag dieser Woche", weekday(Friday, Some(This))),
        ("Freitag diese Woche", weekday(Friday, Some(This))),
        ("Freitag vergangener Woche", weekday(Friday, Some(LastWeek))),
        ("Freitag kommender Woche", weekday(Friday, Some(NextWeek))),
        ("nächste Woche am Freitag", weekday(Friday, Some(NextWeek))),
        ("vorletzten Freitag", weekday(Friday, Some(BeforeLast))),
        ("am vorletzten Freitag", weekday(Friday, Some(BeforeLast))),
        ("Freitag in einer Woche", weekday(Friday, Some(InWeeks(1)))),
        ("Freitag in 2 Wochen", weekday(Friday, Some(InWeeks(2)))),
        ("Freitag in zwei Wochen", weekday(Friday, Some(InWeeks(2)))),
    ] {
        assert_eq!(day(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("Freitag in 2 Wochen um 8 Uhr"),
        on(weekday(Friday, Some(InWeeks(2))), at(8, 0))
    );
    for (input, reason) in [
        ("Freitag in 14 Tagen", "count whole weeks"),
        ("Freitag in 1,5 Wochen", "count whole weeks"),
        ("nächsten Freitag in 2 Wochen", "already named"),
        ("nächste Woche", "name the weekday"),
        ("übernächste Woche", "name the weekday"),
    ] {
        rejects_with(input, reason);
    }
}

#[test]
fn a_comma_follows_a_day_and_its_part() {
    assert_eq!(
        parse_de("heute Abend, 20 Uhr"),
        on(DayReference::Today, at(20, 0))
    );
    rejects_with("Freitag Abend, 15.03.2024", "without the part of the day");
    rejects_with("Freitagabend, 15.03.2024", "without the part of the day");
}

/// A redundant `Uhr` after a 12-hour form, and `Dreivierteljahr`.
#[test]
fn twelve_hour_forms_take_a_redundant_uhr() {
    for (input, expected) in [
        ("um halb acht Uhr", at(7, 30)),
        ("fünf nach acht Uhr", at(8, 5)),
        ("Viertel nach acht Uhr", at(8, 15)),
        ("um fünf vor halb acht Uhr", at(7, 25)),
    ] {
        assert_eq!(
            parse_de(input),
            TimeExpression::TwelveHourTime(expected),
            "{input:?}"
        );
    }
    assert_eq!(
        parse_de("in einem Dreivierteljahr"),
        relative(9, TimeUnit::Month, Direction::Future)
    );
    assert_eq!(
        parse_de("vor einem Dreivierteljahr"),
        relative(9, TimeUnit::Month, Direction::Past)
    );
    rejects_with("15.März 2024", "put a space after the dot");
    rejects_with("15 März 2024", "the day takes a dot");
}

#[test]
fn round_eight_diagnostics_address_the_real_problem() {
    for (input, reason) in [
        ("morgen in einer Woche früh", "`um 8 Uhr`"),
        ("heute in einer Woche Abend", "`um 18 Uhr`"),
        ("fünf nach ein Uhr", "`nach eins`"),
        ("fünf vor ein Uhr", "`vor eins`"),
        ("heute in 3 Wochen 2 Tagen", "`heute in 23 Tagen`"),
        ("morgen vor 2 Wochen und 3 Tagen", "`morgen vor 17 Tagen`"),
        ("Ein paar Minuten", "needs `in` or `vor`"),
        ("5 Minuten", "needs `in` or `vor`"),
        ("um fünf vor halb", "the hour after `vor halb` is missing"),
        ("um Acht", "number words are lower-case; write `acht`"),
        (
            "zehn nach Acht",
            "number words are lower-case; write `acht`",
        ),
    ] {
        rejects_with(input, reason);
    }
    // At the start of the input the capital is the sentence's.
    assert_eq!(
        parse_de("In ein paar Minuten"),
        relative(2, TimeUnit::Minute, Direction::Future)
    );
    let message = parse("am 15. März 2024 am Abend", Language::German)
        .unwrap_err()
        .to_string();
    assert!(!message.contains("2-digit"), "{message}");
}

/// A sum's second part is less than one of the first unit and not zero; a
/// count of days is never zero in all.
#[test]
fn sums_reject_overflowing_and_zero_parts() {
    for (input, reason) in [
        (
            "in 2 Stunden und 90 Minuten",
            "write `in 3 Stunden und 30 Minuten`",
        ),
        ("in 1 Tag und 25 Stunden", "write `in 2 Tagen und 1 Stunde`"),
        (
            "in 1 Jahr und 13 Monaten",
            "write `in 2 Jahren und 1 Monat`",
        ),
        ("in 1 Minute und 60 Sekunden", "write `in 2 Minuten`"),
        ("vor 1 Woche und 8 Tagen", "write `vor 2 Wochen und 1 Tag`"),
        ("in 2 Stunden 75 Minuten", "write `in 3 Stunden 15 Minuten`"),
        ("in 0 Stunden 5 Minuten", "drop the zero amount"),
        ("in 2 Stunden 0 Minuten", "drop the zero amount"),
        ("heute in 0 Tagen", "write just `heute`"),
        ("morgen vor 1 Tag", "write `heute`"),
        ("gestern in einem Tag", "write `heute`"),
    ] {
        rejects_with(input, reason);
    }
}

/// Years join months and weeks join days, as one amount; a day or week
/// fraction folds its rest into the smaller unit after it.
#[test]
fn sums_merge_into_one_unit_where_they_can() {
    use Direction::{Future, Past};
    use TimeUnit::{Day, Hour, Minute, Month};
    for (input, expected) in [
        ("in einem Jahr und 6 Monaten", relative(18, Month, Future)),
        ("in einem Jahr und einem Monat", relative(13, Month, Future)),
        ("vor einem Jahr und 2 Monaten", relative(14, Month, Past)),
        ("in einer Woche und 3 Tagen", relative(10, Day, Future)),
        (
            "in anderthalb Tagen und 3 Stunden",
            sum((1, Day), (15, Hour), Future),
        ),
        (
            "vor anderthalb Tagen und 3 Stunden",
            sum((1, Day), (15, Hour), Past),
        ),
        (
            "in 1,5 Wochen und 3 Stunden",
            sum((10, Day), (15, Hour), Future),
        ),
        (
            "in 2,5 Tagen und 30 Minuten",
            sum((2, Day), (750, Minute), Future),
        ),
        (
            "in 1 Woche und einem halben Tag",
            sum((1, TimeUnit::Week), (12, Hour), Future),
        ),
        (
            "in einem halben Tag und 3 Stunden",
            relative(15, Hour, Future),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    rejects_with("in einem Jahr und einer halben Woche", "fewer units");
}

/// `übermorgen` counts from the same night as `morgen`.
#[test]
fn uebermorgen_reads_after_the_night_too() {
    use DayReference::{AfterNight, DayAfterTomorrow};
    for (input, expected) in [
        ("übermorgen früh", on(AfterNight(2), at(8, 0))),
        ("übermorgen Abend", on(AfterNight(2), at(18, 0))),
        ("übermorgen um 8 Uhr", on(AfterNight(2), at(8, 0))),
        ("übermorgen Nacht um 1 Uhr", on(AfterNight(3), at(1, 0))),
        ("übermorgen um Mitternacht", on(AfterNight(3), at(0, 0))),
        (
            "übermorgen in einer Woche um 8 Uhr",
            on(AfterNight(9), at(8, 0)),
        ),
        ("morgen in 2 Tagen um 8 Uhr", on(AfterNight(3), at(8, 0))),
        ("übermorgen um 2 Uhr", on(DayAfterTomorrow, at(2, 0))),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    assert_eq!(day("übermorgen"), DayAfterTomorrow);
}

/// A weekday night without a week is the current or next one: the backend
/// takes today when the night is still running (before 04:00).
#[test]
fn a_bare_weekday_night_is_the_one_running_or_next() {
    use temps_core::Weekday::Saturday;
    use temps_core::WeekdayModifier::{AfterNight, This};
    for input in [
        "Freitagnacht um 2",
        "diese Freitagnacht um 2",
        "in der Freitagnacht um 2",
        "In der Freitagnacht um 2",
    ] {
        assert_eq!(
            parse_de(input),
            on(weekday(Saturday, Some(AfterNight)), at(2, 0)),
            "{input:?}"
        );
    }
    assert_eq!(
        parse_de("diese Woche Freitagnacht um 2"),
        on(weekday(Saturday, Some(This)), at(2, 0))
    );
    assert!(matches!(
        parse_de("So um acht"),
        TimeExpression::DayTime(DayTime {
            day: DayReference::Weekday {
                day: temps_core::Weekday::Sunday,
                modifier: None
            },
            ..
        })
    ));
}

/// Week forms with `in <n> Wochen am`, `vorletzte Woche` and `der` after a
/// weekday.
#[test]
fn round_nine_week_forms() {
    use temps_core::Weekday::Friday;
    use temps_core::WeekdayModifier::{NextWeek, WeekAfterNext, WeekBeforeLast, WeeksAhead};
    for (input, expected) in [
        ("in einer Woche am Freitag", weekday(Friday, Some(NextWeek))),
        (
            "in 2 Wochen am Freitag",
            weekday(Friday, Some(WeekAfterNext)),
        ),
        (
            "in 3 Wochen am Freitag",
            weekday(Friday, Some(WeeksAhead(3))),
        ),
        (
            "vorletzte Woche Freitag",
            weekday(Friday, Some(WeekBeforeLast)),
        ),
        (
            "Freitag vorletzter Woche",
            weekday(Friday, Some(WeekBeforeLast)),
        ),
    ] {
        assert_eq!(day(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("in drei Wochen am Freitag um 8"),
        on(weekday(Friday, Some(WeeksAhead(3))), at(8, 0))
    );
    assert!(matches!(
        parse_de("Freitag, der 1. März 2024"),
        TimeExpression::Date(_)
    ));
    for (input, reason) in [
        ("in 0 Wochen am Freitag", "zero weeks"),
        ("in 14 Tagen am Freitag", "count whole weeks"),
        (
            "am Freitag, der 1. März 2024",
            "after `am` write `dem` or `den`",
        ),
        ("Freitag, dem 1. März 2024", "write `den` here"),
        (
            "nächste Woche am Freitagnacht",
            "`Nacht` is feminine: write `in der Freitagnacht`",
        ),
        (
            "diese Woche am Sonntagnacht um 2",
            "`Nacht` is feminine: write `in der Sonntagnacht`",
        ),
    ] {
        rejects_with(input, reason);
    }
}

/// Quarter years and quarter hours join a sum by their converted amount; a
/// date takes a part-of-day adverb at its default hour.
#[test]
fn quarters_sum_and_dates_take_a_part_adverb() {
    use Direction::Future;
    use TimeUnit::{Hour, Minute, Month};
    for (input, expected) in [
        (
            "in einem Vierteljahr und 2 Monaten",
            relative(5, Month, Future),
        ),
        (
            "in einem Dreivierteljahr und 2 Monaten",
            relative(11, Month, Future),
        ),
        ("in einem viertel Jahr", relative(3, Month, Future)),
        ("in einem dreiviertel Jahr", relative(9, Month, Future)),
        (
            "in einer Stunde und einer Viertelstunde",
            sum((1, Hour), (15, Minute), Future),
        ),
    ] {
        assert_eq!(parse_de(input), expected, "{input:?}");
    }
    assert_eq!(
        parse_de("am 15. März abends"),
        TimeExpression::YearlessDate {
            day: 15,
            month: 3,
            time: Some(at(18, 0))
        }
    );
    assert!(matches!(
        parse_de("15.03.2024 abends"),
        TimeExpression::Absolute(temps_core::AbsoluteTime {
            hour: Some(18),
            minute: Some(0),
            ..
        })
    ));
    rejects_with("15.03.2024 xyz", "Tageszeit");
}

/// Without an exact conversion a second part must stay below the first unit;
/// a fraction's sum that makes a whole unit says so; the second part is whole.
#[test]
fn round_nine_sum_rules() {
    for (input, reason) in [
        ("in einem Monat und 28 Tagen", "makes a Monat or more"),
        ("in einem Monat und 4 Wochen", "makes a Monat or more"),
        ("in einem Jahr und 365 Tagen", "makes a Jahr or more"),
        ("in einem Jahr und 52 Wochen", "makes a Jahr or more"),
        (
            "in einer halben Stunde und 30 Minuten",
            "write `in 1 Stunde`",
        ),
        ("in 1,5 Tagen und 12 Stunden", "write `in 2 Tagen`"),
        (
            "in einer halben Stunde und 40 Minuten",
            "write `in 1 Stunde und 10 Minuten`",
        ),
        (
            "in 2 Stunden und 30,5 Minuten",
            "write the second amount as a whole number",
        ),
    ] {
        rejects_with(input, reason);
    }
    for input in ["in einem Monat und 3 Tagen", "in einem Jahr und 51 Wochen"] {
        assert!(matches!(parse_de(input), TimeExpression::RelativeSum(_)));
    }
}

/// Function words are lower-case inside the input; the sentence's first word
/// may be capitalised, though not all-caps.
#[test]
fn function_words_are_lower_case_after_the_first_word() {
    for (input, reason) in [
        ("Freitag In 2 Wochen", "write `in`: it is lower-case here"),
        ("in 2 Stunden Und 30 Minuten", "write `und`"),
        ("Freitag, DEN 1. März 2024", "write `den`"),
        ("morgen UM 8", "write `um`"),
        ("IN 5 Minuten", "write `in`"),
        ("HEUTE Abend", "write `heute`"),
        ("Freitag Nächster Woche", "write `nächster`"),
        (
            "Freitag in 2 Wochen Abend",
            "give a time, not a part of the day",
        ),
    ] {
        rejects_with(input, reason);
    }
    for input in [
        "Heute Abend",
        "Morgen um 8",
        "Um 8",
        "Am Freitag",
        "Nächsten Freitag",
        "Viertel nach acht",
        "um viertel acht",
        "Vor 5 Minuten",
        "Halb acht",
        "Diese Woche Freitag",
        "Jetzt",
        "heute Morgen",
    ] {
        assert!(parse(input, Language::German).is_ok(), "{input:?}");
    }
}

#[test]
fn round_nine_diagnostics() {
    for (input, reason) in [
        ("nächste Woche", "`nächste Woche Freitag`"),
        ("letzte Woche", "`letzte Woche Freitag`"),
        ("heute Abend, acht", "write `um acht` or `acht Uhr`"),
        ("eine Stunde", "needs `in` or `vor`"),
        ("eine halbe Stunde", "needs `in` or `vor`"),
        (
            "in der nächste Freitagnacht",
            "write `in der nächsten Freitagnacht`",
        ),
        ("Freitag vor 2 Wochen", "in <n> Wochen"),
    ] {
        rejects_with(input, reason);
    }
    let message = parse("heute Abend, acht", Language::German)
        .unwrap_err()
        .to_string();
    assert!(!message.contains("12 Uhr"), "{message}");
}

/// The night after the Sunday of a counted week is the Monday of the week
/// after it: `übernächste Woche` is two weeks on, so its Sunday night ends in
/// the third.
#[test]
fn a_counted_weeks_sunday_night_ends_in_the_following_week() {
    use temps_core::Weekday::Monday;
    use temps_core::WeekdayModifier::WeeksAhead;
    for (input, weeks) in [
        ("übernächste Woche Sonntagnacht um 2", 3),
        ("übernächste Woche in der Sonntagnacht um 2", 3),
        ("in 3 Wochen in der Sonntagnacht um 2", 4),
    ] {
        assert_eq!(
            parse_de(input),
            on(weekday(Monday, Some(WeeksAhead(weeks))), at(2, 0)),
            "{input:?}"
        );
    }
    // `um Mitternacht` after a weekday could be either end of it.
    rejects_with(
        "übernächste Woche Sonntag um Mitternacht",
        "could be either end",
    );
}

#[test]
fn a_sum_keeps_each_unit_and_rejects_an_overflowing_total() {
    use Direction::Future;
    use TimeUnit::{Day, Year};
    assert_eq!(
        parse_de("in einem Jahr und 3 Tagen"),
        sum((1, Year), (3, Day), Future)
    );
    for input in [
        "in 9223372036854775807 Wochen und 1 Tag",
        "in 768614336404564651 Jahren und 1 Monat",
    ] {
        rejects_with(input, "number too large");
    }
}

/// The sentence starts at the first word, after any leading space, and only
/// there may a word be capitalised.
#[test]
fn a_sentence_initial_capital_means_the_same_as_lower_case() {
    for input in [
        "morgen um 8",
        "nächsten Freitag",
        "übermorgen",
        "heute Abend",
        "in 5 Minuten",
        "vor 3 Tagen",
        "halb acht",
        "zehn nach acht",
        "gestern um 8 Uhr",
        "letzte Woche Freitag",
    ] {
        let mut chars = input.chars();
        let first = chars.next().unwrap();
        let capitalised: String = first.to_uppercase().chain(chars).collect();
        assert_eq!(parse_de(&capitalised), parse_de(input), "{capitalised:?}");
        assert_eq!(
            parse_de(&format!(" {capitalised}")),
            parse_de(input),
            "leading space before {capitalised:?}"
        );
    }
    rejects_with("15.03.2027 Um 8 Uhr", "write `um`");
}

#[test]
fn a_bare_eins_names_the_hour_forms() {
    for input in ["eins", "morgen eins"] {
        rejects_with(input, "write `um eins` or `ein Uhr`");
    }
}
