use temps_core::*;

// ===== Parsing Tests =====

#[test]
fn test_parse_with_different_languages() {
    // Test English
    let result = parse("now", Language::English).unwrap();
    assert_eq!(result, TimeExpression::Now);

    // Test German
    let result = parse("jetzt", Language::German).unwrap();
    assert_eq!(result, TimeExpression::Now);
}

#[test]
fn test_time_units() {
    let test_cases = vec![
        ("in 5 seconds", TimeUnit::Second, 5, Direction::Future),
        ("2 minutes ago", TimeUnit::Minute, 2, Direction::Past),
        ("in 3 hours", TimeUnit::Hour, 3, Direction::Future),
        ("4 days ago", TimeUnit::Day, 4, Direction::Past),
        ("in 2 weeks", TimeUnit::Week, 2, Direction::Future),
        ("3 months ago", TimeUnit::Month, 3, Direction::Past),
        ("in 1 year", TimeUnit::Year, 1, Direction::Future),
    ];

    for (input, expected_unit, expected_amount, expected_direction) in test_cases {
        let result = parse(input, Language::English).unwrap();
        match result {
            TimeExpression::Relative(rel) => {
                assert_eq!(rel.unit, expected_unit);
                assert_eq!(rel.amount, expected_amount);
                assert_eq!(rel.direction, expected_direction);
            }
            _ => panic!("Expected relative time expression"),
        }
    }
}

#[test]
fn test_language_specific_expressions() {
    // Test some common expressions
    let test_cases = vec![
        (
            "1 day ago",
            Language::English,
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Past,
            }),
        ),
        (
            "in 1 day",
            Language::English,
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Future,
            }),
        ),
        (
            "vor 1 Tag",
            Language::German,
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Past,
            }),
        ),
        (
            "in 1 Tag",
            Language::German,
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Future,
            }),
        ),
    ];

    for (input, lang, expected) in test_cases {
        let result = parse(input, lang).unwrap();
        assert_eq!(result, expected);
    }
}

#[test]
fn test_invalid_language_expressions() {
    // Try parsing German with English parser
    let result = parse("jetzt", Language::English);
    assert!(result.is_err());

    // Try parsing English with German parser
    let result = parse("now", Language::German);
    assert!(result.is_err());
}

// ===== Number Parsing Tests =====

#[test]
fn test_english_one_variations() {
    let test_cases = vec![
        "one second ago",
        "a second ago",
        "an hour ago",
        "one hour ago",
    ];

    for input in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let expr = result.unwrap();
        if let TimeExpression::Relative(rel) = expr {
            assert_eq!(rel.amount, 1, "Expected amount 1 for: {input}");
        } else {
            panic!("Expected relative time expression for: {input}");
        }
    }
}

#[test]
fn test_german_one_variations() {
    let test_cases = vec![
        ("vor einem Tag", TimeUnit::Day),
        ("vor einer Woche", TimeUnit::Week),
        ("vor einem Monat", TimeUnit::Month),
        ("vor einem Jahr", TimeUnit::Year),
        ("vor einer Stunde", TimeUnit::Hour),
        ("vor einer Minute", TimeUnit::Minute),
        ("vor einer Sekunde", TimeUnit::Second),
    ];

    for (input, expected_unit) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let expr = result.unwrap();
        if let TimeExpression::Relative(rel) = expr {
            assert_eq!(rel.amount, 1, "Expected amount 1 for: {input}");
            assert_eq!(rel.unit, expected_unit, "Wrong unit for: {input}");
            assert_eq!(rel.direction, Direction::Past);
        } else {
            panic!("Expected relative time expression for: {input}");
        }
    }
}

#[test]
fn test_mixed_case() {
    let test_cases = vec![
        ("NOW", Language::English),
        ("Now", Language::English),
        ("Jetzt", Language::German),
    ];

    for (input, lang) in test_cases {
        let result = parse(input, lang);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let expr = result.unwrap();
        assert_eq!(expr, TimeExpression::Now);
    }
    // German is strict about case: a capital to start the sentence, not all-caps.
    assert!(parse("JETZT", Language::German).is_err());
}

// ===== Comprehensive Expression Parsing Tests =====

#[test]
fn test_parsing_english_expressions() {
    // Test that all English expressions parse correctly
    let test_cases = vec![
        ("now", TimeExpression::Now),
        (
            "in 5 seconds",
            TimeExpression::Relative(RelativeTime {
                amount: 5,
                unit: TimeUnit::Second,
                direction: Direction::Future,
            }),
        ),
        (
            "2 minutes ago",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Minute,
                direction: Direction::Past,
            }),
        ),
        (
            "in an hour",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        ),
        (
            "a day ago",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Past,
            }),
        ),
        (
            "in one week",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Week,
                direction: Direction::Future,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_parsing_german_expressions() {
    // Test that all German expressions parse correctly
    let test_cases = vec![
        ("jetzt", TimeExpression::Now),
        (
            "in 5 Sekunden",
            TimeExpression::Relative(RelativeTime {
                amount: 5,
                unit: TimeUnit::Second,
                direction: Direction::Future,
            }),
        ),
        (
            "vor 2 Minuten",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Minute,
                direction: Direction::Past,
            }),
        ),
        (
            "in einer Stunde",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        ),
        (
            "vor einem Tag",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Day,
                direction: Direction::Past,
            }),
        ),
        (
            "in einer Woche",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Week,
                direction: Direction::Future,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_articles_parsing() {
    // Test that "a", "an", "one" all parse to 1
    let articles = vec!["a", "an", "one"];

    for article in articles {
        let input = format!("in {article} hour");
        let result = parse(&input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");

        let expr = result.unwrap();
        if let TimeExpression::Relative(rel) = expr {
            assert_eq!(
                rel.amount, 1,
                "Article '{article}' should parse to amount 1"
            );
        } else {
            panic!("Expected relative time expression for: {input}");
        }
    }
}

#[test]
fn test_iso_datetime_parsing() {
    let test_cases = vec![
        // Basic date
        "2024-01-15",
        // Leap day
        "2024-02-29",
        // Date with time
        "2024-01-15T14:30:00",
        // Date with time and timezone
        "2024-01-15T14:30:00Z",
        "2024-01-15T14:30:00+02:00",
        "2024-01-15T14:30:00-05:00",
        // With fractional seconds
        "2024-01-15T14:30:00.123Z",
        // Space separator instead of T
        "2024-01-15 14:30:00",
    ];

    for input in test_cases {
        // Test English parser
        let result = parse(input, Language::English);
        assert!(
            result.is_ok(),
            "Failed to parse '{input}' with English parser"
        );
        let expr = result.unwrap();

        if let TimeExpression::Absolute(abs) = expr {
            // Verify the parsed components match the input
            match input {
                "2024-01-15" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, None);
                }
                "2024-02-29" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 2);
                    assert_eq!(abs.day, 29);
                    assert_eq!(abs.hour, None);
                }
                "2024-01-15T14:30:00" | "2024-01-15 14:30:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                }
                "2024-01-15T14:30:00Z" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(abs.timezone, Some(crate::Timezone::Utc));
                }
                "2024-01-15T14:30:00+02:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(
                        abs.timezone,
                        Some(crate::Timezone::Offset { total_minutes: 120 })
                    );
                }
                "2024-01-15T14:30:00-05:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(
                        abs.timezone,
                        Some(crate::Timezone::Offset {
                            total_minutes: -300
                        })
                    );
                }
                "2024-01-15T14:30:00.123Z" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(abs.nanosecond, Some(123000000)); // .123 seconds = 123 million nanoseconds
                    assert_eq!(abs.timezone, Some(crate::Timezone::Utc));
                }
                _ => panic!("Unhandled test case: {input}"),
            }
        } else {
            panic!("Expected absolute time expression for: {input}");
        }

        // Test German parser
        let result = parse(input, Language::German);
        assert!(
            result.is_ok(),
            "Failed to parse '{input}' with German parser"
        );
        let expr = result.unwrap();

        if let TimeExpression::Absolute(abs) = expr {
            // Verify the parsed components match the input
            match input {
                "2024-01-15" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, None);
                }
                "2024-02-29" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 2);
                    assert_eq!(abs.day, 29);
                    assert_eq!(abs.hour, None);
                }
                "2024-01-15T14:30:00" | "2024-01-15 14:30:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                }
                "2024-01-15T14:30:00Z" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(abs.timezone, Some(crate::Timezone::Utc));
                }
                "2024-01-15T14:30:00+02:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(
                        abs.timezone,
                        Some(crate::Timezone::Offset { total_minutes: 120 })
                    );
                }
                "2024-01-15T14:30:00-05:00" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(
                        abs.timezone,
                        Some(crate::Timezone::Offset {
                            total_minutes: -300
                        })
                    );
                }
                "2024-01-15T14:30:00.123Z" => {
                    assert_eq!(abs.year, 2024);
                    assert_eq!(abs.month, 1);
                    assert_eq!(abs.day, 15);
                    assert_eq!(abs.hour, Some(14));
                    assert_eq!(abs.minute, Some(30));
                    assert_eq!(abs.second, Some(0));
                    assert_eq!(abs.nanosecond, Some(123000000)); // .123 seconds = 123 million nanoseconds
                    assert_eq!(abs.timezone, Some(crate::Timezone::Utc));
                }
                _ => panic!("Unhandled test case: {input}"),
            }
        } else {
            panic!("Expected absolute time expression for: {input}");
        }
    }
}

#[test]
fn test_parser_accepts_negative_sub_hour_offset() {
    // RFC 3339 permits offsets between -00:01 and -00:59; the sign has to live
    // on the offset as a whole, not on its hour component.
    let parsed = parse("2024-01-15T23:59:00-00:30", Language::English).unwrap();
    match parsed {
        TimeExpression::Absolute(abs) => assert_eq!(
            abs.timezone,
            Some(crate::Timezone::Offset { total_minutes: -30 })
        ),
        other => panic!("expected an absolute datetime, got {other:?}"),
    }
}

#[test]
fn test_parser_rejects_invalid_iso_datetime_components() {
    let test_cases = vec![
        "2023-02-29",
        "2024-02-30",
        "2024-13-01",
        "2024-01-32",
        "2024-01-15T24:00:00",
        "2024-01-15T23:60:00",
        "2024-01-15T23:59:60",
        "2024-01-15T23:59:00+14:30",
        "2024-01-15T23:59:00-12:30",
    ];

    for input in test_cases {
        assert!(
            parse(input, Language::English).is_err(),
            "Invalid ISO datetime parsed successfully with English parser: {input}"
        );
        assert!(
            parse(input, Language::German).is_err(),
            "Invalid ISO datetime parsed successfully with German parser: {input}"
        );
    }
}

#[test]
fn test_timezone_offset_seconds_preserve_negative_minutes() {
    assert_eq!(time_utils::calculate_timezone_offset_seconds(330), 19_800);
    assert_eq!(time_utils::calculate_timezone_offset_seconds(-330), -19_800);
    // A negative sub-hour offset keeps its sign, which a split hour/minute
    // pair could not represent.
    assert_eq!(time_utils::calculate_timezone_offset_seconds(-30), -1_800);
}

#[test]
fn test_german_articles_parsing() {
    // Test German articles
    let test_cases = vec![
        ("in einem Tag", TimeUnit::Day),
        ("in einer Woche", TimeUnit::Week),
        ("in einem Monat", TimeUnit::Month),
        ("in einem Jahr", TimeUnit::Year),
    ];

    for (input, expected_unit) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");

        let expr = result.unwrap();
        if let TimeExpression::Relative(rel) = expr {
            assert_eq!(rel.amount, 1, "German article should parse to amount 1");
            assert_eq!(rel.unit, expected_unit, "Unexpected unit for: {input}");
        } else {
            panic!("Expected relative time expression for: {input}");
        }
    }
}

#[test]
fn test_parsing_with_specific_context() {
    // This test shows that parsing is deterministic and doesn't need time mocking
    let test_cases = vec![
        ("now", Language::English, TimeExpression::Now),
        ("jetzt", Language::German, TimeExpression::Now),
    ];

    for (input, lang, expected) in test_cases {
        let result = parse(input, lang).unwrap();
        assert_eq!(result, expected);
    }
}

#[test]
fn test_time_parsing_english() {
    let test_cases = vec![
        (
            "3:30 pm",
            Time {
                hour: 3,
                minute: 30,
                second: 0,
                meridiem: Some(Meridiem::PM),
            },
        ),
        (
            "10:15 am",
            Time {
                hour: 10,
                minute: 15,
                second: 0,
                meridiem: Some(Meridiem::AM),
            },
        ),
        (
            "12:00 pm",
            Time {
                hour: 12,
                minute: 0,
                second: 0,
                meridiem: Some(Meridiem::PM),
            },
        ),
        (
            "12:00 am",
            Time {
                hour: 12,
                minute: 0,
                second: 0,
                meridiem: Some(Meridiem::AM),
            },
        ),
        (
            "14:30",
            Time {
                hour: 14,
                minute: 30,
                second: 0,
                meridiem: None,
            },
        ),
        (
            "09:45:30",
            Time {
                hour: 9,
                minute: 45,
                second: 30,
                meridiem: None,
            },
        ),
        (
            "3:30pm",
            Time {
                hour: 3,
                minute: 30,
                second: 0,
                meridiem: Some(Meridiem::PM),
            },
        ),
        (
            "3pm",
            Time {
                hour: 3,
                minute: 0,
                second: 0,
                meridiem: Some(Meridiem::PM),
            },
        ),
        (
            "12am",
            Time {
                hour: 12,
                minute: 0,
                second: 0,
                meridiem: Some(Meridiem::AM),
            },
        ),
    ];

    for (input, expected_time) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        if let TimeExpression::Time(time) = parsed {
            assert_eq!(time, expected_time, "Mismatch for input: {input}");
        } else {
            panic!("Expected Time expression for: {input}");
        }
    }
}

#[test]
fn test_parser_rejects_invalid_time_components() {
    let english_test_cases = vec![
        "24:00",
        "23:60",
        "23:59:60",
        "0:30 pm",
        "13:00 pm",
        "tomorrow at 24:00",
        "tomorrow at 13:00 pm",
    ];

    for input in english_test_cases {
        assert!(
            parse(input, Language::English).is_err(),
            "Invalid English time parsed successfully: {input}"
        );
    }

    let german_test_cases = vec!["24:00", "23:60", "23:59:60", "morgen um 24:00"];

    for input in german_test_cases {
        assert!(
            parse(input, Language::German).is_err(),
            "Invalid German time parsed successfully: {input}"
        );
    }
}

#[test]
fn test_day_at_time_english() {
    let test_cases = vec![
        "today at 3:30 pm",
        "yesterday at 3pm",
        "tomorrow at 10:00 am",
        "monday at 14:30",
        "next friday at 9:00 pm",
        "last tuesday at 8:15 am",
    ];

    for input in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert!(
            matches!(parsed, TimeExpression::DayTime(_)),
            "Expected DayTime expression for: {input}"
        );
    }
}

#[test]
fn test_date_format_parsing() {
    let test_cases = vec![
        (
            "15/03/2024",
            StandardDate {
                day: 15,
                month: 3,
                year: 2024,
            },
        ),
        (
            "13-12-2023",
            StandardDate {
                day: 13,
                month: 12,
                year: 2023,
            },
        ),
        (
            "12/13/2023",
            StandardDate {
                day: 13,
                month: 12,
                year: 2023,
            },
        ),
        (
            "15.03.24",
            StandardDate {
                day: 15,
                month: 3,
                year: 2024,
            },
        ),
        (
            "2024/03/15",
            StandardDate {
                day: 15,
                month: 3,
                year: 2024,
            },
        ),
        (
            "31/12/2025",
            StandardDate {
                day: 31,
                month: 12,
                year: 2025,
            },
        ),
    ];

    for (input, expected_date) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        if let TimeExpression::Date(date) = parsed {
            assert_eq!(date, expected_date, "Mismatch for input: {input}");
        } else {
            panic!("Expected Date expression for: {input}");
        }
    }
}

#[test]
fn test_parser_rejects_invalid_english_date_formats() {
    let test_cases = vec![
        "31/04/2024",
        "29/02/2023",
        "15/13/2024",
        "00/03/2024",
        "15/03-2024",
        "15-03/2024",
    ];

    for input in test_cases {
        assert!(
            parse(input, Language::English).is_err(),
            "Invalid English date parsed successfully: {input}"
        );
    }
}

#[test]
fn test_time_parsing_german() {
    let test_cases = vec![
        (
            "14:30",
            Time {
                hour: 14,
                minute: 30,
                second: 0,
                meridiem: None,
            },
        ),
        (
            "09:45 Uhr",
            Time {
                hour: 9,
                minute: 45,
                second: 0,
                meridiem: None,
            },
        ),
        (
            "23:59",
            Time {
                hour: 23,
                minute: 59,
                second: 0,
                meridiem: None,
            },
        ),
    ];

    for (input, expected_time) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        if let TimeExpression::Time(time) = parsed {
            assert_eq!(time, expected_time, "Mismatch for input: {input}");
        } else {
            panic!("Expected Time expression for: {input}");
        }
    }
}

#[test]
fn test_day_at_time_german() {
    let test_cases = vec![
        "heute um 14:30",
        "morgen um 10:00 Uhr",
        "Montag um 15:45",
        "nächsten Freitag um 21:00",
    ];

    for input in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert!(
            matches!(parsed, TimeExpression::DayTime(_)),
            "Expected DayTime expression for: {input}"
        );
    }
}

#[test]
fn test_german_relative_keywords_are_case_insensitive() {
    let test_cases = vec![
        (
            "In 5 Minuten",
            TimeExpression::Relative(RelativeTime {
                amount: 5,
                unit: TimeUnit::Minute,
                direction: Direction::Future,
            }),
        ),
        (
            "Vor 2 Stunden",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Past,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let parsed = parse(input, Language::German).unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_date_format_parsing_german() {
    let test_cases = vec![
        (
            "15.03.2024",
            StandardDate {
                day: 15,
                month: 3,
                year: 2024,
            },
        ),
        (
            "01.12.2023",
            StandardDate {
                day: 1,
                month: 12,
                year: 2023,
            },
        ),
        (
            "31.12.2025",
            StandardDate {
                day: 31,
                month: 12,
                year: 2025,
            },
        ),
    ];

    for (input, expected_date) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        if let TimeExpression::Date(date) = parsed {
            assert_eq!(date, expected_date, "Mismatch for input: {input}");
        } else {
            panic!("Expected Date expression for: {input}");
        }
    }
}

#[test]
fn test_parser_rejects_invalid_german_date_formats() {
    let test_cases = vec!["31.04.2024", "29.02.2023", "15.13.2024", "00.03.2024"];

    for input in test_cases {
        assert!(
            parse(input, Language::German).is_err(),
            "Invalid German date parsed successfully: {input}"
        );
    }
}

#[test]
fn test_day_shortcuts_english() {
    let test_cases = vec![
        ("today", TimeExpression::Day(DayReference::Today)),
        ("tomorrow", TimeExpression::Day(DayReference::Tomorrow)),
        ("yesterday", TimeExpression::Day(DayReference::Yesterday)),
        (
            "day after tomorrow",
            TimeExpression::Day(DayReference::DayAfterTomorrow),
        ),
        ("TODAY", TimeExpression::Day(DayReference::Today)),
        ("Tomorrow", TimeExpression::Day(DayReference::Tomorrow)),
        ("YESTERDAY", TimeExpression::Day(DayReference::Yesterday)),
        (
            "Day After Tomorrow",
            TimeExpression::Day(DayReference::DayAfterTomorrow),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_named_times_english() {
    let test_cases = vec![
        (
            "noon",
            TimeExpression::Time(Time {
                hour: 12,
                minute: 0,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "midnight",
            TimeExpression::Time(Time {
                hour: 0,
                minute: 0,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "NOON",
            TimeExpression::Time(Time {
                hour: 12,
                minute: 0,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "Midnight",
            TimeExpression::Time(Time {
                hour: 0,
                minute: 0,
                second: 0,
                meridiem: None,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_day_shortcuts_german() {
    let test_cases = vec![
        ("heute", TimeExpression::Day(DayReference::Today)),
        ("morgen", TimeExpression::Day(DayReference::Tomorrow)),
        ("gestern", TimeExpression::Day(DayReference::Yesterday)),
        ("Heute", TimeExpression::Day(DayReference::Today)),
        ("Morgen", TimeExpression::Day(DayReference::Tomorrow)),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
    // A sentence-initial capital is fine; all-caps is not.
    for input in ["HEUTE", "GESTERN"] {
        assert!(parse(input, Language::German).is_err(), "{input:?}");
    }
}

#[test]
fn test_weekday_parsing_english() {
    let test_cases = vec![
        (
            "monday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: None,
            }),
        ),
        (
            "tuesday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Tuesday,
                modifier: None,
            }),
        ),
        (
            "wednesday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Wednesday,
                modifier: None,
            }),
        ),
        (
            "thursday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Thursday,
                modifier: None,
            }),
        ),
        (
            "friday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: None,
            }),
        ),
        (
            "saturday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: None,
            }),
        ),
        (
            "sunday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Sunday,
                modifier: None,
            }),
        ),
        // Abbreviations
        (
            "mon",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: None,
            }),
        ),
        (
            "tue",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Tuesday,
                modifier: None,
            }),
        ),
        (
            "wed",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Wednesday,
                modifier: None,
            }),
        ),
        (
            "thu",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Thursday,
                modifier: None,
            }),
        ),
        (
            "fri",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: None,
            }),
        ),
        (
            "sat",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: None,
            }),
        ),
        (
            "sun",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Sunday,
                modifier: None,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_weekday_modifiers_english() {
    let test_cases = vec![
        (
            "next monday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: Some(WeekdayModifier::Next),
            }),
        ),
        (
            "last friday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: Some(WeekdayModifier::Last),
            }),
        ),
        (
            "next sun",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Sunday,
                modifier: Some(WeekdayModifier::Next),
            }),
        ),
        (
            "last wed",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Wednesday,
                modifier: Some(WeekdayModifier::Last),
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_weekday_parsing_german() {
    let test_cases = vec![
        (
            "Montag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: None,
            }),
        ),
        (
            "Dienstag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Tuesday,
                modifier: None,
            }),
        ),
        (
            "Mittwoch",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Wednesday,
                modifier: None,
            }),
        ),
        (
            "Donnerstag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Thursday,
                modifier: None,
            }),
        ),
        (
            "Freitag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: None,
            }),
        ),
        (
            "Samstag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: None,
            }),
        ),
        (
            "Sonntag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Sunday,
                modifier: None,
            }),
        ),
        // Abbreviations
        (
            "Mo",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: None,
            }),
        ),
        (
            "Di",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Tuesday,
                modifier: None,
            }),
        ),
        (
            "Mi",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Wednesday,
                modifier: None,
            }),
        ),
        (
            "Do",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Thursday,
                modifier: None,
            }),
        ),
        (
            "Fr",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: None,
            }),
        ),
        (
            "Sa",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: None,
            }),
        ),
        (
            "So",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Sunday,
                modifier: None,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

#[test]
fn test_weekday_modifiers_german() {
    let test_cases = vec![
        (
            "nächsten Montag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: Some(WeekdayModifier::Next),
            }),
        ),
        (
            "letzten Freitag",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: Some(WeekdayModifier::Last),
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::German);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── Fractional times ──

#[test]
fn test_fractional_times_english() {
    let test_cases = vec![
        (
            "half past 3",
            TimeExpression::TwelveHourTime(Time {
                hour: 3,
                minute: 30,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "half past noon",
            TimeExpression::Time(Time {
                hour: 12,
                minute: 30,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "quarter past 6",
            TimeExpression::TwelveHourTime(Time {
                hour: 6,
                minute: 15,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "quarter to 3",
            TimeExpression::TwelveHourTime(Time {
                hour: 2,
                minute: 45,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "quarter to midnight",
            TimeExpression::Time(Time {
                hour: 23,
                minute: 45,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "quarter to noon",
            TimeExpression::Time(Time {
                hour: 11,
                minute: 45,
                second: 0,
                meridiem: None,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── Number words (couple, few, dozen) ──

#[test]
fn test_number_words_english() {
    let test_cases = vec![
        (
            "in a couple hours",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        ),
        (
            "in a few minutes",
            TimeExpression::Relative(RelativeTime {
                amount: 3,
                unit: TimeUnit::Minute,
                direction: Direction::Future,
            }),
        ),
        (
            "a couple hours ago",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Past,
            }),
        ),
        (
            "a dozen minutes ago",
            TimeExpression::Relative(RelativeTime {
                amount: 12,
                unit: TimeUnit::Minute,
                direction: Direction::Past,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── Part of day: "tomorrow morning", "today afternoon" ──

#[test]
fn test_part_of_day_english() {
    let test_cases = vec![
        (
            "tomorrow morning",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Tomorrow,
                time: Time {
                    hour: 8,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "tomorrow afternoon",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Tomorrow,
                time: Time {
                    hour: 13,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "tomorrow evening",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Tomorrow,
                time: Time {
                    hour: 18,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "today evening",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 18,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── "this" expressions ──

#[test]
fn test_this_expressions_english() {
    let test_cases = vec![
        (
            "this morning",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 8,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "this afternoon",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 13,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "this evening",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 18,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "this night",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 20,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "this Monday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Monday,
                modifier: None,
            }),
        ),
        (
            "this Friday",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Friday,
                modifier: None,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── Weekend references ──

#[test]
fn test_weekend_refs_english() {
    let test_cases = vec![
        (
            "this weekend",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: Some(WeekdayModifier::This),
            }),
        ),
        (
            "next weekend",
            TimeExpression::Day(DayReference::Weekday {
                day: Weekday::Saturday,
                modifier: Some(WeekdayModifier::NextWeek),
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── Standalone expressions: tonight, EOD, teatime, later ──

#[test]
fn test_standalone_expressions_english() {
    let test_cases = vec![
        (
            "tonight",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 20,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "EOD",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 17,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "end of day",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 17,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "end of the day",
            TimeExpression::DayTime(DayTime {
                day: DayReference::Today,
                time: Time {
                    hour: 17,
                    minute: 0,
                    second: 0,
                    meridiem: None,
                },
            }),
        ),
        (
            "teatime",
            TimeExpression::Time(Time {
                hour: 16,
                minute: 0,
                second: 0,
                meridiem: None,
            }),
        ),
        (
            "later",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Hour,
                direction: Direction::Future,
            }),
        ),
        ("later today", TimeExpression::LaterToday),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── "the day after tomorrow" / "the day before yesterday" ──

#[test]
fn test_the_day_expressions_english() {
    let test_cases = vec![
        (
            "the day after tomorrow",
            TimeExpression::Day(DayReference::DayAfterTomorrow),
        ),
        (
            "the day before yesterday",
            TimeExpression::Day(DayReference::DayBeforeYesterday),
        ),
        (
            "day before yesterday",
            TimeExpression::Day(DayReference::DayBeforeYesterday),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── fortnight, a week from now ──

#[test]
fn test_week_fortnight_english() {
    let test_cases = vec![
        (
            "fortnight",
            TimeExpression::Relative(RelativeTime {
                amount: 2,
                unit: TimeUnit::Week,
                direction: Direction::Future,
            }),
        ),
        (
            "a week from now",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Week,
                direction: Direction::Future,
            }),
        ),
        (
            "a week from today",
            TimeExpression::Relative(RelativeTime {
                amount: 1,
                unit: TimeUnit::Week,
                direction: Direction::Future,
            }),
        ),
    ];

    for (input, expected) in test_cases {
        let result = parse(input, Language::English);
        assert!(result.is_ok(), "Failed to parse: {input}");
        let parsed = result.unwrap();
        assert_eq!(parsed, expected, "Mismatch for input: {input}");
    }
}

// ── English forms: clock readings, parts of the day, weeks, dates ──

fn en(input: &str) -> TimeExpression {
    parse(input, Language::English).unwrap_or_else(|e| panic!("{input:?} failed: {e}"))
}

fn clock(hour: u8, minute: u8) -> Time {
    Time {
        hour,
        minute,
        second: 0,
        meridiem: None,
    }
}

fn with_meridiem(hour: u8, meridiem: Meridiem) -> Time {
    Time {
        meridiem: Some(meridiem),
        ..clock(hour, 0)
    }
}

fn on(day: DayReference, time: Time) -> TimeExpression {
    TimeExpression::DayTime(DayTime { day, time })
}

fn weekday(day: Weekday, modifier: Option<WeekdayModifier>) -> DayReference {
    DayReference::Weekday { day, modifier }
}

fn relative(amount: i64, unit: TimeUnit, direction: Direction) -> RelativeTime {
    RelativeTime {
        amount,
        unit,
        direction,
    }
}

#[test]
fn english_clock_readings_depend_on_the_day() {
    use DayReference::{DayAfterTomorrow, Today, Tomorrow};
    use TimeExpression::{Time as At, TwelveHourTime, TwelveHourToday};
    let monday = weekday(Weekday::Monday, None);
    for (input, expected) in [
        // Midnight with a day is the one that ends it.
        ("midnight", At(clock(0, 0))),
        ("today at midnight", on(Tomorrow, clock(0, 0))),
        ("tonight at midnight", on(Tomorrow, clock(0, 0))),
        ("tomorrow at midnight", on(DayAfterTomorrow, clock(0, 0))),
        ("yesterday at midnight", on(Today, clock(0, 0))),
        // Fractions of the hour: 12-hour alone, as `today` reads it after
        // `today`, in the daytime after another day.
        ("half past 3", TwelveHourTime(clock(3, 30))),
        ("quarter past four", TwelveHourTime(clock(4, 15))),
        ("quarter to one", TwelveHourTime(clock(12, 45))),
        ("today at half past 3", TwelveHourToday(clock(3, 30))),
        ("tomorrow at half past 3", on(Tomorrow, clock(15, 30))),
        ("tomorrow at quarter to 9", on(Tomorrow, clock(8, 45))),
        ("half past 3 pm", At(clock(15, 30))),
        ("quarter to 1 am", At(clock(0, 45))),
        // An hour alone after `at`.
        ("today at 9", TwelveHourToday(clock(9, 0))),
        ("tomorrow at 9", on(Tomorrow, clock(9, 0))),
        ("tomorrow at 12", on(Tomorrow, clock(12, 0))),
        ("monday at 5", on(monday, clock(17, 0))),
        (
            "tomorrow at nine pm",
            on(Tomorrow, with_meridiem(9, Meridiem::PM)),
        ),
        // Without `at`, am/pm or a colon.
        ("tomorrow 3pm", on(Tomorrow, with_meridiem(3, Meridiem::PM))),
        (
            "next friday 5pm",
            on(
                weekday(Weekday::Friday, Some(WeekdayModifier::Next)),
                with_meridiem(5, Meridiem::PM),
            ),
        ),
        ("monday 9am", on(monday, with_meridiem(9, Meridiem::AM))),
        ("tomorrow 14:30", on(Tomorrow, clock(14, 30))),
        // Every spelling of am.
        ("3 a.m", At(with_meridiem(3, Meridiem::AM))),
        ("3 a.m.", At(with_meridiem(3, Meridiem::AM))),
        ("3am", At(with_meridiem(3, Meridiem::AM))),
        ("3 A.M.", At(with_meridiem(3, Meridiem::AM))),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

#[test]
fn english_parts_of_the_day_read_the_hour() {
    use DayReference::{DayAfterTomorrow, Today, Tomorrow};
    let friday = weekday(Weekday::Friday, None);
    let after_friday_night = weekday(Weekday::Saturday, Some(WeekdayModifier::AfterNight));
    for (input, expected) in [
        ("tonight", on(Today, clock(20, 0))),
        ("this evening", on(Today, clock(18, 0))),
        ("tonight at 9", on(Today, clock(21, 0))),
        ("tonight at 5", on(Today, clock(17, 0))),
        ("tonight at 2", TimeExpression::Time(clock(2, 0))),
        ("tonight at 12", on(Tomorrow, clock(0, 0))),
        ("this evening at 8", on(Today, clock(20, 0))),
        ("this afternoon at 3", on(Today, clock(15, 0))),
        ("this morning at 9", on(Today, clock(9, 0))),
        ("tomorrow evening at 8", on(Tomorrow, clock(20, 0))),
        ("friday morning at 9", on(friday, clock(9, 0))),
        ("friday night at 1", on(after_friday_night, clock(1, 0))),
        (
            "friday night at midnight",
            on(after_friday_night, clock(0, 0)),
        ),
        ("tomorrow night at 12", on(DayAfterTomorrow, clock(0, 0))),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

#[test]
fn english_noon_and_midnight_take_a_day_on_either_side() {
    use DayReference::{DayAfterTomorrow, Today, Tomorrow};
    let friday = weekday(Weekday::Friday, None);
    for (input, expected) in [
        ("noon tomorrow", on(Tomorrow, clock(12, 0))),
        ("tomorrow noon", on(Tomorrow, clock(12, 0))),
        ("tomorrow at noon", on(Tomorrow, clock(12, 0))),
        ("noon today", on(Today, clock(12, 0))),
        ("midnight tomorrow", on(DayAfterTomorrow, clock(0, 0))),
        ("tomorrow midnight", on(DayAfterTomorrow, clock(0, 0))),
        ("noon friday", on(friday, clock(12, 0))),
        ("friday at noon", on(friday, clock(12, 0))),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

#[test]
fn english_week_forms_name_a_weekday_of_that_week() {
    use WeekdayModifier::{LastWeek, NextWeek, This};
    let friday = |modifier| TimeExpression::Day(weekday(Weekday::Friday, Some(modifier)));
    for (input, expected) in [
        ("next week friday", friday(NextWeek)),
        ("friday next week", friday(NextWeek)),
        ("next week on friday", friday(NextWeek)),
        ("friday of next week", friday(NextWeek)),
        ("last week friday", friday(LastWeek)),
        ("friday last week", friday(LastWeek)),
        ("this week friday", friday(This)),
        ("friday this week", friday(This)),
        (
            "last weekend",
            TimeExpression::Day(weekday(Weekday::Saturday, Some(LastWeek))),
        ),
        ("fri", TimeExpression::Day(weekday(Weekday::Friday, None))),
        (
            "Tues.",
            TimeExpression::Day(weekday(Weekday::Tuesday, None)),
        ),
        (
            "thurs",
            TimeExpression::Day(weekday(Weekday::Thursday, None)),
        ),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

#[test]
fn english_dates_take_month_names_ordinals_and_numbers() {
    let date = |day, month, year| TimeExpression::Date(StandardDate { day, month, year });
    let yearless = |day, month, time| TimeExpression::YearlessDate { day, month, time };
    let absolute = |hour, minute| {
        TimeExpression::Absolute(AbsoluteTime {
            year: 2024,
            month: 3,
            day: 15,
            hour: Some(hour),
            minute: Some(minute),
            second: Some(0),
            nanosecond: None,
            timezone: None,
        })
    };
    for (input, expected) in [
        ("15 march 2024", date(15, 3, 2024)),
        ("15th march 2024", date(15, 3, 2024)),
        ("march 15 2024", date(15, 3, 2024)),
        ("march 15th, 2024", date(15, 3, 2024)),
        ("the 15th of march 2024", date(15, 3, 2024)),
        ("friday, march 15 2024", date(15, 3, 2024)),
        ("Fri, 15 Mar. 2024", date(15, 3, 2024)),
        ("on march 15th", yearless(15, 3, None)),
        ("sept 3", yearless(3, 9, None)),
        ("the 1st of jan", yearless(1, 1, None)),
        ("march 15 at 3pm", yearless(15, 3, Some(clock(15, 0)))),
        ("15th march 2024 at 14:30", absolute(14, 30)),
        ("march 15 2024 3pm", absolute(15, 0)),
        ("15.03.2024", date(15, 3, 2024)),
        ("2024/03/15", date(15, 3, 2024)),
        ("13/04/2024", date(13, 4, 2024)),
        ("04/13/2024", date(13, 4, 2024)),
        ("4/4/2024", date(4, 4, 2024)),
        ("15/03/24", date(15, 3, 2024)),
        ("15/03/70", date(15, 3, 1970)),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

#[test]
fn english_amounts_take_halves_decimals_words_and_abbreviations() {
    use Direction::{Future, Past};
    use TimeExpression::{Relative, RelativeSum};
    use TimeUnit::{Day, Hour, Minute, Second, Week};
    for (input, expected) in [
        ("in half an hour", Relative(relative(30, Minute, Future))),
        ("in a half hour", Relative(relative(30, Minute, Future))),
        ("half an hour ago", Relative(relative(30, Minute, Past))),
        (
            "in an hour and a half",
            Relative(relative(90, Minute, Future)),
        ),
        (
            "in 2 hours and a half",
            Relative(relative(150, Minute, Future)),
        ),
        ("in 1.5 hours", Relative(relative(90, Minute, Future))),
        ("in 1.25 hours", Relative(relative(75, Minute, Future))),
        (
            "in 1.5 days",
            RelativeSum([relative(1, Day, Future), relative(12, Hour, Future)]),
        ),
        (
            "in twenty-five minutes",
            Relative(relative(25, Minute, Future)),
        ),
        ("in nineteen days", Relative(relative(19, Day, Future))),
        ("5 days from now", Relative(relative(5, Day, Future))),
        ("2 weeks from today", Relative(relative(2, Week, Future))),
        ("a week from now", Relative(relative(1, Week, Future))),
        ("in 5min", Relative(relative(5, Minute, Future))),
        ("5mins ago", Relative(relative(5, Minute, Past))),
        ("in 2h", Relative(relative(2, Hour, Future))),
        ("in 2hr", Relative(relative(2, Hour, Future))),
        ("in 2hrs", Relative(relative(2, Hour, Future))),
        ("in 30s", Relative(relative(30, Second, Future))),
        ("in 30sec", Relative(relative(30, Second, Future))),
        ("in 5 mins", Relative(relative(5, Minute, Future))),
    ] {
        assert_eq!(en(input), expected, "{input:?}");
    }
}

/// What English rejects, and what it says instead of guessing.
#[test]
fn english_ambiguous_or_malformed_forms_are_rejected_with_a_hint() {
    for (input, hint) in [
        ("in 5m", "write `min` or `months`"),
        ("in 5 m", "write `min` or `months`"),
        ("5 m ago", "write `min` or `months`"),
        ("in 5minutes", "takes a space after the number"),
        ("03/04/2024", "could be either day first or month first"),
        ("1/2/03", "could be either day first or month first"),
        ("2th march", "write `2nd`"),
        ("1nd march", "write `1st`"),
        ("thursday, march 15 2024", "that date is a friday"),
        ("next week", "name a weekday after the week"),
        ("last week", "or write `in a week`"),
        ("this morning at 3", "is not in the morning"),
        ("this evening at 3", "is not in the evening"),
        ("tonight at 14:00", "is not in the night"),
        ("friday at midnight", "could start or end the day"),
        ("march 15 at midnight", "could start or end it"),
        ("tomorrow at 13", "write `13:00`"),
        ("half past 15", "the hour here is 1-12; write `15:30`"),
        ("half past 25", "hour must be 0-23"),
        ("in 1.5 hours and a half", "not both"),
        ("in 0.1 seconds", "not a whole number of seconds"),
        ("31 april 2024", "invalid calendar date"),
    ] {
        let message = parse(input, Language::English)
            .expect_err(input)
            .to_string();
        assert!(
            message.contains(hint),
            "{input:?} should say {hint:?}:\n{message}"
        );
    }
}
