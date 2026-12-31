# Feature Specification: Receive Direct Messages

**Created**: 2026-12-21

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: Save trusted text before acknowledging Signal and suppress duplicate events within the
tested window. App delivery may repeat until acknowledgement under 015.

**Scope check**: Part 11 of 25 in the [specification index](../README.md). Milestone: M1 Direct messages.
Depends on: [009-setup-trust](../009-setup-trust/spec.md),
[010-maintain-sessions](../010-maintain-sessions/spec.md).

## User Scenarios & Testing

### User Story 1 - Receive a trusted message (Priority: P1)

A trusted contact sends a text and it is saved for its app, even if the daemon stops at the worst moment.

**Why this priority**: A lost message is the worst failure of a relay.

**Independent Test**: Stop the daemon before and after saving and confirming, then compare the results.

**Acceptance Scenarios**:

1. **Given** a text from a trusted contact, **When** it arrives, **Then** it is saved before it is confirmed
   to Signal
2. **Given** a daemon killed after saving but before confirming, **When** Signal delivers the message again,
   **Then** no second event is created
3. **Given** storage that fails, **When** a message arrives, **Then** it is not confirmed to Signal

---

### User Story 2 - Limit floods (Priority: P1)

One sender cannot overwhelm the operator or the computer.

**Why this priority**: Even a trusted account can be compromised.

**Independent Test**: Send messages at and just above each limit.

**Acceptance Scenarios**:

1. **Given** 20 messages from one sender within 60 seconds, **When** a 21st arrives, **Then** the first 20
   are accepted and the 21st is discarded and counted without a reply
2. **Given** a text of 65,536 bytes and another of 65,537 bytes, **When** they arrive, **Then** the first is
   accepted and the second is discarded and counted

---

### User Story 3 - Ignore everything else (Priority: P2)

Only plain, standalone texts create events.

**Why this priority**: Unexpected content must not reach apps in a misleading form.

**Independent Test**: Send every unsupported kind of content.

**Acceptance Scenarios**:

1. **Given** an attachment with a caption, a reaction, an edit or a disappearing message, **When** it
   arrives, **Then** no app event is created
2. **Given** a text the account's own phone sent to a chat that is not approved, **When** it is synchronized,
   **Then** no app event is created. In an approved chat it is delivered and marked as the owner's
   ([030](../030-show-own-messages/spec.md))

### Edge Cases

- Two different messages share a sender and a time.
- The queue or disk budget is full.
- The message is trusted when received, but the sender is removed before it is saved.
- Data is damaged, extremely large or deeply nested.

## Requirements

### Functional Requirements

- **FR-001**: Session changes, duplicate detection and the message or its deliberate discard MUST be saved
  together before confirming to Signal.
- **FR-002**: For the outbound half of SP-2, follow 012 FR-002. Spec 012 owns implementation and tests.
- **FR-003**: A deliberate discard MUST be recorded without the text.
- **FR-004**: Repeated deliveries MUST NOT create a second event while the original is pending or
  within the documented duplicate window after acknowledgement. Beyond it, repeats are possible.
- **FR-005**: An event MUST keep the same ID until its app acknowledges it.
- **FR-006**: Duplicate records MUST contain no message content, survive restarts and have a documented
  limit.
- **FR-007**: The rule for recognizing duplicates MUST be proven against messages that share a sender and
  time.
- **FR-008**: Text MUST be limited to 65,536 bytes.
- **FR-009**: Each sender MUST be limited to 20 accepted messages in any 60 seconds across chats, adjustable
  by the administrator and counted by local arrival time. Count each distinct message once. Texts from
  the account's other devices are not counted (030).
- **FR-010**: Work on senders that are not yet approved MUST also be limited.
- **FR-011**: Only standalone text MUST create an event. Copies of what sig-comm sent, history, receipts,
  edits, deletions, captions, unsupported content and disappearing messages MUST NOT. A text from another
  device of the account creates one under 030.
- **FR-012**: Necessary control messages MUST be processed separately without downloading media.

### Security and Failure Behavior

- **Requirements covered**: SP-2, IN-3, IN-4, IN-6
- **Trust boundaries**: All incoming data is untrusted. Permission is checked before a message is saved for
  an app.
- **Denied cases**: Untrusted senders, groups before M4, excess messages, oversized text and unsupported content
  create no event and no reply.
- **Limits**: 65,536 bytes per text and 20 messages per sender in 60 seconds. When storage is full, messages
  are left unconfirmed.
- **Failure and restart**: A committed message or discard survives a crash. Before commit, withhold
  acknowledgement. Recovery of an uncommitted message depends on Signal redelivery.
- **Data handling**: Text is stored only for eligible messages and deleted when acknowledged or discarded.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities

- **Incoming event**: One eligible message with a stable ID, waiting for its app.
- **Duplicate record**: Content-free proof that a delivery was already handled.

## Success Criteria

### Measurable Outcomes

- **SC-001**: In 1,000 forced stops, no confirmed message is lost without a recorded outcome.
- **SC-002**: No repeated delivery creates a second event within the tested window.
- **SC-003**: 100% of prepared unsupported content creates no event.
- **SC-004**: While storage and the Signal connection remain available, accept an eligible message from
  a second sender even when the first exceeds the rate limit.

## Assumptions

- A text with an attached continuation, which Signal apps use above 2,048 bytes, is discarded in full and
  counted (CONFIRMED by the project owner, 2026-12-22).
- The daemon's M1 behavior is observed through automated tests, because apps connect in M2.
- M1 must record observed redelivery after withholding acknowledgement, any effect on unrelated
  traffic, collision tests and the measured duplicate window (section 10). Do not assume redelivery.
