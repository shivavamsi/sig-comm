# Tasks: Safe Trust and Assignment Changes

**M2 Apps and terminal** · TR-6 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [009](../009-setup-trust/tasks.md), [015](../015-deliver-to-apps/tasks.md), [016](../016-accept-app-sends/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 016.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/018-handle-trust-changes/spec.md` and `specs/018-handle-trust-changes/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Check approval and assignment IDs from 009 and 014 against `specs/018-handle-trust-changes/data-model.md` and `docs/app-guide.md`. Confirm the 015 and 016 tests preserve result ownership and do not rely on aliases.

## Phase 2: Foundation (blocking)

- [ ] T003 Create a failing test matrix covering each kind of trust or assignment change in `crates/core/tests/withdrawal.rs` for unacknowledged input, queued parts, active submissions, partial writes and completed results. Use generation IDs and independent controlled clocks.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test withdrawal` and `cargo test --locked --workspace --test handover`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Cut off a contact with waiting work (Priority: P1) — MVP

**Goal** — The administrator removes a contact and nothing waiting for them is delivered or sent.

**Requirements** — FR-003, FR-004, FR-005, FR-006, FR-007, FR-008, FR-009, FR-010

**Independent test** — Remove a contact with waiting messages in both directions.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/006-setup-privileges/contracts/admin-control.md` in `crates/core/tests/withdrawal.rs`. Test removal, identity suspension, reapproval and an unchanged contact. Require discard counts and correct sent, failed or unknown results.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/handover.rs`. Race a partial socket write and Signal submission against withdrawal. Test answer just before and after one second and crashes on both sides of commit.

### Implementation for User Story 1

- [ ] T006 [US1] Compute exact withdrawal effects in `crates/core/src/withdrawal.rs` and atomically revoke, delete affected text and finalize sends in `crates/store/src/withdrawal.rs`. Preserve extra group review for 025.
- [ ] T007 [US1] Stop affected writers and close partial lines in `crates/daemon/src/handover.rs`. Wait at most one second for an in-flight answer, then record unknown and never retry. Report effects via `crates/cli/src/commands/untrust.rs` and `crates/cli/src/commands/trust.rs`.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/018-handle-trust-changes/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Move a chat to another app (Priority: P1)

**Goal** — The administrator assigns a chat to a new app, which receives only new messages.

**Requirements** — FR-003, FR-004, FR-005, FR-006, FR-007, FR-008

**Independent test** — Move a chat with waiting work between two apps.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/006-setup-privileges/contracts/admin-control.md` in `crates/core/tests/withdrawal.rs`. Test reassignment, UID change and alias reuse with unrelated bindings. Preserve unchanged IDs and results for the original app.
- [ ] T010 [P] [US2] Add integration tests in `crates/daemon/tests/handover.rs`. Move a chat between apps during delivery and restart. Confirm the new app sees only newly authorized traffic and the prior scoped connection ends.

### Implementation for User Story 2

- [ ] T011 [US2] Compare complete assignment sets in `crates/core/src/withdrawal.rs`. Apply only differences in `crates/store/src/withdrawal.rs` and invalidate affected routes and sessions through `crates/daemon/src/handover.rs` before reporting success.
- [ ] T012 [US2] Run both focused checks and the independent test for US2 in `specs/018-handle-trust-changes/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Refuse a bad change (Priority: P2)

**Goal** — A change with an error leaves everything as it was.

**Requirements** — FR-001, FR-002, FR-006

**Independent test** — Apply a change with one error among valid entries.

### Tests for User Story 3

- [ ] T013 [P] [US3] Add contract tests for `specs/006-setup-privileges/contracts/admin-control.md` in `crates/core/tests/withdrawal.rs`. Reject a single invalid entry in a valid batch and ensure no partial counts or misleading success.
- [ ] T014 [P] [US3] Add integration tests in `crates/daemon/tests/handover.rs`. Mix failed reloads, no-op changes and forced stops while traffic flows. Check every durable state is entirely before or after a valid change.

### Implementation for User Story 3

- [ ] T015 [US3] Wire all-or-nothing settings validation and effect commits into `crates/daemon/src/settings_file.rs`. Display safe counts, reasons and uncertain results in `crates/cli/src/commands/reload.rs` only after success.
- [ ] T016 [US3] Run both focused checks and the independent test for US3 in `specs/018-handle-trust-changes/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T017 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify that stale aliases, old assignment IDs, partially written lines and reapproval cannot restore withdrawn access.
- [ ] T018 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/018-handle-trust-changes/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/018-handle-trust-changes/spec.md`. List failures and skipped checks with reasons.
- [ ] T019 Exercise 1,000 changes under traffic and a full 500-message plus 500-part queue. Verify the two-second bound and no cross-owner transfer using `specs/018-handle-trust-changes/quickstart.md`. Document irretrievable handoffs in `docs/app-guide.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Exercise reassignment with the same withdrawal rules as revocation. Test invalid changes against a fresh snapshot. Coordinate shared files with 017 if they overlap.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `withdrawal.rs` | T005 in `handover.rs` |
| US2 | T009 in `withdrawal.rs` | T010 in `handover.rs` |
| US3 | T013 in `withdrawal.rs` | T014 in `handover.rs` |

## Implementation Strategy

Start with US1 (Cut off a contact with waiting work). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
