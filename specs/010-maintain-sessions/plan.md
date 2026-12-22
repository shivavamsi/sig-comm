# Implementation Plan: Encryption Session Maintenance

**Branch**: `feature/010-maintain-sessions` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/010-maintain-sessions/spec.md`

## Summary

Run all protocol steps in one order on the state thread, tell harmless errors from repairable ones, limit
session repair, keep keys supplied and handle device changes and synchronization.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-protocol and libsignal-net-chat. No new library

**Storage**: Sessions, one-time keys, signed keys, sender keys and maintenance progress

**Testing**: `cargo test` with two simulated accounts, a controlled clock and 10,000 mixed operations

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Protocol work for one message stays below 10 ms in addition to disk time

**Constraints**: One repair for each device per hour and 5 for each contact per day. 5 sessions per
device including the current session

**Scale/Scope**: Up to 500 contacts with several devices each

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Repair is available only to trusted, unsuspended contacts |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: libsignal performs all encryption. We only store its records and choose when to call it |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: libsignal's assertions are avoided by checking its inputs first. Device counts and repairs are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: A session change and its result are saved together or not at all |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Keys stay in private storage. Logs contain only causes and counts |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Two simulated accounts test every error class, repair limit and 90 days of key supply |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One order for all sessions is simpler than a lock for each. 023 measures the effect |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core classifies errors and decides on repair without knowing libsignal's types |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Thresholds follow Signal Desktop and are confirmed as M1 evidence |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: No platform-specific code |

**Requirements covered**: SP-1, SP-3, SP-4

**Threat model changes**: Hostile messages that force repairs or reset sessions, and lost keys. Mitigations
are strict error classes, limits and scheduled checks. Test: random damage never resets a session.

## Project Structure

### Documentation (this feature)

```text
specs/010-maintain-sessions/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── protocol_error.rs          # Four classes of failure
├── repair.rs                  # Who may be repaired and how often
└── key_supply.rs              # Thresholds and schedule
crates/signal/src/
├── sessions.rs                # Encrypt, decrypt and repair
├── key_upload.rs
├── devices.rs                 # Changed device lists
└── sync.rs                    # Copies for our own devices
crates/store/src/protocol.rs   # Opaque protocol records
```

**Structure Decision**: Implements `ProtocolRecords` from
[002](../002-design-architecture/contracts/component-boundaries.md), so that libsignal reads and writes
inside the current transaction.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Records**: Test that a failed save leaves every protocol record unchanged
2. **One at a time**: Test 10,000 mixed sends and receives, including two chats with one session
3. **Error classes**: Test malformed, repeated, changed identity and repairable messages
4. **Repair**: Test limits, exhaustion and refusal for untrusted senders
5. **Key supply**: Test link, reconnect, schedule, restart and 90 simulated days
6. **Devices and synchronization**: Test added and removed devices and a failed copy that causes no second
   send

## Complexity Tracking

No exceptions needed.
