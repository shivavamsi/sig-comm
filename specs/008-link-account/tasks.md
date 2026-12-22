# Tasks: Account Linking

**M1 Direct messages** · AC-1, AC-2, SL-2 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/link-command.md](contracts/link-command.md), [quickstart.md](quickstart.md)

**Prerequisites** — [006](../006-setup-privileges/tasks.md), [007](../007-connect-to-signal/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/008-link-account/spec.md` and `specs/008-link-account/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Check the pinned provisioning versions and raw device-link request in `specs/008-link-account/research.md` against `docs/dependencies.md`. Vet qrcode for `crates/cli/Cargo.toml` and confirm the operator has a dedicated test phone before live validation.

## Phase 2: Foundation (blocking)

- [ ] T003 Test one in-memory attempt, expiry, cancellation and invalid stage orders in `crates/core/tests/link_stages.rs`.
- [ ] T004 Model preparation, scan, confirmation and retirement in `crates/core/src/link.rs` with a new generation per activation.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test link_command` and `cargo test --locked --workspace --test linking`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Link the account (Priority: P1) — MVP

**Goal** — An administrator shows a short-lived QR code, scans it with the dedicated phone and confirms the account.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-010

**Independent test** — Link a test account and check the confirmation, then try cancelled, expired and failed attempts.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add contract tests for `specs/008-link-account/contracts/link-command.md` in `crates/cli/tests/link_command.rs`. Assert the link-command stages, terminal-only QR display, 45-second replacement, five-minute timeout, cancellation and refusal of parallel attempts.
- [ ] T006 [P] [US1] Add integration tests in `crates/daemon/tests/linking.rs`. Test altered, oversized, late and replayed answers, wrong account, lost registration reply and crashes either side of confirmation. No partial activation is usable. With 006 and 007 integrated, verify real `status` remains responsive during network loss.

### Implementation for User Story 1

- [ ] T007 [US1] Handle current and previous provisioning in `crates/signal/src/provisioning.rs` and the missing device registration request via the pinned connection in `crates/signal/src/register_device.rs`. Discard unused phone secrets per R4.
- [ ] T008 [US1] Persist both account identities, credentials and generation only on confirmed activation in `crates/store/src/account.rs`. Connect `crates/daemon/src/control_socket.rs` and `crates/cli/src/commands/link.rs` for local QR, account review and cancellation.
- [ ] T009 [US1] Document phone use, inactivity, mailbox limits and checking for unfinished devices after lost responses in `docs/account.md`.
- [ ] T010 [US1] Run both focused checks and the independent test for US1 in `specs/008-link-account/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Stop when unlinked (Priority: P1)

**Goal** — When the phone removes the device, the daemon stops both directions and waits for the administrator.

**Requirements** — FR-005

**Independent test** — Unlink from the phone and check the state.

### Tests for User Story 2

- [ ] T011 [P] [US2] Add contract tests for `specs/008-link-account/contracts/link-command.md` in `crates/cli/tests/link_command.rs`. Check the admin and status responses after device refusal. Accept only the administrator relink path.
- [ ] T012 [P] [US2] Add integration tests in `crates/daemon/tests/linking.rs`. Remove the device during both traffic directions, restart and confirm no queued work resumes or credentials are reused.

### Implementation for User Story 2

- [ ] T013 [US2] Persist the unlinked state in `crates/store/src/account.rs`. Block both directions in `crates/daemon/src/connection_task.rs` and surface the relink step through `crates/core/src/readiness.rs`.
- [ ] T014 [US2] Run both focused checks and the independent test for US2 in `specs/008-link-account/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Relink without reviving old work (Priority: P2)

**Goal** — An administrator relinks and starts without old trust, sessions or queued messages.

**Requirements** — FR-006, FR-007, FR-008, FR-009

**Independent test** — Relink with queued work and trusted contacts, using the same and a different account.

### Tests for User Story 3

- [ ] T015 [P] [US3] Add contract tests for `specs/008-link-account/contracts/link-command.md` in `crates/cli/tests/link_command.rs`. Check the retirement summary, stale counts and explicit confirmation on same-account and different-account relinks.
- [ ] T016 [P] [US3] Add integration tests in `crates/daemon/tests/linking.rs`. Seed pending work and unresolved suspensions. Crash before and after activation and verify final outcomes, fresh approvals and no old traffic. Relink A → B → A across restart. Require A’s suspension to apply only on A.

### Implementation for User Story 3

- [ ] T017 [US3] Compute retirement counts and invalidate stale confirmations in `crates/core/src/link.rs` and `crates/cli/src/commands/link.rs`. Require an unchanged administrator decision.
- [ ] T018 [US3] Retire old work and trust atomically with activation in `crates/store/src/account.rs`. Resolve unfinished sends under OUT-5, retain unresolved suspensions by account and peer until verification and test later record types as introduced.
- [ ] T019 [US3] Run both focused checks and the independent test for US3 in `specs/008-link-account/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T020 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check QR display and durable retirement against stolen, stale and substituted link attempts. Exclude secrets from evidence.
- [ ] T021 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/008-link-account/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/008-link-account/spec.md`. List failures and skipped checks with reasons.
- [ ] T022 Record a real link under three minutes, declined confirmation, device removal and relinking in `docs/evidence/m1.md`. Search test files and logs for QR material without recording any secrets.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Start unlink tests with an active fixture. Start relink tests with a retired generation and queued work from that generation.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `link_command.rs` | T006 in `linking.rs` |
| US2 | T011 in `link_command.rs` | T012 in `linking.rs` |
| US3 | T015 in `link_command.rs` | T016 in `linking.rs` |

## Implementation Strategy

Start with US1 (Link the account). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
