# Tasks: Group Sending

**M4 Groups** · TR-4 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/confirm-group.md](contracts/confirm-group.md), [quickstart.md](quickstart.md)

**Prerequisites** — [024](../024-approve-groups/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 024. If its evidence fails, group sending stays off.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M3 gate in `docs/evidence/m3.md`. Check `specs/025-send-to-groups/spec.md` and `specs/025-send-to-groups/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Require 024 real-group evidence in `docs/evidence/m4.md`. Check fresh authenticated membership and exact audience enforcement against `specs/025-send-to-groups/contracts/confirm-group.md`. Keep sending disabled and report any missing proof.

## Phase 2: Foundation (blocking)

- [ ] T003 Test rejection of unknown, stale and mismatched recipients in `crates/core/tests/audience.rs` before defining the exact approval ID, version, members and paused or blocked states in `crates/core/src/audience.rs`. Deny by default until all send safeguards pass.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test confirm_group` and `cargo test --locked --workspace --test group_sending`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Send to the approved audience (Priority: P1) — MVP

**Goal** — An app sends a text and it reaches exactly the members the administrator approved.

**Requirements** — FR-001, FR-002, FR-007, FR-008, FR-011, FR-013, FR-014

**Independent test** — Send to a test group and compare recipients with the approved list. Use controlled transport here. Defer the live group exchange until all three stories pass.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/025-send-to-groups/contracts/confirm-group.md` in `crates/cli/tests/confirm_group.rs`. Check the initial approved membership against current state, departures without expansion, unknown state and changed identities.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/group_sending.rs`. Inject a departure or suspension during submission and a changed membership before retry. Verify no unapproved destination is attempted and group state updates are serialized. Turn the timer on before acceptance and while a send waits. Require a refusal and then a final `timer_active` result.

### Implementation for User Story 1

- [ ] T006 [US1] Implement current-versus-approved comparison and immediate departure exclusion in `crates/core/src/audience.rs`. Persist exact approved versions in `crates/store/src/audience.rs` and block if eligibility cannot be proven.
- [ ] T007 [US1] Fetch fresh membership and the timer for each attempt in `crates/signal/src/groups/submit.rs`. Recheck both before each handoff and use libsignal direct encryption with group context sequentially. Keep production dispatch disabled pending US2 and US3.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/025-send-to-groups/spec.md`. Verify scenarios 1–4 in isolation.

## Phase 4: User Story 2 - Pause when someone joins (Priority: P1)

**Goal** — A person joins or rejoins and sending stops until the administrator approves the new audience.

**Requirements** — FR-003, FR-004, FR-005, FR-006, FR-008, FR-009, FR-010

**Independent test** — Add a member while messages are waiting.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/025-send-to-groups/contracts/confirm-group.md` in `crates/cli/tests/confirm_group.rs`. Check confirm-group shows the full audience, known changes, unexplained revisions and revoked contacts. Reject missing terminal, stale answers, unverified identities and any response other than yes. After review allow the revoked reader but reject their input. Keep suspended readers blocked.
- [ ] T010 [P] [US2] Add integration tests in `crates/daemon/tests/group_sending.rs`. Run 1,000 pre-submission changes. Require cancellation on expansion, unaffected eligible inbound messages and no revival of queued work after confirmation. Include identical members after a missed leave and rejoin. Require cancellation and a pause until confirmation. Relink and require old audiences and member attempts to be gone.

### Implementation for User Story 2

- [ ] T011 [US2] Pause and atomically retire affected queued sends through `crates/store/src/audience.rs` and `crates/store/src/withdrawal.rs` on audience expansion or an unexplained revision change. Require review of revoked readers while retaining individual input blocks. Retire audiences and member attempts with their link in `crates/store/src/account.rs`.
- [ ] T012 [US2] Implement `crates/cli/src/commands/confirm_group.rs` with two authenticated fetches around interactive confirmation. Save only an identical reviewed revision. Keep identity verification separate from audience approval.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/025-send-to-groups/spec.md`. Verify scenarios 1–5 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Report partial results (Priority: P2)

**Goal** — Signal accepts a group message for only some members, and the app is told truthfully.

**Requirements** — FR-001, FR-011, FR-012, FR-013

**Independent test** — Make sending fail for some members.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/025-send-to-groups/contracts/confirm-group.md` in `crates/cli/tests/confirm_group.rs`. Enumerate confirmed, definite temporary, permanent and uncertain outcomes and verify group delivery fields without member IDs. For three recipients and two parts, confirm all first parts and two second parts. Lose the last answer. Expect unknown, 1/2 parts and 2/3 members.
- [ ] T015 [P] [US3] Add integration tests in `crates/daemon/tests/group_sending.rs`. Interrupt before and after individual submissions. Lose a member response, respect server waits and assert no repeated accepted or ambiguous member and no later part after uncertainty.

### Implementation for User Story 3

- [ ] T016 [US3] Implement `crates/core/src/group_result.rs` for honest counts, partly_accepted failure and unknown precedence. Persist each member state before submission in `crates/store/src/audience.rs`. Only definite temporary refusals qualify for retry. Count distinct recipients with all parts confirmed per FR-012.
- [ ] T017 [US3] Wire `crates/daemon/src/sending.rs` and `crates/signal/src/groups/submit.rs` to 012 and 016. Charge one global attempt per part attempt, honor shared delays and emit one durable result. Enable only after all authorization, recovery and audience tests pass.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/025-send-to-groups/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify audience freshness, per-member uncertainty and interactive confirmation under races. Keep sending disabled without proof.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/025-send-to-groups/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/025-send-to-groups/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Use `specs/025-send-to-groups/quickstart.md` to verify a terminal conversation with an approved consenting group and simulated membership races. Record results or the reason sending stays disabled in `docs/evidence/m4.md`. Measure one part for 100 simulated members against 60 seconds.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the approved snapshot for join races. Inject per-member outcomes under the same authorization rules. Keep production sending disabled until the full gate passes.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `confirm_group.rs` | T005 in `group_sending.rs` |
| US2 | T009 in `confirm_group.rs` | T010 in `group_sending.rs` |
| US3 | T014 in `confirm_group.rs` | T015 in `group_sending.rs` |

## Implementation Strategy

Start with US1 (Send to the approved audience). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
