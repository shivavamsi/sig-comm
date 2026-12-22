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
