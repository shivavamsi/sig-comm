# Tasks: Architecture and Threat Model

**Foundation** · PF-1, baseline sections 3 and 6 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/component-boundaries.md](contracts/component-boundaries.md), [quickstart.md](quickstart.md)

**Prerequisites** — No earlier spec required. Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Check `specs/002-design-architecture/spec.md` and `specs/002-design-architecture/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Reconcile the 59 IDs in `docs/requirements.md` with `specs/README.md` and the seven component owners in `specs/002-design-architecture/contracts/component-boundaries.md`. Identify any gap before assigning owners.

## Phase 2: Foundation (blocking)

- [ ] T003 Create temporary-copy fixtures in `scripts/tests/check-traceability-test.sh` for missing, duplicate and unknown owners. Run them against the unfinished traceability checker before writing the ownership tables.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `bash scripts/tests/check-traceability-test.sh`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Know which part owns what (Priority: P1) — MVP

**Goal** — A reviewer can see each part of the system, its single responsibility and what it may depend on.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-008

**Independent test** — Give a reviewer ten baseline requirements and ask which part owns each. Every answer matches the document.

### Tests for User Story 1

- [ ] T004 [US1] Add contract tests for `specs/002-design-architecture/contracts/component-boundaries.md` in `scripts/tests/check-traceability-test.sh`. Check owner uniqueness for all 59 IDs and reject an outward core dependency, a store-to-signal edge and platform leakage.

### Implementation for User Story 1

- [ ] T005 [US1] Document the seven crates, permitted edges, four replaceable traits and three threads in `docs/architecture.md` using `specs/002-design-architecture/contracts/component-boundaries.md`. Include each owner, limit, data lifetime and recovery point from `specs/002-design-architecture/data-model.md`.
- [ ] T006 [US1] Implement the ownership and dependency checks in `scripts/check-traceability.sh` and verify the deliberate omissions fail without modifying source documents.
- [ ] T007 [US1] Run the focused check and the independent test for US1 in `specs/002-design-architecture/spec.md`. Verify scenarios 1–2 in isolation. Review both message flows for cancellation, overload and crash points, and confirm that every limit states its retention and full-queue outcome.

## Phase 4: User Story 2 - See every threat and its proof (Priority: P1)

**Goal** — A reviewer can follow each threat to its mitigation, the test that proves it and the spec that delivers it.

**Requirements** — FR-006, FR-007

**Independent test** — Trace every risk in baseline section 6 through the threat model.

### Tests for User Story 2

- [ ] T008 [US2] Add contract tests for `specs/002-design-architecture/contracts/component-boundaries.md` in `scripts/tests/check-traceability-test.sh`. Reject threats missing an ID, owner, verification or recorded acceptance and test duplicated owners.

### Implementation for User Story 2

- [ ] T009 [US2] Map assets, actors and entry points to threat IDs, mitigations, test owners and residual exposure in `docs/threat-model.md`. Record who accepts any remaining unmitigated risk and why.
- [ ] T010 [US2] Extend `scripts/check-traceability.sh` to check threat ownership and links to tests or explicit acceptance.
- [ ] T011 [US2] Run the focused check and the independent test for US2 in `specs/002-design-architecture/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions. Review the seven baseline risks plus dependency compromise, hostile crash loops and library logging for a concrete refusal or documented exposure.

## Phase 5: User Story 3 - Understand costly decisions (Priority: P2)

**Goal** — A future maintainer can see why each hard-to-reverse choice was made and what was rejected.

**Requirements** — FR-009, FR-010

**Independent test** — Pick any recorded decision and confirm that it lists options, reasons and consequences.

### Tests for User Story 3

- [ ] T012 [US3] Add contract tests for `specs/002-design-architecture/contracts/component-boundaries.md` in `scripts/tests/check-traceability-test.sh`. Reject missing decisions, alternatives, consequences and broken references in the decision index.

### Implementation for User Story 3

- [ ] T013 [US3] Write `docs/decisions/0001-storage.md`, `docs/decisions/0002-concurrency.md`, `docs/decisions/0003-faults.md` and `docs/decisions/0004-control.md` with choices, alternatives and consequences from research.
- [ ] T014 [US3] Complete `docs/decisions/0005-status.md`, `docs/decisions/0006-message-formats.md`, `docs/decisions/0007-logging.md` and `docs/decisions/0008-group-sending.md`. Index the eight records and R10–R12 feasibility findings in `docs/architecture.md`.
- [ ] T015 [US3] Run the focused check and the independent test for US3 in `specs/002-design-architecture/spec.md`. Verify scenario 1 in isolation and rerun earlier stories for regressions. Review the eight decisions against both message flows and the separate control and status paths.

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T016 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Trace all seven baseline risks plus dependency compromise, hostile crash loops and unsafe library logs. Record explicit owner acceptance for residual risks.
- [ ] T017 Run `scripts/check-traceability.sh` on macOS and Linux. Follow `specs/002-design-architecture/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/002-design-architecture/spec.md`. List failures and skipped checks with reasons.
- [ ] T018 Have a new reviewer trace ten randomly selected requirements and all seven baseline risks using `docs/architecture.md` and `docs/threat-model.md` within 60 minutes. Confirm that `README.md` still states that sig-comm is an unofficial client. Verify the seven-crate exception and rejected alternative against `specs/002-design-architecture/plan.md`.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Use US1’s component owners in the threat table, then check the decision records against both documents. This review can overlap 001.

## Parallel Examples

The stories share one test file, so write their tests in order. Spec 001 can proceed at the same time.

## Implementation Strategy

Start with US1 (Know which part owns what). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
