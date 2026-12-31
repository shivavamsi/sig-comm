# Tasks: Show Messages You Send From Other Devices

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md),
[data-model.md](data-model.md), `contracts/` and [quickstart.md](quickstart.md).

Follow the [constitution](../../.specify/memory/constitution.md), including its code checks and owner-only
Git rule. All paths below are repository-relative. Keep temporary files inside this repo and clean up
only files created for these tasks. Write each behavior/refusal test first and observe
the expected failure before implementation. Do not mark planned or skipped checks as passed.

`[P]` marks independent work within a phase after its prerequisites. Each task must leave existing
behavior passing; extend constructor/fixture callers with any changed types in the same step.

## Phase 1: Setup

- [X] T001 Check that IN-1, IN-4, IN-5 and IN-6 in `docs/requirements.md` still match this spec (updated 2026-12-30). Align `specs/011-receive-direct-messages/spec.md`, the settings contract in `specs/006-setup-privileges/contracts/settings-file.md` and the message contract in `specs/013-define-message-contract/contracts/app-protocol.md` with the approved own-message and per-app rules; keep self approval reserved for 032.

## Phase 2: Foundational

- [X] T002 [P] Add failing content/origin tests in `crates/signal/tests/content.rs` and `crates/signal/tests/envelope.rs` for own direct/group syncs, bad destinations, inconsistent nested timestamps, recipient updates, unsupported/disappearing content, own DataMessage (FR-002–FR-004).
- [X] T003 [P] Add failing per-app parsing/default/type tests in `crates/core/tests/settings.rs` and settings reload tests in `crates/daemon/tests/admin_control.rs`; cover omitted/true/false, independently disabled terminal, invalid complete reload and unchanged scope/assignments (FR-008).
- [X] T004 Extend the sent-copy reader in `crates/signal/src/content.rs` and content meaning in `crates/core/src/admission.rs` with ordinary nested text/discard/timer meaning plus destination/original-time metadata; suppress own ordinary-data and recipient-update events without a ledger (T002).
- [X] T005 Add receive_own_messages default true to declared/checked apps in `crates/core/src/settings.rs` and strict TOML parsing in `crates/daemon/src/settings_file.rs`; preserve existing app binding/scope and make T003 pass.

## Phase 3: US1 - See both sides in the terminal (P1)

**Independent test**: An approved assigned direct chat and group show phone-authored own text as me; unapproved, suspended or disappearing traffic creates no terminal event.

- [X] T006 [P] [US1] Add failing destination/withdrawal/restart tests in `crates/store/tests/incoming.rs` and `crates/store/tests/delivery.rs`; retain old record bytes/reads and prove own-direct text is not treated as group traffic (FR-003, FR-004).
- [X] T007 [P] [US1] Add failing direct/group intake, rate, no-listener and commit-failure tests in `crates/daemon/tests/delivery.rs` and `crates/daemon/tests/group_receiving.rs`; include current-device echoes, target suspension, unsaved denial on intake/replay and an unapproved chat, which must add nothing to the discard counts (FR-001, FR-003, FR-004, FR-007).
- [X] T008 [P] [US1] Add failing is_own message fixture tests in `crates/contract/tests/app_protocol.rs` and own-author display tests in `crates/cli/tests/messaging_commands.rs`; assert destination chat, actual sender, null sender_alias and protocol version 1 (FR-002).
- [X] T009 [P] [US1] Add failing tests in `crates/daemon/tests/app_connections.rs` for two apps and terminal, disabled-only listeners, queued copies, failed reload and re-enabling. Pause before and during a socket write. Check cancellation, reconnect and rapid disable/re-enable (FR-001, FR-008).
- [X] T010 [P] [US1] Add failing tests in `crates/daemon/tests/receiving_forced_stops.rs` for crashes before and after own-event and retirement commits, full disk and queue pressure, duplicate delivery, revocation and relink. Verify no replay after verification (FR-003, FR-004, FR-008).
- [X] T011 [P] [US1] Add privacy regressions in `crates/daemon/tests/private_logs.rs` for own text, account IDs and chat names in logs, errors and Debug. Check the refusal paths before enabling delivery (FR-004).
- [X] T012 [US1] In `crates/daemon/src/state/receiving.rs`, compare authenticated source device with the active link, suppress daemon echoes, check destination approval and group membership, bypass only own sender rates and select enabled online recipients. Keep self destinations closed until 032 (T007, T009–T011).
- [X] T013 [US1] Fix target-aware replay, suspension and unsaved-denial checks in `crates/daemon/src/state/delivering.rs`; fix withdraw/withdraw_untrusted in `crates/store/src/incoming.rs` to use actual direct target/group records; preserve event/index encoding and rename misleading group-only terms (T006–T007, T010).
- [X] T014 [US1] Add always-present is_own in `crates/contract/src/notification.rs` and `crates/contract/examples/valid/`, update every MessageNotice constructor/fixture, and render own authors as me in `crates/cli/src/display.rs` without changing hello version (T008).
- [X] T015 [US1] Apply the flag in `crates/daemon/src/state.rs` and `crates/daemon/src/state/apps.rs` on startup and reload. Retire only disabled copies with counts in `crates/store/src/incoming.rs`. Recheck at selection in `crates/daemon/src/state/delivering.rs` and stop stale writes in `crates/daemon/src/app_connection.rs` before reporting success. Preserve other work and scopes (T009–T011).

## Phase 4: US2 - Apps see your messages (P2)

**Independent test**: Two enabled online apps receive separate own-event IDs; one disabled app receives none while ordinary messages and send results still reach it.

- [X] T016 [P] [US2] In `crates/cli/tests/agent_example.rs`, verify that the manual agent prints and acknowledges both authors’ messages and sends no automatic replies (FR-005).
- [X] T017 [P] [US2] Validate distinct IDs and independent acknowledgements with both apps enabled in `crates/daemon/tests/delivery.rs`. Disable one app and confirm only the other receives the next own message. Test ordinary messages and results for both (FR-001, FR-008).
- [X] T018 [US2] Update `docs/app-guide.md`, `docs/app-protocol.md`, `docs/terminal.md` and `README.md` with is_own JSON, per-app TOML, no-history behavior and the automatic-reply hazard. Say in the terminal guide that replies sent by other apps are not shown. Show how a replying app can skip replies to own events while still acknowledging them (FR-006, FR-008).

## Phase 5: Verification and documentation

- [X] T019 Update `docs/architecture.md` and T02/T04/T07/T10/T12 in `docs/threat-model.md` with destination authorization, device echo suppression and per-app withdrawal. Link the tests from T007, T009–T011.
- [ ] T020 Run `specs/030-show-own-messages/quickstart.md`, the full offline gate and existing latency/idle tests; record budgets and separate official phone/second-linked-device direct/group/echo trials in `docs/validation.md`. Mark this spec implemented in `specs/README.md` and `spec.md`.

## Dependencies and Parallel Work

T002 and T003 can run together. Complete T004 and T005 before the independent US1 tests T006–T011.
Run T012–T015 in order. After US1, T016 and T017 can run together. Complete 030 before 032.

The recommended feature order is **033 → 031 → 030 → 032 → 029**, matching the
[specification index](../README.md#from-first-use-feedback). Only 030 → 032 is a new hard
feature dependency. Keep shared source/contract edits sequential and preserve earlier feature changes.

## Notes from implementation

- T004: echoes are dropped before decryption (in T012's file). The daemon cannot open a message from its
  own device, so dropping it later would have counted it as unreadable.
- T006: the store tests are all in `crates/store/tests/incoming.rs`. Delivery and quoting of own events
  need no store change.
- T011: no log event was added, and the log accepts fixed event codes only, so the regression is on `Debug`
  output in `crates/signal/tests/content.rs`.

**Not met on 2026-12-30** T020 has its automated checks and the idle figures. The send latency trial missed its budget in Low Power
Mode on battery, and the official-app trials are not run.

## Requirement Coverage

| Requirement | Tasks |
| --- | --- |
| FR-001 | T007, T009, T012, T017 |
| FR-002 | T008, T014 |
| FR-003 | T007, T010, T012 |
| FR-004 | T002, T006–T007, T010–T013 |
| FR-005 | T016 |
| FR-006 | T018 |
| FR-007 | T007, T012 |
| FR-008 | T003, T005, T009–T010, T012, T015, T017–T018 |

## Implementation Strategy

US1 brings your texts to the terminal, with the setting for each app. US2 covers several apps, the example app and the app guide.

Finish setup and foundation, then implement and verify one story at a time. Use the targeted commands
in [quickstart.md](quickstart.md) for each affected slice; run the full offline gate after the feature
passes. Record actual results in `docs/validation.md`, including official-app evidence where required.
List changed files and leave branch/commit operations to the owner.
