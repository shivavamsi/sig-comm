# Implementation Plan: Accept Sends from Apps

**Branch**: `feature/016-accept-app-sends` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/016-accept-app-sends/spec.md`

## Summary

Accept a send from an app only after the complete request is saved, recognize repeated requests by client
ID, and share the global rate fairly between waiting sends.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: Client IDs, send IDs, requests and recent attempt times

**Testing**: `cargo test` with the simulated service and a controlled clock

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Saving and answering takes under 15 ms at the 99th percentile

**Constraints**: 500 unfinished parts, 1,000 results, 50,000 client IDs, 30 attempts in any 60 seconds, 24 hours of life and 2,048 bytes for
each text until 017

**Scale/Scope**: Personal traffic from up to 16 apps

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: A short name is searched only among the app's own chats. All refusals for other names look the same |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Submission stays in 012 |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Text, client ID, life, parts and attempts are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The send ID is returned after the commit. A repeat in the current scope returns the same ID. Reject stale scopes |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Text is deleted with the result. IDs remain for 24 hours without text |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Lost answers, conflicts, expiry and rate limits are tested in simulated time |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: The client ID is a database key. No separate cache |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `send_request.rs` and `rate_limit.rs` are pure rules |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The meaning of a repeated ID is exact in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 015. M2 confirms the 24-hour period with an app |

**Requirements covered**: OUT-1, OUT-2, OUT-3, OUT-4, OUT-7

**Threat model changes**: Sending to another app's chat, double sends after a lost answer and filling the
queue. Mitigations are own-chat lookup, client IDs and reserved space. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/016-accept-app-sends/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── send_request.rs            # Checks one request
├── client_request.rs          # New, repeated or conflicting
├── rate_limit.rs              # Attempts in the last 60 seconds
└── fair_turns.rs              # Which send goes next
crates/store/src/send_requests.rs
crates/daemon/src/accepting.rs
```

**Structure Decision**: Connects `send` from the [app
protocol](../013-define-message-contract/contracts/app-protocol.md) with the send states from 012.

## Implementation Outline

Use isolated tests until deduplication, scope checks, rate limits and retry delays pass. Only then enable app sends.

Each step starts with its failing tests and ends with all checks passing.

1. **Request rules**: Test one chat only, unknown chats, sizes and life
2. **Repeated requests**: Test the same request, a conflict, a renamed chat, deleted content and the 24-hour
   limit
3. **Space**: Test the part limit, the budget and that nothing is partly accepted
4. **Quotes**: Test valid, missing, ambiguous, acknowledged and foreign quotes plus acknowledgement after acceptance
5. **Rate and turns**: Test rolling limits, retries, restarts, fairness and challenge recovery under FR-014
6. **Results**: Test that each send creates one event for its app
7. **Lost answers**: Test 1,000 repeated requests, including stale scopes after relinking

## Complexity Tracking

No exceptions needed.
