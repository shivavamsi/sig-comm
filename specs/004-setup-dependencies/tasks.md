# Tasks: Vetted Dependencies

**Foundation** · SP-5, baseline section 2 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [003](../003-build-empty-project/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Check `specs/004-setup-dependencies/spec.md` and `specs/004-setup-dependencies/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Apply R1–R4 in `specs/004-setup-dependencies/research.md` to select the eligible Signal Desktop release and paired libsignal revision. Check API availability, source commits and compatibility on both targets before building.

## Phase 2: Foundation (blocking)

- [ ] T003 Register the signal test target in `Cargo.toml` and `crates/signal/Cargo.toml` with a safe crate root in `crates/signal/src/lib.rs`. Cover one millisecond below and exactly seven days in `crates/signal/tests/release_age.rs` plus reviewed, missing and expired security exceptions.
- [ ] T004 After the age fixtures fail, configure `.cargo/config.toml` and enforce equivalent age checks on exact pins in `scripts/check.sh`. Rerun the release-age tests.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test official_components` and `bash scripts/tests/dependencies-test.sh`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Build with official Signal components (Priority: P1) — MVP

**Goal** — A contributor builds the project with Signal's own library and message definitions on macOS and Linux.

**Requirements** — FR-001, FR-002, FR-003, FR-007, FR-008

**Independent test** — Build both platforms and run a test that encrypts and decrypts one sample message locally.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add behavior tests in `crates/signal/tests/official_components.rs`. Use libsignal in-memory stores to encrypt and decrypt text offline. Round-trip multiline Unicode through the pinned schema unchanged.
- [ ] T006 [P] [US1] Add scenario tests in `scripts/tests/dependencies-test.sh`. Compare the recorded version, commit and publication time against the selected pair. Refuse mismatched fixtures and unofficial components.

### Implementation for User Story 1

- [ ] T007 [US1] Extend `Cargo.toml` and `crates/signal/Cargo.toml` with exact libsignal commits, paired boring patches, prost and test-only tools. Generate `Cargo.lock` and record provenance in `docs/dependencies.md` before use.
- [ ] T008 [US1] Copy unchanged `crates/signal/protos/SignalService.proto` and `crates/signal/protos/DeviceMessages.proto` from that release. Generate bindings in `crates/signal/build.rs` and isolate them behind `crates/signal/src/lib.rs`.
- [ ] T009 [US1] Record authoritative release metadata in `crates/signal/src/release.rs`. Keep overflow checks enabled and verify both targets using the locked dependency set.
- [ ] T010 [US1] Run both focused checks and the independent test for US1 in `specs/004-setup-dependencies/spec.md`. Verify scenarios 1–2 in isolation.

## Phase 4: User Story 2 - Block unwanted dependencies (Priority: P1)

**Goal** — A risky, unknown or incorrectly licensed dependency is stopped before it enters the project.

**Requirements** — FR-004, FR-005, FR-006, FR-010

**Independent test** — Propose one dependency for each forbidden case and confirm that each is refused.

### Tests for User Story 2

- [ ] T011 [P] [US2] Add behavior tests in `crates/signal/tests/official_components.rs`. Check release metadata against `docs/dependencies.md` and reject incomplete provenance or expired security exceptions.
- [ ] T012 [P] [US2] Add scenario tests in `scripts/tests/dependencies-test.sh`. Inject unknown hosts, imprecise pins, wrappers, incompatible licenses, unreviewed advisories, missing records, indirect license changes and boundary violations in temporary manifests. Require each check to fail.

### Implementation for User Story 2

- [ ] T013 [US2] Complete `deny.toml` for approved sources, exact project commits, indirect pins under R4, compatible licenses and wrapper boundaries. Wire refusal fixtures into `scripts/check.sh`.
- [ ] T014 [US2] Include the AGPL-3.0-only text in `LICENSE`. Record purpose, license, maintenance, transitive impact, reviewer, review date and exception expiry in `docs/dependencies.md`.
- [ ] T015 [US2] Run both focused checks and the independent test for US2 in `specs/004-setup-dependencies/spec.md`. Verify scenarios 1–5 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Keep Signal components current (Priority: P2)

**Goal** — The project owner reviews new official releases every month with a repeatable procedure.

**Requirements** — FR-009

**Independent test** — Follow the procedure once for a newer release and record the result.

### Tests for User Story 3

- [ ] T016 [P] [US3] Add behavior tests in `crates/signal/tests/official_components.rs`. Test a newer release fixture against the required network, encryption and text APIs. Flag any missing API or incompatible schema.
- [ ] T017 [P] [US3] Add scenario tests in `scripts/tests/dependencies-test.sh`. Check that `docs/signal-review.md` records a release pair, age, compatibility evidence, decision and next review date. Require unchanged pins on refusal.

### Implementation for User Story 3

- [ ] T018 [US3] Write and perform one monthly review in `docs/signal-review.md` with the newer pair, API differences, license findings, adoption decision and next review.
- [ ] T019 [US3] Run both focused checks and the independent test for US3 in `specs/004-setup-dependencies/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T020 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Check approved sources, dependency boundaries, advisory expiry and the seven-day exception path against the sealed dependency set.
- [ ] T021 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/004-setup-dependencies/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/004-setup-dependencies/spec.md`. List failures and skipped checks with reasons.
- [ ] T022 Confirm both targets build the paired pins within 30 minutes via `scripts/check.sh`. Review `Cargo.lock` and record the Foundation gate including license compatibility, refused samples and any exceptions in `docs/dependencies.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Exercise policy failures on copies of the working release pair. Use the validated pair as the starting point for the monthly review.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `official_components.rs` | T006 in `dependencies-test.sh` |
| US2 | T011 in `official_components.rs` | T012 in `dependencies-test.sh` |
| US3 | T016 in `official_components.rs` | T017 in `dependencies-test.sh` |

## Implementation Strategy

Start with US1 (Build with official Signal components). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
