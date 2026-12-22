# Tasks: Safe Upgrades

**M3 macOS service** · RS-8 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/upgrade.md](contracts/upgrade.md), [quickstart.md](quickstart.md)

**Prerequisites** — [021](../021-install-macos-service/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 021.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M2 gate in `docs/evidence/m2.md`. Check `specs/022-upgrade-safely/spec.md` and `specs/022-upgrade-safely/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Confirm the installed 021 version, its data layout and the newer test build in `specs/022-upgrade-safely/contracts/upgrade.md`. Identify the administrator-supplied manifest digest and supported layout ranges before modifying the service.

## Phase 2: Foundation (blocking)

Use isolated tests until preflight, rollback and interrupted recovery pass. Only then enable upgrades on an installed service.

- [ ] T003 Write sequence and failure tests for every upgrade stage in `crates/core/tests/upgrade_stages.rs`.
- [ ] T004 Implement the ordered transition rules in `crates/core/src/upgrade.rs` including the durable traffic-allowed boundary and preflight refusal before any service stop.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test upgrade`, then repeat with `--test held_start` and `--test upgrade_recovery`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Upgrade in one step (Priority: P1) — MVP

**Goal** — The administrator runs one operation and the new version continues with existing trust and messages.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-009, FR-010, FR-011

**Independent test** — Upgrade an installation with waiting work and compare its state.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add contract tests for `specs/022-upgrade-safely/contracts/upgrade.md` in `crates/cli/tests/upgrade.rs`. Test the command and result codes, manifest and binary digests, manual initiation only, unchanged blocked account and the 60-second readiness deadline.
- [ ] T006 [P] [US1] Add integration tests in `crates/daemon/tests/held_start.rs`. Observe the held process with pending traffic and a stale release warning. Restart it as macOS would and check a marker that cannot be read. Assert no app or Signal admission, automatic download or lost work, and refusal of `enable_traffic` while the marker exists. Verify incomplete safeguards keep upgrades on an installed service disabled.

### Implementation for User Story 1

- [ ] T007 [US1] Implement root-owned staging and verified manifest checks in `crates/cli/src/commands/upgrade.rs` with OS, layout and space checks before stop. Create `scripts/release.sh` to build both programs with locked dependencies, write `release.json` with the version, data layouts and both checksums, and print the checksum of that file.
- [ ] T008 [US1] Create the hold marker, stop the service and copy protected data in `crates/platform/src/macos/upgrade_recovery.rs`. Apply compatible layout changes in `crates/store/src/migration.rs`. Start `crates/daemon/src/held_start.rs` with control only while the marker exists, compare local readiness to the original state and persist traffic permission before removing the marker and enabling any traffic.
- [ ] T009 [US1] Return old and new versions and one outcome in `crates/cli/src/commands/upgrade.rs`. Document administrator verification, temporary recovery and manual operation in `docs/upgrade.md`.
- [ ] T010 [US1] Run the focused checks and the independent test for US1 in `specs/022-upgrade-safely/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Return after a failure (Priority: P1)

**Goal** — A new version does not become ready and the previous one is restored.

**Requirements** — FR-004, FR-005, FR-007, FR-008, FR-011

**Independent test** — Make each upgrade step fail once.

### Tests for User Story 2

- [ ] T011 [P] [US2] Add contract tests for `specs/022-upgrade-safely/contracts/upgrade.md` in `crates/cli/tests/upgrade.rs`. Check each recovery action before and after the irreversible boundary, including a failure between persisting permission and actually starting traffic.
- [ ] T012 [P] [US2] Add integration tests in `crates/cli/tests/upgrade_recovery.rs`. Force stops around each durable stage, including between saving permission and removing the marker, and a 60-second readiness failure. Require exactly one compatible running version and no restoration after traffic permission.

### Implementation for User Story 2

- [ ] T013 [US2] Persist upgrade progress in `crates/platform/src/macos/upgrade_recovery.rs`. Install the temporary recovery start setting and route root-only recovery through `crates/cli/src/commands/upgrade.rs`.
- [ ] T014 [US2] Restore compatible programs and protected copies only before the boundary. Complete forward cleanup after it. Do both in `crates/platform/src/macos/upgrade_recovery.rs`, removing the hold marker, obsolete copies and recovery settings.
- [ ] T015 [US2] Run the focused checks and the independent test for US2 in `specs/022-upgrade-safely/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Refuse an unsafe upgrade (Priority: P2)

**Goal** — The administrator is told in advance when an upgrade cannot be undone safely.

**Requirements** — FR-002, FR-003, FR-006, FR-009

**Independent test** — Try an upgrade without a safe way back.

### Tests for User Story 3

- [ ] T016 [P] [US3] Add contract tests for `specs/022-upgrade-safely/contracts/upgrade.md` in `crates/cli/tests/upgrade.rs`. Refuse wrong checksum, replaced source file, unsupported host, incompatible layout, unknown source and non-root operation.
- [ ] T017 [P] [US3] Add integration tests in `crates/cli/tests/upgrade_recovery.rs`. Simulate space below and at one additional protected copy. Verify refusal cleans staging, never stops service and preserves active data.

### Implementation for User Story 3

- [ ] T018 [US3] Complete preflight and rollback feasibility checks in `crates/core/src/upgrade.rs` and `crates/cli/src/commands/upgrade.rs`. Compare protected copies, inspect both layout ranges and return refused without touching live state. Enable upgrades on an installed service only after preflight, rollback and interrupted recovery pass.
- [ ] T019 [US3] Run the focused checks and the independent test for US3 in `specs/022-upgrade-safely/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T020 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Review protected staging, interruption recovery and the ban on restoring stale state once traffic is permitted.
- [ ] T021 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/022-upgrade-safely/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/022-upgrade-safely/spec.md`. List failures and skipped checks with reasons.
- [ ] T022 Measure a real upgrade, forced interruption recovery and rollback in `docs/evidence/m3.md`. Follow `specs/022-upgrade-safely/quickstart.md` to verify less than two minutes of disruption and no automatic update traffic over one day.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the successful upgrade as the control for each interruption. Check invalid input at preflight from the first change.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `upgrade.rs` | T006 in `held_start.rs` |
| US2 | T011 in `upgrade.rs` | T012 in `upgrade_recovery.rs` |
| US3 | T016 in `upgrade.rs` | T017 in `upgrade_recovery.rs` |

## Implementation Strategy

Start with US1 (Upgrade in one step). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
