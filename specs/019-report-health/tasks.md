# Tasks: Health and Status Reporting

**M2 Apps and terminal** · NF-5, NF-6, RS-7 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/status-format.md](contracts/status-format.md), [quickstart.md](quickstart.md)

**Prerequisites** — [016](../016-accept-app-sends/tasks.md), [018](../018-handle-trust-changes/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 018. Disk encryption is checked as the service user in 021.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/019-report-health/spec.md` and `specs/019-report-health/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Compare `specs/019-report-health/contracts/status-format.md` with `specs/013-define-message-contract/contracts/app-protocol.md` and the 018 change reports. Keep read-only status separate from app and control requests.

## Phase 2: Foundation (blocking)

- [ ] T003 Build a failing role-by-fault matrix in `crates/core/tests/health_visibility.rs` using synthetic text, identities and keys. Check every expected warning and next step, including when stored data is unreadable.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test status_format` and `cargo test --locked --workspace --test health_reporting`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Check the service (Priority: P1) — MVP

**Goal** — The operator runs one command and understands the current state.

**Requirements** — FR-001, FR-002, FR-003, FR-007, FR-008, FR-009

**Independent test** — Create each prepared fault and read the status.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/019-report-health/contracts/status-format.md` in `crates/daemon/tests/status_format.rs`. Verify status schema for root, configured users, app sessions and denied callers. Check unknown facts, readiness, counters, versions, queue pressure, encryption states and next steps. Verify the same UID cannot learn other apps’ totals through status.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/health_reporting.rs`. Model clean and abrupt exits, missing history, more than 100 starts, a rolling day and damaged data. Check scoped app statistics and offline inspection. Evict a start inside the window. Expect unknown until it ages out, then an exact count.

### Implementation for User Story 1

- [ ] T006 [US1] Define role-specific projections in `crates/core/src/health.rs`. Persist the newest 100 run records in `crates/store/src/history.rs` with `crates/core/src/run_history.rs` counting 24-hour restarts and treating incomplete exits as unknown. Track the last evicted start time for FR-003.
- [ ] T007 [US1] Implement safe reporting in `crates/daemon/src/health_reporting.rs` and `crates/cli/src/commands/status.rs` through the 014 socket. Limit global totals and named app usage to root and expose no message or contact identities.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/019-report-health/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Warn connected apps (Priority: P2)

**Goal** — An app learns that the service is degraded or has recovered.

**Requirements** — FR-004, FR-005, FR-007, FR-010

**Independent test** — Disconnect the service for more than five minutes and reconnect it.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/019-report-health/contracts/status-format.md` in `crates/daemon/tests/status_format.rs`. Verify health notifications at five awake minutes offline, through sleep and reconnect, and on storage warning entry and recovery.
- [ ] T010 [P] [US2] Add integration tests in `crates/daemon/tests/health_reporting.rs`. Send 1,000 rapid updates to a reading and a stalled app. Require only the latest pending state per app and at most one update every five seconds.

### Implementation for User Story 2

- [ ] T011 [US2] Coalesce pending health in `crates/core/src/combined_updates.rs`. Drive fault transitions and recovery in `crates/daemon/src/health_reporting.rs` with awake-time accounting and scope per connection.
- [ ] T012 [US2] Run both focused checks and the independent test for US2 in `specs/019-report-health/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Know when to update (Priority: P2)

**Goal** — The operator is warned when the Signal components are getting old.

**Requirements** — FR-006

**Independent test** — Check with component ages of 30 and 31 days.

### Tests for User Story 3

- [ ] T013 [P] [US3] Add contract tests for `specs/019-report-health/contracts/status-format.md` in `crates/daemon/tests/status_format.rs`. Check release age at 30 days and immediately above it against pinned publication time, even after rebuilding.
- [ ] T014 [P] [US3] Add integration tests in `crates/daemon/tests/health_reporting.rs`. Compare health and status on both sides of the cutoff with network unavailable. Verify no release check or download.

### Implementation for User Story 3

- [ ] T015 [US3] Read the release date from `crates/signal/src/release.rs` in `crates/daemon/src/health_reporting.rs` and generate the same actionable warning in both views via `crates/core/src/health.rs`.
- [ ] T016 [US3] Run both focused checks and the independent test for US3 in `specs/019-report-health/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T017 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check that health and status expose only authorized fields and never reveal another app’s records.
- [ ] T018 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/019-report-health/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/019-report-health/spec.md`. List failures and skipped checks with reasons.
- [ ] T019 Follow `specs/019-report-health/quickstart.md` offline and across restart. Verify one-second status responses, operator recovery identification within a minute and no private test values in any output. Record the FileVault service-user check for 021 in `docs/evidence/m2.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use one fault snapshot for operator and app views. Drive release age with controlled time independently of live connectivity.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `status_format.rs` | T005 in `health_reporting.rs` |
| US2 | T009 in `status_format.rs` | T010 in `health_reporting.rs` |
| US3 | T013 in `status_format.rs` | T014 in `health_reporting.rs` |

## Implementation Strategy

Start with US1 (Check the service). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
