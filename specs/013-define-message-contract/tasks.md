# Tasks: Message Input and Output Contract

**M2 Apps and terminal** · IN-1, IPC-3, IPC-4 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/app-protocol.md](contracts/app-protocol.md), [quickstart.md](quickstart.md)

**Prerequisites** — [012](../012-send-direct-messages/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- The M1 evidence from 012 must be complete before coding.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/013-define-message-contract/spec.md` and `specs/013-define-message-contract/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Compare the exact request, notification and rejection shapes in `specs/013-define-message-contract/contracts/app-protocol.md` with `specs/013-define-message-contract/data-model.md` and 019 status fields.

## Phase 2: Foundation (blocking)

- [ ] T003 Create synthetic positive and negative JSON lines in `crates/contract/examples/valid/hello.jsonl` and `crates/contract/examples/invalid/unknown-method.jsonl`. Test byte-preserving round trips and invalid shapes before extending the control line reader. Keep each exchange in its own file.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test app_protocol` and `cargo test --locked --workspace --test malformed_input`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Build an app from the contract (Priority: P1) — MVP

**Goal** — An app developer reads the contract and exchanges correct messages without reading sig-comm's code.

**Requirements** — FR-001, FR-006, FR-007, FR-008, FR-011

**Independent test** — Give the contract and examples to a developer and check their app against the shared examples.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/contract/tests/app_protocol.rs`. Check fixtures for hello, send, ack, health and all four notifications, including delivery part and member counts, epochs, explicit null fields and replay_end. Cover scope_id on hello and send, missing and malformed values, and stale_scope. Check every health field type and reason, and that a full health answer stays within four levels of nesting.
- [ ] T005 [P] [US1] Add integration tests in `crates/contract/tests/malformed_input.rs`. Round-trip multiline Unicode, combining characters and a quoted sender. Reject sender substitution and verify published examples match fixture files.

### Implementation for User Story 1

- [ ] T006 [US1] Start with bounded line parsing in `crates/contract/src/lines.rs`. Define named requests and bounded IDs in `crates/contract/src/request.rs` and notifications in `crates/contract/src/notification.rs`. Preserve nullable alias and sent time, authenticated authorship and original text. Return scope_id on hello and require it on send.
- [ ] T007 [US1] Publish schemas, result ownership, stable error reasons, caller duties and valid exchanges in `docs/app-protocol.md`. Test each against `crates/contract/examples/valid/hello.jsonl`.
- [ ] T008 [US1] Run both focused checks and the independent test for US1 in `specs/013-define-message-contract/spec.md`. Verify scenarios 1–2 in isolation.

## Phase 4: User Story 2 - Refuse malformed input (Priority: P1)

**Goal** — Damaged or misleading input is refused before it has any effect.

**Requirements** — FR-002, FR-003, FR-004, FR-005, FR-009, FR-010, FR-011

**Independent test** — Send every shared invalid example and confirm that nothing changes.

### Tests for User Story 2

- [ ] T009 [P] [US2] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/contract/tests/app_protocol.rs`. Check JSON-RPC errors and close rules for unknown or duplicate fields, bad UTF-8, batches, wrong IDs, nesting 4/5 and invalid request order.
- [ ] T010 [P] [US2] Add integration tests in `crates/contract/tests/malformed_input.rs`. Generate fragmented and concatenated lines at 1,048,576 bytes and one beyond, 64/65-byte IDs, integer precision limits and 128/129-byte client IDs. Scan failures for echoed input.

### Implementation for User Story 2

- [ ] T011 [US2] Extend `crates/contract/src/lines.rs` to enforce LF framing and bounds before allocation without weakening control limits. Reject malformed request shapes in `crates/contract/src/request.rs`.
- [ ] T012 [US2] Implement stable JSON-RPC code, reason and disconnect behavior in `crates/contract/src/rejection.rs`. Hide private values and distinguish protocol failures from application denials.
- [ ] T013 [US2] Run both focused checks and the independent test for US2 in `specs/013-define-message-contract/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Agree on a version (Priority: P2)

**Goal** — An app and the daemon agree on version 1 before exchanging anything else.

**Requirements** — FR-005, FR-012

**Independent test** — Connect with a supported, unsupported and missing version.

### Tests for User Story 3

- [ ] T014 [P] [US3] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/contract/tests/app_protocol.rs`. Require version 1 and exactly one hello. Verify missing, repeated, early requests and failed negotiations close as specified.
- [ ] T015 [P] [US3] Add integration tests in `crates/contract/tests/malformed_input.rs`. Try an unauthorized chat, alias reuse and assignment change. Require authenticated health before replay and no escape from a selected chat.

### Implementation for User Story 3

- [ ] T016 [US3] Implement introduction, open and closed states in `crates/contract/src/session.rs` with a permanent optional chat scope, version and current health. Expose the caller check for 014.
- [ ] T017 [US3] Run both focused checks and the independent test for US3 in `specs/013-define-message-contract/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T018 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Review framing, duplicate fields, rejected methods, redaction and bounded allocation before exposing the parser.
- [ ] T019 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/013-define-message-contract/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/013-define-message-contract/spec.md`. List failures and skipped checks with reasons.
- [ ] T020 Run the one-hour malformed-input exercise and time maximum-size frames against 5 ms in `specs/013-define-message-contract/quickstart.md`. Publish tested examples in `docs/app-protocol.md` and have an app author exercise them.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Derive malformed and unsupported-version examples from a valid exchange. Reject unknown input from the first parser change.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `app_protocol.rs` | T005 in `malformed_input.rs` |
| US2 | T009 in `app_protocol.rs` | T010 in `malformed_input.rs` |
| US3 | T014 in `app_protocol.rs` | T015 in `malformed_input.rs` |

## Implementation Strategy

Start with US1 (Build an app from the contract). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
