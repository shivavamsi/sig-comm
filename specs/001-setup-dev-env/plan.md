# Implementation Plan: Development Environment

**Branch**: `feature/001-setup-dev-env` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/001-setup-dev-env/spec.md`

## Summary

Provide one setup guide, one file of agreed tool versions and one read-only verification script. The script
reports each tool as ready, missing, wrong version or not checked.

## Technical Context

**Language/Version**: Bash compatible with version 3.2 (the version macOS ships) for the script. Rust
1.100.1 is the toolchain being agreed

**Primary Dependencies**: Rust 1.100.1 with clippy and rustfmt, cargo-deny, cargo-audit, clang, cmake, make
and protoc

**Storage**: None. The script writes only to its own output

**Testing**: A Bash test script that places fake tools on a temporary search path

**Target Platform**: macOS on Apple Silicon and Debian-based Linux

**Project Type**: Contributor documentation and one script

**Performance Goals**: Verification finishes within 60 seconds, with at most 5 seconds for each tool

**Constraints**: Works offline. Never installs, updates or changes anything

**Scale/Scope**: About ten tools, one guide and one script

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Only official download sources are named. Nothing here handles messages |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: The guide installs build tools only. Signal code arrives in 004 |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | N/A: no Rust code. Each tool check has a 5-second limit and reports `not checked` at the limit |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | N/A: no state is stored |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Runs as the contributor. Output holds tool names, versions and guide steps only |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Fake tools produce all four outcomes offline, including one that never answers |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One script and one version file. No new package manager or container |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: One function for each outcome, named after it |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The Sonar decision is confirmed and no question is open |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git command is used. The guide leaves git to the owner |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: Toolchain is pinned to stable Rust, edition 2024 |

**Requirements covered**: Constitution, "After Every Code Change" and "Toolchain"

**Threat model changes**: Untrusted tool downloads. Mitigation: only official sources are named and exact
versions are checked. Test: a wrong version is reported.

## Project Structure

### Documentation (this feature)

```text
specs/001-setup-dev-env/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
rust-toolchain.toml            # Agreed Rust version and components
docs/setup.md                  # Setup guide for macOS and Linux
scripts/tool-versions.txt      # One line for each tool: name, version rule, guide step
scripts/verify-tools.sh        # Read-only verification
scripts/tests/verify-tools-test.sh
```

**Structure Decision**: Tool versions live in one file that both the script and the automated checks in 003
read. The Rust version lives only in `rust-toolchain.toml`.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Agreed versions**: Write `rust-toolchain.toml` and `tool-versions.txt`. Verify that each entry has a
   version rule and a guide step
2. **Verification outcomes**: Write tests with fake tools for ready, missing, wrong version and never
   answering. Then write the script
3. **Offline and read-only proof**: Test with the network off and compare a file listing before and after
4. **Setup guide**: Cover both platforms, JetBrains inspections, the connected agent route and Sonar's
   published rules. Follow it on a clean account

## Complexity Tracking

No exceptions needed.
