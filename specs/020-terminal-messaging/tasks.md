# Tasks: Terminal Messaging

This is the implementation record. Unchecked items require verification in the
[release validation guide](../../docs/validation.md).

**M2 Apps and terminal** · CLI-1, CLI-2, CLI-3, CLI-4 · [Specification index](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/messaging-commands.md](contracts/messaging-commands.md), [quickstart.md](quickstart.md)

**Prerequisites** [017](../017-format-messages/tasks.md), [019](../019-report-health/tasks.md). Paths in tasks are relative to the repository root.

- Complete 017 and 019. It completes the M2 evidence.

## Phase 1: Setup

- [X] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/validation.md`. Check `specs/020-terminal-messaging/spec.md` and `specs/020-terminal-messaging/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Require completion of 017 and 019 in `specs/020-terminal-messaging/plan.md`. Use the configured terminal UID with an explicit test route and compare `specs/020-terminal-messaging/contracts/messaging-commands.md` with the app contract.

## Phase 2: Foundation (blocking)

- [X] T003 Create a failing simulated daemon and interrupted-output harness in `crates/cli/tests/terminal_session.rs`.
- [X] T004 Implement verified terminal hello, one session and common error exits in `crates/cli/src/messaging_session.rs`. Never open private storage. Include the hello scope_id on every send, including chat.

**Rules** Principles III, VI and VII and [After Every Code Change](../../.specify/memory/constitution.md#after-every-code-change) apply to every task.

**Focused checks** Run `cargo test --locked --workspace --test messaging_commands` and `cargo test --locked --workspace --test terminal_session`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Chat from the terminal (Priority: P1)

**Goal** The operator opens one conversation, sees waiting and new messages and types replies.

**Requirements** FR-001, FR-002, FR-003, FR-004, FR-006, FR-007, FR-008, FR-009, FR-010, FR-011, FR-012, FR-013

**Independent test** Hold a two-way conversation with a trusted contact without another app.

### Tests for User Story 1

- [X] T005 [P] [US1] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Check scoped chat, local /quit, interrupt and EOF, incoming /quit, busy exits, other apps and an assignment change.
- [X] T006 [P] [US1] Add integration tests in `crates/cli/tests/terminal_session.rs`. Inject control and direction characters, spoofed continuation lines, missing alias or time and delayed events. Check flush before ack, no transcript and no unintended commands. Replay a delivery without a chat field after restart. Expect the send ID and no alias.

### Implementation for User Story 1

- [X] T007 [US1] Render safe indented local-time messages and complete result counts in `crates/cli/src/display.rs`. Use the ACI fallback and visible control codes. Flush before acknowledging in `crates/cli/src/messaging_session.rs`.
- [X] T008 [US1] Implement bounded input and connection handling in `crates/cli/src/commands/chat.rs`. Send nonempty lines only to the selected chat. Register commands in `crates/cli/src/main.rs` and document the account, routes, shell history and scrollback in `docs/terminal.md`.
- [X] T009 [US1] Run both focused checks and the independent test for US1 in `specs/020-terminal-messaging/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Read messages without losing any (Priority: P1)

**Goal** The operator checks the inbox or listens, and a message counts as read only after it was shown.

**Requirements** FR-001, FR-002, FR-004, FR-008, FR-009, FR-010, FR-011, FR-012, FR-013

**Independent test** Interrupt output while messages are being printed.

### Tests for User Story 2

- [X] T010 [P] [US2] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Test empty and populated inbox, replay_end followed by live events, duplicate listeners, missing access and interrupt exit codes.
- [X] T011 [P] [US2] Add integration tests in `crates/cli/tests/terminal_session.rs`. Interrupt output at 1,000 points including full disk, broken pipe, flush error and lost acknowledgement. Require stable IDs and no loss of unseen events.

### Implementation for User Story 2

- [X] T012 [US2] Implement `crates/cli/src/commands/inbox.rs` through the replay boundary and `crates/cli/src/commands/listen.rs` for continuing delivery. Stop on output failure without acknowledging the failed event and explain possible repeats and why scripts that only send must run `inbox` in `docs/terminal.md`.
- [X] T013 [US2] Run both focused checks and the independent test for US2 in `specs/020-terminal-messaging/spec.md`. Verify scenarios 1–5 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Send one message (Priority: P2)

**Goal** The operator or a script sends one text and sees that it was queued.

**Requirements** FR-001, FR-004, FR-005, FR-006, FR-007, FR-011, FR-012

**Independent test** Send text given directly and through standard input.

### Tests for User Story 3

- [X] T014 [P] [US3] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Check argument and stdin input, empty or oversized text, busy or denied routes and queued output distinct from sent.
- [X] T015 [P] [US3] Add integration tests in `crates/cli/tests/terminal_session.rs`. Drop the acceptance response, repeat once with the same client ID and inject unknown. Require no second logical send or consumption of queued inbound events. Change scope_id on reconnect and assert no retry.

### Implementation for User Story 3

- [X] T016 [US3] Implement `crates/cli/src/commands/send.rs` with bounded plain-text input, one generated client ID, one same-ID recovery after lost IPC response and no new send after an uncertain outcome. Show queued and the send ID only after acceptance. Stop on a changed scope and report the unresolved outcome.
- [X] T017 [US3] Run both focused checks and the independent test for US3 in `specs/020-terminal-messaging/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T018 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check terminal escaping, shell-history guidance and failure between displaying and acknowledging a message.
- [ ] T019 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/020-terminal-messaging/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/020-terminal-messaging/spec.md`. List failures and skipped checks with reasons.
- [ ] T020 Complete `docs/validation.md` using `specs/020-terminal-messaging/quickstart.md`. Include all four commands, a conversation under five minutes, startup below 200 ms, mixed routing, contract fixtures, refusals, saturation, replay, client ID retention and the disappearing-message exclusion before M3.

## Implementation dependencies

Setup → Foundation → US1 → US2 → US3 → Polish.

Reuse the verified session and display logic for inbox and listen. Test one-shot send against a separate simulated session.
