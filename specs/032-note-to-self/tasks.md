# Tasks: Note to Self

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md),
[data-model.md](data-model.md), `contracts/` and [quickstart.md](quickstart.md).

Follow the [constitution](../../.specify/memory/constitution.md), including its code checks and owner-only
Git rule. All paths below are repository-relative. Keep temporary files inside this repo and clean up
only files created for these tasks. Write each behavior/refusal test first and observe
the expected failure before implementation. Do not mark planned or skipped checks as passed.

`[P]` marks independent work within a phase after its prerequisites. Each task must leave existing
behavior passing; extend constructor/fixture callers with any changed types in the same step.

## Phase 1: Setup

- [X] T001 Confirm 030's contract is implemented, then align the explicit self-chat exception in `docs/requirements.md`, `specs/009-setup-trust/contracts/trust-commands.md` and `specs/027-identify-pending-senders/spec.md`; keep ordinary contact identity verification and pre-approval no-body rules.

## Phase 2: Foundational

- [X] T002 Add failing transaction-aware pending tests in `crates/store/tests/trust.rs` and `crates/store/tests/forced_stops.rs` for own-sync pending metadata/session/remember commits, no retained body, shared 100/101-entry eviction and write failure without ack; preserve 029's optional number when installed.
- [X] T003 Expose the existing pending update through LinkChange in `crates/store/src/trust.rs`, reusing the ordinary Store helper and existing eviction/serialization; make T002 pass without nested transactions or a second pending store.

## Phase 3: US1 - Approve Note to Self (P1)

**Independent test**: An unapproved own note appears as the own account in pending; explicit current-link confirmation creates a labeled contact, without saving/replaying the earlier body or requesting a safety-number comparison.

- [X] T004 [P] [US1] Add failing self-versus-ordinary approval contract/CLI tests in `crates/contract/tests/messages.rs` and `crates/cli/tests/trust_commands.rs`; cover is_this_account, null safety_number for self only, own-account explanation and unchanged non-self comparison (FR-001–FR-003).
- [X] T005 [P] [US1] Add failing own-note pending/approval tests in `crates/daemon/tests/contact_trust.rs` for no body/replay, stale link/identity confirmation, unknown self number, rename/untrust, listing and relink. In `crates/daemon/tests/group_receiving.rs` and `crates/daemon/tests/group_sending.rs`, verify self removal and reapproval preserve group traffic, other queued own messages and device sync (FR-001–FR-003).
- [X] T006 [US1] Recognize authenticated own-sync destination==active ACI in `crates/daemon/src/state/receiving.rs`; until approved, drop the body without adding to the discard counts and save only pending metadata with protocol/dedup state in LinkChange (T005).
- [X] T007 [US1] Reuse ordinary contact approval/local own identity in `crates/daemon/src/state/trust.rs` and `crates/daemon/src/trust_commands.rs`; bind confirmation to the active link/identity and never infer self from a phone number or supplied flag. In `crates/store/src/trust.rs` and `crates/store/src/incoming.rs`, withdraw only the self chat and its work. Skip account revocation, session deletion, group pauses and sender-wide withdrawal (T005).
- [X] T008 [US1] Extend derived self indicators and nullable self safety-number results in `crates/contract/src/trust.rs`; render them in `crates/cli/src/commands/pending.rs`, `crates/cli/src/commands/trust.rs` and `crates/cli/src/commands/list.rs`; leave out 029's number line for the own account. Update constructors/fixtures and preserve 033 contact/group split (T004).

## Phase 4: US2 - Use your notes from apps and the terminal (P1)

**Independent test**: An approved assigned phone note reaches enabled online listeners once; a terminal/app reply appears once in the phone's Note to Self with normal send results and no incoming echo.

- [X] T009 [P] [US2] Add failing enabled/disabled-app, unassigned/no-listener, timer, duplicate/restart and relink tests in `crates/daemon/tests/delivery.rs` and `crates/daemon/tests/terminal_program.rs` for approved self notes (FR-004, FR-006).
- [X] T010 [P] [US2] Add failing primary self-send payload/device-exclusion and global 30/31-attempt tests with multipart notes, other chats and retries in `crates/daemon/tests/send_requests.rs`; assert one sent-sync payload, no duplicate secondary copy, bounded backoff and expiry for lookup failure or missing sessions and ordinary result IDs (FR-005, FR-006).
- [X] T011 [P] [US2] Add failing self-send crash/unknown/withdrawal tests in `crates/daemon/tests/sending_interruptions.rs`; refuse the first send after approval with timer_unknown, allow a new send after a fresh note shows the timer is off, refuse an active timer, and cover queue/disk failure, untrust and relink before dispatch, and both sides of every durable attempt/result commit (FR-005, FR-006).
- [X] T012 [US2] Complete approved self-note eligibility through 030's existing receive/replay paths in `crates/daemon/src/state/receiving.rs` and `crates/daemon/src/state/delivering.rs`; enforce the independent receive_own_messages setting with no new queue or rate records (T009).
- [X] T013 [US2] Specialize `crates/daemon/src/state/sending.rs::prepare_submission` to use existing `crates/signal/src/content.rs::sent_copy` and `crates/signal/src/sync.rs::copy_for_our_devices` as the primary self payload; preserve normal durable attempts, the shared OUT-7 limit and results and skip keep_copy after acceptance. In looked_up_ours, use the normal bounded retry path for temporary lookup failures or missing sessions on a self send (T010–T011).

## Phase 5: Verification and documentation

- [X] T014 Update `docs/contacts.md`, `docs/account.md`, `docs/terminal.md`, `docs/app-guide.md`, `docs/architecture.md` and T01/T02/T04/T07 in `docs/threat-model.md` with explicit approval, self labels, setting, the fresh note required after approval and the own-device trust boundary.
- [ ] T015 Run `specs/032-note-to-self/quickstart.md` and the full offline gate; record official phone/second-device two-way notes and restart/disabled-app trials in `docs/validation.md`; missing or duplicate official-phone notes block release. Mark this spec implemented in `specs/README.md` and `spec.md`.

## Dependencies and Parallel Work

Implemented 030 → setup → transaction foundation → US1 → US2 → verification. T004/T005 can be written in parallel after T003; T009–T011 can be written in parallel after US1. T012/T013 implement their respective input/output paths after their failing tests. Coordinate pending encoding with 029 and list output with 033; preserve earlier merged changes.

US1: T004 (contract/CLI) and T005 (daemon) can run together. US2: T009 (delivery/terminal), T010 (send requests) and T011 (interruptions) can run together. Do not parallelize edits to the same state files across features.

The recommended feature order is **033 → 031 → 030 → 032 → 029**, matching the
[specification index](../README.md#from-first-use-feedback). Only 030 → 032 is a new hard
feature dependency. Keep shared source/contract edits sequential and preserve earlier feature changes.

## Notes from implementation

- T002: the all-or-nothing commit is proved by the refused write in `crates/store/tests/trust.rs`. No case was
  added to `forced_stops.rs`, whose stops already cover this kind of change.
- T005: relink and a stale confirmation use the checks every approval has, and have no case of their own.
- T009: the terminal program shows own messages as `me` since 030, so `terminal_program.rs` has no new case.
- T012: 030's receive and delivery paths needed no change for an approved own chat.

**Not met on 2026-12-30** T015 has its automated checks. The official phone and second-device trials are not run.

## Requirement Coverage

| Requirement | Tasks |
| --- | --- |
| FR-001 | T004–T007 |
| FR-002 | T002–T003, T005–T006 |
| FR-003 | T004–T008 |
| FR-004 | T009, T012 |
| FR-005 | T010–T011, T013 |
| FR-006 | T009–T011, T013 |

## Implementation Strategy

US1 covers approval. US2 brings notes to apps and their replies to the phone.

Finish setup and foundation, then implement and verify one story at a time. Use the targeted commands
in [quickstart.md](quickstart.md) for each affected slice; run the full offline gate after the feature
passes. Record actual results in `docs/validation.md`, including official-app evidence where required.
List changed files and leave branch/commit operations to the owner.
