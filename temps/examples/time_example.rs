//! Example demonstrating the temps library with the `time` crate.
//!
//! Results are `time::OffsetDateTime`s in the system's local offset (UTC when
//! it cannot be determined), with no time zone rules applied.

use temps::time::*;

fn main() {
    println!("=== temps with time ===\n");

    let examples = [
        ("in 5 minutes", Language::English),
        ("2 hours ago", Language::English),
        ("in 2 months", Language::English),
        ("tomorrow at 3:30 pm", Language::English),
        ("next friday", Language::English),
        ("2024-12-25T15:30:00+05:30", Language::English),
        ("later today", Language::English),
        ("morgen um halb vier", Language::German),
        ("nächsten Montag", Language::German),
        ("in 20000 years", Language::English),
    ];

    for (expr, language) in examples {
        match parse_to_offset_datetime(expr, language) {
            Ok(dt) => println!("  '{expr}' => {dt}"),
            Err(e) => println!("  '{expr}' => Error: {e}"),
        }
    }

    // Pin the clock for reproducible results.
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let provider = TimeProvider::at(now);
    let expr = parse("in 1 day", Language::English).unwrap();
    println!(
        "\n  'in 1 day' from {now} => {}",
        provider.parse_expression(expr).unwrap()
    );
}
