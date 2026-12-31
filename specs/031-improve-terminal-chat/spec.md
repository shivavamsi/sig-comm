# Feature Specification: Keep the Terminal Chat Readable

**Feature Branch**: `feature/031-improve-terminal-chat` (created by the project owner)

**Created**: 2026-12-30

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: "If I receive a message while I'm midway through typing, whatever is typed so far disappears from the
screen, but is sent." and "It would be nice to see the name and timestamp of the sender as well."

**Scope check**: One spec: both change the `chat` screen. Depends on
[020-terminal-messaging](../020-terminal-messaging/spec.md). `send`, `inbox`, `listen` and the example app do not
change.

## Clarifications

### Session 2026-12-30

- Q: May `chat` read each key to redraw the unfinished line? → A: No. It is a privacy concern. `chat` gets text
  only when you press Enter, as today.
- Q: How does the unfinished line come back? → A: macOS holds it and shows it again when asked. It comes back at
  your next key, not at the moment the message arrives.

## User Scenarios & Testing

### User Story 1 - Type while messages arrive (Priority: P1)

The operator is halfway through a line when a message arrives. The next key brings the whole line back.

**Why this priority**: The operator cannot check what they are about to send.

**Independent Test**: In a test terminal, type half a line, deliver a message, type one more character and read the
screen.

**Acceptance Scenarios**:

1. **Given** a partly typed line, **When** a message arrives, **Then** the message starts on a clean row
2. **Given** that message, **When** the operator presses the next key, **Then** the whole typed line is shown below
   it, and can be edited as before
3. **Given** that line, **When** the operator presses Enter, **Then** all of it is sent, including what was typed
   before the message

### User Story 2 - Read your own lines like the others (Priority: P2)

An accepted line is shown with the chat, the time and the sender, like a received one:

```text
[alex] 2027-01-01 10:00:00 alex: are you there?
yes
[alex] 2027-01-01 10:00:20 me: yes
queued s-91c3
```

The line as you typed it stays above. `chat` cannot remove it safely, because a message may have arrived in between.

**Why this priority**: The screen shows who wrote what, and when.

**Independent Test**: Send a line and compare it with a received one.

**Acceptance Scenarios**:

1. **Given** an open chat, **When** a line is accepted, **Then** it is shown with the chat, time and `me`, followed by
   its send ID and later its result
2. **Given** a refused line, **When** the refusal is shown, **Then** it gives the reason, and no line with `me`
   appears

### Edge Cases

- Several messages arrive before the next key: the line comes back once, below the last one.
- The unfinished line covers several rows: earlier rows may stay on the screen above the message. The next key shows
  the whole line again.
- Nothing is typed when a message arrives: nothing extra is shown.
- macOS cannot show the line again: `chat` goes on, and the line is still sent in full. Ctrl-R shows it.
- Several lines are pasted at once: each is sent, as today.
- Ctrl-C with a partly typed line: nothing is sent, as today.
- Input or output is not a terminal: plain lines, as in a script.

## Requirements

### Functional Requirements

- **FR-001**: In `chat`, a message or result that arrives MUST start on a clean row. An unfinished line MUST be shown
  again in full no later than the next key.
- **FR-002**: Enter MUST send the whole line, including what was typed before a message arrived.
- **FR-003**: Each accepted line MUST be shown in the form of a received line, with `me` as the sender and the time it
  was accepted.
- **FR-004**: Send results MUST still show the send ID with its state (020 FR-006).
- **FR-005**: `chat` MUST NOT read, store or log single keys or an unfinished line. It MUST get text only after Enter.
  Line editing, echo and Ctrl-C MUST stay with the system.
- **FR-006**: When input or output is not a terminal, `chat` MUST print no cursor control characters and MUST NOT ask
  the system to show anything again.
- **FR-007**: If the system cannot show the line again, `chat` MUST go on without an error. The terminal guide MUST
  say that Ctrl-R shows the line.

### Security and Failure Behavior

- **Requirements covered**: CLI-2, CLI-3, CLI-4
- **Trust boundaries**: Received text is untrusted. It MUST NOT move the cursor, change the typed line or look like
  something the operator typed (020 FR-010).
- **Denied cases**: Unchanged.
- **Limits**: Unchanged.
- **Failure and restart**: Unchanged. A typed line that was never sent is lost on exit.
- **Data handling**: `chat` never receives an unfinished line. No transcript or input history is written to disk
  (020 FR-011).
- **Tests**: Automated tests with a test terminal for each scenario and edge case.

## Success Criteria

### Measurable Outcomes

- **SC-001**: In every test, the whole typed line is on the screen after the next key and is sent complete.
- **SC-002**: Every accepted or received text on the screen names its sender and time.
- **SC-003**: No test finds typed text in `chat` before Enter.

## Assumptions

- macOS only. On Linux the line may not come back by itself, which has not been tested. `chat` otherwise works there as
  today.
- No library is added to the shipped programs. The project owner asked for this on 2026-12-30.
