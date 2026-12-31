# Tasks: Clearer Status, Lists and Account Advice

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md),
[data-model.md](data-model.md), `contracts/` and [quickstart.md](quickstart.md).

Follow the [constitution](../../.specify/memory/constitution.md), including its code checks and owner-only
Git rule. All paths below are repository-relative. Keep temporary files inside this repo and clean up
only files created for these tasks. Write each behavior/refusal test first and observe
the expected failure before implementation. Do not mark planned or skipped checks as passed.

`[P]` marks independent work within a phase after its prerequisites. Each task must leave existing
behavior passing; extend constructor/fixture callers with any changed types in the same step.

## Phase 1: Setup

- [X] T001 Check that `docs/requirements.md`, FR-010 in `specs/009-setup-trust/spec.md` and FR-014 in `specs/024-approve-groups/spec.md` still match this spec (updated 2026-12-30). Align `specs/009-setup-trust/contracts/trust-commands.md`, `specs/024-approve-groups/contracts/group-commands.md` and `specs/019-report-health/contracts/status-format.md` with the two public commands and the internal snapshot reuse in `specs/033-clarify-status-and-lists/contracts/operator-commands.md`.

## Phase 2: Foundational

- [X] T002 Add failing help/parse tests in `crates/cli/tests/commands.rs` for list-contacts and list-groups and unknown list; add or reuse combined snapshot fixtures in `crates/cli/tests/support/admin.rs` with contacts, groups and suspended group-only members before changing dispatch.

## Phase 3: US1 - List contacts and groups separately (P1)

**Independent test**: Each new command shows only its intended entries and all repair hints; empty views and group-only suspensions remain informative, and old list fails.

- [X] T003 [P] [US1] Add failing contact-only/empty/suspended-contact output tests in `crates/cli/tests/trust_commands.rs`, including full IDs and escaped aliases (FR-001, FR-002).
- [X] T004 [P] [US1] Add failing group/empty/paused/left/group-only-suspension output tests in `crates/cli/tests/group_commands.rs`, including verify-by-ACI and no lost hints (FR-001, FR-002).
- [X] T005 [P] [US1] Extend `crates/daemon/tests/admin_control.rs` and `crates/daemon/tests/privileges.rs` to prove the reused snapshot stays root-only, offline and upgrade-held readable with no new authorization path or message text (FR-001, FR-002). No new test was needed: `hears_only_root_about_trust` in `contact_trust.rs` and `refuses_every_change` in `held_start.rs` already cover it.
- [X] T006 [US1] Replace AdminCommand::List with ListContacts/ListGroups and dispatch in `crates/cli/src/lib.rs`; split renderers in `crates/cli/src/commands/list.rs` while reusing Request::List/ContactList, retaining every ID/hint and no public alias (T002–T004).
- [X] T007 [US1] Update both repair hints in `crates/daemon/src/trust_commands.rs` to the contract's wording, and every use of `sig-comm list` and `` `list` `` in `README.md`, `docs/contacts.md`, `docs/groups.md`, `docs/terminal.md`, `docs/app-guide.md` and `docs/validation.md`; preserve historical records and unrelated internal list names (FR-001).

## Phase 4: US2 - Understand status and the 30-day advice (P2)

**Independent test**: Status labels past restarts as such. The account guide gives both rules as Signal does.

- [X] T008 [P] [US2] Update the expected restart label in `crates/cli/tests/commands.rs` and observe the failure before T010. Keep the numeric field and rolling window checks in `crates/daemon/tests/status_format.rs` (FR-003).
- [X] T009 [P] [US2] Verify `docs/account.md` claims against the Signal page linked in `specs/033-clarify-status-and-lists/research.md`; record the checked date and use Signal's own wording for the 30-day and 45-day rules before changing advice (FR-004).
- [X] T010 [US2] Change only the displayed restart label in `crates/cli/src/commands/status.rs` to Restarts in the last 24 hours, retaining restarts_in_last_day and existing counters (T008).
- [X] T011 [US2] Update `docs/account.md` and any current account-setup wording in `README.md` with both verified rules and the link; do not promise sig-comm keeps the primary account active (T009).

## Phase 5: Verification and documentation

- [X] T012 Run the classified stale-command/wording scan in `specs/033-clarify-status-and-lists/quickstart.md`; correct remaining supported usage/contract examples and record any intentionally historical matches in `docs/validation.md`.
- [ ] T013 Run the quickstart targeted checks and full offline gate from `scripts/check.sh`; record pass/fail/skips in `docs/validation.md` and confirm no persistent-data, wire-format or privilege change. Mark this spec implemented in `specs/README.md` and `spec.md`.

## Dependencies and Parallel Work

Setup → foundation → US1 → US2 → verification. T003–T005 may run in parallel after T002; finish their failures before T006. T008/T009 may run together after US1. No new control request or database prerequisite is needed. Start here in the feedback-feature index order, before overlapping CLI changes in 031/030/032.

US1: T003 (contacts), T004 (groups) and T005 (daemon boundary) are parallel test-writing opportunities. US2: T008 (status test) and T009 (source/document check) edit separate files.

The recommended feature order is **033 → 031 → 030 → 032 → 029**, matching the
[specification index](../README.md#from-first-use-feedback-drafts). Only 030 → 032 is a new hard
feature dependency. Keep shared source/contract edits sequential and preserve earlier feature changes.

## Requirement Coverage

| Requirement | Tasks |
| --- | --- |
| FR-001 | T001–T007, T012 |
| FR-002 | T003–T006 |
| FR-003 | T008, T010 |
| FR-004 | T009, T011 |

## Implementation Strategy

US1 can ship alone. US2 changes only wording.

Finish setup and foundation, then implement and verify one story at a time. Use the targeted commands
in [quickstart.md](quickstart.md) for each affected slice; run the full offline gate after the feature
passes. Record actual results in `docs/validation.md`, including official-app evidence where required.
List changed files and leave branch/commit operations to the owner.
