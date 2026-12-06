//! Backend-independent regression tests.
//!
//! Every test here pins a behaviour that was once wrong at the parser or
//! tokenizer level: a phrase that did not parse, two phrases that collided, a
//! value that could not be represented, or a diagnostic that pointed nowhere.
//! Nothing in this file needs a datetime backend — it is all `temps-core`.

use chumsky::prelude::*;
use temps_core::common::{token_stream, word_ci};
use temps_core::lexer::{Token, lex};
use temps_core::time_utils::calculate_weekday_offset;
use temps_core::{
    AbsoluteTime, DayReference, Direction, Language, RelativeTime, TempsError, TimeExpression,
    TimeUnit, Timezone, Weekday, WeekdayModifier, parse,
};

fn parse_en(input: &str) -> TimeExpression {
    parse(input, Language::English).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"))
}

fn parse_de(input: &str) -> TimeExpression {
    parse(input, Language::German).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"))
}

// ===== Colloquial quantities =====

/// "a couple of X" is the same quantity however the speaker spells it out. The
/// `of` variant used to be the one that failed, so all three spellings are
/// pinned together.
#[test]
fn a_couple_means_two_however_it_is_phrased() {
    let expected = TimeExpression::Relative(RelativeTime {
        amount: 2,
        unit: TimeUnit::Day,
        direction: Direction::Past,
    });

    for input in [
        "a couple of days ago",
        "a couple days ago",
        "couple of days ago",
    ] {
        assert_eq!(parse_en(input), expected, "mismatch for {input:?}");
    }
}

/// A known gap, pinned so that closing it is a deliberate act: the article and
/// the `of` are each optional on their own, but dropping *both* leaves nothing
/// to anchor `couple` and the phrase is rejected.
#[test]
fn couple_needs_either_its_article_or_its_of() {
    assert!(
        parse("couple days ago", Language::English).is_err(),
        "if this now parses, drop this test and fold the phrase into \
         `a_couple_means_two_however_it_is_phrased`"
    );
}

#[test]
fn a_couple_reads_the_same_in_the_future_direction() {
    assert_eq!(
        parse_en("in a couple of days"),
        TimeExpression::Relative(RelativeTime {
            amount: 2,
            unit: TimeUnit::Day,
            direction: Direction::Future,
        })
    );
}

// ===== Weekend references =====

/// "this weekend" and "next weekend" both name a Saturday, so they are only
/// distinguishable by their modifier. They used to produce the *same*
/// `DayReference`, which made them resolve to the same date.
#[test]
fn this_weekend_and_next_weekend_are_different_references() {
    let this = parse_en("this weekend");
    let next = parse_en("next weekend");

    assert_eq!(
        this,
        TimeExpression::Day(DayReference::Weekday {
            day: Weekday::Saturday,
            modifier: Some(WeekdayModifier::This),
        })
    );
    assert_eq!(
        next,
        TimeExpression::Day(DayReference::Weekday {
            day: Weekday::Saturday,
            modifier: Some(WeekdayModifier::NextWeek),
        })
    );
    assert_ne!(
        this, next,
        "`this weekend` and `next weekend` must not collide"
    );
}

/// Sunday is the day the two used to agree on: with `This` unimplemented, both
/// walked forward to the coming Saturday. `This` now looks *back* to the
/// Saturday of the current Monday-to-Sunday week.
#[test]
fn this_and_next_weekend_resolve_to_different_days_when_asked_on_a_sunday() {
    // Offsets from Monday: Monday = 0 ... Saturday = 5, Sunday = 6.
    let sunday = 6;
    let saturday = 5;

    let this = calculate_weekday_offset(sunday, saturday, Some(WeekdayModifier::This));
    let next = calculate_weekday_offset(sunday, saturday, Some(WeekdayModifier::NextWeek));

    assert_eq!(
        this, -1,
        "`this weekend` on a Sunday is yesterday's Saturday"
    );
    assert_eq!(next, 6, "`next weekend` on a Sunday is six days out");
    assert_ne!(this, next);
}

/// `next weekend` is the Saturday of the *following* Monday-to-Sunday week,
/// exactly seven days after `this weekend`, whatever day it is asked on. It
/// used to share `next saturday`'s rule, which made it the same day as `this
/// weekend` from Monday through Friday. Both backends resolve the modifier
/// through `calculate_weekday_offset`, so pinning it here covers both.
#[test]
fn next_weekend_is_a_week_after_this_weekend_on_every_weekday() {
    let saturday = 5;
    for today in 0..7 {
        let this = calculate_weekday_offset(today, saturday, Some(WeekdayModifier::This));
        let next = calculate_weekday_offset(today, saturday, Some(WeekdayModifier::NextWeek));
        assert_eq!(this, saturday - today, "this weekend, asked on day {today}");
        assert_eq!(next, this + 7, "next weekend, asked on day {today}");
    }
    // `next saturday` keeps its own rule: the next Saturday after today.
    assert_eq!(
        calculate_weekday_offset(0, saturday, Some(WeekdayModifier::Next)),
        5
    );
}

/// The unmodified weekday keeps its own rule (the next occurrence, today
/// included), so it must not be confused with either modifier.
#[test]
fn a_bare_weekday_takes_the_next_occurrence_including_today() {
    let sunday = 6;
    assert_eq!(calculate_weekday_offset(sunday, sunday, None), 0);
    assert_eq!(calculate_weekday_offset(sunday, 5, None), 6);
    assert_eq!(
        calculate_weekday_offset(sunday, sunday, Some(WeekdayModifier::Next)),
        7,
        "`next Sunday` asked on a Sunday must not mean today"
    );
    assert_eq!(
        calculate_weekday_offset(sunday, sunday, Some(WeekdayModifier::Last)),
        -7,
        "`last Sunday` asked on a Sunday must not mean today"
    );
}

// ===== "later" vs "later today" =====

/// "later today" is clamped to today; "later" is a plain two-hour offset that
/// may cross midnight. They are different expressions and must stay so — the
/// bug was `later today` parsing as `later` plus ignored input.
#[test]
fn later_today_is_clamped_but_bare_later_is_relative() {
    assert_eq!(parse_en("later today"), TimeExpression::LaterToday);
    assert_eq!(
        parse_en("later"),
        TimeExpression::Relative(RelativeTime {
            amount: 2,
            unit: TimeUnit::Hour,
            direction: Direction::Future,
        })
    );
    assert_ne!(parse_en("later today"), parse_en("later"));
}

// ===== Calendar days rather than durations =====

/// "the day before yesterday" names a calendar day, not "48 hours ago"; it used
/// to parse as a duration, which drifts across a DST transition.
#[test]
fn the_day_before_yesterday_is_a_calendar_day() {
    let expected = TimeExpression::Day(DayReference::DayBeforeYesterday);
    for input in ["the day before yesterday", "day before yesterday"] {
        assert_eq!(parse_en(input), expected, "mismatch for {input:?}");
    }
}

#[test]
fn the_day_after_tomorrow_is_a_calendar_day() {
    let expected = TimeExpression::Day(DayReference::DayAfterTomorrow);
    for input in ["the day after tomorrow", "day after tomorrow"] {
        assert_eq!(parse_en(input), expected, "mismatch for {input:?}");
    }
}

// ===== Timezone offsets =====

/// A negative sub-hour offset has a zero hour field, so the sign lives only on
/// the minutes. Storing hours and minutes separately made `-00:30` inexpressible
/// (it came back as `+00:30`); a single signed minute count fixes it.
#[test]
fn negative_sub_hour_timezone_offsets_keep_their_sign() {
    let TimeExpression::Absolute(AbsoluteTime { timezone, .. }) =
        parse_en("2024-01-15T23:59:00-00:30")
    else {
        panic!("expected an absolute datetime");
    };
    assert_eq!(timezone, Some(Timezone::Offset { total_minutes: -30 }));
}

#[test]
fn timezone_offsets_round_trip_across_the_sign_boundary() {
    let cases = [
        ("2024-01-15T23:59:00-00:30", -30),
        ("2024-01-15T23:59:00+00:30", 30),
        ("2024-01-15T23:59:00-05:30", -330),
        ("2024-01-15T23:59:00+05:45", 345),
    ];
    for (input, total_minutes) in cases {
        let TimeExpression::Absolute(AbsoluteTime { timezone, .. }) = parse_en(input) else {
            panic!("expected an absolute datetime for {input:?}");
        };
        assert_eq!(
            timezone,
            Some(Timezone::Offset { total_minutes }),
            "mismatch for {input:?}"
        );
    }
}

// ===== German capitalisation =====

/// German capitalises the first word of a sentence, so a modifier can arrive
/// capitalised. Matching was ASCII-only case folding, which leaves `Ä` alone
/// and so rejected `Nächsten`. (The weekday *noun* stays case-sensitive by
/// design — `Montag` is a proper noun — so only the modifier varies here.)
#[test]
fn german_modifiers_take_a_sentence_initial_capital_only() {
    let expected = TimeExpression::Day(DayReference::Weekday {
        day: Weekday::Monday,
        modifier: Some(WeekdayModifier::Next),
    });
    for input in ["Nächsten Montag", "nächsten Montag"] {
        assert_eq!(parse_de(input), expected, "mismatch for {input:?}");
    }
    for input in ["NÄCHSTEN Montag", "nÄcHsTeN Montag"] {
        assert!(parse(input, Language::German).is_err(), "{input:?}");
    }
}

/// `nächste` and `letzte` are mirror images; whatever case one accepts, the
/// other must accept too, including uppercased umlauts (`ä` -> `Ä`).
#[test]
fn german_next_and_last_accept_the_same_cases() {
    // The weekday abbreviation is capitalised like its noun (`Mo`, not `MO`).
    for case in ["nächsten Mo", "Nächsten Mo"] {
        assert_eq!(
            parse_de(case),
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: Some(WeekdayModifier::Next),
            }),
            "mismatch for {case:?}"
        );
    }
    for case in ["letzten Mo", "Letzten Mo"] {
        assert_eq!(
            parse_de(case),
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: Some(WeekdayModifier::Last),
            }),
            "mismatch for {case:?}"
        );
    }
    // All-caps fails for both alike (`Ä` uppercased with the rest).
    for case in ["NÄCHSTEN Mo", "LETZTEN Mo"] {
        assert!(parse(case, Language::German).is_err(), "{case:?}");
    }
}

// ===== Diagnostics on non-ASCII input =====

const UMLAUT_FAILURE: &str = "in fünf TageX";

/// Character index of `needle` in `haystack` — the unit a rendered report and
/// `ParseError::position` both speak in, and the one a byte offset is easy to
/// mistake for.
fn char_index_of(haystack: &str, needle: &str) -> usize {
    let byte = haystack.find(needle).expect("needle is present");
    haystack[..byte].chars().count()
}

fn umlaut_parse_error() -> (String, Option<usize>) {
    match parse(UMLAUT_FAILURE, Language::German) {
        Err(TempsError::ParseError {
            message, position, ..
        }) => (message, position),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

/// The renderer indexes its source by character while parser spans are byte
/// offsets. Feeding one to the other silently dropped the underline on any
/// input containing an umlaut, leaving a diagnostic that pointed at nothing.
#[test]
fn a_failure_on_umlaut_input_still_underlines_the_offending_token() {
    let (message, _) = umlaut_parse_error();

    assert!(
        message.contains(UMLAUT_FAILURE),
        "the diagnostic should quote the source line:\n{message}"
    );

    let (source_line, marker_line) = message
        .lines()
        .zip(message.lines().skip(1))
        .find(|(line, _)| line.contains(UMLAUT_FAILURE))
        .expect("the report should show the source line");

    // ariadne draws the pointer as `──┬──` under the span; a plain `^` caret
    // would do just as well. What matters is that *something* points.
    let caret = marker_line
        .chars()
        .position(|c| c == '┬' || c == '^')
        .unwrap_or_else(|| {
            panic!("no caret under the offending token:\n{message}");
        });

    // Both lines carry the same gutter, so character columns line up.
    let token_start = char_index_of(source_line, "TageX");
    let token_end = token_start + "TageX".chars().count();
    assert!(
        (token_start..token_end).contains(&caret),
        "the caret sits at column {caret}, outside the offending token's columns \
         {token_start}..{token_end}:\n{message}"
    );
}

/// The terminal column `byte` of `line` is drawn in, for text whose only
/// zero-width characters are combining marks such as U+0308.
fn display_column(line: &str, byte: usize) -> usize {
    line[..byte]
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{300}'..='\u{36f}'
                    | '\u{1ab0}'..='\u{1aff}'
                    | '\u{1dc0}'..='\u{1dff}'
                    | '\u{20d0}'..='\u{20ff}'
                    | '\u{fe20}'..='\u{fe2f}'
            )
        })
        .count()
}

/// A decomposed (NFD) umlaut is a letter followed by U+0308 COMBINING
/// DIAERESIS, which takes no column of its own. ariadne attaches the pointer
/// from the underline to the message to the label's middle character and draws
/// it as wide as that character, so when the middle of a rejected NFD word was
/// the mark, the `┬` and the `╰` below it were not drawn at all and the
/// message pointed nowhere.
#[test]
fn a_failure_on_a_decomposed_umlaut_still_points_at_the_offending_token() {
    // Each token's middle character is the U+0308.
    for (input, token) in [
        ("in Fu\u{308}nf Tagen", "Fu\u{308}nf"),
        ("in 5 Minu\u{308}ten", "Minu\u{308}ten"),
        ("A\u{308}", "A\u{308}"),
        ("Tu\u{308}r", "Tu\u{308}r"),
    ] {
        let (message, _) = parse_error(input, Language::German);
        let lines: Vec<&str> = message.lines().collect();
        let row = lines
            .iter()
            .position(|line| line.contains(token))
            .unwrap_or_else(|| panic!("{input:?}: no source row:\n{message}"));

        let pointer = lines[row + 1]
            .chars()
            .position(|c| c == '┬')
            .unwrap_or_else(|| panic!("{input:?}: no `┬` under the token:\n{message}"));
        let start = lines[row].find(token).expect("the row holds the token");
        let columns =
            display_column(lines[row], start)..display_column(lines[row], start + token.len());
        assert!(
            columns.contains(&pointer),
            "{input:?}: the pointer is in column {pointer}, the token in {columns:?}:\n{message}"
        );
        assert_eq!(
            lines[row + 2].chars().position(|c| c == '╰'),
            Some(pointer),
            "{input:?}: the pointer must lead down to the message:\n{message}"
        );
    }
}

/// A combining mark with no letter before it is a token of its own, and one
/// that takes no column: a terminal draws it on the character before it. The
/// pointer, drawn as wide as the character it attaches to, used to vanish on
/// such a token, and did so too on a word that began with an `Alphabetic`
/// mark such as U+036F (which is now a token of its own as well). It now sits
/// under the character the mark is drawn on, or, for a mark that begins its
/// line, the one after it, while the header still names the mark's column.
#[test]
fn a_failure_on_a_stray_combining_mark_still_points_at_it() {
    // (input, the byte offset in it of the character the pointer sits under)
    let cases = [
        ("in 5 \u{36f}xy\u{30a}z", 4),
        ("in 5 \u{36f}xy\u{30a}z\u{1ab0}", 4),
        ("in 5 \u{36f}", 4),
        ("5\u{308}", 0),
        ("5\u{36f}\u{36f}", 0),
        ("\u{36f}M\u{301}o\u{308}", 2),
        ("in 5\n\u{308}x", 7),
    ];

    for lang in [Language::English, Language::German] {
        for (input, target) in cases {
            let (message, position) = parse_error(input, lang);
            let lines: Vec<&str> = message.lines().collect();
            // The error's line is the input's last, whole and at the row's end.
            let last_line = input.lines().last().expect("non-empty");
            let row = lines
                .iter()
                .position(|line| line.ends_with(last_line))
                .unwrap_or_else(|| panic!("{lang:?} {input:?}: no source row:\n{message}"));

            // The error is on the first stray mark.
            let mark = input
                .char_indices()
                .find(|&(at, c)| {
                    ('\u{300}'..='\u{36f}').contains(&c)
                        && !input[..at].ends_with(|b: char| b.is_alphabetic())
                })
                .map(|(at, _)| at)
                .expect("the input holds a stray mark");
            assert_eq!(
                position,
                Some(input[..mark].chars().count()),
                "{lang:?} {input:?}:\n{message}"
            );
            let line_start = input.len() - last_line.len();
            let column = input[line_start..mark].chars().count() + 1;
            let line_no = input.lines().count();
            assert!(
                message.contains(&format!("input:{line_no}:{column}")),
                "{lang:?} {input:?}: the header must name the mark's column:\n{message}"
            );

            let row_byte = lines[row].len() - last_line.len() + (target - line_start);
            let expected = display_column(lines[row], row_byte);
            let pointer = lines[row + 1]
                .chars()
                .position(|c| c == '┬')
                .unwrap_or_else(|| panic!("{lang:?} {input:?}: no `┬`:\n{message}"));
            assert_eq!(
                pointer,
                expected,
                "{lang:?} {input:?}: the pointer must sit under {:?}:\n{message}",
                &input[target..]
            );
            assert_eq!(
                lines[row + 2].chars().position(|c| c == '╰'),
                Some(pointer),
                "{lang:?} {input:?}: the pointer must lead down to the message:\n{message}"
            );
        }
    }
}

/// The diagnostic is folded into an error message that callers may log, embed,
/// or compare, so it must not carry terminal colour codes.
#[test]
fn diagnostics_carry_no_ansi_escapes() {
    let (message, _) = umlaut_parse_error();
    assert!(
        !message.contains('\u{1b}'),
        "the rendered diagnostic must be plain text:\n{message:?}"
    );
}

/// `position` is documented as a character position. On `in fünf TageX` the
/// byte offset of the offending token is 9 but its character index is 8, so the
/// two can be told apart.
#[test]
fn parse_error_position_is_a_character_index_not_a_byte_offset() {
    let (_, position) = umlaut_parse_error();

    let byte_offset = UMLAUT_FAILURE.find("TageX").expect("token is present");
    let char_index = char_index_of(UMLAUT_FAILURE, "TageX");
    assert_ne!(
        byte_offset, char_index,
        "this input must contain a multi-byte character for the test to mean anything"
    );

    assert_eq!(position, Some(char_index));
}

// ===== Diagnostic size =====

/// The start of `input`, for a panic message that must not carry a megabyte
/// of it.
fn head(input: &str) -> String {
    input.chars().take(24).collect()
}

/// The report used to echo the whole failing line, underline every character
/// of the failing token and quote that token again, so its message was up to
/// seven times the size of a one-line input. A long line is now cut down to the
/// stretch around the error and a long token is quoted only in part; the full
/// input is still in the error's `input` field.
#[test]
fn a_diagnostic_does_not_grow_with_its_input() {
    const ONE_MIB: usize = 1 << 20;
    // Comfortably above the longest report a short input gets (the English
    // list of expected expressions is most of it), far below any echo.
    const MAX_MESSAGE_BYTES: usize = 2048;

    let inputs = [
        "x".repeat(ONE_MIB),
        "ä".repeat(ONE_MIB / 2),
        "!".repeat(ONE_MIB),
        format!("in {} days", "9".repeat(ONE_MIB)),
        format!("tomorrow{}x", " ".repeat(ONE_MIB)),
        format!("12:  \n  {}30", "x".repeat(ONE_MIB)),
        format!("{}\nin 5 {}", "y".repeat(ONE_MIB), "z".repeat(ONE_MIB)),
        // German once reported every miscased function word, a report each,
        // in quadratic time: 32000 of them took seconds and gave megabytes.
        "UND ".repeat(32_000),
        "Morgen UM ".repeat(16_000),
    ];

    for lang in [Language::English, Language::German] {
        for input in &inputs {
            match parse(input, lang) {
                Err(TempsError::ParseError {
                    message,
                    input: echoed,
                    ..
                }) => {
                    assert!(
                        message.len() <= MAX_MESSAGE_BYTES,
                        "{lang:?} {:?}…: a {} byte input got a {} byte message",
                        head(input),
                        input.len(),
                        message.len()
                    );
                    assert!(echoed == *input, "the error must keep the whole input");
                }
                Err(other) => panic!("{lang:?} {:?}…: not a parse error: {other}", head(input)),
                Ok(_) => panic!("{lang:?} {:?}… parsed", head(input)),
            }
        }
    }
}

/// Cutting a long line down must not cut through a multi-byte character, and
/// the underline must still start under the offending token, with the header
/// naming its line and column in the *original* input.
#[test]
fn a_cut_down_line_still_points_at_the_offending_token() {
    // U+00A0 is whitespace to the lexer, two bytes long and one column wide.
    let nbsp = "\u{a0}".repeat(500);
    let cases = [
        // (input, the offending token's first characters, its line:column,
        // whether the cut leaves out text and so is marked)
        (format!("in{nbsp}5 blargs"), "blargs", "1:505", true),
        // Only blanks are left out, at the front of the error's line.
        (format!("in\n{nbsp}5 blargs"), "blargs", "2:503", false),
        (format!("in 5 {}", "ö".repeat(100_000)), "ööö", "1:6", true),
        (
            format!("in{nbsp}5 {}", "ü".repeat(100_000)),
            "üüü",
            "1:505",
            true,
        ),
    ];

    for (input, needle, location, marked) in &cases {
        let (message, position) = parse_error(input, Language::English);

        assert_eq!(position, Some(char_index_of(input, needle)), "{message}");
        assert!(message.len() <= 2048, "{} bytes:\n{message}", message.len());
        assert_eq!(
            message.contains('…'),
            *marked,
            "a cut is marked if it leaves out text:\n{message}"
        );
        assert!(
            message.contains(&format!("input:{location}")),
            "the header must name {location}:\n{message}"
        );

        // The source row is the first to show the token; the underline row
        // follows it, and both carry the same gutter.
        let lines: Vec<&str> = message.lines().collect();
        let row = lines
            .iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no source row:\n{message}"));
        let token_column = char_index_of(lines[row], needle);
        let underline = lines[row + 1]
            .chars()
            .position(|c| c == '─' || c == '┬')
            .unwrap_or_else(|| panic!("no underline:\n{message}"));
        assert_eq!(
            underline, token_column,
            "the underline starts in column {underline}, the token in {token_column}:\n{message}"
        );
    }
}

/// The line terminator is not part of the line a diagnostic echoes, so it must
/// not count toward the 100 characters a line may have before it is cut down.
/// It used to: a 100-character line followed by `\n`, or a 99-character one
/// followed by `\r\n`, was cut down, unlike the same line at the end of the
/// input.
#[test]
fn the_echo_limit_does_not_count_the_line_terminator() {
    // `in 5 ` and a 95-character word that is no time unit.
    let full = format!("in 5 {}", "q".repeat(95));
    // The same length, but a third of it trailing blanks.
    let blank_tail = format!("in 5 {}{}", "q".repeat(30), " ".repeat(65));

    for line in [&full, &blank_tail] {
        assert_eq!(line.chars().count(), 100);
        let (unterminated, _) = parse_error(line, Language::English);
        assert!(
            unterminated.contains(line.trim_end()),
            "a 100-character line is echoed whole:\n{unterminated}"
        );
        for terminator in ["\n", "\r\n", "\r", "\u{2028}"] {
            let (message, _) = parse_error(&format!("{line}{terminator}x"), Language::English);
            assert_eq!(
                message, unterminated,
                "{terminator:?} must not change how the line before it is echoed"
            );
        }
    }

    // One character more is over the limit, whatever the terminator.
    let long = format!("{full}q");
    for terminator in ["", "\n", "\r\n"] {
        let (message, _) = parse_error(&format!("{long}{terminator}x"), Language::English);
        assert!(
            !message.contains(&full),
            "{terminator:?}: a 101-character line is cut down:\n{message}"
        );
    }
}

/// `…` marks where a cut left text out, and blanks at the end of a line are
/// not text: the echo drops them anyway. A long line that holds nothing but
/// blanks after the stretch kept around the error ends without a `…`.
#[test]
fn a_cut_marks_only_text_it_left_out() {
    // The source row of the report on `input`, and the whole report.
    let source_row = |input: &str| {
        let (message, _) = parse_error(input, Language::English);
        let row = message
            .lines()
            .find(|line| line.contains("blargs"))
            .unwrap_or_else(|| panic!("no source row:\n{message}"))
            .to_string();
        (row, message)
    };

    let line = format!("in 5 blargs{}", " ".repeat(200));
    for rest in ["", "\nx", "\r\nx"] {
        let (row, message) = source_row(&format!("{line}{rest}"));
        assert!(
            row.ends_with("in 5 blargs"),
            "{rest:?}: only blanks were cut, so no `…`:\n{message}"
        );
    }

    // Text after the kept stretch is still marked as cut.
    let (row, message) = source_row(&format!("{line}x"));
    assert!(row.ends_with('…'), "{message}");
}

/// The front of a long line follows the same rule as its back: blanks before
/// the stretch kept around the error are left out without a `…`, and so is a
/// single character, which is kept instead. It used to get a `…` whenever
/// anything at all was left out. The header still names the error's column in
/// the whole line, and the underline still starts under the offending token.
#[test]
fn a_front_cut_marks_only_text_it_left_out() {
    let spaces = |n: usize| " ".repeat(n);
    // (input, what the source row shows after its gutter, the error's column)
    let cases = [
        // Only blanks before the kept stretch.
        (
            format!("{}blargs", spaces(200)),
            format!("{}blargs", spaces(32)),
            201,
        ),
        (
            format!("{}in 5 blargs{}q", spaces(80), spaces(32)),
            format!("{}in 5 blargs{}q", spaces(27), spaces(32)),
            86,
        ),
        // Blanks, then a single character: the character is kept.
        (
            format!("{}in{}5 blargs", spaces(80), spaces(29)),
            format!("in{}5 blargs", spaces(29)),
            114,
        ),
        // A single character only: it is kept.
        (
            format!("in{}5 blargs {}", spaces(29), "q".repeat(80)),
            format!("in{}5 blargs {}…", spaces(29), "q".repeat(31)),
            34,
        ),
        // More than a single character is still marked as cut.
        (
            format!("in{}5 blargs", spaces(100)),
            format!("…{}5 blargs", spaces(30)),
            105,
        ),
    ];

    for (input, shown, column) in &cases {
        let (message, _) = parse_error(input, Language::English);
        let lines: Vec<&str> = message.lines().collect();
        let row = lines
            .iter()
            .position(|line| line.contains("blargs"))
            .unwrap_or_else(|| panic!("no source row:\n{message}"));
        let echoed = lines[row]
            .split_once("│ ")
            .map(|(_, echoed)| echoed)
            .unwrap_or_else(|| panic!("no gutter:\n{message}"));
        assert_eq!(echoed, shown, "{input:?}:\n{message}");
        assert!(
            message.contains(&format!("input:1:{column}")),
            "{input:?}: the header must name 1:{column}:\n{message}"
        );

        let token_column = char_index_of(lines[row], "blargs");
        let underline = lines[row + 1]
            .chars()
            .position(|c| c == '─' || c == '┬')
            .unwrap_or_else(|| panic!("no underline:\n{message}"));
        assert_eq!(underline, token_column, "{input:?}:\n{message}");
    }
}

/// A long token is quoted up to a fixed length and marked as cut.
#[test]
fn a_long_token_is_quoted_only_in_part() {
    let (message, _) = parse_error(&format!("in 5 {}", "ö".repeat(1000)), Language::English);
    assert!(
        message.contains(&format!("found `{}…`", "ö".repeat(32))),
        "{message}"
    );

    // A token that fits is quoted whole.
    let (message, _) = parse_error("in 5 blargs", Language::English);
    assert!(message.contains("found `blargs`"), "{message}");
}

// ===== Tokenizer guarantees =====

/// The parsers used to run over characters, so `word_ci("day")` matched the
/// `day` *inside* `days` and correctness depended on hand-ordering every
/// alternation longest-first. Words are now consumed maximally and compared
/// whole, so ordering cannot matter.
#[test]
fn a_keyword_never_matches_part_of_a_longer_word() {
    assert_eq!(
        lex("days").into_iter().map(|(t, _)| t).collect::<Vec<_>>(),
        vec![Token::Word("days")],
        "`days` must lex as one word"
    );

    let tokens = lex("days");
    let matched = word_ci("day")
        .then_ignore(end())
        .parse(token_stream("days", &tokens))
        .into_result()
        .is_ok();
    assert!(!matched, "the keyword `day` must not match the word `days`");

    let tokens = lex("day");
    let matched = word_ci("day")
        .then_ignore(end())
        .parse(token_stream("day", &tokens))
        .into_result()
        .is_ok();
    assert!(matched, "the keyword `day` must still match the word `day`");
}

/// Whole-word matching also means a keyword cannot be extended by trailing
/// junk: `daysx` is one word and matches no unit.
#[test]
fn trailing_junk_on_a_keyword_is_a_parse_error() {
    for input in ["in 5 daysx", "in 5 dayss", "tomorrowx", "nowish"] {
        assert!(
            parse(input, Language::English).is_err(),
            "{input:?} should not parse"
        );
    }
}

/// Whitespace is a token, not something the lexer throws away: `5 minutes` is a
/// quantity and `5minutes` is not, and the parser can only tell them apart if
/// the gap survives lexing.
#[test]
fn whitespace_separates_a_number_from_its_unit() {
    assert_eq!(
        lex("5 minutes")
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>(),
        vec![Token::Number("5"), Token::Space, Token::Word("minutes")],
    );
    assert_eq!(
        lex("5minutes")
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>(),
        vec![Token::Number("5"), Token::Word("minutes")],
        "the missing gap must be visible to the parser"
    );

    assert!(
        parse("in 5 minutes", Language::English).is_ok(),
        "`in 5 minutes` should parse"
    );
    assert!(
        parse("in 5minutes", Language::English).is_err(),
        "`in 5minutes` should not parse"
    );
}

// ===== Fixed-width fields =====

/// A clock minute or second, and every ISO 8601 field, is written with two
/// digits. They used to share the one-or-two-digit helper a clock hour needs,
/// so `10:5` quietly read as 10:05 (when 10:50 may have been meant) and
/// `2024-1-5` passed as ISO 8601, although ISO 8601 and RFC 3339 fix every
/// field's width and jiff's parser rejects the short form. (chrono's lenient
/// `NaiveDate` parser accepts it, so it is no guide here.) Each row pairs a
/// short field with its two-digit spelling, which must still parse.
#[test]
fn fixed_width_fields_need_both_digits() {
    let clock_times = [
        (Language::English, "10:5", "10:05"),
        (Language::English, "3:5 pm", "3:05 pm"),
        (Language::English, "14:30:5", "14:30:05"),
        (Language::English, "14:3:05", "14:03:05"),
        (
            Language::English,
            "tomorrow at 9:5 am",
            "tomorrow at 9:05 am",
        ),
        (Language::German, "14:5", "14:05"),
        (Language::German, "9:5 Uhr", "9:05 Uhr"),
        (Language::German, "14:30:5 Uhr", "14:30:05 Uhr"),
        (Language::German, "morgen um 14:5", "morgen um 14:05"),
    ];
    // The ISO 8601 grammar is shared, so it is checked in both languages.
    let iso = [
        ("2024-1-5", "2024-01-05"),
        ("2024-1-15", "2024-01-15"),
        ("2024-01-5", "2024-01-05"),
        ("2024-01-15T1:5:5", "2024-01-15T01:05:05"),
        ("2024-01-15T1:30:00", "2024-01-15T01:30:00"),
        ("2024-01-15T14:3:00", "2024-01-15T14:03:00"),
        ("2024-01-15T14:30:5", "2024-01-15T14:30:05"),
        ("2024-01-15 9:30", "2024-01-15 09:30"),
        ("2024-01-15T14:30:00+2", "2024-01-15T14:30:00+02"),
        ("2024-01-15T14:30:00+02:5", "2024-01-15T14:30:00+02:05"),
        ("2024-01-15T14:30:00-5:30", "2024-01-15T14:30:00-05:30"),
    ]
    .into_iter()
    .flat_map(|(short, full)| {
        [
            (Language::English, short, full),
            (Language::German, short, full),
        ]
    });

    for (lang, short, full) in clock_times.into_iter().chain(iso) {
        assert!(
            parse(short, lang).is_err(),
            "[{lang:?}] {short:?} has a one-digit fixed-width field and must not parse, got {:?}",
            parse(short, lang)
        );
        assert!(
            parse(full, lang).is_ok(),
            "[{lang:?}] {full:?} should parse: {:?}",
            parse(full, lang)
        );
    }
}

/// The flip side: a clock hour and the day and month of a dotted or slashed
/// date are *not* fixed-width, so their one-digit forms keep parsing.
#[test]
fn hours_and_date_components_keep_their_one_digit_form() {
    for (lang, input) in [
        (Language::English, "9:30"),
        (Language::English, "3:30 pm"),
        (Language::English, "3 pm"),
        (Language::English, "half past 3"),
        (Language::English, "tomorrow at 9:05 am"),
        (Language::English, "1/1/2023"),
        (Language::English, "1-13-2023"),
        (Language::German, "9:45 Uhr"),
        (Language::German, "morgen um 9:30"),
        (Language::German, "1.12.2023"),
    ] {
        assert!(
            parse(input, lang).is_ok(),
            "[{lang:?}] {input:?} should parse: {:?}",
            parse(input, lang)
        );
    }
}

// ===== Empty input =====

fn parse_error(input: &str, lang: Language) -> (String, Option<usize>) {
    match parse(input, lang) {
        Err(TempsError::ParseError {
            message, position, ..
        }) => (message, position),
        other => panic!("[{lang:?}] expected a parse error for {input:?}, got {other:?}"),
    }
}

/// To the grammar, whitespace-only input *is* empty input: the lexer folds it
/// into one `Space` token and the top-level padding discards it. It used to
/// miss the dedicated empty-input message, because that checked the raw string
/// for `""`, and got the all-alternatives report under a blank source line.
#[test]
fn whitespace_only_input_is_reported_as_empty() {
    for lang in [Language::English, Language::German] {
        let (empty, position) = parse_error("", lang);
        assert_eq!(position, Some(0));
        for input in [" ", "   ", "\t", "\n", " \t\r\n ", "\u{a0}", "\u{3000}"] {
            assert_eq!(
                parse_error(input, lang),
                (empty.clone(), Some(0)),
                "[{lang:?}] {input:?} should get the empty-input message"
            );
        }

        // Only input with nothing *but* whitespace counts as empty.
        let (message, _) = parse_error(" x ", lang);
        assert_ne!(message, empty, "[{lang:?}] ` x ` is not empty input");
    }
}

/// The empty-input message suggests what to type instead, so every example it
/// names must parse in the language the caller chose. German callers used to
/// be offered `now` and `in 5 minutes`, both of which the German grammar
/// rejects.
#[test]
fn the_empty_input_hint_only_suggests_inputs_that_parse() {
    for lang in [Language::English, Language::German] {
        let (message, _) = parse_error("", lang);
        let examples: Vec<&str> = message.split('`').skip(1).step_by(2).collect();
        assert!(
            !examples.is_empty(),
            "[{lang:?}] the hint should name examples in backticks: {message}"
        );
        for example in examples {
            assert!(
                parse(example, lang).is_ok(),
                "[{lang:?}] the empty-input hint suggests {example:?}, which does not parse: \
                 {message}"
            );
        }
    }

    let (german, _) = parse_error("", Language::German);
    assert!(german.contains("`jetzt`"), "{german}");
}

// ===== German noun capitalisation diagnostics =====

/// German nouns are matched case-sensitively by design, so `montag` stays an
/// error — but it used to get exactly the error a nonsense word gets
/// ("expected Wochentag, found `montag`"), hiding that only the capital letter
/// was wrong.
#[test]
fn a_miscased_german_noun_is_rejected_with_a_capitalisation_hint() {
    for (input, noun) in [
        ("nächsten montag", "Montag"),
        ("letzten FREITAG", "Freitag"),
        ("montag", "Montag"),
        ("MONTAG", "Montag"),
        ("sonntag um 10:00", "Sonntag"),
        ("in 5 minuten", "Minuten"),
        ("vor 2 tagen", "Tagen"),
        ("in 3 STUNDEN", "Stunden"),
        ("in einer woche", "Woche"),
        ("vor einem jahr", "Jahr"),
        ("in 30 sekunden", "Sekunden"),
    ] {
        let (message, _) = parse_error(input, Language::German);
        let hint = format!("German nouns are capitalised; write `{noun}`");
        assert!(
            message.contains(&hint),
            "{input:?} should carry the hint {hint:?}:\n{message}"
        );
    }
}

/// The hint is for real nouns only. A word that is no noun in any case keeps
/// the plain category diagnostic, and correctly cased nouns and
/// abbreviations still parse.
#[test]
fn the_capitalisation_hint_changes_no_verdict() {
    for input in ["nächsten Blah", "in 5 Blah", "nächsten Montg", "blah"] {
        let (message, _) = parse_error(input, Language::German);
        assert!(
            !message.contains("capitalised"),
            "{input:?} is no miscased noun:\n{message}"
        );
    }

    for input in [
        "nächsten Montag",
        "Montag",
        "nächsten Mo",
        "in 5 Minuten",
        "in 5 Min",
        "vor 2 Tagen",
        "in 3 Std",
    ] {
        assert!(
            parse(input, Language::German).is_ok(),
            "{input:?} should parse"
        );
    }

    // English has no case rule, so it is untouched.
    assert!(parse("next MONDAY", Language::English).is_ok());
}

// ===== Validation errors keep their own message =====

/// A value that has the right shape but is out of range — Feb 30, hour 24, a
/// 13 o'clock `pm` — is reported as such, at the start of the offending
/// value. The check used to fail the whole alternative, so the error that
/// survived was some sibling rule's "expected whitespace, found `-`".
#[test]
fn an_out_of_range_value_is_reported_as_invalid_not_as_unexpected() {
    for (input, lang, reason, position) in [
        ("2024-02-30", Language::English, "invalid calendar date", 0),
        ("2024-13-01", Language::German, "invalid calendar date", 0),
        ("24:00", Language::English, "invalid time", 0),
        ("12:60", Language::English, "invalid time", 0),
        ("13:00 pm", Language::English, "invalid time", 0),
        ("0 am", Language::English, "invalid time", 0),
        ("31/02/2024", Language::English, "invalid calendar date", 0),
        ("30.02.2024", Language::German, "invalid calendar date", 0),
        ("25:00", Language::German, "invalid time", 0),
        ("tomorrow at 25:00", Language::English, "invalid time", 12),
        (
            "tomorrow at 13:00 pm",
            Language::English,
            "invalid time",
            12,
        ),
        ("morgen um 25:00", Language::German, "invalid time", 10),
        ("half past 25", Language::English, "hour must be 0-23", 10),
    ] {
        let (message, pos) = parse_error(input, lang);
        assert!(
            message.contains(reason) && !message.contains("expected"),
            "{input:?} should say {reason:?}:\n{message}"
        );
        assert_eq!(pos, Some(position), "position for {input:?}");
    }
}

/// An integer too large for an `i64` says so. The label on the number rule
/// used to turn the overflow into "expected number, found end of input".
#[test]
fn an_overlong_number_is_reported_as_too_large() {
    for (input, lang) in [
        ("in 9223372036854775808 seconds", Language::English),
        ("in 9223372036854775808 Sekunden", Language::German),
    ] {
        let (message, pos) = parse_error(input, lang);
        assert!(
            message.contains("number too large") && !message.contains("end of input"),
            "{input:?}:\n{message}"
        );
        assert_eq!(pos, Some(3), "position for {input:?}");
    }
}

/// Every rule a diagnostic can name has a label: no "expected something
/// else", and whitespace is listed once, not as both `'whitespace'` and
/// `whitespace`.
#[test]
fn diagnostics_name_what_they_expected() {
    for (input, lang, expected) in [
        (
            "tomorrow at x",
            Language::English,
            "expected time of day, found `x`",
        ),
        (
            "morgen um x",
            Language::German,
            "expected Uhrzeit, found `x`",
        ),
        (
            "3:30x",
            Language::English,
            "expected one of ':', whitespace, am/pm or end of input, found `x`",
        ),
    ] {
        let (message, _) = parse_error(input, lang);
        assert!(message.contains(expected), "{input:?}:\n{message}");
        assert!(!message.contains("something else"), "{input:?}:\n{message}");
        assert!(!message.contains("'whitespace'"), "{input:?}:\n{message}");
    }
}

/// Terminal control sequences and bidi overrides in the input are echoed as
/// U+FFFD, one for one so the underline stays under the right column. The
/// error's `input` field keeps the original text.
#[test]
fn control_characters_in_the_input_are_not_echoed_raw() {
    let input = "\u{1b}]0;pwned\u{7}\u{1b}[2J\u{202e}now";
    let err = parse(input, Language::English).expect_err("not a time expression");
    let rendered = err.to_string();
    for c in ['\u{1b}', '\u{7}', '\u{202e}'] {
        assert!(!rendered.contains(c), "{c:?} echoed raw:\n{rendered}");
    }
    assert!(rendered.contains("\u{fffd}]0;pwned\u{fffd}\u{fffd}[2J\u{fffd}now"));
    assert!(rendered.contains("found `\u{fffd}`"), "{rendered}");
    for invisible in [
        '\u{feff}',
        '\u{200b}',
        '\u{200d}',
        '\u{200f}',
        '\u{61c}',
        '\u{ad}',
        '\u{e0041}',
        '\u{fe0f}',
        '\u{3164}',
        '\u{fff9}',
    ] {
        let input = format!("a{invisible}b x");
        let rendered = parse(&input, Language::English)
            .expect_err("not a time expression")
            .to_string();
        assert!(
            !rendered.contains(invisible),
            "{invisible:?} echoed raw:\n{rendered}"
        );
    }
    match err {
        TempsError::ParseError {
            input: stored,
            position,
            ..
        } => {
            assert_eq!(stored, input);
            assert_eq!(position, Some(0));
        }
        other => panic!("unexpected error {other:?}"),
    }

    // The replacement is one column wide, so the caret lands right under it.
    let (message, pos) = parse_error("tomorrow at \u{1b}[31m", Language::English);
    assert_eq!(pos, Some(12));
    let mut lines = message.lines().skip_while(|l| !l.contains("[31m"));
    let source_line = lines.next().expect("source line");
    let caret_line = lines.next().expect("underline");
    let column = |line: &str, c: char| line.chars().position(|x| x == c);
    assert_eq!(
        column(source_line, '\u{fffd}'),
        column(caret_line, '┬'),
        "{message}"
    );
}

// ===== Non-digit times after `at` =====

/// Every clock time that parses on its own also follows `at`.
#[test]
fn named_and_fractional_times_follow_at() {
    for (input, hour, minute) in [
        ("tomorrow at noon", 12, 0),
        ("today at midnight", 0, 0),
        ("tomorrow at teatime", 16, 0),
        ("tomorrow at half past 3", 15, 30),
        ("next monday at quarter to 9", 8, 45),
    ] {
        match parse_en(input) {
            TimeExpression::DayTime(dt) => {
                assert_eq!((dt.time.hour, dt.time.minute), (hour, minute), "{input:?}");
            }
            other => panic!("{input:?} parsed as {other:?}"),
        }
    }
}
