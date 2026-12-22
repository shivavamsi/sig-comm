# Implementation Plan: Message Delivery to Apps

**Branch**: `feature/015-deliver-to-apps` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/015-deliver-to-apps/spec.md`

## Summary

Replay and deliver waiting events in saved order, mark delayed messages at each delivery, and delete text
only after a saved acknowledgement.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: Event owner, delivery order and recently acknowledged event IDs

**Testing**: `cargo test` with a simulated app and 1,000 forced disconnections

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A waiting event reaches a reading app within 50 ms

**Constraints**: 500 waiting messages, one event being written for each app, and 10,000 acknowledged IDs
kept for 24 hours

**Scale/Scope**: Up to 16 connected apps

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Trust and assignment are read again for each delivery. An event from another chat cannot be acknowledged |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Only one event is prepared for each app, so slow apps use little memory |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The acknowledgement is saved before it is answered. A lost answer can be repeated |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Text is deleted in the same transaction as the acknowledgement |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Disconnection is tested before, during and after each step |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: The store is the queue. There is no second copy in memory |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `delay.rs` and `replay.rs` are pure rules |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The rule for `delayed` is exact in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 014 |

**Requirements covered**: IN-2, IPC-5

**Threat model changes**: Delivery after trust was withdrawn, and acknowledging another app's event.
Mitigations are the check at each delivery and ownership of events. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/015-deliver-to-apps/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── delay.rs                   # Marks delayed messages
└── replay.rs                  # Waiting events first, then new ones
crates/store/src/delivery.rs   # Next event, acknowledge and delete
crates/daemon/src/delivering.rs
docs/app-guide.md              # Repeated events and freshness
```

**Structure Decision**: Adds delivery to `app_connection.rs` from 014. The format is defined by the [app
protocol](../013-define-message-contract/contracts/app-protocol.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Delay rule**: Test just below, at and above five minutes for both ages, and missing, future and
   unreliable times
2. **Replay**: Test order, `replay_end` with and without events, and messages that arrive during replay
3. **Delivery check**: Test withdrawn trust and changed assignment immediately before delivery
4. **Acknowledgement**: Test repeats, unknown events and another app's or chat's event
5. **Limited sessions**: Test that events of other chats remain waiting and a changed assignment ends the
   session
6. **Disconnections**: Test 1,000 at every stage
7. **App removal**: Test refusal without a decision and removal after confirmation

## Complexity Tracking

No exceptions needed.
