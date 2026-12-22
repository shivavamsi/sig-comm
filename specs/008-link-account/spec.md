# Feature Specification: Account Linking

**Feature Branch**: `feature/008-link-account` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let an administrator link, unlink and relink a dedicated Signal account by scanning a QR code.

**Scope check**: Part 8 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [006-setup-privileges](../006-setup-privileges/spec.md),
[007-connect-to-signal](../007-connect-to-signal/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Link the account (Priority: P1)

An administrator shows a short-lived QR code, scans it with the dedicated phone and confirms the account.

**Why this priority**: Nothing can be sent or received before linking.

**Independent Test**: Link a test account and check the confirmation, then try cancelled, expired and failed
attempts.

**Acceptance Scenarios**:

1. **Given** an unlinked daemon, **When** the administrator starts linking and scans the code, **Then** the
   linked account's identity is shown for confirmation before it becomes active
2. **Given** a displayed code, **When** it expires, is cancelled or fails, **Then** no usable partial link
   remains and linking can start again
3. **Given** an account that was not confirmed, **When** the administrator declines, **Then** the link is
   not activated

---

### User Story 2 - Stop when unlinked (Priority: P1)

When the phone removes the device, the daemon stops both directions and waits for the administrator.

**Why this priority**: Continuing with a removed device would lose or misreport messages.

**Independent Test**: Unlink from the phone and check the state.

**Acceptance Scenarios**:

1. **Given** a linked daemon, **When** the phone unlinks it, **Then** sending and receiving stop and
   `status` asks for relinking

---

### User Story 3 - Relink without reviving old work (Priority: P2)

An administrator relinks and starts without old trust, sessions or queued messages.

**Why this priority**: Old work must never reach people through a new link.

**Independent Test**: Relink with queued work and trusted contacts, using the same and a different account.

**Acceptance Scenarios**:

1. **Given** old state from a previous link, **When** the administrator relinks, **Then** the affected
   counts are shown and nothing is retired without explicit confirmation
2. **Given** a completed relink, **When** the daemon starts, **Then** old queued work is not sent and
   contacts and groups need new approval
3. **Given** a contact with an unresolved identity change, **When** the same account is relinked, **Then**
   the contact still needs verification

### Edge Cases

- The daemon stops halfway through linking.
- A different account scans the code during relinking.
- The network is lost after the scan but before confirmation.
- Unlinking happens while a send has an uncertain result.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The daemon MUST start unlinked with no trusted contacts or groups.
- **FR-002**: `sudo sig-comm link` MUST display a short-lived QR code locally and never log or store it.
- **FR-003**: Cancelled, expired and failed attempts MUST leave no usable partial link.
- **FR-004**: The linked account's identity MUST be confirmed by the administrator before activation.
- **FR-005**: When unlinking is detected, both directions MUST stop until an administrator relinks.
- **FR-006**: Approvals, assignments, sessions, credentials, event IDs and queues MUST NOT carry over
  to another link. An unresolved suspension under FR-009 is a denial tied to the same account and
  contact IDs. It grants no trust and MUST NOT apply to a different account.
- **FR-007**: Before old state is retired, affected counts MUST be shown and explicitly confirmed.
- **FR-008**: Unfinished sends MUST receive a final result before their records are retired.
- **FR-009**: Keep unresolved suspensions until verification, including across A → B → A links.
  Apply them only to the matching account and peer. Never evict a suspension to admit new work.
- **FR-010**: Setup instructions MUST explain opening Signal on the phone at least every 30 days, the 45-day
  inactivity limit and that delivery after long absences is not guaranteed (SL-2).

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: AC-1, AC-2, SL-2
- **Trust boundaries**: The dedicated phone and other linked devices are inside the account's trust
  boundary. Anyone who can see the QR code could use it while it is valid.
- **Denied cases**: Linking by non-administrators, activation without confirmation and reuse of old state
  are refused.
- **Limits**: One linked account and one linking attempt at a time. Every attempt expires.
- **Failure and restart**: A crash before confirmation leaves the daemon unlinked. A crash after
  confirmation leaves a complete link.
- **Data handling**: Account keys and credentials are stored privately. The QR code is never written to logs
  or files.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Linked account**: The dedicated Signal account and this daemon's place in it.
- **Link generation**: One completed link. All approvals and work belong to exactly one generation.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An administrator links an account in under three minutes, following the instructions once.
- **SC-002**: 100% of interrupted attempts leave no usable partial link.
- **SC-003**: No old message or approval is used after relinking in any test.

## Assumptions

- A dedicated Signal account is already registered on a phone (CONFIRMED, section 1).
- Account registration and history import are excluded (CONFIRMED, section 1).
- Retiring old trust and queued work is tested here with prepared records. Each later spec that stores data
  for an account must add it to this process.
