# Tasks: Accept Sends from Apps

**M2 Apps and terminal** · OUT-1, OUT-2, OUT-3, OUT-4, OUT-7 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [012](../012-send-direct-messages/tasks.md), [015](../015-deliver-to-apps/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 015. M2 confirms the 24-hour period with an app.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/016-accept-app-sends/spec.md` and `specs/016-accept-app-sends/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Check the 012 submission states and 015 result ownership against `specs/013-define-message-contract/contracts/app-protocol.md`. Keep one 2,048-byte part until 017.

## Phase 2: Foundation (blocking)

Use isolated tests until deduplication, scope checks, rate limits and retry delays pass. Only then enable app sends.

- [ ] T003 Build a failing two-app acceptance fixture in `crates/daemon/tests/send_admission.rs` with controlled time, one unacknowledged quote, a dropped IPC answer and independently controllable Signal responses.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test send_requests` and `cargo test --locked --workspace --test send_admission`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Send from an app (Priority: P1) — MVP

**Goal** — An app sends a text to one of its chats and receives an ID and later one final result.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006, FR-007, FR-010, FR-011

**Independent test** — Send a reply and a new notification from a test app.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/send_requests.rs`. Check send parameters for one chat, TTL 1–86,400,000 ms, caller scope and quote ownership. Reject lists, patterns, unknown or suspended chats and deleted quotes. Reject a stale scope before lookup. Reject active and unknown timers with their own reasons before queuing.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/send_admission.rs`. Verify offline admission, 500/501 parts, 1,000/1,001 results and 50,000/50,001 client IDs, with another app still able to use its share, storage exhaustion, sleep expiry, stopped commits and one delivery result retained for the original app. Verify incomplete safeguards keep app sends disabled. Acknowledge the source after acceptance and restart before dispatch. Verify a reference-only quote and no retained source text.

### Implementation for User Story 1

- [ ] T006 [US1] Validate typed send requests, plain text, quotes and a positive lifetime in `crates/core/src/send_request.rs`. Preserve permanent identity, scope and time checks from 012.
- [ ] T007 [US1] Commit the unique app/link/client key with the complete request, reserved capacity, result and client ID limits, and result ownership in `crates/store/src/send_requests.rs`. Return the send ID only after durable acceptance. Check scope_id atomically against the active binding first. Capture the quote reference in this transaction and encode it via `crates/signal/src/submit.rs` without copying the source text.
- [ ] T008 [US1] Connect `crates/daemon/src/accepting.rs` to 012 submission and 015 result delivery. Refuse at once unless the timer is known and inactive. Never recover deleted text or disclose another assignment.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/016-accept-app-sends/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Repeat safely after a lost answer (Priority: P1)

**Goal** — An app that did not receive an answer repeats its request and does not cause a second message.

**Requirements** — FR-006, FR-007, FR-008, FR-009

**Independent test** — Drop the answer, repeat the request and count messages at the recipient.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/send_requests.rs`. Test key equality across apps and links, alias reuse, conflicting content while retained, final content deletion and expiry 24 hours after completion.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/send_admission.rs`. Repeat 1,000 lost-response requests across restarts, including an unknown outcome. Each retained key in its original scope returns its original ID without any new send. After relink or app replacement with alias reuse, require stale_scope and zero new sends.

### Implementation for User Story 2

- [ ] T012 [US2] Decide duplicate versus conflict in `crates/core/src/client_request.rs` before alias resolution. Look up and expire mappings in `crates/store/src/send_requests.rs` and integrate `crates/daemon/src/accepting.rs` without re-enqueuing results. Retire mappings with their link in `crates/store/src/account.rs`.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/016-accept-app-sends/spec.md`. Verify scenarios 1–4 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Prevent flooding (Priority: P2)

**Goal** — Sends from all apps are paced fairly and stay within a global limit.

**Requirements** — FR-012, FR-013, FR-014

**Independent test** — Send at and above the limits from two apps.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/daemon/tests/send_requests.rs`. Test the rolling limit at 30/31 attempts, retries after restart and a server delay exceeding local backoff.
- [ ] T015 [P] [US3] Add integration tests in `crates/daemon/tests/send_admission.rs`. Queue 60 parts from three apps across chats, introduce a challenge and verify fair turns and global suspension until resolved. Test restart, ordinary reload, explicit confirmation, failed attempt and successful recovery.

### Implementation for User Story 3

- [ ] T016 [US3] Implement rolling attempt history and app then chat rotation in `crates/core/src/rate_limit.rs` and `crates/core/src/fair_turns.rs`. Keep oldest-first order within a chat.
- [ ] T017 [US3] Persist each attempt with its timestamp and challenge state in `crates/store/src/send_requests.rs`. Gate `crates/daemon/src/sending.rs` on overrides, expiry, authorization and server delays. Enable app sends only after deduplication, scope checks, rate limits and retry delays pass. Use the 006 confirmation path in `crates/daemon/src/control_socket.rs` for FR-014.
- [ ] T018 [US3] Run both focused checks and the independent test for US3 in `specs/016-accept-app-sends/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify ownership, quote lifetime, lost-response deduplication and full-queue behavior across restart.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/016-accept-app-sends/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/016-accept-app-sends/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Measure durable admission below 15 ms p99 using `specs/016-accept-app-sends/quickstart.md`. Verify the 24-hour client ID rule with an integrating app and record results in `docs/evidence/m2.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the durable acceptance record to test duplicate requests. Drive scheduling with separately seeded queues and controlled time.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `send_requests.rs` | T005 in `send_admission.rs` |
| US2 | T010 in `send_requests.rs` | T011 in `send_admission.rs` |
| US3 | T014 in `send_requests.rs` | T015 in `send_admission.rs` |

## Implementation Strategy

Start with US1 (Send from an app). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
