# Feature Specification: Safe Trust and Assignment Changes

**Feature Branch**: `feature/018-handle-trust-changes` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Make changes to trust and chat assignments take effect at once, without delivering or sending old
work to the wrong place.

**Scope check**: Part 18 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [009-setup-trust](../009-setup-trust/spec.md),
[015-deliver-to-apps](../015-deliver-to-apps/spec.md),
[016-accept-app-sends](../016-accept-app-sends/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Cut off a contact with waiting work (Priority: P1)

The administrator removes a contact and nothing waiting for them is delivered or sent.

**Why this priority**: Withdrawal is only meaningful if it covers queued work.

**Independent Test**: Remove a contact with waiting messages in both directions.

**Acceptance Scenarios**:

1. **Given** waiting messages from a contact, **When** the administrator removes the contact, **Then** the
   messages are discarded and counted
2. **Given** waiting sends to the contact, **When** the administrator removes the contact, **Then** the
   sends stop with a final result
3. **Given** a send already in progress, **When** the contact is removed, **Then** the result says
   truthfully whether it was sent, failed or is unknown

---

### User Story 2 - Move a chat to another app (Priority: P1)

The administrator assigns a chat to a new app, which receives only new messages.

**Why this priority**: Old content must not leak to a new owner.

**Independent Test**: Move a chat with waiting work between two apps.

**Acceptance Scenarios**:

1. **Given** a chat with waiting messages, **When** it is assigned to another app, **Then** the new app
   receives none of them
2. **Given** a short name reused for another contact, **When** old work is still recorded, **Then** none of
   it reaches the new contact

---

### User Story 3 - Refuse a bad change (Priority: P2)

A change with an error leaves everything as it was.

**Why this priority**: A partial change could open access by accident.

**Independent Test**: Apply a change with one error among valid entries.

**Acceptance Scenarios**:

1. **Given** a change containing one error, **When** the administrator applies it, **Then** no part applies
   and the previous settings stay active

### Edge Cases

- Trust changes between a check and handing a message to the network.
- A contact is removed and approved again while work is waiting.
- The daemon stops halfway through a change.
- A removed contact is still a member of a group.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Trust and assignment changes MUST apply completely or not at all, without a restart.
- **FR-002**: An invalid change MUST be refused completely and keep the previous valid settings.
- **FR-003**: Permission MUST be checked again before every app delivery, network attempt and retry.
- **FR-004**: Removal, identity change and reassignment MUST discard affected unacknowledged messages and
  stop affected waiting sends. Re-approving the same contact MUST NOT revive discarded input or
  stopped sends. Final results remain with the original app under 015.
- **FR-005**: Every stopped send MUST receive a final result under 012.
- **FR-006**: The administrator MUST see affected counts, reasons and any uncertain results.
- **FR-007**: Queued work MUST NOT transfer to a new app, identity or group of recipients.
- **FR-008**: Queued work MUST be tied to permanent identities, never to a short name alone.
- **FR-009**: Documentation MUST state that content already handed over cannot be recalled.
- **FR-010**: Removing a contact MUST NOT claim to remove them from a Signal group. The effect on group
  sends is delivered in 025.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: TR-6
- **Trust boundaries**: Only the administrator changes trust and assignments. Apps see the effects on their
  own chats only.
- **Denied cases**: Deliveries and attempts under withdrawn permission are refused, including work accepted
  earlier.
- **Limits**: A change affects at most the work already limited by the queues. It never waits for an app.
- **Failure and restart**: After a crash, the change and its effects on queued work are either both present
  or both absent.
- **Data handling**: Discarded text is deleted. Counts and reasons remain without text.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 changes made during traffic, no old message reaches a new contact, app or group.
- **SC-002**: 100% of invalid changes leave the previous settings unchanged.
- **SC-003**: Withdrawn permission applies to every message not yet handed over when the command reports
  success.

## Assumptions

- Messages already handed to an app or Signal cannot be recalled (CONFIRMED, TR-6).
