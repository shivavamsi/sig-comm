# Tasks: Keep Terminal Chat Readable

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md),
[contract](contracts/terminal-chat.md) and [quickstart.md](quickstart.md).

Follow the [constitution](../../.specify/memory/constitution.md). Write each test first and see it fail for the
expected reason. Add no library and read no single keys. `[P]` marks tasks that can run in parallel.

## Phase 1: Foundation

- [X] T001 Turn on the `term` feature of the existing `nix` for tests only, in `crates/platform/Cargo.toml` and `crates/daemon/Cargo.toml`. Run `scripts/tests/workspace-test.sh`. The daemon tests use the system's `script` for a terminal, so only `platform` needed the feature.
- [X] T002 Add failing tests in new `crates/platform/tests/terminal.rs`: in a test terminal, an unfinished line comes back at the next key and is read whole after Enter, with accents, with emoji and with nothing typed. Without a terminal, the request fails without harm. Run the redisplay tests only on macOS (FR-001, FR-002, FR-007).
- [X] T003 Add the request in new `crates/platform/src/terminal.rs`, using the time limit in `crates/platform/src/command.rs` (T002).

## Phase 2: US1 - Type while messages arrive (P1)

**Independent test**: Half a line survives a message, comes back at the next key and is sent whole.

- [X] T004 [US1] Add failing tests in `crates/daemon/tests/terminal_program.rs` with a test terminal: one message and several messages during typing, nothing typed, Ctrl-C with a half-typed line, and piped input or output. Check that the terminal's settings are the same before, during and after `chat` (FR-001, FR-002, FR-005, FR-006).
- [X] T005 [US1] Add failing tests in `crates/cli/tests/messaging_commands.rs`: the row is cleared before the text, the request follows the flush, a failed request changes nothing, and a failed write or flush prevents the acknowledgement (FR-001, FR-007).
- [X] T006 [US1] Wrap the output in `crates/cli/src/commands/chat.rs` when `crates/cli/src/lib.rs` finds two terminals. Leave the line reader and `crates/cli/src/messaging_session.rs` unchanged (T004, T005).

## Phase 3: US2 - Read your own lines like the others (P2)

**Independent test**: An accepted line shows the chat, time and `me`, then its send ID. A refused line shows its reason.

- [X] T007 [US2] Add failing tests in `crates/cli/tests/messaging_commands.rs` for accepted and refused lines, with control characters escaped. Piped output gets the same lines without cursor controls (FR-003, FR-004, FR-006).
- [X] T008 [US2] Show accepted lines in `crates/cli/src/commands/chat.rs`, sharing the format in `crates/cli/src/display.rs` (T007).

## Phase 4: Verification and documentation

- [X] T009 Update `docs/terminal.md` with `me`, the line coming back at the next key, Ctrl-R, and that `chat` gets text only after Enter. Update T17 in `docs/threat-model.md`.
- [ ] T010 Run [quickstart.md](quickstart.md). Record the results in `docs/validation.md`, with real terminal trials apart from simulated ones. Mark this spec implemented in `specs/README.md` and `spec.md`.

## Order

T001 to T006 in order, then US2, then verification. The feature order is in the
[specification index](../README.md#from-first-use-feedback).

**Not met on 2026-12-30** T010 has its automated checks. The trials in real terminal apps are not run.

## Requirement Coverage

| Requirement | Tasks |
| --- | --- |
| FR-001 | T002 to T006 |
| FR-002 | T002, T004, T006 |
| FR-003 | T007, T008 |
| FR-004 | T007, T008 |
| FR-005 | T004, T006 |
| FR-006 | T004, T006, T007 |
| FR-007 | T002, T003, T005, T009 |
