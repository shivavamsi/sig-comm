# Feature Specification: Message Delivery to Apps

**Feature Branch**: `feature/015-deliver-to-apps` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Deliver incoming messages to all authorized online listeners. Retain only
events accepted for those listeners. Discard and count a message if nobody listens.

**Scope check**: Part 15 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [011-receive-direct-messages](../011-receive-direct-messages/spec.md),
[014-connect-local-apps](../014-connect-local-apps/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Resume interrupted deliveries (Priority: P1)

An app reconnects and receives its outstanding events before new messages.

**Why this priority**: Apps restart and must not lose work.

**Independent Test**: Disconnect before acknowledgement, send another text, then reconnect.

**Acceptance Scenarios**:

1. **Given** events saved before a disconnection, **When** it reconnects, **Then** they arrive in saved
   order for each chat, followed by `replay_end` and then new messages
2. **Given** no waiting messages, **When** an app connects, **Then** `replay_end` is still sent once
3. **Given** an app connected for one chat, **When** it reconnects, **Then** other chats' events stay
   waiting

---

### User Story 2 - Take responsibility once (Priority: P1)

An app acknowledges an event and it never returns within the tested window.

**Why this priority**: Clear responsibility prevents both loss and repeated actions.

**Independent Test**: Lose the acknowledgement before and after it is saved.

**Acceptance Scenarios**:

1. **Given** an event without an acknowledgement, **When** the app reconnects, **Then** it arrives again
   with the same ID
2. **Given** an acknowledged event, **When** the app repeats the acknowledgement, **Then** it is accepted
   harmlessly
3. **Given** an event owned by another app, **When** an app acknowledges it, **Then** it is refused
4. **Given** Terminal and an agent share Sam and Alex, **When** both contacts write, **Then**
   each app receives both texts. Acknowledging Sam in Terminal leaves the agent’s event waiting
5. **Given** the agent is offline when Sam writes, **when** it reconnects, **then** it gets
   no event for that message. An online Terminal listening for Sam receives its own event
6. **Given** no active listener for Sam, **when** Sam writes, **then** one `no_listener`
   discard is recorded and no text is queued, even if Sam has only one assigned app

---

### User Story 3 - Recognize old messages (Priority: P2)

An app can see that a message was delayed and decide whether to act on it.

**Why this priority**: Old instructions can be dangerous.

**Independent Test**: Deliver messages with ages around five minutes and with unreliable times.

**Acceptance Scenarios**:

1. **Given** a message older than five minutes or with a missing, future or unreliable time, **When** it is
   delivered, **Then** it is marked `delayed`
2. **Given** a replayed message, **When** it is delivered, **Then** its original times are unchanged and
   `delayed` is evaluated again

### Edge Cases

- The contact loses trust while a message is waiting.
- The app disconnects halfway through a replay.
- New messages arrive during a replay.
- 500 messages are waiting.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Up to 500 incoming events MUST be kept across all apps, within the disk budget.
- **FR-002**: Waiting messages and send results MUST be replayed on connection, in saved order for each
  chat.
- **FR-003**: `replay_end` MUST be sent exactly once after events that were waiting at introduction, and
  before new ones.
- **FR-004**: A connection limited to one chat MUST receive only that chat's events and leave others
  waiting.
- **FR-005**: That connection MUST end if the chat's assignment changes.
- **FR-006**: Recheck authorization before every delivery. For message text, require current trust
  and assignment. For a content-free result, require the original app under FR-011.
- **FR-007**: Save an independent event for every online listener selected under IN-5
  before acknowledging Signal. Commit all events for one message together or none. Keep each
  event until its app acknowledges it or it is explicitly retired.
- **FR-008**: Acknowledgements MUST be saved, repeatable and limited to the app's own events.
- **FR-009**: Delete text after the final event is acknowledged or retired.
- **FR-010**: Recompute `delayed` for every message delivery under IN-2. With reliable times,
  either age over five minutes triggers the flag. If neither exceeds five minutes, leave it clear.
- **FR-011**: Send results MUST stay with the original app even when the chat is no longer assigned.
- **FR-012**: Removing an app MUST require an explicit decision to discard its waiting events.
- **FR-013**: App documentation MUST require apps to recognize repeated event IDs before acting and to treat
  `delayed` as insufficient proof of freshness.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: IN-2, IPC-5
- **Trust boundaries**: An app may read and acknowledge only events assigned to it. Sender times are
  untrusted.
- **Denied cases**: Never deliver text from a revoked chat. Refuse acknowledgements outside the app or
  the selected chat, even when the same app owns both chats.
- **Limits**: 500 waiting events in total. When full, new messages stay unconfirmed with Signal and
  accepted ones are never dropped.
- **Failure and restart**: Unacknowledged events are replayed after a crash. A lost acknowledgement can
  cause one event to repeat with the same ID.
- **Data handling**: Text is stored until acknowledged or retired. Acknowledged events leave only limited,
  content-free records.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 forced disconnections, no unacknowledged event is lost.
- **SC-002**: No acknowledged event returns within the tested window.
- **SC-003**: 100% of messages around the five-minute limit are marked correctly.

## Assumptions

- Apps are responsible for deciding what a message may do (CONFIRMED, section 1).
- Send results are delivered by the same mechanism once 016 creates them for apps.
