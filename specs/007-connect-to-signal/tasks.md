# Tasks: Signal Connection

**M1 Direct messages** · RS-2, SL-1, NF-4 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [005](../005-setup-storage/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the Foundation gate in `docs/dependencies.md`. Check `specs/007-connect-to-signal/spec.md` and `specs/007-connect-to-signal/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Verify the selected network APIs and test facilities against `docs/dependencies.md`. Map SignalService and Clock in `specs/002-design-architecture/contracts/component-boundaries.md` to the production and simulated paths specified by `specs/007-connect-to-signal/research.md`.

## Phase 2: Foundation (blocking)

- [ ] T003 Test delayed, dropped, reordered and failed operations and lost replies in `crates/signal/tests/simulation.rs`.
- [ ] T004 Define `crates/core/src/signal_service.rs` and implement the test-only `crates/signal/src/simulation.rs` with controllable time and no live credentials. Put it behind a Cargo feature named `simulation` in `crates/signal/Cargo.toml` and enable that feature only from test dependencies in `crates/daemon/Cargo.toml`. Make `scripts/check.sh` fail if a normal `sig-commd` build includes the feature.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test connection`, then repeat with `--test restorations` and `--test stopping`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Stay connected (Priority: P1) — MVP

**Goal** — The operator starts the daemon and it connects without attention, and connects again after an interruption.

**Requirements** — FR-001, FR-003, FR-004, FR-005, FR-010

**Independent test** — Interrupt and restore the network repeatedly and measure the time to reconnect.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add behavior tests in `crates/signal/tests/connection.rs`. Use FakeChatRemote to test the real adapter on close, version expiry and a stalled consumer at 64/65 envelopes and 4 MB plus one byte, including transport buffers. Test randomized exponential waits from 1 to 60 seconds and reset on restored service.
- [ ] T006 [P] [US1] Add integration tests in `crates/daemon/tests/restorations.rs`. Exercise close, wake and 200 restorations through the simulated service. Require a single connection within 30 seconds whenever eligible. Require a longer Signal delay to override local waits and survive restart. Stall processing under sustained input and verify no premature acknowledgement. Test one-second and longer sleeps, network return and the five-second check deadline with a simulated readiness observer.

### Implementation for User Story 1

- [ ] T007 [US1] Implement `crates/core/src/reconnect.rs` and persisted requested delays in `crates/store/src/connection.rs`. Detect sleep via calendar versus awake time and check network availability in `crates/platform/src/awake_time.rs` and `crates/platform/src/network.rs`.
- [ ] T008 [US1] Connect `crates/signal/src/connection.rs` to `crates/daemon/src/connection_task.rs` using verified production endpoints, 30-second waits and the planned five-second checks. Pause the producer or disconnect before overflow. Drain before reconnect. Block activation unless both bounds are proven. Block expired versions.
- [ ] T009 [US1] Run the focused checks and the independent test for US1 in `specs/007-connect-to-signal/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Wait safely when conditions are wrong (Priority: P1)

**Goal** — With no network or a wrong clock, the daemon keeps running and never weakens its security checks.

**Requirements** — FR-002, FR-006, FR-007, FR-008

**Independent test** — Test with no network, a wrong clock and an invalid server certificate.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `crates/signal/tests/connection.rs`. Reject false certificates and any endpoint or verification override.
- [ ] T011 [P] [US2] Add integration tests in `crates/daemon/tests/restorations.rs`. Exercise backward jumps, time offset at and beyond 60 seconds, sleep over ten seconds and expiry during sleep. Check loss of connectivity preserves local work. Require revalidation before resuming.

### Implementation for User Story 2

- [ ] T012 [US2] Define trusted and uncertain time in `crates/core/src/clock.rs`. Compare against stored trusted time and Signal time, and count sleep toward age and expiry.
- [ ] T013 [US2] Pause time-dependent decisions in `crates/daemon/src/connection_task.rs` without weakening certificate checks in `crates/signal/src/connection.rs`. Keep local functions available offline.
- [ ] T014 [US2] Run the focused checks and the independent test for US2 in `specs/007-connect-to-signal/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Stop cleanly (Priority: P2)

**Goal** — The operator stops the daemon and it finishes quickly without losing saved work.

**Requirements** — FR-009

**Independent test** — Stop the daemon while connecting, connected, idle and waiting.

### Tests for User Story 3

- [ ] T015 [P] [US3] Add behavior tests in `crates/daemon/tests/stopping.rs`. Exercise SIGTERM and SIGINT while waiting, connecting, connected and idle. Require exit within five seconds.
- [ ] T016 [P] [US3] Add integration tests in `crates/daemon/tests/restorations.rs`. Cancel network waits with pending durable work and verify no new admission, loss of commits or shortened retry delay on restart.

### Implementation for User Story 3

- [ ] T017 [US3] Implement bounded shutdown in `crates/daemon/src/shutdown.rs` and wire `crates/daemon/src/main.rs` to stop intake, cancel waits and close the connection without discarding saved state.
- [ ] T018 [US3] Run the focused checks and the independent test for US3 in `specs/007-connect-to-signal/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T019 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify server authentication, uncertain clock handling and bounded flow under overload without weakening TLS.
- [ ] T020 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/007-connect-to-signal/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003, SC-004 in `specs/007-connect-to-signal/spec.md`. List failures and skipped checks with reasons.
- [ ] T021 Use `specs/007-connect-to-signal/quickstart.md` to measure all 200 restorations, idle CPU during a one-hour outage and shutdown in every state. Reserve real linked-account evidence for 008.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Drive the connection through the simulated service for timing and stop tests. Coordinate shared daemon changes with 006 if they overlap.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `connection.rs` | T006 in `restorations.rs` |
| US2 | T010 in `connection.rs` | T011 in `restorations.rs` |
| US3 | T015 in `stopping.rs` | T016 in `restorations.rs` |

## Implementation Strategy

Start with US1 (Stay connected). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
