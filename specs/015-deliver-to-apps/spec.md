# Feature Specification: Message Delivery to Apps

**Feature Branch**: `feature/015-deliver-to-apps` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Deliver saved messages to the right app, keep them while the app is away and replay them until it
takes responsibility.

**Scope check**: Part 15 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [011-receive-direct-messages](../011-receive-direct-messages/spec.md),
[014-connect-local-apps](../014-connect-local-apps/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Receive messages after being away (Priority: P1)

An app reconnects and receives everything it missed, in order, before new messages.

**Why this priority**: Apps restart and must not lose work.

**Independent Test**: Queue messages while an app is stopped, then connect it.

**Acceptance Scenarios**:

1. **Given** messages saved while an app was away, **When** it reconnects, **Then** they arrive in saved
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

- **FR-001**: Up to 500 incoming messages MUST be kept across all apps, within the disk budget.
- **FR-002**: Waiting messages and send results MUST be replayed on connection, in saved order for each
  chat.
- **FR-003**: `replay_end` MUST be sent exactly once after events that were waiting at introduction, and
  before new ones.
- **FR-004**: A connection limited to one chat MUST receive only that chat's events and leave others
  waiting.
- **FR-005**: That connection MUST end if the chat's assignment changes.
- **FR-006**: Recheck authorization before every delivery. For message text, require current trust
  and assignment. For a content-free result, require the original app under FR-011.
- **FR-007**: Events MUST be kept until acknowledged by their app or explicitly retired.
- **FR-008**: Acknowledgements MUST be saved, repeatable and limited to the app's own events.
- **FR-009**: Acknowledged content MUST be deleted.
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
- **Limits**: 500 waiting messages in total. When full, new messages stay unconfirmed with Signal and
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
