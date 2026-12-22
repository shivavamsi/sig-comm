# Tasks: Development Environment

**Foundation** · Constitution, "After Every Code Change" and "Toolchain" · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — No earlier spec required. Paths in tasks are relative to the repository root.

## Phase 1: Setup

- [ ] T001 Check `specs/001-setup-dev-env/spec.md` and `specs/001-setup-dev-env/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Verify the R3 pins and ranges in `specs/001-setup-dev-env/research.md` on both targets. Report incompatible or unavailable versions before adopting the rules.

## Phase 2: Foundation (blocking)

- [ ] T003 Start `scripts/tests/verify-tools-test.sh` with an isolated fake PATH, a nonresponding tool and a filesystem snapshot. Require missing rules, duplicate names and absent guide steps to fail before populating the version files.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `bash scripts/tests/verify-tools-test.sh`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Get ready from one guide (Priority: P1) — MVP

**Goal** — A contributor follows one setup guide on a clean computer and ends with every required tool installed at the agreed version.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005

**Independent test** — Follow the guide on a clean macOS account and a clean Linux machine, then run the verification.

### Tests for User Story 1

- [ ] T004 [US1] Add behavior tests in `scripts/tests/verify-tools-test.sh`. Fake ready, missing, hidden and wrong-version commands including a newer pin. Assert required and actual versions, guide steps and exit codes. Check both endpoints and adjacent rejected versions for each range.
- [ ] T005 [US1] Extend `scripts/tests/verify-tools-test.sh`. Simulate a hung check, absent toolchain and offline run. Assert no install, file change or background leak, a 5-second per-tool cutoff and a 60-second ceiling.

### Implementation for User Story 1

- [ ] T006 [US1] Pin stable 1.100.1 with rustfmt and Clippy in `rust-toolchain.toml` and complete `scripts/tool-versions.txt` with unique names, commands, exact or range rules and guide steps for cargo-deny, cargo-audit, clang/libclang, cmake, make and protoc.
- [ ] T007 [US1] Implement Bash 3.2 verification in `scripts/verify-tools.sh` with RUSTUP_AUTO_INSTALL=0, bounded child cleanup, four outcomes and success only when every rule passes.
- [ ] T008 [US1] Write consent, official sources, installation effects, resume and troubleshooting steps for both platforms in `docs/setup.md`.
- [ ] T009 [US1] Run the focused check and the independent test for US1 in `specs/001-setup-dev-env/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - See editor and code quality findings (Priority: P2)

**Goal** — A contributor sees JetBrains inspections for the files they change and knows which Sonar rules the code must follow.

**Requirements** — FR-006, FR-007

**Independent test** — Inspect a sample file with a known problem, then find the matching Sonar rule from the guide.

### Implementation for User Story 2

- [ ] T010 [US2] Add JetBrains inspection steps and the published Rust rule reference to `docs/setup.md`. Include the connected-agent route. Explain how to check each rule locally and where 003 will record coverage.
- [ ] T011 [US2] Run the focused check and the independent test for US2 in `specs/001-setup-dev-env/spec.md`. Verify scenarios 1–2 in isolation and rerun earlier stories for regressions. Have a reviewer reproduce the sample finding and locate its Sonar rule from the guide, without a server or account.

## Phase 5: Polish & Cross-Cutting Concerns

- [ ] T012 Check `docs/setup.md` against the refusal tests and update any changed trust boundaries. Prevent tool installation or updates during checks. Test a missing toolchain with an offline, read-only home.
- [ ] T013 Run `scripts/verify-tools.sh` on macOS and Linux. Follow `specs/001-setup-dev-env/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/001-setup-dev-env/spec.md`. List failures and skipped checks with reasons.
- [ ] T014 Time a clean setup on Apple Silicon and Debian-based Linux using `docs/setup.md`. Exclude downloads, require readiness within 60 minutes and confirm a second offline verification writes nothing.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → Polish.

Use US1’s setup guide for the inspection exercise. The architecture review in 002 can proceed independently.

## Parallel Examples

The stories share one test file, so write their tests in order. Spec 002 can proceed at the same time.

## Implementation Strategy

Start with US1 (Get ready from one guide). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
