# Implementation Plan: Terminal Messaging

**Branch**: `feature/020-terminal-messaging` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/020-terminal-messaging/spec.md`

## Summary

Add `send`, `inbox`, `listen` and `chat` to the command-line program. It is an ordinary app with its own
account and stores nothing.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: clap. No new library

**Storage**: None

**Testing**: `cargo test` with a simulated daemon, output that fails, and a real terminal session

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A command starts within 200 ms

**Constraints**: One messaging command at a time and the limits of every app

**Scale/Scope**: Four commands

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: It uses the app socket like every other app and has no special rights |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: It contains no Signal code and no key |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Input lines are limited to 10,240 bytes, the most that can be sent |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: An event is acknowledged only after it was written and flushed |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Nothing is stored. Harmful characters are made visible |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Output that fails or stops at each position is tested |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Two threads are enough. No terminal interface library |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Commands use the client from 014 and contain only presentation |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Every command is defined in the baseline table |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 017 and 019. It completes the M2 evidence |

**Requirements covered**: CLI-1, CLI-2, CLI-3, CLI-4

**Threat model changes**: Received text that controls the terminal, and messages lost during output.
Mitigations are visible control characters and acknowledgement after output. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/020-terminal-messaging/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/messaging-commands.md    # Messaging commands
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/cli/src/
├── commands/                  # send.rs, inbox.rs, listen.rs and chat.rs
├── display.rs                 # Safe text, times and warnings
└── messaging_session.rs       # Shared connection and acknowledgement
docs/terminal.md               # Account, history, scrollback and replays
docs/evidence/m2.md
```

**Structure Decision**: Extends `cli`. See the [messaging commands](contracts/messaging-commands.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Display**: Test control sequences, right-to-left text, delays and missing times
2. **Acknowledge after output**: Test closed output, a full disk and interruption at each step
3. **send**: Test argument, standard input, lost answer and refusals
4. **inbox and listen**: Test empty queues, order and interruption
5. **chat**: Test `/quit`, end of input, other chats and a changed assignment
6. **M2 evidence**: Hold a conversation without another app and complete `docs/evidence/m2.md`

## Complexity Tracking

No exceptions needed.
