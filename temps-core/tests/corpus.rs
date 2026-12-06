//! Whole-surface behaviour corpus.
//!
//! `all_tests.rs` and `regressions.rs` assert things somebody thought to assert.
//! This test asserts everything else: every phrase in
//! `tests/data/parser_corpus.tsv` is parsed in both languages and compared
//! against a recorded expectation, so any change in what a phrase *means* —
//! including phrases no hand-written test mentions — shows up as a diff instead
//! of as silence. It is the net that proved a full parser rewrite
//! behaviour-preserving.
//!
//! Expectations are the `Debug` rendering of the returned `TimeExpression`, or
//! the literal `ERR` for a parse failure. `Debug` is deliberate: it pins the
//! whole value, and a failing line reads as a diff.
//!
//! # Regenerating the expectations
//!
//! Only when a behaviour change is *intended*, and never to make a red test
//! green:
//!
//! ```text
//! TEMPS_BLESS_CORPUS=1 just test
//! ```
//!
//! That rewrites the third column of the data file from the current parser,
//! leaving the phrase list and the header comment alone, and fails the test so
//! the run cannot be mistaken for a pass. Review the resulting diff line by
//! line — each changed line is a phrase whose meaning changed.

use std::fmt::Write as _;
use temps_core::{Language, parse};

const CORPUS: &str = include_str!("data/parser_corpus.tsv");
const CORPUS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/parser_corpus.tsv");
const BLESS_VAR: &str = "TEMPS_BLESS_CORPUS";

/// One recorded expectation: which language, which phrase, what it meant.
struct Case<'a> {
    /// 1-based line number in the data file, for pointing a human at the row.
    line: usize,
    lang: Language,
    lang_tag: &'a str,
    input: &'a str,
    expected: &'a str,
}

fn cases() -> Vec<Case<'static>> {
    CORPUS
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.starts_with('#') && !line.trim().is_empty())
        .map(|(index, line)| {
            let number = index + 1;
            let mut fields = line.split('\t');
            let (Some(tag), Some(input), Some(expected), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                panic!(
                    "{CORPUS_PATH}:{number}: expected exactly three tab-separated fields \
                     `<lang>\\t<phrase>\\t<expectation>`, got: {line:?}"
                );
            };
            let lang = match tag {
                "en" => Language::English,
                "de" => Language::German,
                other => panic!("{CORPUS_PATH}:{number}: unknown language tag {other:?}"),
            };
            Case {
                line: number,
                lang,
                lang_tag: tag,
                input,
                expected,
            }
        })
        .collect()
}

/// What the parser says today, in the data file's own notation.
fn actual(case: &Case<'_>) -> String {
    match parse(case.input, case.lang) {
        Ok(expression) => format!("{expression:?}"),
        Err(_) => "ERR".to_string(),
    }
}

#[test]
fn corpus_of_phrases_parses_to_its_recorded_meaning() {
    let cases = cases();
    assert!(
        cases.len() > 2000,
        "the corpus lost most of its rows ({} left) — did the data file get truncated?",
        cases.len()
    );

    if std::env::var_os(BLESS_VAR).is_some() {
        bless(&cases);
        return;
    }

    let mut failures = Vec::new();
    for case in &cases {
        let actual = actual(case);
        if actual != case.expected {
            failures.push(format!(
                "{}:{}: [{}] {:?}\n     expected: {}\n       actual: {}",
                CORPUS_PATH, case.line, case.lang_tag, case.input, case.expected, actual
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {} corpus phrases changed meaning:\n\n{}\n\n\
         If these changes are intended, regenerate with `{BLESS_VAR}=1 just test` \
         and review the diff line by line.",
        failures.len(),
        cases.len(),
        failures.join("\n\n"),
    );
}

/// Every variant of [`TimeExpression`](temps_core::TimeExpression),
/// [`DayReference`](temps_core::DayReference) and
/// [`WeekdayModifier`](temps_core::WeekdayModifier) a language produces is
/// pinned by at least three rows of that language, so a change to any one of
/// them shows up here.
#[test]
fn corpus_pins_every_variant_in_every_language_that_has_it() {
    const BOTH: &[&str] = &["en", "de"];
    const GERMAN: &[&str] = &["de"];
    // A variant, how its `Debug` rendering is recognised, and the languages
    // that produce it.
    let expression = |name: &'static str| {
        move |expected: &str| {
            expected == name
                || expected.starts_with(&format!("{name}("))
                || expected.starts_with(&format!("{name} {{"))
        }
    };
    let day = |name: &'static str| {
        move |expected: &str| {
            [format!("Day({name}"), format!("day: {name}")]
                .iter()
                .any(|form| {
                    expected.match_indices(form.as_str()).any(|(at, _)| {
                        !expected[at + form.len()..]
                            .starts_with(|c: char| c.is_ascii_alphanumeric())
                    })
                })
        }
    };
    let modifier = |name: &'static str| {
        move |expected: &str| {
            let form = format!("Some({name}");
            expected.match_indices(form.as_str()).any(|(at, _)| {
                !expected[at + form.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
            })
        }
    };
    type Matcher = Box<dyn Fn(&str) -> bool>;
    let mut variants: Vec<(String, Matcher, &[&str])> = Vec::new();
    for name in [
        "Now",
        "Relative",
        "Absolute",
        "Day",
        "Time",
        "Date",
        "DayTime",
        "LaterToday",
        "TwelveHourTime",
        "TwelveHourToday",
        "RelativeSum",
        "YearlessDate",
    ] {
        variants.push((
            format!("TimeExpression::{name}"),
            Box::new(expression(name)),
            BOTH,
        ));
    }
    for (name, languages) in [
        ("Today", BOTH),
        ("Yesterday", BOTH),
        ("Tomorrow", BOTH),
        ("DayBeforeYesterday", BOTH),
        ("DayAfterTomorrow", BOTH),
        ("Weekday", BOTH),
        ("DaysFromToday", GERMAN),
        ("AfterNight", GERMAN),
    ] {
        variants.push((
            format!("DayReference::{name}"),
            Box::new(day(name)),
            languages,
        ));
    }
    for (name, languages) in [
        ("Last", BOTH),
        ("Next", BOTH),
        ("This", BOTH),
        ("NextWeek", BOTH),
        ("AfterNext", GERMAN),
        ("LastWeek", BOTH),
        ("WeekAfterNext", GERMAN),
        ("BeforeLast", GERMAN),
        ("InWeeks", GERMAN),
        ("WeekBeforeLast", GERMAN),
        ("WeeksAhead", GERMAN),
        ("AfterNight", BOTH),
    ] {
        variants.push((
            format!("WeekdayModifier::{name}"),
            Box::new(modifier(name)),
            languages,
        ));
    }

    let cases = cases();
    let mut thin = Vec::new();
    for (variant, matches, languages) in &variants {
        for &language in *languages {
            let rows = cases
                .iter()
                .filter(|case| case.lang_tag == language && matches(case.expected))
                .count();
            if rows < 3 {
                thin.push(format!("{variant} in [{language}]: {rows} row(s)"));
            }
        }
    }
    assert!(
        thin.is_empty(),
        "variants pinned by fewer than three corpus rows:\n{}",
        thin.join("\n")
    );
}

/// Rewrite the expectations in place, then fail so a blessing run is never
/// mistaken for a passing one.
fn bless(cases: &[Case<'_>]) {
    let mut fresh: Vec<Option<String>> = vec![None; CORPUS.lines().count()];
    let mut changed = 0usize;
    for case in cases {
        let actual = actual(case);
        if actual != case.expected {
            changed += 1;
        }
        fresh[case.line - 1] = Some(format!("{}\t{}\t{}", case.lang_tag, case.input, actual));
    }

    let mut out = String::with_capacity(CORPUS.len());
    for (index, original) in CORPUS.lines().enumerate() {
        let line = fresh[index].as_deref().unwrap_or(original);
        let _ = writeln!(out, "{line}");
    }
    std::fs::write(CORPUS_PATH, out).expect("failed to rewrite the corpus data file");

    panic!(
        "blessed {changed} changed expectation(s) into {CORPUS_PATH}. \
         Review the diff, then re-run without {BLESS_VAR} to confirm it is green."
    );
}
