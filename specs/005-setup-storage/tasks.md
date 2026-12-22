# Tasks: Durable Private Storage

**M1 Direct messages** · RS-4, RS-5, NF-7, NF-8 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [004](../004-setup-dependencies/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/005-setup-storage/spec.md` and `specs/005-setup-storage/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Review `specs/005-setup-storage/data-model.md` and `docs/dependencies.md` for rusqlite with bundled SQLite, nix and log. Register store and platform manifests in `Cargo.toml` via `crates/store/Cargo.toml` and `crates/platform/Cargo.toml` with locked pins and shared safety settings.

## Phase 2: Foundation (blocking)

- [ ] T003 Use `crates/platform/tests/private_files.rs` to reject symlinks, wrong owners, unexpected files and weak modes before writing `crates/platform/src/private_files.rs`. Verify 0700 directories and 0600 files before opening data.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test storage`, then repeat with `--test forced_stops`, `--test private_logs`, `--test private_files` and `--test disk_encryption` in turn. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Survive a crash (Priority: P1) — MVP

**Goal** — The operator loses power or the daemon is killed, and everything it had confirmed is still there.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-006

**Independent test** — Kill the daemon before and after each save, restart it and compare what was confirmed with what is stored.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add behavior tests in `crates/store/tests/storage.rs`. Reject a competing process, damaged header and newer schema without modifying any byte. Simulate a failed full sync and require no acknowledgement.
- [ ] T005 [P] [US1] Add integration tests in `crates/store/tests/forced_stops.rs`. Run 1,000 forced stops on both sides of commit. Compare all committed records and allow only a whole transaction or no change for interrupted saves.

### Implementation for User Story 1

- [ ] T006 [US1] Acquire the exclusive lock in `crates/store/src/owner_lock.rs` before opening the versioned layout in `crates/store/src/schema.rs`. Reject incompatible layouts without repair or reinitialization.
- [ ] T007 [US1] Implement open, commit, rollback and close in `crates/store/src/lib.rs` using bundled SQLite, WAL, synchronous FULL, fullfsync and secure deletion. Keep the connection private to its owner.
- [ ] T008 [US1] Run the focused checks and the independent test for US1 in `specs/005-setup-storage/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Keep private data private (Priority: P1)

**Goal** — No other ordinary user of the computer can read the daemon's stored data, and logs never contain message content.

**Requirements** — FR-005, FR-010, FR-011, FR-012, FR-013

**Independent test** — Try to read every created file from another account and search all logs for known test values.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add behavior tests in `crates/daemon/tests/private_logs.rs`. Inject sensitive sentinel values and library logs. Check five rotating 2 MB files and no raw text. Check in `crates/store/tests/storage.rs` that deleted content no longer appears in the database file.
- [ ] T010 [P] [US2] Add integration tests in `crates/platform/tests/disk_encryption.rs`. Simulate encryption on, off, unknown and a hung check while ensuring operation continues without leaking output. Attempt reads from another account in `crates/platform/tests/private_files.rs`.

### Implementation for User Story 2

- [ ] T011 [US2] Restrict `crates/core/src/log_event.rs` to fixed events, counts and reasons. Rotate in `crates/daemon/src/log_files.rs`, dropping third-party records and unsafe fields. State in `docs/architecture.md` that logical deletion cannot guarantee forensic erasure.
- [ ] T012 [US2] Implement `crates/platform/src/disk_encryption.rs` with the fixed fdesetup path, five-second timeout, startup and daily checks. Expose and clear nonblocking warnings.
- [ ] T013 [US2] Run the focused checks and the independent test for US2 in `specs/005-setup-storage/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions. Check the deletion warning in `docs/architecture.md`.

## Phase 5: User Story 3 - Stay within the disk budget (Priority: P2)

**Goal** — The administrator sets how much disk space sig-comm may use and it never uses more.

**Requirements** — FR-007, FR-008, FR-009

**Independent test** — Fill the store to its limit and confirm that new work is refused while existing work can finish.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add behavior tests in `crates/store/tests/storage.rs`. Test below, at and above the 50 MB default, a valid increase, rejected shrink and every count limit in the model.
- [ ] T015 [P] [US3] Add integration tests in `crates/store/tests/forced_stops.rs`. Fill storage under sustained writes, exhaust physical disk separately and verify outstanding work can still use the reserved budget when physically available.

### Implementation for User Story 3

- [ ] T016 [US3] Define collection caps in `crates/core/src/limits.rs` and byte accounting in `crates/store/src/budget.rs`. Charge database, WAL, shared and temporary files, reserve 5 MB, limit pages and checkpoint at 1 MB.
- [ ] T017 [US3] Enforce admission before changes in `crates/store/src/lib.rs`. Refuse over-budget work without evicting committed records and retain the previous budget on invalid reload.
- [ ] T018 [US3] Run the focused checks and the independent test for US3 in `specs/005-setup-storage/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify ownership, exclusive open, sync failure and bounded growth with no sensitive logs, including library diagnostics.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/005-setup-storage/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/005-setup-storage/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Measure fully synced saves below 15 ms p99 on the reference Mac with `crates/store/tests/forced_stops.rs`. Recheck all files as another ordinary user and search rotated logs for private test values.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the same durable store for privacy and budget exercises. Keep it isolated from real accounts until all three pass.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `storage.rs` | T005 in `forced_stops.rs` |
| US2 | T009 in `private_logs.rs` | T010 in `disk_encryption.rs` |
| US3 | T014 in `storage.rs` | T015 in `forced_stops.rs` |

## Implementation Strategy

Start with US1 (Survive a crash). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
