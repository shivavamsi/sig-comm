# Tasks: Administrator Control and Safe Startup

**M1 Direct messages** · RS-6, baseline section 3 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/admin-control.md](contracts/admin-control.md), [contracts/settings-file.md](contracts/settings-file.md), [quickstart.md](quickstart.md)

**Prerequisites** — [005](../005-setup-storage/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/006-setup-privileges/spec.md` and `specs/006-setup-privileges/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Compare `specs/006-setup-privileges/contracts/admin-control.md` and `specs/006-setup-privileges/contracts/settings-file.md` with `docs/architecture.md`. Vet tokio, nix, serde, serde_json, toml and clap in `docs/dependencies.md` and register the contract crate in `Cargo.toml` and `crates/contract/Cargo.toml`.

## Phase 2: Foundation (blocking)

- [ ] T003 Test queue capacity 64, dropped replies and cancellation in `crates/daemon/tests/state_thread.rs` before implementing `crates/daemon/src/state_thread.rs`. Give it sole store ownership and finish each admitted transaction independently of its waiter. Under a stalled consumer, refuse excess requests immediately, withhold inbound acknowledgement and reserve completion slots before dispatch.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test admin_control` and `cargo test --locked --workspace --test privileges`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Control the daemon as administrator (Priority: P1) — MVP

**Goal** — An administrator runs a control command and the daemon verifies who is asking before doing anything.

**Requirements** — FR-001, FR-002, FR-003, FR-009, FR-010

**Independent test** — Run every administrator command as an administrator, an ordinary user and an app account.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/006-setup-privileges/contracts/admin-control.md` in `crates/daemon/tests/admin_control.rs`. Check control.sock mode 0600, root peer credentials, refuse other or unknown peers before reading, and reject a false daemon.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/privileges.rs`. Test 4 versus 5 connections, 65,536 versus 65,537 bytes, 5-second request and 5-minute confirmation deadlines, repeated fields and stale or reused tokens.

### Implementation for User Story 1

- [ ] T006 [US1] Read effective UID through safe platform calls in `crates/platform/src/caller.rs`. Implement bounded JSON lines and typed ok, refused and single-use confirm exchanges in `crates/contract/src/lines.rs` and `crates/contract/src/control.rs`.
- [ ] T007 [US1] Open `crates/daemon/src/control_socket.rs` before loading state. Reject non-root callers, remote access and app requests. Verify the server before sending in `crates/contract/src/client.rs`, using the core `HostSystem` trait for the peer identity. Use it from `crates/cli/src/main.rs` and map control exit codes.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/006-setup-privileges/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Understand why it is not working (Priority: P1)

**Goal** — When settings or stored data are unusable, the daemon stays up, stops messaging and says how to recover.

**Requirements** — FR-007, FR-008, FR-009

**Independent test** — Start with invalid settings and unreadable data, then repair each.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/006-setup-privileges/contracts/admin-control.md` in `crates/daemon/tests/admin_control.rs`. Verify a status response for each blocked cause with only reasons, warnings and recovery steps. Check denied diagnostics for unverified callers.
- [ ] T010 [P] [US2] Add integration tests in `crates/daemon/tests/privileges.rs`. Simulate missing or weak settings, unreadable state and no link. Require a live process with messaging stopped, then recover on valid repair.

### Implementation for User Story 2

- [ ] T011 [US2] Define readiness in `crates/core/src/readiness.rs` and sanitized fields in `crates/contract/src/status.rs`. Revalidate on repair and never initialize over unreadable state.
- [ ] T012 [US2] Expose root status in `crates/daemon/src/control_socket.rs` and `crates/cli/src/commands/status.rs`. Keep customer data and identities out of all failure responses.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/006-setup-privileges/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Change settings safely (Priority: P2)

**Goal** — An administrator reloads changed settings without a restart.

**Requirements** — FR-004, FR-005, FR-006

**Independent test** — Reload one valid and one invalid change.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/006-setup-privileges/contracts/settings-file.md` in `crates/daemon/tests/admin_control.rs`. Test the settings contract with a 256 KiB boundary, ownership, parent protection, unknown and duplicate fields, app conflicts, sender ranges and minimum budget.
- [ ] T015 [P] [US3] Add integration tests in `crates/daemon/tests/privileges.rs`. Interrupt 100 reloads and inject invalid entries among valid ones. Require all-old or all-new state and one safe diagnostic.

### Implementation for User Story 3

- [ ] T016 [US3] Implement typed settings in `crates/core/src/settings.rs` and protected root-owned 0640 TOML reads in `crates/daemon/src/settings_file.rs`. Apply contract defaults and validate app declarations without activating routes until 014.
- [ ] T017 [US3] Connect `crates/cli/src/commands/reload.rs` through `crates/daemon/src/control_socket.rs` to one state transaction. Preserve the full previous configuration on refusal.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/006-setup-privileges/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Trace every administrator command to the root peer check and verify malformed settings cannot replace a valid state.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/006-setup-privileges/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/006-setup-privileges/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Use `specs/006-setup-privileges/quickstart.md` with separate root, administrator-group and ordinary callers. Measure one-second status, verify 100 interrupted reloads and inspect diagnostics for private fields.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the root-only connection to request status, then exercise reload against the blocked and ready states. Coordinate shared daemon changes with 007 if they overlap.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `admin_control.rs` | T005 in `privileges.rs` |
| US2 | T009 in `admin_control.rs` | T010 in `privileges.rs` |
| US3 | T014 in `admin_control.rs` | T015 in `privileges.rs` |

## Implementation Strategy

Start with US1 (Control the daemon as administrator). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
