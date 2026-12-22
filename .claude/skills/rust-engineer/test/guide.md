# Test

A test earns its place by failing when the behaviour breaks. For security behaviour, test the **refusal**: the forged signature, the oversized body, the other user's record.

For property tests, fuzzing, Miri, loom and sanitizers, read `verification.md`. For a written strategy, use `templates/test-plan.md`.

## What to test

Start from the risk, not the file list:

- Every invariant and threat ID from design and threat model.
- Every rejection path, with the specific error asserted.
- Boundaries: empty, one, limit, limit + 1, maximum integer, non-ASCII, truncated input.
- Failure of dependencies: timeout, error, partial write.
- Concurrency: duplicates, reordering, cancellation, shutdown under load.
- Every fixed bug gets a regression test that failed before the fix.

## Where tests live

- Unit tests in `#[cfg(test)] mod tests` for private logic.
- Tests of the public API in `tests/` (M-INTEGRATION-TESTS).
- Doc examples on public items; `cargo test` runs them.
- Shared test helpers and fakes can use a `test-util` feature (M-TEST-UTIL). Do not expose security bypasses through production features.

## A rejection test

```rust
#[derive(Debug, PartialEq, Eq)]
pub enum PortError {
    NotANumber,
    Zero,
}

/// # Errors
/// Rejects non-numbers, values above 65535 and zero.
pub fn parse_port(text: &str) -> Result<u16, PortError> {
    match text.parse::<u16>() {
        Ok(0) => Err(PortError::Zero),
        Ok(port) => Ok(port),
        Err(_) => Err(PortError::NotANumber),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_values_that_are_not_usable_ports() {
        for (input, expected) in [
            ("", PortError::NotANumber),
            ("-1", PortError::NotANumber),
            ("65536", PortError::NotANumber),
            ("80 ", PortError::NotANumber),
            ("0", PortError::Zero),
        ] {
            assert_eq!(parse_port(input), Err(expected), "input {input:?}");
        }
        assert_eq!(parse_port("65535"), Ok(65535));
    }
}
```

## Make the hard cases reachable

- Put clocks, randomness, network and filesystem behind something you can substitute: an enum with a test variant, or a narrow trait (M-MOCKABLE-SYSCALLS). Passing `now` as a parameter is often enough.
- Async time: `#[tokio::test(start_paused = true)]` with `tokio::time::advance` (tokio `test-util` feature) instead of sleeping.
- Databases: a real one in a container beats a mock of SQL behaviour.
- Never depend on test order or shared mutable global state.

## Tests that prove nothing

- Restating a constant, or recomputing the expected value with the code's own logic (M-TAUTOLOGICAL-TESTS). Use values worked out independently.
- `assert!(result.is_ok())` when the value matters; `is_err()` when **which** error matters.
- Tests that only drive mocks and assert the mock was called.

## Running and measuring

```bash
cargo test --all-features           # unit, integration and doc tests
cargo nextest run                   # faster; does not run doc tests
cargo hack --feature-powerset test  # feature combinations
cargo llvm-cov --all-features       # coverage: finds what never ran
cargo mutants                       # finds code your tests don't actually check
```

Coverage shows where tests are missing, not that the covered lines are checked. Point `cargo mutants` at the security-critical modules first: a surviving mutant in an authorization check is a real gap.

After writing a test, see it fail: break the code, or run it before the fix.
