# Implementation Plan: Build-Ready Empty Project

**Branch**: `feature/003-build-empty-project` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/003-build-empty-project/spec.md`

## Summary

Create a workspace with `core`, `daemon` and `cli`, one check command and automated checks on macOS and
Linux. Both programs only print their version and stop.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: None at run time. cargo-deny and cargo-audit run as checks

**Storage**: None

**Testing**: `cargo test`, plus a script test that introduces one fault for each check

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A fresh copy passes all checks in under 10 minutes. Automated runs stop after 30
minutes

**Constraints**: No network, files or special permissions in the programs

**Scale/Scope**: Three crates, one check script and one workflow

## Constitution Check

Source: `.specify/memory/constitution.md`. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The programs accept only a version option. Automated checks run read-only without secrets |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code yet |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: `unsafe_code = "forbid"`, overflow checks in release builds and strict lints are shared by all crates |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | N/A: no state yet |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: The programs need no permissions and create no files |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Each check is proven by a fault that it must catch |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Only three crates are created. Later specs add the others when needed |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Lints that demand documentation comments are off, with the reason recorded |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: No question is open |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: The owner creates the branch and enables the workflow by pushing it |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: `--locked` builds on macOS and Linux, plus weekly dependency checks |

**Requirements covered**: PF-2

**Threat model changes**: Untrusted proposed changes run in automated checks. Mitigation: read-only token,
no secrets and actions pinned by commit. Test: review of the workflow permissions.

## Project Structure

### Documentation (this feature)

```text
specs/003-build-empty-project/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                     # Workspace, shared lints and release profile
Cargo.lock
clippy.toml
rustfmt.toml
deny.toml                      # License, source, advisory and boundary rules
LICENSE                        # Added in 004
crates/
├── core/src/lib.rs            # Product name and version
├── daemon/src/lib.rs          # Everything the daemon does, reachable from tests
├── daemon/src/main.rs         # Starts sig-commd and nothing else
├── cli/src/lib.rs             # Every command, reachable from tests
└── cli/src/main.rs            # Starts sig-comm and nothing else
scripts/check.sh               # Every check with one command
scripts/tests/check-test.sh    # Introduces faults and expects failures
docs/sonar-rules.md            # How each published Rust rule is covered
.github/workflows/checks.yml
```

**Structure Decision**: Follows the layout from
[002](../002-design-architecture/contracts/component-boundaries.md). `contract`, `store`, `signal` and
`platform` are added by 004, 005 and 006. Packages are named `sig-comm-<folder>`. `daemon` and `cli` have a
library because Rust cannot import a program without one into a test.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Workspace and programs**: Test that both programs print their version, refuse other input and create no
   files
2. **Shared rules**: Add lints, formatting and the release profile. Test that release arithmetic overflow is
   detected
3. **Check command**: Write the fault tests first: format, lint, test, documentation, dependency and missing
   tool
4. **Sonar coverage**: List all 85 published rules as enforced by lint, reviewed or not applicable. Enable
   every matching lint
5. **Automated checks**: Add macOS and Linux jobs, a weekly schedule, a 30-minute limit and pinned actions.
   Run every suite in `scripts/tests` after the check command

## Complexity Tracking

No exceptions needed.
