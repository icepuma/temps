# Default recipe runs check
default: check

# Format all code including examples
format:
    cargo fmt --all

# Run clippy on every target (tests, examples) with every feature; warnings fail the recipe
lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Run all tests with nextest, then the cross-backend tests again in a zone with DST (TZ is set
# for the whole process, never per test)
test:
    cargo nextest run --workspace --all-features
    TZ=Europe/Berlin cargo nextest run -p temps-backend-agreement

# Run documentation tests, including the README code blocks (via the temps-readme-check crate)
doc-test:
    cargo test --doc --workspace --all-features

# Build the API docs with warnings as errors (broken intra-doc links, stray HTML), as CI does
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --all-features

# Run chrono example
example-chrono:
    @printf 'Running chrono example...\n'
    cargo run -p temps --example chrono_example --features chrono

# Run jiff example
example-jiff:
    @printf '\nRunning jiff example...\n'
    cargo run -p temps --example jiff_example --features jiff

# Run time example
example-time:
    @printf '\nRunning time example...\n'
    cargo run -p temps --example time_example --features time

# Run all examples
examples: example-chrono example-jiff example-time

# Run complete check (format, lint, test, doc-test, doc, examples)
check: format lint test doc-test doc examples