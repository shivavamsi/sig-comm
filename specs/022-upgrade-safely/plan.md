# Implementation Plan: Safe Upgrades

**Branch**: `feature/022-upgrade-safely` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/022-upgrade-safely/spec.md`

## Summary

Upgrade with one administrator command that checks everything first, starts the new version without traffic,
and returns to the old version if anything fails before the durable `traffic allowed` decision.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: A root-owned upgrade record, the previous program and a temporary private copy of the database

**Testing**: Every stage with prepared failures and forced stops, then one real upgrade

**Target Platform**: macOS 27.0 or newer on Apple Silicon only

**Project Type**: Background service with a command-line client

**Performance Goals**: Messaging is interrupted for less than two minutes

**Constraints**: 60 seconds to become ready. Free space for one more copy of the data and programs is needed

**Scale/Scope**: One step from the installed to the next version

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Only root can start it. New files are untrusted until the checksum given by the administrator matches |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Every wait has a limit, and reaching it returns to the old version |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The record is saved before each stage. After `traffic allowed` old session data is never restored |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: The temporary copy has the same protection and is deleted as soon as it is unsafe or not needed |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: A failure and a forced stop are tested at every stage |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One record file and one temporary start setting. No update service |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `upgrade.rs` holds the stages as a pure rule |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Manual upgrades only, as confirmed in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 021 |

**Requirements covered**: RS-8

**Threat model changes**: A changed program file, an interrupted upgrade and reuse of old sessions.
Mitigations are checking the protected copy, the stage record and the point of no return. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/022-upgrade-safely/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/upgrade.md               # Upgrade
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/upgrade.rs     # Stages and the point of no return
crates/platform/src/macos/upgrade_recovery.rs # Hold marker, copy, return and cleanup
crates/store/src/migration.rs  # Compatible layout changes
crates/daemon/src/held_start.rs # Ready, but without traffic
crates/cli/src/commands/upgrade.rs
scripts/release.sh             # Builds both programs and release.json
docs/upgrade.md
```

**Structure Decision**: Extends the installer from 021. See the [upgrade contract](contracts/upgrade.md).

## Implementation Outline

Use isolated tests until preflight, rollback and interrupted recovery pass. Only then enable upgrades on an installed service.

Each step starts with its failing tests and ends with all checks passing.

1. **Stages**: Test every order, including recovery from each stage
2. **Checks before stopping**: Test a wrong checksum, wrong system, no space and an incompatible version
3. **Held start**: Test that no connection is opened and no app is admitted, also after a restart by the system
4. **Return**: Test each failure before saving `traffic allowed`, with accepted work intact
5. **Point of no return**: Test that a failure after it never restores the copy
6. **Interruption**: Test a forced stop and restart at each stage
7. **Real upgrade**: Measure the interruption and record it

## Complexity Tracking

No exceptions needed.
