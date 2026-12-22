# Tasks: App Connections and Chat Assignment

**M2 Apps and terminal** · IN-5, IPC-1, IPC-2, IPC-6 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/local-sockets.md](contracts/local-sockets.md), [quickstart.md](quickstart.md)

**Prerequisites** — [006](../006-setup-privileges/tasks.md), [009](../009-setup-trust/tasks.md), [013](../013-define-message-contract/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 013. Folder access rules are specific to macOS and stay in `platform`.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/014-connect-local-apps/spec.md` and `specs/014-connect-local-apps/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Confirm 006, 009 and 013 and compare `specs/014-connect-local-apps/contracts/local-sockets.md` with `specs/002-design-architecture/contracts/component-boundaries.md`. Verify the service user can manage search-only permissions on its run directory before enabling real app access.

## Phase 2: Foundation (blocking)

- [ ] T003 Test root, admin, daemon, unknown, shared and ordinary account cases in `crates/platform/tests/local_accounts.rs` before writing `crates/platform/src/local_accounts.rs`. Reuse the 006 OS peer check and the 005 owner lock.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test local_sockets` and `cargo test --locked --workspace --test app_connections`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Connect as the right app (Priority: P1) — MVP

**Goal** — A configured app connects from its own computer account and can only be itself.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006

**Independent test** — Connect with the correct, wrong, shared and administrator accounts.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/014-connect-local-apps/contracts/local-sockets.md` in `crates/daemon/tests/local_sockets.rs`. Verify socket ownership and access, fake daemon refusal before content, eight pending introductions and a five-second handshake deadline.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/app_connections.rs`. Try impersonation, shared UIDs, 16/17 apps, a second connection and stale paths. Require the original client to remain connected and unauthorized access to fail.

### Implementation for User Story 1

- [ ] T006 [US1] Protect the run directory and stale socket cleanup in `crates/platform/src/socket_folder.rs`. Grant search only to eligible users. Reuse the service peer check from 006 in `crates/contract/src/client.rs`.
- [ ] T007 [US1] Bind `crates/daemon/src/app_socket.rs` and `crates/daemon/src/status_socket.rs` separately from control. Negotiate a single authenticated session per app in `crates/daemon/src/app_connection.rs`, with read-only one-shot status outside that session.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/014-connect-local-apps/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Assign each chat to one app (Priority: P1)

**Goal** — The administrator assigns trusted chats to apps, and each app sees only its own.

**Requirements** — FR-007, FR-008, FR-009, FR-010

**Independent test** — Assign chats to two apps and test access across them.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/014-connect-local-apps/contracts/local-sockets.md` in `crates/daemon/tests/local_sockets.rs`. Reject untrusted, conflicting and foreign assignments. Preserve unchanged IDs and bind chat-specific hello to one permanent ID.
- [ ] T010 [P] [US2] Add integration tests in `crates/daemon/tests/app_connections.rs`. Remove an account or reuse its UID during a connection. Require invalidation before another request and no transfer of existing events. Repeat across restart with the same name and UID but a different OS account ID. Verify an unchanged account keeps its scope.

### Implementation for User Story 2

- [ ] T011 [US2] Define trusted chat and ordinary account bindings in `crates/core/src/assignment.rs`. Persist changes as a single validated set with stable unchanged IDs in `crates/store/src/assignments.rs`. Keep the 16-entry list in memory. Match the OS account ID through `crates/platform/src/local_accounts.rs` and save scope_id on the existing binding per FR-010.
- [ ] T012 [US2] Wire settings reload to `crates/daemon/src/app_connection.rs`. Close invalid sessions, disable unmapped chats and refuse unauthorized scopes without revealing owners. Return the current scope_id at hello and close old sessions on scope changes. Require administrator reload before admitting a replacement account.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/014-connect-local-apps/spec.md`. Verify scenarios 1–4 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Contain a slow app (Priority: P2)

**Goal** — An app that stops reading is disconnected without affecting others or losing saved messages.

**Requirements** — FR-011, FR-012, FR-013, FR-014

**Independent test** — Stop one reader while another receives prepared frames. Verify live replay in 015.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/014-connect-local-apps/contracts/local-sockets.md` in `crates/daemon/tests/local_sockets.rs`. Check half of count and byte capacity reserved as equal shares, shared remainder, 16 pending requests and 30-second line and output deadlines.
- [ ] T015 [P] [US3] Add integration tests in `crates/daemon/tests/app_connections.rs`. Stall one app with prepared frames until capacity runs out. Check disconnection without event loss, healthy peers progressing, withheld Signal acknowledgements, shared warnings and recovery.

### Implementation for User Story 3

- [ ] T016 [US3] Implement per-app reservation math in `crates/core/src/fair_share.rs`. Limit outstanding work and disconnect stalled peers in `crates/daemon/src/app_connection.rs`.
- [ ] T017 [US3] Apply shares in `crates/daemon/src/receiving.rs` with upstream backpressure. Distinguish single-app pressure from global interruption and resume on released capacity.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/014-connect-local-apps/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify no socket replacement, cross-UID access or starvation under stalled clients and verify stale socket cleanup.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/014-connect-local-apps/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/014-connect-local-apps/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Exercise `specs/014-connect-local-apps/quickstart.md` with real separate accounts on macOS, verify isolation and startup after a stale socket, and measure authenticated hello within 100 ms. Record M2 connection evidence in `docs/evidence/m2.md`. Time the first assignment through reload against the two-minute limit. Use prepared frames until 015.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use distinct authenticated users before testing assignment. Add a stalled peer alongside a healthy peer for isolation checks.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `local_sockets.rs` | T005 in `app_connections.rs` |
| US2 | T009 in `local_sockets.rs` | T010 in `app_connections.rs` |
| US3 | T014 in `local_sockets.rs` | T015 in `app_connections.rs` |

## Implementation Strategy

Start with US1 (Connect as the right app). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
