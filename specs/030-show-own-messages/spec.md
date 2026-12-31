# Feature Specification: Show Messages You Send From Other Devices

**Feature Branch**: `feature/030-show-own-messages` (created by the project owner)

**Created**: 2026-12-30

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: "The full conversation is not visible in sig-comm when messages are sent from a different device."

**Scope check**: One spec, from first-use feedback. Depends on
[015-deliver-to-apps](../015-deliver-to-apps/spec.md) and
[020-terminal-messaging](../020-terminal-messaging/spec.md). Changes IN-6 and
[011](../011-receive-direct-messages/spec.md), which ignore the account's own messages, exempts them from
the rate limit in IN-4, adds a mark to the event in IN-1 and a setting for each app to IN-5. Note to Self is
[032](../032-note-to-self/spec.md).

"Your message" below means a text written on the phone, or on another linked device, of the account sig-comm is
linked to.

## Clarifications

### Session 2026-12-30

- Q: How should apps receive messages written on the account's other devices? → A: Deliver them to all
  assigned, connected apps by default. There are no existing integrations or official releases to
  preserve. Provide a setting to disable this delivery when needed.
- Q: Where does the setting to receive your own messages apply? → A: Independently for each app,
  including `terminal`, enabled by default for each app.
- Q: Should your own messages to a suspended contact be withheld? → A: Yes, until the contact's current
  identity is verified. Existing group rules remain unchanged.
- Q: What happens to queued copies when an app disables delivery of your messages? → A: Discard and
  count that app's outstanding copies. Stop any unfinished delivery and never replay those copies.

## User Scenarios & Testing

### User Story 1 - See both sides in the terminal (Priority: P1)

The operator follows a chat in the terminal and also answers from the phone. Both sides appear.

**Why this priority**: Without your own messages the conversation reads wrongly.

**Independent Test**: With `chat` open, receive a text from a stand-in contact and a copy of one sent from the
phone to the same contact.

**Acceptance Scenarios**:

1. **Given** an approved chat assigned to the terminal, **When** you send a text to it from the phone, **Then**
   `chat` and `listen` show it, marked as yours
2. **Given** an approved group chat, **When** you write in it from the phone, **Then** it appears the same way
3. **Given** a chat that is not approved, **When** you write to it from the phone, **Then** nothing is shown,
   saved or counted as discarded, as today
4. **Given** a contact suspended after an identity change, **When** you write to that contact from another
   device, **Then** your text is discarded and never replayed after verification. Only new eligible messages
   can be delivered once the current identity is verified

### User Story 2 - Apps see your messages (Priority: P2)

Every app assigned to a chat receives your messages in it by default, and can tell them from the other
person's. The administrator can disable this separately for each app, including `terminal`.

**Why this priority**: An app that answers needs to know what you have already said.

**Independent Test**: Assign one chat to two apps and copy in one message from the phone.

**Acceptance Scenarios**:

1. **Given** two connected apps on a chat, **When** you write in it from the phone, **Then** each receives the
   text once, marked as yours
2. **Given** a text that sig-comm sent for an app, **When** anything is received afterwards, **Then** that text
   never comes back as an event
3. **Given** two connected apps on a chat, with delivery of your own messages disabled for one and enabled for
   the other, **When** you write from another device, **Then** only the enabled app receives the event.
   Messages from other people and send results remain eligible for both apps. The same setting applies to
   `terminal` independently.

### Edge Cases

- No assigned app with delivery of your own messages enabled is listening when your message arrives: it is
  counted and discarded, as any message is.
- Your message arrives twice, or again after a restart: suppress duplicates under the existing bounded
  retention rule (IN-3).
- The chat has a disappearing-message timer: your text is not delivered (IN-6).
- Another app replies through sig-comm in the same chat: the terminal does not show that reply (FR-003).
- You send a file, a picture, a reaction, an edit or a deletion: nothing is delivered.
- You send more than the configured per-sender limit in a minute: that limit does not discard your texts.
  Other eligibility rules and queue limits still apply.
- sig-comm was offline: the text arrives late and is marked `delayed`, as any message is.

## Requirements

### Functional Requirements

- **FR-001**: A text of yours in an approved chat MUST be delivered to every connected app assigned to that
  chat, the terminal included, by default. This covers texts from all your other linked devices.
- **FR-002**: The event MUST say that the account's owner wrote it, so that an app does not have to compare IDs.
- **FR-003**: A message sig-comm itself sent MUST NOT come back as an event, through any restart, retry or
  repeated delivery.
- **FR-004**: Your messages MUST follow the rules for received ones: approval, assignment, order, one event for
  each message, the text size limit and disappearing content (IN-3, IN-4, IN-5, IN-6).
  Your messages to a contact suspended after an identity change MUST be withheld until the current identity
  is verified. Affected messages MUST be discarded under TR-6, never held for replay after verification.
  Existing group suspension rules remain unchanged.
- **FR-005**: The example app MUST display and acknowledge your messages without replying automatically.
- **FR-006**: The app guide MUST explain how to recognize your messages and skip automatic replies
  while still acknowledging the events.
- **FR-007**: Your messages MUST NOT be discarded by, or count toward, the limit of texts a minute for each
  sender (IN-4).
- **FR-008**: An administrator setting MUST allow delivery of your own messages to be disabled independently
  for each app, including `terminal`. Its default MUST be enabled for each app. Disabling it MUST NOT disable
  messages from other people or send results, or change delivery to other apps. No client opt-in or protocol
  version change is required for this feature.
  Before a successful disable returns, sig-comm MUST stop unfinished writes of these events and discard
  and count that app's unacknowledged copies. Re-enabling MUST NOT replay them. Bytes already written
  cannot be recalled.

### Security and Failure Behavior

- **Requirements covered**: TR-1, TR-6, IN-1, IN-3, IN-4, IN-5, IN-6
- **Trust boundaries**: Your phone and other linked devices are already inside the account's trust boundary.
  Their texts now reach assigned apps.
- **Denied cases**: Chats that are not approved and apps not assigned to the chat receive nothing. Your
  messages to a suspended contact are withheld until verification. Existing group suspension rules apply.
- **Limits**: The text size limit applies. There is no limit of texts a minute for your own. The storage budget
  and each app's share of the queue still apply.
- **Failure and restart**: As for received messages: saved before Signal is told they arrived.
- **Data handling**: As for received messages. Logs never contain the text or the chat.
- **Tests**: Automated tests for each scenario, denied case and edge case.

### Key Entities

- **Message event**: As today, with a mark for who wrote it.

## Success Criteria

### Measurable Outcomes

- **SC-001**: With delivery of your own messages enabled for `terminal`, a followed chat shows each eligible
  text from the other person and from your other devices in the order received, subject to the existing queue
  limits and duplicate retention rule. Replies that other apps send through sig-comm are not shown.
- **SC-002**: No text sent by sig-comm returns as an event in any test.
