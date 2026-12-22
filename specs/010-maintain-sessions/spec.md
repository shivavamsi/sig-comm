# Feature Specification: Encryption Session Maintenance

**Feature Branch**: `feature/010-maintain-sessions` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Keep the account's encryption keys and sessions healthy so messages keep working without operator
attention.

**Scope check**: Part 10 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [009-setup-trust](../009-setup-trust/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Keep working over time (Priority: P1)

The daemon supplies and renews its keys and the operator notices nothing.

**Why this priority**: Without fresh keys, new conversations fail.

**Independent Test**: Use up one-time keys and move time forward, then confirm that they are refilled and
renewed.

**Acceptance Scenarios**:

1. **Given** a low supply of one-time keys, **When** the daemon connects or runs scheduled maintenance,
   **Then** the supply is refilled
2. **Given** keys due for renewal, **When** maintenance runs, **Then** they are renewed and progress
   survives a restart
3. **Given** maintenance that cannot finish, **When** the administrator checks the status, **Then** it is
   reported as overdue

---

### User Story 2 - Recover from a broken session (Priority: P1)

A trusted contact's message cannot be read, and the daemon attempts a limited repair without affecting
others.

**Why this priority**: One broken session must not stop everything or open a way to abuse recovery.

**Independent Test**: Break one session and send from several contacts.

**Acceptance Scenarios**:

1. **Given** an unreadable message from a trusted contact, **When** the cause can be repaired, **Then** the
   daemon attempts limited recovery
2. **Given** recovery attempts that are used up, **When** the message still cannot be read, **Then** it is
   discarded, the failure is reported and other contacts continue
3. **Given** an unreadable message from an untrusted sender, **When** it arrives, **Then** no recovery
   message is sent

---

### User Story 3 - Follow device changes (Priority: P2)

A contact adds or removes a device and messages continue correctly.

**Why this priority**: People change phones.

**Independent Test**: Add and remove devices on a test contact.

**Acceptance Scenarios**:

1. **Given** a trusted contact with a new device, **When** their device list changes, **Then** later
   messages use the current list

### Edge Cases

- Two messages for the same session are processed at the same moment.
- The daemon stops halfway through renewing keys.
- A sender deliberately sends many unreadable messages.
- A repeated message looks like a damaged one.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Operations that change the same device session or group sender state MUST run one at a
  time, including concurrent sends and receives (group traffic starts in M4).
- **FR-002**: Chats that share a session MUST follow the same rule.
- **FR-003**: Malformed data, duplicates, changed identities and repairable session failures MUST be told
  apart.
- **FR-004**: A session MUST NOT be reset because of an arbitrary error.
- **FR-005**: Recovery MUST be bounded in number and rate. Limit direct repair to trusted contacts.
  In 024, allow repair only for a confirmed, eligible member in that approved group. Deny repair
  if the group cannot be authenticated. Group repair grants no direct access.
- **FR-006**: When recovery is exhausted, the message MUST be discarded and reported without claiming that
  its text can be restored.
- **FR-007**: Key supply MUST be checked on linking, on reconnecting and on a schedule.
- **FR-008**: One-time keys MUST be refilled and signed keys renewed at documented thresholds verified
  against the pinned Signal components.
- **FR-009**: Maintenance progress MUST survive restarts and overdue work MUST be reported.
- **FR-010**: Changes to a contact's or the account's own devices MUST be handled.
- **FR-011**: Sent messages MUST be synchronized to the account's other devices, and a synchronization
  failure alone MUST NOT cause another send to the recipient.
  At recipient acceptance, save at most one encrypted own-device copy per part within the existing
  part and disk budgets. Delete the plaintext at final outcome. Attempt sync once before the original
  expiry. Delete the copy on completion, failure, expiry or link retirement. Count failures separately.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: SP-1, SP-3, SP-4
- **Trust boundaries**: Incoming encrypted data is untrusted, even from trusted contacts. Encryption itself
  belongs to the official Signal components.
- **Denied cases**: Recovery for untrusted senders and session resets for unknown errors are refused.
- **Limits**: Recovery attempts and rates have documented limits. Beyond them, the message is discarded and
  counted.
- **Failure and restart**: Session changes are complete or absent after a crash, and interrupted maintenance
  resumes.
- **Data handling**: Stores keys, session state and pending encrypted sync copies privately. Logs contain counts and causes, never keys or
  identities.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 10,000 mixed simultaneous sends and receives leave every session usable.
- **SC-002**: 100% of unrelated contacts continue to work while one session is broken.
- **SC-003**: Key supply never runs out in a simulated 90-day run with normal connectivity.

## Assumptions

- Exact thresholds and schedules are recorded as M1 evidence (section 10).
