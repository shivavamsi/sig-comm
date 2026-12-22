# Tasks: Send Direct Messages

**M1 Direct messages** · OUT-5 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [011](../011-receive-direct-messages/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/012-send-direct-messages/spec.md` and `specs/012-send-direct-messages/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Check `specs/012-send-direct-messages/research.md` against the pinned submission API. Follow the confirmed refusal for unknown timers in FR-010. Record all R1 answer classes in `docs/evidence/m1.md` before allowing network submission.

## Phase 2: Foundation (blocking)

- [ ] T003 Write generated part-state transitions in `crates/core/tests/send_state.rs`.
- [ ] T004 Define send, ordered part and final result states in `crates/core/src/send_state.rs` with immutable link, approval, chat and original timestamps.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test submission` and `cargo test --locked --workspace --test sending_interruptions`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Know the result of a send (Priority: P1) — MVP

**Goal** — Every accepted send ends with one clear result: sent, failed or unknown.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-007, FR-008, FR-009, FR-010, FR-011

**Independent test** — Fail the connection at each step of a send and compare the result with what Signal received.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add behavior tests in `crates/core/tests/submission.rs`. Map every R1 answer, challenge and unknown cause. Test 2,048-byte text, timer unknown or active, expired or suspended contacts, group denial and permanent failure.
- [ ] T006 [P] [US1] Add integration tests in `crates/daemon/tests/sending_interruptions.rs`. Inject definite refusals, changed devices, 1-second to 5-minute waits, longer server delays, sleep and revoked access. Require one durable result with correct part counts and no finished text.

### Implementation for User Story 1

- [ ] T007 [US1] Implement answer classification in `crates/core/src/submission_answer.rs` and definite-rejection retries in `crates/core/src/retry.rs`. Honor original timestamps, deadlines, device refresh and challenge holds.
- [ ] T008 [US1] Commit session changes with attempting state in `crates/store/src/outgoing.rs`. Recheck trust, timer and expiry before each submission and finalize the result and text deletion together.
- [ ] T009 [US1] Implement authenticated multi-device submission with the signed identity link in `crates/signal/src/submit.rs`. Wire `crates/daemon/src/sending.rs` to wait at most 30 seconds and handle operator intervention.
- [ ] T010 [US1] Run both focused checks and the independent test for US1 in `specs/012-send-direct-messages/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Never send twice by guessing (Priority: P1)

**Goal** — When the answer from Signal is lost, the daemon stops and reports `unknown`.

**Requirements** — FR-005, FR-006, FR-008, FR-009

**Independent test** — Lose the answer halfway through a send with several parts and restart.

### Tests for User Story 2

- [ ] T011 [P] [US2] Add behavior tests in `crates/core/tests/submission.rs`. Model interruption before submission, a lost answer, server errors and unexpected replies. Every ambiguous part must stop remaining parts.
- [ ] T012 [P] [US2] Add integration tests in `crates/daemon/tests/sending_interruptions.rs`. Force 1,000 interruptions around attempt and answer commits. Verify no duplicate automatic submission and exact known counts after restart. Relink with waiting and uncertain sends and require final results before their records are retired.

### Implementation for User Story 2

- [ ] T013 [US2] Recover unresolved attempts as unknown in `crates/store/src/outgoing.rs` and `crates/daemon/src/sending.rs`. Resume only eligible unsent or definitely rejected parts and never retry accepted ones. On relinking, finalize unfinished sends and retire their records in `crates/store/src/account.rs`.
- [ ] T014 [US2] Run both focused checks and the independent test for US2 in `specs/012-send-direct-messages/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Keep other devices in step (Priority: P3)

**Goal** — A message sent by the daemon appears on the account's phone.

**Requirements** — FR-007, FR-009, FR-011

**Independent test** — Send a text and check the phone.

### Tests for User Story 3

- [ ] T015 [P] [US3] Add behavior tests in `crates/core/tests/submission.rs`. Test successful recipient acceptance creates independent local-device work once, with no recipient state change on sync failure.
- [ ] T016 [P] [US3] Add integration tests in `crates/daemon/tests/sending_interruptions.rs`. Drop sync answers across restart and compare recipient submissions and the single original result with the simulated service.

### Implementation for User Story 3

- [ ] T017 [US3] Connect `crates/daemon/src/sending.rs` to `crates/signal/src/sync.rs` from 010. Keep failure reporting separate and verify own-device copies cannot echo into inbound events. Commit sync work with acceptance per 010 FR-011. Resume pending copies only.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/012-send-direct-messages/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check every uncertain outcome and recheck authorization at handoff. Document metadata visible on the authenticated connection.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/012-send-direct-messages/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/012-send-direct-messages/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Finish `docs/evidence/m1.md` with official direct exchange, device sync, early RSS and CPU, wake timing, submission costs, stable identifiers, key maintenance and redelivery observations. Review 013–025 against these results before M2.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use recorded attempts to test restart. Simulate device sync independently of the final send outcome.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `submission.rs` | T006 in `sending_interruptions.rs` |
| US2 | T011 in `submission.rs` | T012 in `sending_interruptions.rs` |
| US3 | T015 in `submission.rs` | T016 in `sending_interruptions.rs` |

## Implementation Strategy

Start with US1 (Know the result of a send). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
