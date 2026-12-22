# Tasks: macOS Service

**M3 macOS service** · RS-1, RS-3, RS-9 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/installation.md](contracts/installation.md), [quickstart.md](quickstart.md)

**Prerequisites** — [020](../020-terminal-messaging/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- The M2 evidence from 020 must be complete before coding.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M2 gate in `docs/evidence/m2.md`. Check `specs/021-install-macos-service/spec.md` and `specs/021-install-macos-service/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Compare `specs/021-install-macos-service/contracts/installation.md` with the test Mac and vet sha2 in `docs/dependencies.md`. Reserve a FileVault-enabled Mac for operator-controlled restarts.

## Phase 2: Foundation (blocking)

- [ ] T003 Test the root-only installation record, step ordering, checksums and resumable stages in `crates/core/tests/install_state.rs` before modelling them in `crates/core/src/installation.rs`. Isolate host operations behind the platform boundary.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test installation`, then repeat with `--test install_steps`, `--test progress` and `--test watchdog`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Install once and forget (Priority: P1) — MVP

**Goal** — The administrator installs sig-comm and it runs after every restart without anyone logging in.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-008, FR-009, FR-010, FR-012, FR-013

**Independent test** — Install on a clean Mac, restart it and check the service before logging in. Measure startup after disk unlock as required by the installation contract.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/021-install-macos-service/contracts/installation.md` in `crates/cli/tests/installation.rs`. Verify all installation contract paths, owners, modes and launch settings. Reject older macOS, Intel, non-root, writable ancestors, links and unrelated accounts without writes.
- [ ] T005 [P] [US1] Add integration tests in `crates/cli/tests/install_steps.rs`. Interrupt each installation step and repeat it. Check existing settings, service ownership, no app changes, restart throttling and the 30-second status deadline.

### Implementation for User Story 1

- [ ] T006 [US1] Implement preflight in `crates/platform/src/macos/system_version.rs` and `crates/platform/src/macos/safe_paths.rs` for macOS 27+ Apple Silicon. Provision only a verified hidden service account with a free ID in 450–499 in `crates/platform/src/macos/service_account.rs`.
- [ ] T007 [US1] Set the label `com.sig-comm.daemon`, RunAtLoad, KeepAlive, user, group and both ten-second settings in `packaging/com.sig-comm.daemon.plist`. Implement protected copying and startup in `crates/platform/src/macos/launch_service.rs`.
- [ ] T008 [US1] Wire `crates/cli/src/commands/install.rs` to resume the protected installation record, preserve existing settings, wait for status and refuse version changes. Document account setup, FileVault and recovery in `docs/install.md`.
- [ ] T009 [US1] Run the focused checks and the independent test for US1 in `specs/021-install-macos-service/spec.md`. Verify scenarios 1–5 in isolation.

## Phase 4: User Story 2 - Recover from a freeze or crash (Priority: P1)

**Goal** — The daemon stops responding and is restarted automatically.

**Requirements** — FR-005, FR-006, FR-007

**Independent test** — Freeze and kill the daemon and measure the recovery.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `crates/core/tests/progress.rs`. Test five-second observations at 59/60 seconds of awake inactivity for each thread with idle, offline, sleep and suspension controls.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/watchdog.rs`. Stall the main and state threads individually in a child process. Require restart within 90 seconds and no false restart during a one-hour sleep.

### Implementation for User Story 2

- [ ] T012 [US2] Track independent awake-time progress in `crates/core/src/progress.rs`. Feed `crates/daemon/src/watchdog.rs` from `crates/daemon/src/main.rs` and `crates/daemon/src/state_thread.rs` and terminate on a true stall. Keep process-wide suspension outside watchdog guarantees.
- [ ] T013 [US2] Run the focused checks and the independent test for US2 in `specs/021-install-macos-service/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Remove it cleanly (Priority: P2)

**Goal** — The administrator uninstalls sig-comm and only its own parts are removed.

**Requirements** — FR-008, FR-009, FR-011, FR-012

**Independent test** — Uninstall while keeping data, and again while deleting it.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/021-install-macos-service/contracts/installation.md` in `crates/cli/tests/installation.rs`. Check uninstall prompts, refusal without root, exact delete confirmation and retention with root-only permissions.
- [ ] T015 [P] [US3] Add integration tests in `crates/cli/tests/install_steps.rs`. Repeat interrupted removal at every stage with retained or erased data. Check ownership before service-account removal and preserve unrelated files and users.

### Implementation for User Story 3

- [ ] T016 [US3] Implement `crates/cli/src/commands/uninstall.rs` with waiting counts, explicit deletion, service stop, private root retention and account removal in contract order. Add phone unlinking steps to `docs/install.md`.
- [ ] T017 [US3] Run the focused checks and the independent test for US3 in `specs/021-install-macos-service/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T018 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify path ownership and modes against planted links and unrelated accounts. Keep all app users intact.
- [ ] T019 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/021-install-macos-service/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/021-install-macos-service/spec.md`. List failures and skipped checks with reasons.
- [ ] T020 Use `specs/021-install-macos-service/quickstart.md` on the supported Mac. Record installation time, 20 post-unlock starts, logout, user switching, FileVault detection as the service user, real stall recovery, sleep and both removal outcomes in `docs/evidence/m3.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use an isolated installation for recovery tests and a fresh installation for each removal mode.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `installation.rs` | T005 in `install_steps.rs` |
| US2 | T010 in `progress.rs` | T011 in `watchdog.rs` |
| US3 | T014 in `installation.rs` | T015 in `install_steps.rs` |

## Implementation Strategy

Start with US1 (Install once and forget). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
