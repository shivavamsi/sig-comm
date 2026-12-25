# Tasks: Message Delivery to Apps

**M2 Apps and terminal** · IN-2, IPC-5 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [011](../011-receive-direct-messages/tasks.md), [014](../014-connect-local-apps/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 014.

## Phase 1: Setup

- [X] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/015-deliver-to-apps/spec.md` and `specs/015-deliver-to-apps/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [X] T002 Confirm the 014 socket contract, caller isolation and ownership rules in `specs/015-deliver-to-apps/spec.md`. Compare message/result replay with `specs/013-define-message-contract/contracts/app-protocol.md`.

## Phase 2: Foundation (blocking)

- [X] T003 Write scoped replay fixtures in `crates/daemon/tests/replay_order.rs` with multiple chats, two apps, permanent assignment IDs, pending messages and synthetic send results. Verify the missing replay boundary fails first.

**Rules** — Principles III, VI and VII and [After Every Code Change](../../.specify/memory/constitution.md#after-every-code-change) apply to every task.

**Focused checks** — Run `cargo test --locked --workspace --test delivery` and `cargo test --locked --workspace --test replay_order`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Receive messages after being away (Priority: P1) — MVP

**Goal** — An app reconnects and receives everything it missed, in order, before new messages.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006, FR-007, FR-011, FR-012

**Independent test** — Disconnect before acknowledging, send another text, then reconnect.

### Tests for User Story 1

- [X] T004 [P] [US1] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/delivery.rs`. Verify empty and populated replay_end, per-chat save order, arrivals during replay, restricted chat sessions, changed assignments and one event being written per app.
- [X] T005 [P] [US1] Add integration tests in `crates/daemon/tests/replay_order.rs`. Disconnect during replay, remove trust or the app, and fill 500 slots. Never release revoked text or transfer content-free results. Require explicit retirement of pending work. Recreate an app with the same name and UID and reject reads and acknowledgements of old events. Stall one live reader while another receives events. Reconnect and verify complete replay for the stalled app. Relink and require the old events, results and acknowledged IDs to be gone.

### Implementation for User Story 1

- [X] T006 [US1] Capture the newest saved event at hello and track replay progress per connection in `crates/core/src/replay.rs`. Select only scoped records by owner and assignment in `crates/store/src/delivery.rs`. Use scope_id for ownership of messages, results and acknowledgements.
- [X] T007 [US1] Drive `crates/daemon/src/delivering.rs` through `crates/daemon/src/app_connection.rs`, rechecking access before each write. Emit replay_end once, then stream live work without waiting for every ack. Preserve original result ownership.
- [X] T008 [US1] Reject app removal with outstanding events until the administrator confirms unchanged counts in `crates/daemon/src/settings_file.rs`. Retire records transactionally in `crates/store/src/delivery.rs`, and with their link in `crates/store/src/account.rs`.
- [X] T009 [US1] Run both focused checks and the independent test for US1 in `specs/015-deliver-to-apps/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Take responsibility once (Priority: P1)

**Goal** — An app acknowledges an event and it never returns within the tested window.

**Requirements** — FR-006, FR-007, FR-008, FR-009, FR-011, FR-013

**Independent test** — Lose the acknowledgement before and after it is saved.

### Tests for User Story 2

- [X] T010 [P] [US2] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/delivery.rs`. Test repeated, unknown, cross-app and cross-chat acknowledgements, 10,000 retained IDs and the 24-hour boundary.
- [X] T011 [P] [US2] Add integration tests in `crates/daemon/tests/replay_order.rs`. Interrupt before and after durable acknowledgement and drop its reply. Verify identical replay IDs, no loss, deletion on commit and safe repeats within retention.

### Implementation for User Story 2

- [X] T012 [US2] Commit scoped acknowledgement, text removal and content-free ID history together in `crates/store/src/delivery.rs`. Return unknown_event beyond retention and answer only after commit from `crates/daemon/src/delivering.rs`.
- [X] T013 [US2] Run both focused checks and the independent test for US2 in `specs/015-deliver-to-apps/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

- [X] T021 [US2] Test shared delivery, independent acknowledgement and replay after disconnect. Count a single discard when no listener matches. Verify the final acknowledgement removes the text.

## Phase 5: User Story 3 - Recognize old messages (Priority: P2)

**Goal** — An app can see that a message was delayed and decide whether to act on it.

**Requirements** — FR-010, FR-013

**Independent test** — Deliver messages with ages around five minutes and with unreliable times.

### Tests for User Story 3

- [X] T014 [P] [US3] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/delivery.rs`. Test both ages immediately below, at and above five minutes, plus future, missing and uncertain time.
- [X] T015 [P] [US3] Add integration tests in `crates/daemon/tests/replay_order.rs`. Advance time while disconnected. Require a new delay flag on replay, unchanged original times and no delay field on delivery results.

### Implementation for User Story 3

- [X] T016 [US3] Compute the flag at each message write with `crates/core/src/delay.rs` and `crates/daemon/src/delivering.rs`. Explain why sender time and a false delay flag cannot authorize actions in `docs/app-guide.md`.
- [X] T017 [US3] Run both focused checks and the independent test for US3 in `specs/015-deliver-to-apps/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T018 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Review scoped delivery and acknowledgement races. Distinguish withdrawn text from content-free results owed to the original app.
- [ ] T019 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/015-deliver-to-apps/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/015-deliver-to-apps/spec.md`. List failures and skipped checks with reasons.
- [X] T020 Run all six cases in `specs/015-deliver-to-apps/quickstart.md` including 1,000 disconnections, measure time to a reading app against 50 ms and document deduplication and freshness duties in `docs/app-guide.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Seed saved events for acknowledgement tests. Use controlled timestamps to check freshness independently of replay order.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `delivery.rs` | T005 in `replay_order.rs` |
| US2 | T010 in `delivery.rs` | T011 in `replay_order.rs` |
| US3 | T014 in `delivery.rs` | T015 in `replay_order.rs` |

## Implementation Strategy

Start with US1 (Receive messages after being away). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.
