# Tasks: Encryption Session Maintenance

**M1 Direct messages** · SP-1, SP-3, SP-4 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [009](../009-setup-trust/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/010-maintain-sessions/spec.md` and `specs/010-maintain-sessions/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Compare `specs/010-maintain-sessions/research.md` thresholds and the ProtocolRecords boundary in `specs/002-design-architecture/contracts/component-boundaries.md` against the official pins recorded in `docs/dependencies.md`. Record any mismatch before enabling maintenance.

## Phase 2: Foundation (blocking)

- [ ] T003 Test rollback on a failed record write and a dropped reply in `crates/store/tests/protocol.rs`.
- [ ] T004 Define `crates/core/src/protocol_records.rs` and implement opaque link and device scoped operations in `crates/store/src/protocol.rs` inside the current state transaction.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test maintenance` and `cargo test --locked --workspace --test mixed_operations`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Keep working over time (Priority: P1) — MVP

**Goal** — The daemon supplies and renews its keys and the operator notices nothing.

**Requirements** — FR-001, FR-002, FR-007, FR-008, FR-009

**Independent test** — Use up one-time keys and move time forward, then confirm that they are refilled and renewed.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add behavior tests in `crates/core/tests/maintenance.rs`. Use a controlled clock and both identities to test 9 versus 10 keys, reconnect, six-hour checks, 36-hour renewal, 14-day overdue reporting and 90-day cleanup.
- [ ] T006 [P] [US1] Add integration tests in `crates/daemon/tests/mixed_operations.rs`. Run 10,000 mixed operations with shared sessions, interrupt uploads and simulate 90 days. Assert no concurrent mutation, premature key loss or lost progress.

### Implementation for User Story 1

- [ ] T007 [US1] Implement inventory and signed-key policy in `crates/core/src/key_supply.rs`. Upload 100 of each depleted kind, retain at least five signed keys and persist maintenance progress in `crates/store/src/protocol.rs`.
- [ ] T008 [US1] Serialize libsignal session mutations in `crates/signal/src/sessions.rs` via `crates/daemon/src/state_thread.rs`. Save private keys before public upload in `crates/signal/src/key_upload.rs`. Resume interrupted work and report overdue maintenance.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/010-maintain-sessions/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Recover from a broken session (Priority: P1)

**Goal** — A trusted contact's message cannot be read, and the daemon attempts a limited repair without affecting others.

**Requirements** — FR-003, FR-004, FR-005, FR-006

**Independent test** — Break one session and send from several contacts.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `crates/core/tests/maintenance.rs`. Generate malformed, duplicate, changed-identity and repairable failures. Reject arbitrary resets and all recovery traffic to untrusted senders.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/mixed_operations.rs`. Test one repair per device per hour and five per contact per day, exhaustion, restart and an unrelated healthy contact.

### Implementation for User Story 2

- [ ] T012 [US2] Classify errors in `crates/core/src/protocol_error.rs` and apply bounded persistent allowances in `crates/core/src/repair.rs` and `crates/store/src/protocol.rs`. Route identity changes to suspension.
- [ ] T013 [US2] Use libsignal recovery only for authorized repairable failures in `crates/signal/src/sessions.rs`. Count discarded unreadable input without retaining text or claiming recovery.
- [ ] T014 [US2] Run both focused checks and the independent test for US2 in `specs/010-maintain-sessions/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Follow device changes (Priority: P2)

**Goal** — A contact adds or removes a device and messages continue correctly.

**Requirements** — FR-010, FR-011

**Independent test** — Add and remove devices on a test contact.

### Tests for User Story 3

- [ ] T015 [P] [US3] Add behavior tests in `crates/core/tests/maintenance.rs`. Check added and removed peer and own devices, including removal during a refresh and stale session records.
- [ ] T016 [P] [US3] Add integration tests in `crates/daemon/tests/mixed_operations.rs`. Fail every sync after acceptance, then restart. Confirm no additional recipient submission and an unchanged recipient result. Rotate through six sessions and retain the current and four newest previous sessions. Check expiry, capacity, retirement and interrupted sync. Require cleanup and no duplicate attempts.

### Implementation for User Story 3

- [ ] T017 [US3] Refresh device sets and bound saved session history in `crates/signal/src/devices.rs` and `crates/store/src/protocol.rs`. Preserve the link boundary on replacement.
- [ ] T018 [US3] Prepare one encrypted own-device copy per accepted part in `crates/signal/src/sync.rs` after recipient acceptance and track failures separately in `crates/store/src/protocol.rs`.
- [ ] T019 [US3] Run both focused checks and the independent test for US3 in `specs/010-maintain-sessions/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T020 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Ensure hostile input cannot trigger unbounded repair, lose uploaded keys or mutate shared records concurrently.
- [ ] T021 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/010-maintain-sessions/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/010-maintain-sessions/spec.md`. List failures and skipped checks with reasons.
- [ ] T022 Benchmark 10,000 mixed operations under `specs/010-maintain-sessions/quickstart.md` and record the key schedule, session retention and protocol time excluding disk against the 10 ms target in `docs/evidence/m1.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Seed maintenance records for recovery and device-change tests. Keep repair and device sync subject to the same trust checks.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `maintenance.rs` | T006 in `mixed_operations.rs` |
| US2 | T010 in `maintenance.rs` | T011 in `mixed_operations.rs` |
| US3 | T015 in `maintenance.rs` | T016 in `mixed_operations.rs` |

## Implementation Strategy

Start with US1 (Keep working over time). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
