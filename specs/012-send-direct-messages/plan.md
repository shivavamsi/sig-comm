# Implementation Plan: Send Direct Messages

**Branch**: `feature/012-send-direct-messages` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/012-send-direct-messages/spec.md`

## Summary

Send one direct text with saved steps around every network attempt. Retry only when Signal definitely did
not accept it, stop on doubt, and record exactly one final result.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-protocol, libsignal-net-chat and prost. No new library

**Storage**: Sends, parts, attempts and results

**Testing**: `cargo test` with a simulated service that loses answers, 1,000 forced interruptions and one
real exchange

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Two synced saves and one encryption, estimated at 20 ms at the 99th percentile
against the 50 ms limit

**Constraints**: 24-hour default life, waits from 1 second to 5 minutes, 30 seconds for each answer and one
part of 2,048 bytes until 017

**Scale/Scope**: Up to 500 unfinished parts

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Trust, timer and expiry are checked before each attempt in the same transaction that prepares it |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: libsignal encrypts and submits. Messages use Signal's own definition |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Life, waits, sizes and attempts are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: `attempting` is saved before the network is used. After a restart it becomes `unknown` |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Text is deleted with the final result. Results contain IDs, reason and counts |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: The simulation loses, delays and refuses answers at every stage |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One state table for a send and its parts. No job library |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `send_state.rs` lists every state and allowed change without I/O |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Every answer from Signal is assigned to accepted, refused, temporary or uncertain |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: M1 evidence must be complete before 013 starts |

**Requirements covered**: OUT-5

**Threat model changes**: A lost answer that causes a double send, and sending after trust was withdrawn.
Mitigations are the saved attempt state and the check before each attempt. Test: 1,000 interruptions produce
no double send.

## Project Structure

### Documentation (this feature)

```text
specs/012-send-direct-messages/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── send_state.rs              # States and allowed changes
├── submission_answer.rs       # Accepted, refused, temporary or uncertain
└── retry.rs                   # Waits and expiry
crates/signal/src/submit.rs    # Build, encrypt and submit
crates/store/src/outgoing.rs
crates/daemon/src/sending.rs
docs/evidence/m1.md            # Completes the M1 evidence
```

**Structure Decision**: Connects the send path from
[002](../002-design-architecture/contracts/component-boundaries.md). Tests start sends until 016 accepts
them from apps.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **States**: Test every allowed and refused change with generated sequences
2. **Answers**: Test each libsignal answer against R1 in [research.md](research.md)
3. **Attempts**: Test 1,000 interruptions before, during and after submission
4. **Retry**: Test growing waits, Signal's delays, expiry during sleep and the original message time
5. **Refusals**: Test withdrawn trust, suspension, groups and active or unknown timers
6. **Results**: Test that each send ends once and that its text is gone
7. **M1 evidence**: Exchange messages with official apps, check synchronization and measure idle memory,
   processor use and wake

## Complexity Tracking

No exceptions needed.
