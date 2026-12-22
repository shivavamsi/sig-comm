# Feature Specification: Group Sending

**Feature Branch**: `feature/025-send-to-groups` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Send to an approved group only when its exact audience was approved, and pause when people join.

**Scope check**: Part 25 of 25 in the [implementation order](../README.md). Milestone: M4 Groups. Depends
on: [024-approve-groups](../024-approve-groups/spec.md). Completes M4 and version 1.

## Clarifications

### Session 2026-12-21

- Q: How is an identity change handled for a group-only member? → A: Suspend their input and sends to affected groups until verified by account ID. Verification grants no direct access.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send to the approved audience (Priority: P1)

An app sends a text and it reaches exactly the members the administrator approved.

**Why this priority**: Everyone in a group can read a reply.

**Independent Test**: Send to a test group and compare recipients with the approved list.

**Acceptance Scenarios**:

1. **Given** an approved group with unchanged members, **When** an app sends a text, **Then** it goes to the
   approved members
2. **Given** a member who left, **When** an app sends a text, **Then** that person is excluded as soon as
   the departure is detected
3. **Given** a group-only member with a changed identity, **When** the app sends to a group containing
   them, **Then** sending is blocked even after `confirm-group`
4. **Given** that member is verified by account ID, **When** the app sends again, **Then** only new
   sends are eligible and any outstanding audience approval is still required

---

### User Story 2 - Pause when someone joins (Priority: P1)

A person joins or rejoins and sending stops until the administrator approves the new audience.

**Why this priority**: A new reader must not see replies meant for others.

**Independent Test**: Add a member while messages are waiting.

**Acceptance Scenarios**:

1. **Given** waiting sends, **When** a person joins or rejoins, **Then** the old sends are cancelled and
   never reach the new audience
2. **Given** paused sending, **When** the administrator reviews the changes and runs `confirm-group`,
   **Then** new sends resume for exactly that audience
3. **Given** membership that changes during confirmation, **When** the administrator confirms, **Then** the
   confirmation is refused as out of date
4. **Given** paused sending, **When** an eligible member writes, **Then** incoming messages continue
5. **Given** the same members at an unexplained newer revision, **When** a queued send is checked,
   **Then** it is cancelled and new sends wait for confirmation

---

### User Story 3 - Report partial results (Priority: P2)

Signal accepts a group message for only some members, and the app is told truthfully.

**Why this priority**: Hiding a partial result would mislead the app.

**Independent Test**: Make sending fail for some members.

**Acceptance Scenarios**:

1. **Given** acceptance for only some members, **When** the send ends, **Then** known partial acceptance is
   reported and nobody receives an automatic duplicate

### Edge Cases

- A person joins after the message was handed to Signal.
- A member's identity changes.
- The audience includes a contact whose trust was removed.
- Membership information is old or unavailable.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Confirmed membership MUST be checked before every group send and retry.
- **FR-002**: Sending MUST be blocked when membership is missing or out of date.
- **FR-003**: A join or rejoin MUST pause sending until the administrator approves the exact new membership.
  Treat an unexplained revision change as a possible rejoin. Apply FR-004 even if the member list matches.
- **FR-004**: Cancel queued sends with a final result on expansion or an unexplained revision change.
- **FR-005**: `confirm-group` MUST show the changes and require interactive confirmation.
- **FR-006**: An outdated confirmation MUST be refused.
- **FR-007**: Departed members MUST be excluded as soon as their departure is detected.
- **FR-008**: Block sends and retries to every group containing a member with an unresolved
  identity change, including group-only members. Audience approval cannot clear a suspension.
  Verification under 024 cannot approve an audience change or restart cancelled sends.
- **FR-009**: Sending MUST be blocked until the operator reviews an audience that includes a revoked
  contact. Audience confirmation allows that person to read replies but leaves their input blocked.
- **FR-010**: A pause in sending MUST NOT stop incoming messages from otherwise eligible members.
- **FR-011**: Changes to the same group's sending state MUST run one at a time.
- **FR-012**: Partial acceptance MUST be reported when known and follow the rules for uncertain sends in
  012. Count each intended recipient once. Count a member as accepted only when every part
  for that member was confirmed. Exclude our account and uncertain submissions from accepted counts.
- **FR-013**: If the approved audience cannot be enforced, group sending MUST remain disabled and the gap be
  reported.

- **FR-014**: Sending MUST be refused while the group's disappearing-message timer is active or unknown. Check
  it with membership before every send and retry. A timer that becomes active stops waiting sends with a
  final result.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: TR-4
- **Trust boundaries**: Every current member can read a group reply, including people who may not trigger
  the app.
- **Denied cases**: Sends to unapproved, changed, outdated or blocked audiences, and to groups with an active
  or unknown timer, are refused or cancelled.
- **Limits**: Group sends use the same queue, part and rate limits as direct sends.
- **Failure and restart**: After a restart, membership is checked again before sending. Uncertain group
  sends end as `unknown`.
- **Data handling**: Stores the approved membership version privately. Results contain counts, not member
  identities.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Approved audience**: The exact membership version that the administrator confirmed for sending.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 simulated membership changes detected before submission, no queued message
  is submitted to an expanded audience. Record post-submission races separately (TR-4).
- **SC-002**: 100% of sends pause when a join is detected and resume only after confirmation.
- **SC-003**: No automatic retry targets a member whose acceptance was confirmed or uncertain.
- **SC-004**: Record a terminal exchange in an approved group with official apps for the M4 gate.
  If sending is disabled, report the missing outbound evidence explicitly.

## Assumptions

- A person who joins after a message was handed to Signal may still receive it (CONFIRMED, TR-4).
- If the official components cannot enforce the audience, receiving from groups still ships and sending
  stays off (CONFIRMED, section 10).
