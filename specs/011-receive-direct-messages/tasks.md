# Tasks: Receive Direct Messages

**M1 Direct messages** · SP-2, IN-3, IN-4, IN-6 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [009](../009-setup-trust/tasks.md), [010](../010-maintain-sessions/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/011-receive-direct-messages/spec.md` and `specs/011-receive-direct-messages/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Confirm the official message ID, envelope sizes and supported text forms from `specs/011-receive-direct-messages/research.md` against the pins. Follow the confirmed IN-6 rule for attached continuations above 2,048 bytes. Record the observed behavior in `docs/evidence/m1.md`.

## Phase 2: Foundation (blocking)

- [ ] T003 Write malformed-envelope properties in `crates/signal/tests/envelope.rs` before implementing `crates/signal/src/envelope.rs`. Bound size at 256 KiB, reject missing server IDs and excessive nesting, and keep unsupported content denied by default.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test content`, then repeat with `--test duplicates` and `--test receiving_forced_stops`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Receive a trusted message (Priority: P1) — MVP

**Goal** — A trusted contact sends a text and it is saved for its app, even if the daemon stops at the worst moment.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006, FR-007

**Independent test** — Stop the daemon before and after saving and confirming, then compare the results.

### Tests for User Story 1

- [ ] T004 [P] [US1] Add behavior tests in `crates/store/tests/duplicates.rs`. Check equal sender and timestamp with distinct server IDs, duplicates across restarts and links, a missing ID, 50,000 records and the 45-day age cutoff. At 50,001 records replay the evicted ID while its event is still waiting. Require no second event.
- [ ] T005 [P] [US1] Add integration tests in `crates/daemon/tests/receiving_forced_stops.rs`. Run 1,000 forced stops around commit and acknowledgement. Inject storage failure, trust loss and an envelope panic. Require no premature acknowledgement or second event and a working next message. Relink and require the old waiting events, duplicate records and timers to be gone.

### Implementation for User Story 1

- [ ] T006 [US1] Define link plus server ID in `crates/core/src/delivery_identity.rs` and eligible text in `crates/core/src/text_message.rs`. Give each saved event an immutable random ID and chat-local order.
- [ ] T007 [US1] Persist content-free duplicate records in `crates/store/src/duplicates.rs`. Commit trusted session changes and an event or counted discard together in `crates/store/src/incoming.rs`. Protect pending event identity even under record eviction. Retire events, duplicate records and timers with their link in `crates/store/src/account.rs`.
- [ ] T008 [US1] Implement `crates/daemon/src/receiving.rs` with state-thread rechecks, rollback and counted per-envelope fault handling. Acknowledge Signal only after commit. Leave outbound commit testing to 012 T012.
- [ ] T009 [US1] Run the focused checks and the independent test for US1 in `specs/011-receive-direct-messages/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Limit floods (Priority: P1)

**Goal** — One sender cannot overwhelm the operator or the computer.

**Requirements** — FR-008, FR-009, FR-010

**Independent test** — Send messages at and just above each limit. Use standalone synthetic text for the 65,536-byte boundary. Test attachment-backed continuations separately under US3.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `crates/signal/tests/content.rs`. Check 65,536/65,537 UTF-8 bytes and 20/21 distinct messages per rolling minute across chats, including duplicates and configured limits.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/receiving_forced_stops.rs`. Flood strangers and one trusted sender, fill 500 events or the byte budget and exhaust 64 envelopes or 4 MB. Require bounded work, pressure reporting and recovery when capacity returns.

### Implementation for User Story 2

- [ ] T012 [US2] Apply configurable rolling windows in `crates/core/src/sender_rate.rs` and admission outcomes in `crates/core/src/admission.rs`. Discard and count excess without replies while preserving capacity for eligible peers.
- [ ] T013 [US2] Pause affected traffic without acknowledgement in `crates/daemon/src/receiving.rs`. Reuse the bounded inbound buffer, signal shared interruption at saturation and resume safely on available space.
- [ ] T014 [US2] Run the focused checks and the independent test for US2 in `specs/011-receive-direct-messages/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Ignore everything else (Priority: P2)

**Goal** — Only plain, standalone texts create events.

**Requirements** — FR-011, FR-012

**Independent test** — Send every unsupported kind of content.

### Tests for User Story 3

- [ ] T015 [P] [US3] Add behavior tests in `crates/signal/tests/content.rs`. Classify standalone text, echoes, history, edits, deletes, captions, reactions, receipts and timer changes. Reject attached continuations as long_text without partial display.
- [ ] T016 [P] [US3] Add integration tests in `crates/daemon/tests/receiving_forced_stops.rs`. Process a control-only envelope and versioned disappearing text. Verify no download, app event, receipt or stored body and no rollback to an older timer.

### Implementation for User Story 3

- [ ] T017 [US3] Implement strict classification in `crates/signal/src/content.rs`. Route necessary controls separately in `crates/daemon/src/receiving.rs` and update only newer timer versions in `crates/store/src/incoming.rs`, including own-phone updates.
- [ ] T018 [US3] Run the focused checks and the independent test for US3 in `specs/011-receive-direct-messages/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Trace duplicate suppression, hostile parsing, storage pressure and commit-before-acknowledgement through crash cases.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/011-receive-direct-messages/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/011-receive-direct-messages/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Record measured receipt-to-acknowledgement latency against 30 ms, duplicate budget, ID collision observations, withheld acknowledgements and impact on unrelated traffic in `docs/evidence/m1.md`. Separate simulation from official app observations.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the trusted-message fixture for overload tests. Keep unsupported content closed from the first increment and exercise the full refusal matrix in US3.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T004 in `duplicates.rs` | T005 in `receiving_forced_stops.rs` |
| US2 | T010 in `content.rs` | T011 in `receiving_forced_stops.rs` |
| US3 | T015 in `content.rs` | T016 in `receiving_forced_stops.rs` |

## Implementation Strategy

Start with US1 (Receive a trusted message). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
