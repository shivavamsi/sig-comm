# Feature Specification: Group Approval and Receiving

**Feature Branch**: `feature/024-approve-groups` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let an administrator approve a Signal group so that its current members can send messages to the
assigned app.

**Scope check**: Part 24 of 25 in the [implementation order](../README.md). Milestone: M4 Groups. Depends
on: [020-terminal-messaging](../020-terminal-messaging/spec.md).

## Clarifications

### Session 2026-12-21

- Q: How is an identity change handled for a group-only member? → A: Suspend their input and sends to affected groups until verified by account ID. Verification grants no direct access.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Approve a group (Priority: P1)

The administrator reviews a group's members and approves it under a short name.

**Why this priority**: Everyone in the group gains access to the app.

**Independent Test**: Approve a test group and send from several members.

**Acceptance Scenarios**:

1. **Given** a group that the phone has joined, **When** the administrator approves it, **Then** all current
   members are shown first and the group becomes trusted
2. **Given** an approved, assigned group, **When** a current member without a contact entry sends a text,
   **Then** the app receives the authenticated sender ID and a `null` sender alias
3. **Given** a person who joined after approval, **When** their membership is confirmed, **Then** their
   messages are accepted

---

### User Story 2 - Refuse everyone else (Priority: P1)

Former members, invited people and strangers cannot reach the app through the group.

**Why this priority**: Membership is the only basis for access.

**Independent Test**: Send from every kind of non-member.

**Acceptance Scenarios**:

1. **Given** a former member or pending invitee, **When** they send a message, **Then** it is refused
2. **Given** group membership that cannot be confirmed, **When** a message arrives, **Then** it is not
   delivered to the app
3. **Given** a member without direct trust, **When** they write directly, **Then** the message is denied

---

### User Story 3 - Respect individual blocks (Priority: P2)

A person who was removed or suspended stays blocked inside an approved group.

**Why this priority**: An explicit decision outweighs group membership.

**Independent Test**: Change the identities of a trusted contact and a group-only member separately.
Try stale verification, then verify each current identity and test both direct and group access.

**Acceptance Scenarios**:

1. **Given** a suspended or revoked contact in an approved group, **When** they write in the group, **Then**
   the message is not delivered
2. **Given** a group-only member whose identity changed, **When** they write in any approved group,
   **Then** their messages are withheld, including after restart, while other eligible members can write
3. **Given** the administrator has compared the current safety number independently, **When** they
   confirm it with `sudo sig-comm verify <aci>`, **Then** new group input can resume subject to current
   membership and other restrictions. Direct access stays denied and the sender alias remains `null`
4. **Given** another identity change during verification, **When** the administrator confirms the
   previous identity, **Then** the command fails and the suspension remains

### Edge Cases

- A person leaves while their message is on its way.
- The daemon's account is removed from the group.
- An invitation arrives for an unknown group.
- Two groups have the same title.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `sudo sig-comm trust group` MUST show the full audience before approval.
- **FR-002**: Groups MUST be identified only by their authenticated group ID, never by title.
- **FR-003**: Group membership MUST be obtained and confirmed through the official Signal components.
- **FR-004**: Every current member of an approved group MUST be able to send text to its app, including
  later joiners, subject to the individual restrictions in FR-008.
- **FR-005**: Both the sender and the daemon's account MUST be current members.
- **FR-006**: For members without a contact entry the sender alias MUST be `null` (TR-3).
- **FR-007**: Membership MUST NOT grant access to a direct chat.
- **FR-008**: Individual revocation and suspension MUST take precedence over membership.
- **FR-009**: Former members and pending invitees MUST be refused.
- **FR-010**: Messages MUST be withheld from the app when membership cannot be confirmed.
- **FR-011**: If the daemon's account leaves the group, its chat assignment MUST be disabled.
- **FR-012**: Invitations MUST NOT be accepted automatically and are recorded only as pending entries. Under
  FR-017 only an invitation from a trusted contact or the account's own device can be read and recorded.
- **FR-013**: Existing message, sender and queue limits MUST apply to groups.
- **FR-014**: A changed identity MUST suspend a group-only member across approved groups. Apply
  the pending-work rules in 018 and the outbound restriction in 025. Show the authenticated
  account ID (ACI) and suspension to the administrator in `list`.
- **FR-015**: For a suspended group-only member, `sudo sig-comm verify <aci>` MUST require the same
  independent safety-number comparison and confirmation of the current identity as in 009. Refuse
  unknown or ambiguous IDs and stale confirmations. Clear only that identity suspension. Never
  create a trusted contact, grant a direct route or override an explicit revocation.

- **FR-016**: The group's disappearing-message timer MUST be read and saved with its confirmed membership.
- **FR-017**: Before decryption, the authenticated sender MUST be a trusted contact, the account's own device
  or a confirmed current member of an approved group. Messages from everyone else, including revoked or
  suspended members, MUST NOT be decrypted. A direct text from a group-only member MUST be discarded and
  counted without a reply.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: TR-3
- **Trust boundaries**: Group administrators on Signal decide who joins, and so who can reach the app. The
  daemon's administrator approves the group.
- **Denied cases**: Unapproved groups, non-members, invitees, individually blocked people and unconfirmed
  membership are refused without a reply.
- **Limits**: The sender limit applies across direct and group chats. At most 20 groups with 100 members
  each, and membership checks are limited.
- **Failure and restart**: After a restart, membership is confirmed again before messages are delivered.
- **Data handling**: Keep group IDs, short names, confirmed membership, member identity state and
  unresolved suspensions private across restarts. Never log them.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Trusted group**: An approved group ID, short name and confirmed membership.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of messages from non-members and blocked members are withheld.
- **SC-002**: A new member without a suspension or revocation can write as soon as membership is confirmed.
- **SC-003**: An administrator can review and approve a group in under two minutes.

## Assumptions

- Limits of 20 groups and 100 members each are sufficient
  (CONFIRMED by the project owner, 2026-12-22).
- Group invitations are accepted on the phone (CONFIRMED, operator workflow).
- Before enabling group delivery, demonstrate authenticated membership checks with official
  components in M4. If unavailable, withhold group traffic and report the gap (section 10).
