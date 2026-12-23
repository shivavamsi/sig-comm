# Research: Build-Ready Empty Project

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Check command

- **Decision**: Write `scripts/check.sh` using the skill's `gates.sh` as a guide, but fail when a required
  check is skipped
- **Rationale**: The spec requires that a skipped check prevents a pass. `gates.sh` only reports it
- **Alternatives considered**: Using `gates.sh` unchanged. A Rust task runner adds a crate for a short
  script

## R2. Lints

- **Decision**: Start from the skill's lint set and raise it to errors through `-D warnings` in the check
  command. Turn off `missing_errors_doc`, `missing_panics_doc` and `missing_docs`
- **Rationale**: Warnings stay visible while editing but cannot be merged. The constitution forbids lints
  that demand comments
- **Alternatives considered**: Errors in the manifest would block every experiment while editing

## R3. Sonar rules

- **Decision**: Set Clippy's cognitive complexity limit to 15 and map each published rule by hand once
- **Rationale**: Sonar tags several of its rules as coming from Clippy. The full mapping is not published,
  so it must be recorded
- **Alternatives considered**: Running a Sonar server was declined by the owner

## R4. Boundaries

- **Decision**: Use `cargo deny` with `wrappers`, so that only the named crate may depend on a restricted
  library
- **Rationale**: It fails the build when a boundary is crossed and needs no extra tool
- **Alternatives considered**: A custom script over `cargo tree`

## R5. Automated checks

- **Decision**: GitHub Actions with macOS and Linux runners
- **Rationale**: The repository is hosted on GitHub
- **Alternatives considered**: Self-hosted runners expose the owner's computers to proposed changes

## R6. Time the checks take

Decided by the owner on 2026-12-23, when the full check and the script suites had grown too slow to
run after each change.

- **Decision**: `scripts/check.sh` leaves out the three tests of 1,000 forced stops, the 600 mixed
  operations and the 90 days of key use. `--all` runs them, and the automated checks use it. The
  suites in `scripts/tests` have their own workflow, run when the files they test change and weekly.
  `scripts/check-traceability.sh` still runs for every change. Where a task runs `scripts/check.sh` to
  validate a spec, it means with `--all`
- **Rationale**: Those five tests took about half of the test time, and the suites build and check
  several copies of the project
- **Alternatives considered**: Running all of it for every change. Marking the tests `#[ignore]`, which
  would mix them with the tests that need a person or an account
