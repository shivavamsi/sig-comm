# Tasks: Message Formatting and Splitting

**M2 Apps and terminal** · OUT-6 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Prerequisites** — [016](../016-accept-app-sends/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- Complete 016.

## Phase 1: Setup

- [ ] T001 Verify prerequisites in `specs/README.md`. Verify the M1 record and post-M1 plan review in `docs/evidence/m1.md`. Check `specs/017-format-messages/spec.md` and `specs/017-format-messages/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Verify the 016 reservation path against `specs/016-accept-app-sends/plan.md`. Verify the measured part size in `docs/evidence/m1.md` and resolve any disagreement with the owner over the five-part limit. Vet unicode-segmentation in `docs/dependencies.md` before adding it to `crates/core/Cargo.toml`.

## Phase 2: Foundation (blocking)

- [ ] T003 Write failing input and expected-part fixtures in `crates/core/examples-formatting/parts.json` for composed characters, styles, hostile patterns and the fifth-part boundary. Load the fixtures in `crates/core/tests/formatting.rs`. Define the common styled-text and part types in `crates/core/src/formatting/mod.rs` after test failure.

**Test first** — Observe each new test fail for the expected reason before implementing the behavior. Test refusals, each limit and one beyond it. Use property tests or fuzzing for untrusted parsers. Inject crashes before and after each durable commit. Keep CI tests deterministic and offline. Use controlled time and simulated transport for service tests. Record interoperability separately with official apps.

**Focused checks** — Run `cargo test --locked --workspace --test formatting` and `cargo test --locked --workspace --test formatted_sends`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 2 - Send longer text (Priority: P1) — MVP

**Goal** — The daemon submits a longer text in order as up to five readable parts.

**Requirements** — FR-001, FR-005, FR-006, FR-007, FR-008

**Independent test** — Send texts needing one, five and six parts.

### Tests for User Story 2

- [ ] T004 [P] [US2] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/core/tests/formatting.rs`. Generate 100,000 texts and verify rejoining plain parts gives identical input, with no broken grapheme and rejection of unsplittable oversize clusters.
- [ ] T005 [P] [US2] Add integration tests in `crates/daemon/tests/formatted_sends.rs`. Exercise 2,048/2,049 and 10,240/10,241 bytes, empty input, one/five/six parts and insufficient capacity. Require no partial admission.

### Implementation for User Story 2

- [ ] T006 [US2] Split at most five nonempty parts in `crates/core/src/formatting/parts.rs`. Prefer line breaks or spaces in the last quarter, otherwise use a grapheme boundary. Reject excess rendered text before admission.
- [ ] T007 [US2] Replace single-part admission in `crates/daemon/src/accepting.rs` with atomic reservation of all ordered parts and the result in `crates/store/src/send_requests.rs`. Stop later parts on uncertainty.
- [ ] T008 [US2] Run both focused checks and the independent test for US2 in `specs/017-format-messages/spec.md`. Verify scenarios 1–2 in isolation.

## Phase 4: User Story 1 - Send styled text (Priority: P2)

**Goal** — An app sends text with simple markup and the recipient sees Signal's own styles.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-006, FR-007

**Independent test** — Send every style and compare it on an official Signal app.

### Tests for User Story 1

- [ ] T009 [P] [US1] Add contract tests for `specs/013-define-message-contract/contracts/app-protocol.md` in `crates/core/tests/formatting.rs`. Check all five styles, matched combinations, unsupported and unmatched syntax, literal backticks, unstyled defaults, empty pairs and escapes. Use the Markdown examples in `specs/017-format-messages/spec.md` as exact fixtures.
- [ ] T010 [P] [US1] Add integration tests in `crates/daemon/tests/formatted_sends.rs`. Verify UTF-16 style offsets with emoji, multiline text and styles continued across parts. Check plain text is unchanged and hostile input stays linear.

### Implementation for User Story 1

- [ ] T011 [US1] Parse the five opt-in styles in one bounded pass in `crates/core/src/formatting/markdown.rs` without nesting inside code spans. Keep unsupported markup literal.
- [ ] T012 [US1] Rebase and continue ranges across splits in `crates/core/src/formatting/parts.rs`. Encode validated UTF-16 offsets in `crates/signal/src/styles.rs` and enable explicit Markdown through `crates/daemon/src/accepting.rs`.
- [ ] T013 [US1] Run both focused checks and the independent test for US1 in `specs/017-format-messages/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: Polish & Cross-Cutting Concerns

- [ ] T014 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Review limits on adversarial markup, Unicode boundaries and all-or-nothing admission of split parts.
- [ ] T015 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/017-format-messages/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/017-format-messages/spec.md`. List failures and skipped checks with reasons.
- [ ] T016 Time worst-case formatting below 5 ms, compare input-size scaling and run the official app visual checks in `specs/017-format-messages/quickstart.md`. Record observed style and Unicode behavior in `docs/evidence/m2.md`.

## Dependencies & Execution Order

Setup → Foundation → US2 → US1 → Polish.

Split plain text first. Reuse the verified boundaries for styled runs. Coordinate shared admission changes with 018 if they overlap.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US2 | T004 in `formatting.rs` | T005 in `formatted_sends.rs` |
| US1 | T009 in `formatting.rs` | T010 in `formatted_sends.rs` |

## Implementation Strategy

Start with US2 (Send longer text). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.

Minimum code that solves the problem. Nothing speculative. Use the relevant installed skills, including `rust-engineer` for Rust. Register modules, forbid unsafe code and release locks before awaiting. Test cancellation. Vet new dependencies and review `Cargo.lock` changes.

After each code change, apply the [quality checks](../../.specify/memory/constitution.md#after-every-code-change) including formatting, Clippy with warnings denied, connected JetBrains inspections, Sonar Rust rules and affected tests where applicable. Report skipped checks. Agents must leave Git operations to the owner and list changed files.
