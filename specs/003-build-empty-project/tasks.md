# Tasks: Build-Ready Empty Project

**Foundation** · PF-2 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [quickstart.md](quickstart.md)

**Prerequisites** — [001](../001-setup-dev-env/tasks.md), [002](../002-design-architecture/tasks.md). Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Check `specs/003-build-empty-project/spec.md` and `specs/003-build-empty-project/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Confirm the architecture and toolchain in `docs/architecture.md` and `rust-toolchain.toml`. Limit the initial workspace to core, daemon and CLI with no runtime dependencies.

## Phase 2: Foundation (blocking)

- [ ] T003 Write release overflow and forbidden unsafe probes in `scripts/tests/check-test.sh` using disposable copies.
- [ ] T004 After observing failure set up `Cargo.toml` with edition 2024, rust-version 1.100.1, shared lints, unwind and overflow checks.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `bash scripts/tests/check-test.sh` and `bash scripts/tests/workspace-test.sh`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Build and test a fresh copy (Priority: P1) — MVP

**Goal** — A contributor builds the project and runs its tests from a fresh copy without extra steps.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-007, FR-011

**Independent test** — Copy the project to a clean folder on each platform, build it and run the tests.

### Tests for User Story 1

- [ ] T005 [P] [US1] Add behavior tests in `scripts/tests/check-test.sh`. Check product name, version and overflow behavior in debug and release. Reject unsafe code in each project crate.
- [ ] T006 [P] [US1] Add scenario tests in `scripts/tests/workspace-test.sh`. Run both binaries with --version, invalid options and no privileges. Assert correct exits without files or network and a failed locked build on dependency drift.

### Implementation for User Story 1

- [ ] T007 [US1] Register `crates/core/Cargo.toml`, `crates/daemon/Cargo.toml` and `crates/cli/Cargo.toml` in `Cargo.toml` with package names `sig-comm-core`, `sig-comm-daemon` and `sig-comm-cli`, and generate `Cargo.lock`. Inherit workspace rules and forbid unsafe code at every crate root.
- [ ] T008 [US1] Define product version in `crates/core/src/lib.rs` and put program behavior in `crates/daemon/src/lib.rs` and `crates/cli/src/lib.rs`. Keep `crates/daemon/src/main.rs` and `crates/cli/src/main.rs` to starting `sig-commd` and `sig-comm`. Support version reporting only.
- [ ] T009 [US1] Run both focused checks and the independent test for US1 in `specs/003-build-empty-project/spec.md`. Verify scenarios 1–2 in isolation.

## Phase 4: User Story 2 - Run every check with one command (Priority: P1)

**Goal** — A contributor runs one command and sees which checks passed, failed or were skipped.

**Requirements** — FR-005, FR-006, FR-012

**Independent test** — Introduce one formatting, lint, test and dependency problem in turn. Each must fail the command.

### Tests for User Story 2

- [ ] T010 [P] [US2] Add behavior tests in `scripts/tests/check-test.sh`. Inject formatting, lint, test, documentation and dependency faults separately. Each must fail the combined command.
- [ ] T011 [P] [US2] Add scenario tests in `scripts/tests/workspace-test.sh`. Hide a required tool and simulate a crashed tool. Verify explicit skipped or failed outcomes with causes and a nonpassing aggregate.

### Implementation for User Story 2

- [ ] T012 [US2] Configure `rustfmt.toml`, `clippy.toml` and `Cargo.toml` with complexity 15, warnings denied and documented exceptions for the three documentation lints. Establish `deny.toml` boundary checks.
- [ ] T013 [US2] Classify the 85 planned Sonar Rust rules in `docs/sonar-rules.md`. Enable all available matching lints and explain reviewed or inapplicable rules.
- [ ] T014 [US2] Implement `scripts/check.sh` for formatting, Clippy, locked tests, docs, deny and audit. List each result including skipped checks and fail on any missing required check.
- [ ] T015 [US2] Run both focused checks and the independent test for US2 in `specs/003-build-empty-project/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Have every change checked automatically (Priority: P2)

**Goal** — Each proposed change is checked on macOS and Linux without anyone remembering to do it.

**Requirements** — FR-008, FR-009, FR-010

**Independent test** — Propose a change that fails on one platform and confirm that it is reported. The owner handles any proposed change on the hosting service. Use a local fault fixture for agent-run checks.

### Tests for User Story 3

- [ ] T016 [P] [US3] Add behavior tests in `scripts/tests/check-test.sh`. Validate the workflow matrix, pinned actions, weekly schedule, read-only permissions and 30-minute timeout.
- [ ] T017 [P] [US3] Add scenario tests in `scripts/tests/workspace-test.sh`. Simulate a single-platform failure and a lockfile mismatch. Confirm neither can yield a passing overall result.

### Implementation for User Story 3

- [ ] T018 [US3] Run `scripts/check.sh` from `.github/workflows/checks.yml` on macOS and Linux for proposed changes. Pin actions, prohibit secrets and writes, enforce timeout and schedule weekly advisory checks.
- [ ] T019 [US3] Run both focused checks and the independent test for US3 in `specs/003-build-empty-project/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T020 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify read-only workflow permissions and pinned actions. Confirm an untrusted change cannot receive credentials or write access.
- [ ] T021 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/003-build-empty-project/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/003-build-empty-project/spec.md`. List failures and skipped checks with reasons.
- [ ] T022 Time `scripts/check.sh` on a ready clean copy on both platforms. Require under ten minutes, a stable lockfile and evidence that every injected fault is detected.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use the locked build as the input to the combined check and run that same check in CI.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `check-test.sh` | T006 in `workspace-test.sh` |
| US2 | T010 in `check-test.sh` | T011 in `workspace-test.sh` |
| US3 | T016 in `check-test.sh` | T017 in `workspace-test.sh` |

## Implementation Strategy

Start with US1 (Build and test a fresh copy). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
