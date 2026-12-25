# Feature Specification: Terminal Messaging

**Feature Branch**: `feature/020-terminal-messaging` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let the operator read and send Signal messages from the terminal without installing another app.

**Scope check**: Part 20 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [017-format-messages](../017-format-messages/spec.md),
[019-report-health](../019-report-health/spec.md). Completes M2 by exercising trust, delivery, sending and
health together.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Chat from the terminal (Priority: P1)

The operator opens one conversation, sees waiting and new messages and types replies.

**Why this priority**: It makes sig-comm useful by itself.

**Independent Test**: Hold a two-way conversation with a trusted contact without another app.

**Acceptance Scenarios**:

1. **Given** a trusted chat assigned to the terminal, **When** the operator runs `chat`, **Then** waiting
   and new events appear and each nonempty line is sent
2. **Given** an open chat, **When** the operator enters `/quit`, ends the input or interrupts, **Then** the
   command ends and previously queued events for other chats stay waiting
3. **Given** a received text `/quit`, **When** it arrives, **Then** it is only displayed

---

### User Story 2 - Read messages without losing any (Priority: P1)

The operator checks the inbox or listens, and a message counts as read only after it was shown.

**Why this priority**: An interrupted screen must not lose messages.

**Independent Test**: Interrupt output while messages are being printed.

**Acceptance Scenarios**:

1. **Given** waiting events, **When** the operator runs `inbox`, **Then** they are printed once and the
   command ends
2. **Given** events flushed and acknowledged successfully, **When** the operator runs `inbox` again,
   **Then** they are not repeated
3. **Given** output that fails, **When** an event is being printed, **Then** it stays waiting
4. **Given** no pending events, **When** `inbox` reaches `replay_end`, **Then** it exits successfully
5. **Given** an active `listen`, **When** another messaging command starts, **Then** it fails without
   displacing the listener, which continues to display live messages and results

---

### User Story 3 - Send one message (Priority: P2)

The operator or a script sends one text and sees that it was queued.

**Why this priority**: Useful for quick notifications.

**Independent Test**: Send text given directly and through standard input.

**Acceptance Scenarios**:

1. **Given** a trusted chat assigned to the terminal, **When** the operator runs `send`, **Then** `queued`
   and the send ID are printed and waiting events remain untouched

### Edge Cases

- Another messaging command is already running.
- A message contains characters that control the terminal.
- The chat is assigned to another app that is offline.
- Standard input is empty or too large.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `send`, `inbox`, `listen` and `chat` MUST behave as defined in the baseline command table.
- **FR-002**: The terminal MUST run under the account set for it, which may be the person's own login, and
  use the same connection, trust checks and limits as every app.
- **FR-003**: It MUST NOT need administrator rights, direct storage access or a background process.
- **FR-004**: The administrator MUST assign chats to it explicitly. It receives new texts only while
  connected for their chat, independently of other configured listeners (IN-5).
- **FR-005**: `queued` MUST be clearly different from acceptance by Signal.
- **FR-006**: Results MUST show the send ID with `sent`, `failed` or `unknown`, the reason and any partial
  completion. Identify results by send ID alone, without guessing a chat alias.
- **FR-007**: An `unknown` send MUST NOT be repeated automatically. After a lost IPC reply, retry only
  with the original scope and client ID. If the scope changed, stop and report that the outcome is unknown.
- **FR-008**: Incoming messages MUST show the chat, sender, time and any delay warning.
- **FR-009**: An event MUST be acknowledged only after it was written and flushed successfully.
- **FR-010**: Terminal control characters MUST be made harmless. Received text MUST NOT be run or treated as
  a command.
- **FR-011**: The terminal MUST NOT keep a transcript.
- **FR-012**: Refused commands, output errors and a busy connection MUST end with a failure exit status.
- **FR-013**: Documentation MUST explain running under the assigned account, shell history, terminal
  scrollback and possible replays.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: CLI-1, CLI-2, CLI-3, CLI-4
- **Trust boundaries**: The terminal is an app like any other. Received text and names are untrusted.
- **Denied cases**: Chats of other apps, unassigned chats and a second simultaneous messaging command are
  refused.
- **Limits**: One messaging command at a time, with the same text and queue limits as every app.
- **Failure and restart**: Events not shown remain waiting. A failed acknowledgement can cause a message to
  be shown again.
- **Data handling**: Nothing is stored by the terminal. Shell history and scrollback are outside its
  control.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An operator completes a two-way conversation without another app in under five minutes after
  setup.
- **SC-002**: In 1,000 interruptions during output, no message is lost.
- **SC-003**: No prepared control sequence changes the terminal's state.
- **SC-004**: Terminal reads only its own events. When Terminal and another app share a chat,
  both receive each new message and neither consumes the other’s copy.

## Assumptions

- One operator uses the terminal account at a time (CONFIRMED, CLI-4).
