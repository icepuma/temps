# Claude Development Guidelines for temps

This document provides guidelines for Claude when working on the temps codebase.

## Project Structure

This is a Rust workspace project (edition 2024, resolver 3, MSRV 1.88) with six published
crates and two unpublished check crates:
- `temps-core` - Lexer, grammar and language-independent types. Depends only on `chumsky` (parsing), `ariadne` (diagnostics) and `thiserror`
- `temps-chrono` - Chrono integration for time operations. chrono is unmaintained (RUSTSEC-2026-0543); the backend stays for existing users and its docs say so
- `temps-jiff` - Jiff integration for time operations
- `temps-time` - `time` crate integration. Fixed UTC offsets only (no tz database); `backend-agreement/` checks it against the other backends
- `temps-testhelpers` - Shared chrono test helpers, used only as a dev-dependency (published, so temps-chrono's tarball tests build)
- `temps` - Main crate that re-exports functionality from the sub-crates
- `readme-check/` (package `temps-readme-check`, `publish = false`; `release = false` and `publish = false` in
  `release-plz.toml`) - compiles and runs the root `README.md`'s Rust blocks as doctests under
  `just doc-test`. Its only dependency is `temps` with every backend feature, which is what a user
  following the README has, so a snippet that imports anything else (such as `temps_core`) fails.
  Do not give it more dependencies unless the README tells users to add them too, and do not
  `include_str!` the README from a published crate: the README is outside every crate's package,
  so the published tarball's doctests would fail to build

- `backend-agreement/` (package `temps-backend-agreement`, `publish = false`, and `release = false`
  in `release-plz.toml`) - differential tests: one phrase list resolved by all three backends at
  fixed and proptest-generated clocks, which must agree (jiff and time in fixed offsets; chrono,
  jiff and time in the process's zone, with time skipped across a DST change). Unpublished so it
  can depend on every backend without the `=`-pinned dev-dependencies that make release order
  matter. `just test` runs it a second time under `TZ=Europe/Berlin`. When a backend gains an
  expression, add phrases here rather than duplicating assertions per backend

Third-party dependencies are caret requirements floored at the oldest release the workspace
builds and passes its tests with, never exact `=` pins (see the comment in the root `Cargo.toml`).
The `minimal-versions` CI job tests those floors, so raise a floor in the same change that starts
needing a newer release. `Cargo.lock` stays at the newest versions.

## Development Workflow

### After Completing Any Task

**ALWAYS run `just check` after making changes** to ensure:
- Code is properly formatted
- All clippy warnings are addressed
- All tests pass
- The workspace builds successfully

Run it from the workspace root:

```bash
just check
```

**IMPORTANT**: Only use `just test` to run tests. Do not use `cargo test` directly.

### If just check Reports Issues

1. **Formatting issues**: The script runs `cargo fmt --all` automatically
2. **Clippy warnings**: Fix all warnings before considering the task complete
3. **Test failures**: Debug and fix failing tests
4. **Build errors**: Resolve compilation issues

### Common Issues and Fixes

#### Unused imports/variables
- Remove unused imports
- Prefix unused variables with underscore (e.g., `_unused_var`)

#### Method naming conventions
- Methods starting with `from_`, `to_`, `as_`, `into_` should follow Rust conventions
- Consider renaming methods that trigger clippy's `wrong_self_convention` warning

## Parser Architecture

The parsers are built with **chumsky** (there is no nom in this workspace) and run in two
stages:

1. **Lex** (`temps-core/src/lexer.rs`): the input string becomes a flat `Vec<(Token, SimpleSpan)>`
   of `Token::Word` / `Token::Number` / `Token::Punct` / `Token::Space`. Words and digit runs are
   consumed maximally and carry their source slice; spans are byte offsets so diagnostics can
   point back at the original text.
2. **Parse** (`temps-core/src/lib.rs`, module `common`, plus `temps-core/src/language/{english,german}.rs`):
   the grammar runs over those tokens, never over characters.

### Why the lexer exists

The grammar used to match keywords character by character, so `"day"` matched inside `"days"` and
`"m"` inside `"min"`. Correctness then depended on hand-ordering every alternation longest-first —
a convention that fails *silently* when broken. Now a keyword is compared against a whole token
(`word_ci`, `word_cs`, `phrase_ci`, `phrase_cs`), so it can never match part of a longer word,
whatever order the alternatives appear in. Do not reintroduce character-level or prefix matching.

### The invariant the grammar relies on

chumsky's `choice` commits to the **first alternative that succeeds**. Tokenizing killed the
sub-word version of this hazard but not the phrase-level one, so:

> No alternative may succeed on a proper **token-prefix** of another alternative's match.

Two mechanisms uphold it:

- **Keyword tables** built with `phrases_ci` / `phrases_cs` sort their entries internally (most
  tokens first), so the source order of a table is irrelevant, not load-bearing. Prefer them over
  a hand-written `choice` over `phrase_ci` calls.
- **Families sharing a leading token are left-factored** into one rule that parses the shared
  prefix once and treats the rest as an optional tail — e.g. `day_reference().then(tail.or_not())`
  in `day_expr` covers `tomorrow`, `tomorrow morning` and `tomorrow at 3:30 pm`;
  `later_expr` does the same for `later` / `later today`.

**Therefore: if you add an expression that extends an existing one, extend that rule's tail.**
Adding it as a sibling alternative in a `choice` will be silently shadowed by the shorter form,
which commits first and strands the remaining tokens against `end()`.

### Whitespace

`Token::Space` is a real token, not something skipped implicitly: `in 5 minutes` parses and
`in 5minutes` does not. Use `space()` where a gap is required, `opt_space()` where it is optional,
and remember that a space inside a `phrase_ci` pattern requires one in the input. The one deliberate
exception is an amount whose unit is an abbreviation, which may touch its digits in both languages
(German `in 5min`, `vor 2h`, `in 1,5h`; English `in 5min`, `2hrs ago`, `in 30s`); a unit written
out still needs the space (`in 5Minuten`, `in 5minutes` are rejected with a hint).

## Testing Guidelines

### Running Tests
**Always use `just test` to run tests or `just check` for a complete check.** This ensures:
- Code is formatted before testing (with `just check`)
- Clippy checks are run (with `just check`)
- Tests are run with nextest for better output
- All features are properly enabled

### Adding Tests
- Place integration tests in the `tests/` directory of each crate
- Use descriptive test names that explain what is being tested
- For time-dependent behaviour, pin the clock on the **real** provider —
  `ChronoProvider::at(datetime)` / `JiffProvider::at(zoned)` — instead of reimplementing its
  logic in a mock. Mocks that duplicate provider logic drift from production and hide bugs
- `TZ` is process-wide and tests run in parallel, so never set it per-test; construct instants in
  an explicit timezone instead
- Clean up test files by removing unused imports and variables

## Code Quality Standards

1. **No approximations**: Use proper date arithmetic methods (e.g., `checked_add_months` for months/years)
2. **Error handling**: Use proper error types and messages
3. **Documentation**: Add doc comments for public APIs
4. **Feature flags**: Respect feature boundaries - chrono-specific code only when chrono feature is enabled

## The Justfile Commands

The `just check` command performs the following in order:
1. `just format` - Runs `cargo fmt --all` to format all code
2. `just lint` - Runs `cargo clippy --workspace --all-targets --all-features -- -D warnings`, so any clippy or compiler warning fails it
3. `just test` - Runs `cargo nextest run --workspace --all-features` for all tests, then `temps-backend-agreement` again under `TZ=Europe/Berlin`
4. `just doc-test` - Runs `cargo test --doc --workspace --all-features` (nextest does not run doctests), including the README blocks through `temps-readme-check`
5. `just doc` - Runs `cargo doc --no-deps --workspace --all-features` with `RUSTDOCFLAGS="-D warnings"`, so broken intra-doc links and stray HTML in doc comments (`<Tag>`) fail it
6. `just examples` - Runs the chrono, jiff and time examples to ensure they compile and execute

Available Just commands:
- `just` or `just check` - Run complete check (format, lint, test, doc-test, doc, examples)
- `just format` - Format all code
- `just lint` - Run clippy on every target with every feature, denying warnings
- `just test` - Run all tests with nextest
- `just doc-test` - Run doctests only (crate docs and the README)
- `just doc` - Build the API docs, denying warnings
- `just examples` - Run all examples
- `just example-chrono` - Run chrono example only
- `just example-jiff` - Run jiff example only
- `just example-time` - Run time example only

**Always use these Just commands instead of running cargo commands directly.**

## Important Notes

- This is a library project - avoid creating unnecessary binaries or examples
- All crates share workspace-level package metadata (`temps-readme-check` keeps its own
  `version = "0.0.0"`); the three examples live in `temps/examples/` and are wired up as `[[example]]`
  targets of the `temps` crate
- Always verify changes work by running `just check`
- Never commit code without running `just check` first