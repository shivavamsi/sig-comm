# Tasks: Service Release Verification

**M3 macOS service** · NF-1, NF-2, NF-3 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [022](../022-upgrade-safely/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 022.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M2 gate in `docs/evidence/m2.md`. Check `specs/023-verify-service-release/spec.md` and `specs/023-verify-service-release/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Require the 022 evidence in `docs/evidence/m3.md`. Prepare a release build, one linked account, an idle app, an isolated test connection and a consenting contact. Keep real traffic personal and low volume.

## Phase 2: Foundation (blocking)

- [ ] T003 Write known-value cases for peak RSS, mean one-core CPU, decimal units, percentile boundaries and interrupted samples in `scripts/tests/measure-test.sh`. Confirm the missing measurements fail before implementing the collection scripts.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `bash scripts/tests/measure-test.sh` and `cargo test --locked --workspace --test latency`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Prove that it is lightweight (Priority: P1) — MVP

**Goal** — The project owner sees measured memory, processor and speed results for a release.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-007, FR-010

**Independent test** — Repeat the documented measurements on the same Mac and compare results.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add behavior tests in `scripts/tests/measure-test.sh`. Verify warm-up exclusion, one-second sampling, ten-minute duration, peak and mean calculations and the strict 0.5% and 50 ms cutoffs.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/latency.rs`. Check timing boundaries on the simulated connection including durable admission. Reject recipient timing, unrepresentative backlog or mixed live samples.

### Implementation for User Story 1

- [ ] T006 [US1] Implement `scripts/measure-idle.sh` for 600 post-warm-up samples on the reference Mac. Record peak RSS against 30 MB and the 15 MB target and mean CPU below 0.5% of one core.
- [ ] T007 [US1] Instrument `crates/daemon/tests/latency.rs` from final IPC byte to encrypted write with a warm session. Pace 1,000 single-part 1 KiB sends two seconds apart on controlled transport. Require p99 below 50 ms.
- [ ] T008 [US1] Run three consecutive passing idle and latency trials. Measure reserve and storage at default and changed budgets. Record builds, workloads and separate live observations in `docs/evidence/m3.md`.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/023-verify-service-release/spec.md`. Verify scenarios 1–2 in isolation.

## Phase 4: User Story 2 - Prove that it lasts (Priority: P1)

**Goal** — The service runs for seven days with normal use and interruptions.

**Requirements** — FR-004, FR-005, FR-006, FR-008

**Independent test** — Run the service for seven days with a recorded schedule of traffic and outages.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `scripts/tests/measure-test.sh`. Test missing and duplicate sequence numbers, an interrupted week and a restart within a continuing test using synthetic records.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/latency.rs`. Simulate scheduled sleep, clock errors, disk and network failure and recovery. Distinguish deliberate outcomes from silent loss or an automatic duplicate.

### Implementation for User Story 2

- [ ] T012 [US2] Implement `scripts/long-run.sh` with an interruption schedule, bounded observations and sequence reconciliation. Restart an incomplete run and store no bodies or identifiers.
- [ ] T013 [US2] Run seven complete days with recorded outages, restart and sleep in `docs/evidence/m3.md`. Reconcile accepted work, inspect memory trends and fail on loss or duplicate automatic sends. Run or link the lifecycle cases in the quickstart matrix on the same build. Keep destructive cases on a separate installation outside the seven-day run.
- [ ] T014 [US2] Run both focused checks and the independent test for US2 in `specs/023-verify-service-release/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Decide on the release (Priority: P2)

**Goal** — The project owner reviews one record and accepts or rejects the release.

**Requirements** — FR-004, FR-008, FR-009, FR-010

**Independent test** — Review the record without asking its author.

### Tests for User Story 3

- [ ] T015 [US3] Add behavior tests in `scripts/tests/measure-test.sh`. Check evidence fields, owner, date, link, result and prohibition on message text, identities and keys.
- [ ] T016 [US3] Extend `scripts/tests/measure-test.sh` after T015. Use incomplete, simulated-only and over-budget reports to demonstrate each prevents release approval.

### Implementation for User Story 3

- [ ] T017 [US3] Implement `scripts/check-evidence.sh` to refuse a report with missing, simulated-only or over-budget entries. Build the evidence index and decision in `docs/evidence/m3.md`. Link each measurement and recovery case, report misses without changing thresholds and require owner review. Check every quickstart matrix row, including OS update restart, against the evidence index.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/023-verify-service-release/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Inspect evidence for private data, skipped checks and separation of controlled measurements from live traffic.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/023-verify-service-release/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/023-verify-service-release/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Reconcile `docs/evidence/m3.md` with every M3 requirement and baseline failure case. Record owner review and stop M4 on missing evidence or a failed budget. Return defects to the owning spec.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Verify the measuring tools before starting the seven-day run. Require complete measurements and recovery records for the release decision.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files. T015 and T016 share a file, so write them in order.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `measure-test.sh` | T005 in `latency.rs` |
| US2 | T010 in `measure-test.sh` | T011 in `latency.rs` |

## Implementation Strategy

Start with US1 (Prove that it is lightweight). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
