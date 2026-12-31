# Tasks: Show a Pending Sender's Number

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md),
[data-model.md](data-model.md), `contracts/` and [quickstart.md](quickstart.md).

Follow the [constitution](../../.specify/memory/constitution.md), including its code checks and owner-only
Git rule. All paths below are repository-relative. Keep temporary files inside this repo and clean up
only files created for these tasks. Write each behavior/refusal test first and observe
the expected failure before implementation. Do not mark planned or skipped checks as passed.

`[P]` marks independent work within a phase after its prerequisites. Each task must leave existing
behavior passing; extend constructor/fixture callers with any changed types in the same step.

## Phase 1: Setup

- [X] T001 Align TR-7 in `docs/requirements.md`, FR-014 in `specs/009-setup-trust/spec.md` and the pending contract in `specs/009-setup-trust/contracts/trust-commands.md` with the approved optional-number boundary; retain ACI-only authorization and the current pending bound.

## Phase 2: Foundational

- [X] T002 [P] Add failing certificate tests in `crates/signal/tests/envelope.rs` using the existing sealed-message-with-number simulator: present/absent/unsealed, forged/expired certificate, malformed and 15/16-digit values; assert no stranger-body decryption (FR-001, FR-002, FR-005).
- [X] T003 [P] Add privacy and privilege tests in `crates/daemon/tests/private_logs.rs` and `crates/daemon/tests/privileges.rs`. Check that numbers stay out of logs, errors, Debug, status, health and app events. Refuse non-root access (FR-002–FR-005).
- [X] T004 Add optional parsed PhoneNumber to FromDevice in `crates/signal/src/envelope.rs` only after successful certificate validation; retain redacted Debug and update the stale storage comment in `crates/core/src/phone_number.rs`. Check T002 and T003 before exposing any number.

## Phase 3: US1 - Recognize who is waiting (P1)

**Independent test**: Two unapproved senders produce distinguishable pending rows; inspect one ACI without trusting it or exposing text.

- [X] T005 [P] [US1] Add failing round-trip and lifecycle tests in `crates/store/tests/trust.rs` for old version-1 records, version-2 number replace/clear, malformed records, restart, shared 100/101-entry eviction and approval deletion (FR-004).
- [X] T006 [P] [US1] Add failing admin-output tests in `crates/cli/tests/trust_commands.rs` and contract-result tests in `crates/contract/tests/messages.rs` for nullable phone_number and the exact fallback; assert unchanged ACI/safety-number behavior (FR-001, FR-003).
- [X] T007 [P] [US1] Add failing end-to-end pending tests in `crates/daemon/tests/contact_trust.rs` for the last checked certificate, checks 60 and 61, clearing after the window, duplicate delivery, unavailable inspection and changed pending state during lookup. Keep `forgets_strangers_but_still_suspends_when_storage_is_full` passing unchanged (FR-001–FR-005).
- [X] T008 [US1] Extend PendingSender in `crates/core/src/pending.rs` and pending-only encoding/update in `crates/store/src/trust.rs`; accept version 1 as no number, write bounded version 2, and delete the number with the entry (T005).
- [X] T009 [US1] Pass FromDevice metadata through note_stranger in `crates/daemon/src/state/receiving.rs` to `note_pending` in `crates/store/src/trust.rs`. Change nothing else there: full storage, acknowledgement and the limit on stranger checks stay as they are (T007).
- [X] T010 [US1] Extend PendingEntry/PendingCheck in `crates/contract/src/trust.rs` and their construction in `crates/daemon/src/state/trust.rs` and `crates/daemon/src/trust_commands.rs`; obtain the latest number in the post-lookup recheck and keep Debug redacted (T006–T007).
- [X] T011 [US1] Render the optional number in list and inspection in `crates/cli/src/commands/pending.rs`; label the number as coming from the last checked message and use `number not shared or unavailable` for null and keep trust decisions unchanged (T006).

## Phase 4: Verification and documentation

- [X] T012 Update `docs/contacts.md`, `docs/architecture.md` and T01/T02/T10 in `docs/threat-model.md` with the metadata source, absent-number limit and identification-only boundary; link the feature contract.
- [ ] T013 Run targeted commands and the full offline gate in `specs/029-show-sender-number/quickstart.md`; record pass/fail/skips, old-record/upgrade compatibility and official-app number-sharing trials in `docs/validation.md`. Mark this spec implemented in `specs/README.md` and `spec.md`.

## Dependencies and Parallel Work

Run T002 and T003 in parallel before T004. Run T005–T007 in parallel before T008–T011.
032 changes the same pending record, so do not work on both at once.

The recommended feature order is **033 → 031 → 030 → 032 → 029**, matching the
[specification index](../README.md#from-first-use-feedback). Only 030 → 032 is a new hard
feature dependency. Keep shared source/contract edits sequential and preserve earlier feature changes.

## Notes from implementation

- T003: no new case in `privileges.rs` or `private_logs.rs`. Non-root peers are already refused before a request
  is read, and the log takes only fixed events. `Debug` and `status` have their own checks in
  `crates/contract/tests/messages.rs` and `crates/daemon/tests/contact_trust.rs`.
- T005, T007: approval and the 101st entry delete the whole record, number included, through the tests that
  already cover them.

**Not met on 2026-12-30** T013 has its automated checks. The official-app trials with number sharing on and off are not run.

## Requirement Coverage

| Requirement | Tasks |
| --- | --- |
| FR-001 | T002, T004, T006–T011 |
| FR-002 | T002–T003 |
| FR-003 | T003, T006, T010–T011 |
| FR-004 | T005, T007–T009 |
| FR-005 | T002–T003, T007 |

## Implementation Strategy

Finish setup and foundation, then implement and verify one story at a time. Use the targeted commands
in [quickstart.md](quickstart.md) for each affected slice; run the full offline gate after the feature
passes. Record actual results in `docs/validation.md`, including official-app evidence where required.
List changed files and leave branch/commit operations to the owner.
