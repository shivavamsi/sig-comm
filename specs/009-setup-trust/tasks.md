# Tasks: Contact Trust

**M1 Direct messages** · TR-1, TR-2, TR-5, TR-7, TR-8 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/trust-commands.md](contracts/trust-commands.md), [quickstart.md](quickstart.md)

**Prerequisites** — [008](../008-link-account/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/009-setup-trust/spec.md` and `specs/009-setup-trust/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Follow the confirmed approval through `pending` in TR-2 and `specs/009-setup-trust/spec.md`. Compare `specs/009-setup-trust/contracts/trust-commands.md` with the root-only control path and authenticated ID requirements.

## Phase 2: Foundation (blocking)

- [ ] T003 Add hostile-input properties for aliases, lowercase UUIDs and terminal controls in `crates/core/tests/trust_input.rs` before implementing `crates/core/src/alias.rs` and `crates/core/src/safe_text.rs`. Limit aliases to 1–32 allowed characters across contacts and groups.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test trust_commands` and `cargo test --locked --workspace --test contact_trust`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Approve a contact (Priority: P1) — MVP

**Goal** — A contact writes first, the administrator finds the request and approves it under a short name.

**Requirements** — FR-001, FR-002, FR-009, FR-010, FR-011, FR-014, FR-015, FR-016, FR-017, FR-018

**Independent test** — Write from an unknown account, approve it and write again.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/009-setup-trust/contracts/trust-commands.md` in `crates/cli/tests/trust_commands.rs`. Check pending and approval commands for root only, stale identities, duplicate aliases, invalid IDs and absent pending entries.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/contact_trust.rs`. Exercise sealed, unsealed, expired and forged senders, 100/101 pending entries, 500/501 contacts and 60/61 unknown checks per rolling minute. Assert no body, replay or reply.

### Implementation for User Story 1

- [ ] T006 [US1] Extract authenticated senders without reading unknown message bodies in `crates/signal/src/sender.rs`. Bound unknown checks and retain only ID, count and last seen with least-recent eviction in `crates/core/src/pending.rs`.
- [ ] T007 [US1] Fetch the current identity in `crates/signal/src/identity.rs` and approve confirmed ACIs with fresh approval IDs in `crates/core/src/trust.rs` and `crates/store/src/trust.rs`. Require explicit confirmation and preserve suspensions.
- [ ] T008 [US1] Wire `crates/cli/src/commands/pending.rs` and `crates/cli/src/commands/trust.rs` through `crates/daemon/src/control_socket.rs`. Escape output, refuse stale choices and never send receipts or recovery to untrusted callers.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/009-setup-trust/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Approve by phone number (Priority: P1)

**Goal** — The administrator enters a contact's number with `+` and country code, is guided to approving the account from `pending`.

**Requirements** — FR-003, FR-004, FR-005, FR-006, FR-007, FR-008

**Independent test** — Test a valid number, invalid numbers and approval from `pending`.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add contract tests for `specs/009-setup-trust/contracts/trust-commands.md` in `crates/cli/tests/trust_commands.rs`. Check valid +number input returns the pending instructions without granting trust, lookup, phone retention or logging.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/contact_trust.rs`. Generate malformed separators, non-ASCII digits, leading zero, missing plus and 15/16 digit cases. Prove a recycled number grants nothing.

### Implementation for User Story 2

- [ ] T012 [US2] Implement strict in-memory parsing in `crates/core/src/phone_number.rs` and the guidance to `pending` in `crates/cli/src/commands/trust.rs`. Require the sender to write first and approve only the authenticated pending ID.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/009-setup-trust/spec.md`. Verify scenarios 1–4 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Stop when an identity changes (Priority: P1)

**Goal** — A trusted contact's identity changes and the daemon blocks both directions until the administrator verifies it.

**Requirements** — FR-012, FR-013

**Independent test** — Change a test contact's identity and try each way of getting around verification.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/009-setup-trust/contracts/trust-commands.md` in `crates/cli/tests/trust_commands.rs`. Check verify against the current safety number, another change during confirmation and a non-root caller.
- [ ] T015 [P] [US3] Add integration tests in `crates/daemon/tests/contact_trust.rs`. Simulate identity changes through removal, reapproval, session reset, restart and same-account relink. Both directions stay blocked until correct verification.

### Implementation for User Story 3

- [ ] T016 [US3] Use libsignal fingerprints in `crates/signal/src/identity.rs`. Bind persistent suspensions to both account IDs in `crates/store/src/trust.rs` and reject stale verification in `crates/core/src/trust.rs`.
- [ ] T017 [US3] Connect `crates/cli/src/commands/verify.rs` to the admin path for independent comparison and confirmation. Clear only the current suspension.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/009-setup-trust/spec.md`. Verify scenarios 1–4 in isolation and rerun earlier stories for regressions.

## Phase 6: User Story 4 - Review and remove trust (Priority: P2)

**Goal** — The administrator lists trusted contacts and removes one.

**Requirements** — FR-001, FR-010, FR-013

**Independent test** — Remove a contact and send in both directions.

### Tests for User Story 4

- [ ] T019 [P] [US4] Add contract tests for `specs/009-setup-trust/contracts/trust-commands.md` in `crates/cli/tests/trust_commands.rs`. Check list and untrust output, refusal for unknown aliases and caller isolation.
- [ ] T020 [P] [US4] Add integration tests in `crates/daemon/tests/contact_trust.rs`. Remove trust during traffic, restart and reapprove. Verify immediate denial in both directions, no old permissions and retained suspension.

### Implementation for User Story 4

- [ ] T021 [US4] Implement `crates/cli/src/commands/list.rs` and `crates/cli/src/commands/untrust.rs` through `crates/daemon/src/control_socket.rs` and atomic removal in `crates/store/src/trust.rs`. Keep pending-work effects for 018.
- [ ] T022 [US4] Run both focused checks and the independent test for US4 in `specs/009-setup-trust/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 7: Polish & Cross-Cutting Concerns

- [ ] T023 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check identity-based authorization under name spoofing, reassigned numbers, suspension and pending-list floods.
- [ ] T024 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/009-setup-trust/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/009-setup-trust/spec.md`. List failures and skipped checks with reasons.
- [ ] T025 Use `specs/009-setup-trust/quickstart.md` to time approval under one minute and verify 101 pending senders, 500 contacts, reassigned numbers, suspended reapproval and no secret output or response to strangers.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → US4 → Polish.

Reuse pending IDs for phone input. Test identity changes and removal with separate approved contacts. Neither a number nor an alias can authorize a sender.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `trust_commands.rs` | T005 in `contact_trust.rs` |
| US2 | T010 in `trust_commands.rs` | T011 in `contact_trust.rs` |
| US3 | T014 in `trust_commands.rs` | T015 in `contact_trust.rs` |
| US4 | T019 in `trust_commands.rs` | T020 in `contact_trust.rs` |

## Implementation Strategy

Start with US1 (Approve a contact). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
