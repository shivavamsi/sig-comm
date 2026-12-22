# Implementation Plan: Receive Direct Messages

**Branch**: `feature/011-receive-direct-messages` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/011-receive-direct-messages/spec.md`

## Summary

Save the session change, duplicate record and event or discard in one transaction before acknowledging a
message to Signal. Only standalone text from trusted contacts becomes an event.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-protocol, prost and unicode handling from the standard library. No new
library

**Storage**: Incoming events, duplicate records, discard counters and each chat's timer state

**Testing**: `cargo test`, property tests, 1,000 forced stops and recorded observations with Signal

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Under 30 ms from receipt to acknowledgement on the owner's Mac

**Constraints**: 65,536 bytes of text, 20 messages from each sender in 60 seconds, 500 waiting messages and
256 KiB for each envelope

**Scale/Scope**: Personal traffic from up to 500 contacts

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Trust is checked inside the transaction that would save the message |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Decryption uses libsignal and messages use Signal's own definition |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Envelope size, text size, waiting envelopes and sender rates are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The commit comes first. Without it, no acknowledgement is sent |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: A discard records the reason and a count, never the text or sender |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Forced stops surround each commit and acknowledgement. Every unsupported kind has a sample |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One table for each purpose. No separate queue service |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `admission.rs` decides from facts and returns accept, discard or wait |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Duplicate handling is defined. Signal's redelivery is observed and never assumed |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: Observations are recorded as M1 evidence |

**Requirements covered**: SP-2, IN-3, IN-4, IN-6

**Threat model changes**: Repeated, oversized, misleading and flooding messages, and a message that causes a
panic. Mitigations are duplicate records, limits, strict classification and the panic rule from 002. Each
has a test.

## Project Structure

### Documentation (this feature)

```text
specs/011-receive-direct-messages/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── admission.rs               # Accept, discard or wait
├── sender_rate.rs             # Rolling 60-second limit
├── delivery_identity.rs       # Recognizes repeated deliveries
└── text_message.rs            # Checked text and times
crates/signal/src/
├── envelope.rs                # Limits and parsing
└── content.rs                 # Classifies every kind of content
crates/store/src/
├── incoming.rs
└── duplicates.rs
crates/daemon/src/receiving.rs # Commit, then acknowledge
docs/evidence/m1.md            # Observed redelivery and duplicate window
```

**Structure Decision**: Connects the receive path from
[002](../002-design-architecture/contracts/component-boundaries.md). Waiting events are stored until apps
connect in 015.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Classification**: Test every kind of content. Only standalone text may produce an event
2. **Admission**: Test unknown, suspended, oversized, excessive and full storage
3. **Duplicates**: Test repeats, restarts and different messages with the same sender and time
4. **Commit and acknowledge**: Test 1,000 forced stops around both
5. **Waiting for space**: Test that affected messages stay unacknowledged and continue later
6. **Hostile content**: Test damaged envelopes and a forced panic. The next message must still work
7. **Observations**: Withhold acknowledgements on a real connection and record what Signal does

## Complexity Tracking

No exceptions needed.
