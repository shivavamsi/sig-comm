# Implementation Plan: Safe Trust and Assignment Changes

**Branch**: `feature/018-handle-trust-changes` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/018-handle-trust-changes/spec.md`

## Summary

Apply changes to trust and assignments together with their effect on waiting work, and report success only
when no withdrawn message can still be handed over.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: Changes to existing records only

**Testing**: `cargo test` with 1,000 changes during traffic and forced stops

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A change completes within two seconds with full queues

**Constraints**: At most 500 messages and 500 parts are affected

**Scale/Scope**: All administrator changes from 006 and 009

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Every waiting item names the approval and assignment under which it was accepted. Without them it is denied |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Work is limited by the queues, and a change never waits for an app |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The change and its effects are one transaction. A submission in progress keeps its true outcome |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Discarded text is deleted at once. The report contains counts and reasons |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Changes occur at every stage of delivery and submission in tests |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Uses existing IDs. No additional process |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `withdrawal.rs` decides the effect from facts |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Re-approval is defined exactly in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 016 |

**Requirements covered**: TR-6

**Threat model changes**: Old messages that reach a new contact, app or group. Mitigations are approval and
assignment IDs. Test: 1,000 changes during traffic.

## Project Structure

### Documentation (this feature)

```text
specs/018-handle-trust-changes/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/withdrawal.rs  # Effects of each change
crates/store/src/withdrawal.rs # Applies them in one transaction
crates/daemon/src/handover.rs  # Stops deliveries and submissions in progress
crates/cli/src/commands/       # Shows counts in reload, untrust and trust
docs/app-guide.md              # What cannot be recalled
```

**Structure Decision**: Extends `reload`, `untrust` and suspension. No new command is added.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Effects**: Test each kind of change against each kind of waiting work
2. **One transaction**: Test forced stops before and after the change
3. **Work in progress**: Test a change during delivery to an app and during submission
4. **New approval**: Test that approving again revives nothing
5. **Report**: Test counts, reasons and uncertain results
6. **Traffic**: Test 1,000 changes with constant messages in both directions

## Complexity Tracking

No exceptions needed.
