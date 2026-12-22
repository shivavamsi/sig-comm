# Implementation Plan: Group Sending

**Branch**: `feature/025-send-to-groups` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/025-send-to-groups/spec.md`

## Summary

Send to a group only while its confirmed members are exactly the approved audience. Each member receives a
separately encrypted message, so recipients and their answers are always known.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: Approved audience and the answer for each member of a waiting part

**Testing**: `cargo test` with 1,000 simulated membership changes, then a real group

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Sending one part to 100 members takes under 60 seconds

**Constraints**: 100 members, five parts, and the shared queue and rate limits. A part counts as one attempt

**Scale/Scope**: A few personal groups

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The audience is compared exactly before each attempt. Suspension blocks until verified. A revoked reader requires audience review |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Uses the same libsignal functions as direct sends |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Members, parts and time are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Each member's attempt is saved first. One uncertain member makes the send `unknown` |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Results contain counts and never member IDs |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Joins, departures and lost answers occur at every point in tests |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Uses the existing send path. No group encryption for sending is added |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `audience.rs` compares and decides without I/O |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The rules for changes and partial acceptance are exact in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 024. If its evidence fails, group sending stays off |

**Requirements covered**: TR-4

**Threat model changes**: A person who joined shortly before sending, and an old confirmation. Mitigations
are the exact comparison and a confirmation tied to one version. Test: 1,000 membership changes.

## Project Structure

### Documentation (this feature)

```text
specs/025-send-to-groups/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/confirm-group.md         # Confirm a changed group
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── audience.rs                # Approved, changed or blocked
└── group_result.rs            # One result from many answers
crates/signal/src/groups/submit.rs
crates/store/src/audience.rs
crates/cli/src/commands/confirm_group.rs
docs/evidence/m4.md
```

**Structure Decision**: Extends the send path from 012 and 016. See
[`confirm-group`](contracts/confirm-group.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Audience rule**: Test joins, rejoins, departures, unexplained revisions, suspensions, revocations and unknown membership.
   Test an active or unknown timer before acceptance and while waiting
2. **Results**: Test every combination of accepted, refused and uncertain members
3. **Attempts**: Test restart after some members were reached, and retry of definite refusals only
4. **Confirmation**: Test an old version, a change during the question and a blocked member
5. **Pause**: Test that receiving continues and waiting sends end with a result
6. **Changes**: Test 1,000 membership changes before submission
7. **Evidence**: Record a terminal conversation in a real group, or the reason for leaving sending off

## Complexity Tracking

No exceptions needed.
