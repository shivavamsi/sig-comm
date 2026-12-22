# Feature Specification: Message Input and Output Contract

**Feature Branch**: `feature/013-define-message-contract` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Define exactly what apps send to sig-comm and what they receive, with examples that both sides
can test against.

**Scope check**: Part 13 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [012-send-direct-messages](../012-send-direct-messages/spec.md). Defines and checks the format.
Connections belong to 014 and message flow to 015 and 016.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build an app from the contract (Priority: P1)

An app developer reads the contract and exchanges correct messages without reading sig-comm's code.

**Why this priority**: Every app depends on a stable, exact format.

**Independent Test**: Give the contract and examples to a developer and check their app against the shared
examples.

**Acceptance Scenarios**:

1. **Given** the published contract, **When** a developer builds each request, **Then** every shared valid
   example is accepted
2. **Given** an incoming message, **When** an app receives it, **Then** it can tell the sender, chat, times
   and original text apart

---

### User Story 2 - Refuse malformed input (Priority: P1)

Damaged or misleading input is refused before it has any effect.

**Why this priority**: Strict input rules prevent one side from misreading the other.

**Independent Test**: Send every shared invalid example and confirm that nothing changes.

**Acceptance Scenarios**:

1. **Given** a request with an unknown or repeated field, **When** it is checked, **Then** it is refused
   with a stable reason
2. **Given** a line longer than the limit, **When** it is received, **Then** the connection is closed
3. **Given** a refused request containing message text, **When** the error is returned, **Then** the text is
   not repeated

---

### User Story 3 - Agree on a version (Priority: P2)

An app and the daemon agree on version 1 before exchanging anything else.

**Why this priority**: Future changes must not surprise existing apps.

**Independent Test**: Connect with a supported, unsupported and missing version.

**Acceptance Scenarios**:

1. **Given** an app using an unsupported version, **When** it introduces itself, **Then** it is refused with
   a clear reason

### Edge Cases

- Text contains several lines, emoji, combined characters or invisible characters.
- A number is outside the range that apps can represent exactly.
- An incoming message quotes someone else or contains a misleading profile name.
- A line arrives in many small pieces or never ends.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The contract MUST define the requests `hello`, `send`, `ack` and `health` and the
  notifications `message`, `delivery`, `health` and `replay_end`.
- **FR-002**: Messages MUST follow the format required by IPC-3, with one UTF-8 object on each line and at
  most 1,048,576 bytes excluding the line end.
- **FR-003**: Requests MUST use named fields and a request ID. Batches and requests without an ID MUST be
  refused.
- **FR-004**: Unknown methods, unknown fields and repeated fields MUST be refused.
- **FR-005**: An oversized line or failed introduction MUST close the connection.
- **FR-006**: Every incoming message MUST carry the original text, event ID, sender account ID, optional
  sender alias, chat kind, permanent chat ID, chat alias, sent time, first received time and `delayed`.
  A missing sender alias MUST be `null`. Missing sent time MUST be distinguishable from receipt time.
- **FR-007**: Times MUST be milliseconds since 1970 in UTC.
- **FR-008**: A quoted author, forwarded content or profile name MUST NOT be presented as the sender.
- **FR-009**: Errors MUST have stable reasons for denied chats, invalid references, conflicts, unavailable
  service and capacity limits.
- **FR-010**: Errors MUST NOT repeat message text or reveal another app's chats.
- **FR-011**: Exact field types, error codes and valid and invalid examples MUST be published and tested
  automatically.
- **FR-012**: `hello` MUST precede all other requests, negotiate version 1 and return current health
  before replay. Refuse unauthorized chat aliases. An authorized alias restricts the session to
  that permanent chat ID. End that session if the assignment changes.
  Return an opaque `scope_id` for the authenticated app and link. Require it on every `send`.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: IN-1, IPC-3, IPC-4
- **Trust boundaries**: Everything an app sends is untrusted input. Message text from Signal is untrusted
  content for the app.
- **Denied cases**: Every malformed, oversized, unknown or out-of-order request is refused with no side
  effect.
- **Limits**: 1,048,576 bytes per line. Partial lines and nesting are limited, and exceeding a limit closes
  the connection.
- **Failure and restart**: An interrupted line is discarded and has no effect.
- **Data handling**: The contract stores nothing. Examples use invented identities and text only.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Request**: Something an app asks, answered on the same connection by its request ID.
- **Event**: A message or send result with a lasting ID that the app must acknowledge.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of shared valid examples are accepted and 100% of invalid examples are refused without
  side effects.
- **SC-002**: Unicode and multiline text is unchanged in every round trip.
- **SC-003**: One hour of automated malformed input causes no crash or unlimited memory growth.

## Assumptions

- Apps run on the same computer. Remote access is excluded (CONFIRMED, section 1).
- Plain text is the default (OUT-6). M2 must verify omitted format and explicit Markdown with an app.
