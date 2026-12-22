# Tasks: Terminal Messaging

**M2 Apps and terminal** · CLI-1, CLI-2, CLI-3, CLI-4 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/messaging-commands.md](contracts/messaging-commands.md), [quickstart.md](quickstart.md)

**Prerequisites** — [017](../017-format-messages/tasks.md), [019](../019-report-health/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 017 and 019. It completes the M2 evidence.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/020-terminal-messaging/spec.md` and `specs/020-terminal-messaging/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Require completion of 017 and 019 in `specs/020-terminal-messaging/plan.md`. Use the root-provisioned ordinary terminal UID with an explicit test route and compare `specs/020-terminal-messaging/contracts/messaging-commands.md` with the app contract.

## Phase 2: Foundation (blocking)

- [ ] T003 Create a failing simulated daemon and interrupted-output harness in `crates/cli/tests/terminal_session.rs`.
- [ ] T004 Implement verified terminal hello, one session and common error exits in `crates/cli/src/messaging_session.rs`. Never open private storage. Include the hello scope_id on every send, including chat.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test messaging_commands` and `cargo test --locked --workspace --test terminal_session`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Chat from the terminal (Priority: P1) — MVP

**Goal** — The operator opens one conversation, sees waiting and new messages and types replies.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-006, FR-007, FR-008, FR-009, FR-010, FR-011, FR-012, FR-013

**Independent test** — Hold a two-way conversation with a trusted contact without another app.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Check scoped chat, local /quit, interrupt and EOF, incoming /quit, busy exits, other apps and an assignment change.
- [ ] T006 [P] [US1] Add integration tests in `crates/cli/tests/terminal_session.rs`. Inject control and direction characters, spoofed continuation lines, missing alias or time and delayed events. Check flush before ack, no transcript and no unintended commands. Replay a delivery without a chat field after restart. Expect the send ID and no alias.

### Implementation for User Story 1

- [ ] T007 [US1] Render safe indented local-time messages and complete result counts in `crates/cli/src/display.rs`. Use the ACI fallback and visible control codes. Flush before acknowledging in `crates/cli/src/messaging_session.rs`.
- [ ] T008 [US1] Implement bounded input and connection handling in `crates/cli/src/commands/chat.rs`. Send nonempty lines only to the selected chat. Register commands in `crates/cli/src/main.rs` and document the dedicated account, routes, shell history and scrollback in `docs/terminal.md`.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/020-terminal-messaging/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Read messages without losing any (Priority: P1)

**Goal** — The operator checks the inbox or listens, and a message counts as read only after it was shown.

**Requirements** — FR-001, FR-002, FR-004, FR-008, FR-009, FR-010, FR-011, FR-012, FR-013

**Independent test** — Interrupt output while messages are being printed.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Test empty and populated inbox, replay_end followed by live events, duplicate listeners, missing access and interrupt exit codes.
- [ ] T011 [P] [US2] Add integration tests in `crates/cli/tests/terminal_session.rs`. Interrupt output at 1,000 points including full disk, broken pipe, flush error and lost acknowledgement. Require stable IDs and no loss of unseen events.

### Implementation for User Story 2

- [ ] T012 [US2] Implement `crates/cli/src/commands/inbox.rs` through the replay boundary and `crates/cli/src/commands/listen.rs` for continuing delivery. Stop on output failure without acknowledging the failed event and explain possible repeats and why scripts that only send must run `inbox` in `docs/terminal.md`.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/020-terminal-messaging/spec.md`. Verify scenarios 1–5 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Send one message (Priority: P2)

**Goal** — The operator or a script sends one text and sees that it was queued.

**Requirements** — FR-001, FR-004, FR-005, FR-006, FR-007, FR-011, FR-012

**Independent test** — Send text given directly and through standard input.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/020-terminal-messaging/contracts/messaging-commands.md` in `crates/cli/tests/messaging_commands.rs`. Check argument and stdin input, empty or oversized text, busy or denied routes and queued output distinct from sent.
- [ ] T015 [P] [US3] Add integration tests in `crates/cli/tests/terminal_session.rs`. Drop the acceptance response, repeat once with the same client ID and inject unknown. Require no second logical send or consumption of queued inbound events. Change scope_id on reconnect and assert no retry.

### Implementation for User Story 3

- [ ] T016 [US3] Implement `crates/cli/src/commands/send.rs` with bounded plain-text input, one generated client ID, one same-ID recovery after lost IPC response and no new send after an uncertain outcome. Show queued and the send ID only after acceptance. Stop on a changed scope and report the unresolved outcome.
- [ ] T017 [US3] Run both focused checks and the independent test for US3 in `specs/020-terminal-messaging/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T018 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check terminal escaping, shell-history guidance and failure between displaying and acknowledging a message.
- [ ] T019 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/020-terminal-messaging/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/020-terminal-messaging/spec.md`. List failures and skipped checks with reasons.
- [ ] T020 Complete `docs/evidence/m2.md` using `specs/020-terminal-messaging/quickstart.md`. Include all four commands, a conversation under five minutes, startup below 200 ms, mixed routing, contract fixtures, refusals, saturation, replay, client ID retention and the disappearing-message exclusion before M3.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Reuse the verified session and display logic for inbox and listen. Test one-shot send against a separate simulated session.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `messaging_commands.rs` | T006 in `terminal_session.rs` |
| US2 | T010 in `messaging_commands.rs` | T011 in `terminal_session.rs` |
| US3 | T014 in `messaging_commands.rs` | T015 in `terminal_session.rs` |

## Implementation Strategy

Start with US1 (Chat from the terminal). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
