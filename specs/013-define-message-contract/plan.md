# Implementation Plan: Message Input and Output Contract

**Branch**: `feature/013-define-message-contract` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/013-define-message-contract/spec.md`

## Summary

Publish version 1 of the app protocol with exact fields, limits, error reasons and shared examples, and
build the code that reads and writes it. No socket is opened in this spec.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: serde and serde_json. Test only: proptest

**Storage**: None

**Testing**: Shared example files checked by `cargo test`, property tests and one hour of generated
malformed input

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Reading the largest line takes under 5 ms

**Constraints**: 1,048,576 bytes for each line, nesting of 4 levels, 64 bytes for request IDs and 128 for
client IDs

**Scale/Scope**: Four requests and four notifications

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Anything not described exactly is refused. Errors do not reveal other chats |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Line size is checked while reading, before the text is parsed. Depth and field sizes are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: A partial line has no effect |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Errors contain a reason and never repeat input. Examples use invented data |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Every rule has a valid and an invalid example, written before the parser |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Two small libraries that libsignal already includes |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Format types stay in `contract` and are converted to core types at the edge |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: All fields and errors are fixed in the published contract |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: the M1 evidence from 012 must be complete before coding |

**Requirements covered**: IN-1, IPC-3, IPC-4

**Threat model changes**: Hostile input from an app. Mitigations are the size limit before parsing, strict
fields and errors without content. Test: one hour of malformed input.

## Project Structure

### Documentation (this feature)

```text
specs/013-define-message-contract/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/app-protocol.md          # App protocol, version 1
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/contract/
├── src/
│   ├── lines.rs               # Existing reader, now with the app limit
│   ├── request.rs             # hello, send, ack and health
│   ├── notification.rs        # message, delivery, health and replay_end
│   ├── rejection.rs           # Error codes and reasons
│   └── session.rs             # Allowed order of requests
└── examples/                  # valid/ and invalid/, one exchange in each file
docs/app-protocol.md           # Published contract for app authors
```

**Structure Decision**: Extends `contract` from 006. The published document starts from the [app
protocol](contracts/app-protocol.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Examples**: Write the valid and invalid files from the contract. They fail first
2. **Lines**: Test exact limits, partial lines, invalid UTF-8 and several lines at once
3. **Requests**: Test unknown, repeated, missing and wrongly typed fields, batches and missing IDs
4. **Notifications**: Test unchanged Unicode, missing sent time and missing alias
5. **Session order**: Test that `hello` comes first and only once
6. **Malformed input**: Run generated input for one hour and record peak memory
7. **Publication**: Test that every example in the document matches an example file

## Complexity Tracking

No exceptions needed.
