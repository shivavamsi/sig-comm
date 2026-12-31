# Feature Specification: Contact Trust

**Created**: 2026-12-21

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: Deny everyone by default and let an administrator approve individual contacts by account ID,
with protection when a contact's identity changes.

**Scope check**: Part 9 of 25 in the [specification index](../README.md). Milestone: M1 Direct messages.
Depends on: [008-link-account](../008-link-account/spec.md). Groups stay denied until 024. Effects on queued
work belong to 018.

## Clarifications

### Session 2026-12-21

- Q: How should approval work when phone lookup is unavailable? → A: The contact must write first and the administrator must approve the authenticated account ID from `pending`. Official components offer no usable lookup (updated 2026-12-22).
- Q: How is an identity change handled for a group-only member? → A: Suspend their input and sends to affected groups until verified by account ID. Verification grants no direct access.

## User Scenarios & Testing

### User Story 1 - Approve a contact (Priority: P1)

A contact writes first, the administrator finds the request and approves it under a short name.

**Why this priority**: The trust list decides who may talk.

**Independent Test**: Write from an unknown account, approve it and write again.

**Acceptance Scenarios**:

1. **Given** an unknown contact, **When** they send a message, **Then** nothing reaches an app, nothing is
   sent back and an entry without the text appears in `pending`
2. **Given** a pending contact, **When** the administrator approves it, **Then** trust applies immediately
   and the earlier message is not replayed
3. **Given** a name already used by a contact or group, **When** the administrator reuses it, **Then** the
   approval is refused

---

### User Story 2 - Start from a phone number (Priority: P1)

The administrator enters a contact's number with `+` and country code and is guided to approving the account
from `pending`.

**Why this priority**: People know each other's numbers, not their Signal account IDs.

**Independent Test**: Test a valid number, invalid numbers and approval from `pending`.

**Acceptance Scenarios**:

1. **Given** the valid number `+14155550123`, **When** the administrator runs `trust contact`, **Then**
   nothing is trusted and the CLI explains that the contact must write first and be approved from `pending`
2. **Given** a number without `+`, or written with spaces, hyphens, dots or brackets, **When** the
   administrator enters it, **Then** it is refused with an example of the correct form
3. **Given** that contact has written first, **When** the administrator approves their authenticated
   account ID from `pending`, **Then** trust applies and the first message stays discarded
4. **Given** a trusted contact whose number now belongs to someone else, **When** the new owner writes,
   **Then** they are treated as unknown

---

### User Story 3 - Stop when an identity changes (Priority: P1)

A trusted contact's identity changes and the daemon blocks both directions until the administrator verifies
it.

**Why this priority**: A changed identity can mean that someone else is now writing.

**Independent Test**: Change a test contact's identity and try each way of getting around verification.

**Acceptance Scenarios**:

1. **Given** a trusted contact, **When** their identity changes, **Then** both directions stop and the
   contact is shown as suspended
2. **Given** a suspended contact, **When** the administrator compares the new safety number and runs
   `verify`, **Then** the contact resumes
3. **Given** a suspended contact, **When** they are re-added, reconnected or their session is reset,
   **Then** the suspension remains
4. **Given** a verification for an identity that has changed again, **When** the administrator confirms it,
   **Then** the confirmation is refused as out of date

---

### User Story 4 - Review and remove trust (Priority: P2)

The administrator lists trusted contacts and removes one.

**Why this priority**: Trust must be easy to review and withdraw.

**Independent Test**: Remove a contact and send in both directions.

**Acceptance Scenarios**:

1. **Given** a trusted contact, **When** the administrator removes them, **Then** new traffic in both
   directions is denied immediately

### Edge Cases

- A contact changes their display name to match a trusted contact.
- A display name contains characters that control the terminal.
- More than 100 unknown people write.
- The identity changes between displaying and confirming the safety number.
- The country code is left out but the digits still form a valid number elsewhere. The number grants nothing.
- A person hides their phone number or does not allow others to find them by it.
- A number is written with `00` instead of `+`, or with letters or digits from another script.

## Requirements

### Functional Requirements

- **FR-001**: Every sender, chat and destination MUST be denied unless explicitly approved.
- **FR-002**: A contact MUST be identified only by their authenticated Signal account ID. Names, numbers and
  text MUST NOT grant anything.
- **FR-003**: `trust contact` MUST accept a phone number only as `+`, the country code and the remaining
  digits, with at most 15 digits, for example `+14155550123`.
- **FR-004**: Only ASCII digits may follow `+`. Refuse any other character, a missing `+` or a
  country code starting with 0. The daemon MUST NOT correct the number or guess a country.
- **FR-005**: A valid phone number MUST leave trust unchanged and MUST NOT be looked up, because the official
  Signal components cannot resolve a new number to an account ID.
- **FR-006**: Trust MUST belong to the confirmed account ID, never to the number. A number that moves to
  another account MUST grant nothing.
- **FR-007**: `trust contact` MUST accept an authenticated account ID from `pending`. After a valid number it
  MUST direct the administrator to have the contact write first, then explicitly approve that pending ID.
- **FR-008**: Phone numbers MUST NOT be logged or kept after the command ends.
- **FR-009**: Short names MUST be unique across contacts and groups, and ambiguous IDs MUST be refused.
- **FR-010**: `trust contact`, `untrust`, `verify`, `pending` and `list-contacts` (033) MUST be administrator
  commands.
  Use `verify <alias>` for contacts. In M4, spec 024 extends verification to group-only members
  by authenticated account ID without creating a contact.
- **FR-011**: Approval MUST take effect immediately and record the identity presented at that moment.
- **FR-012**: An identity change MUST suspend the contact until an administrator verifies the current
  identity.
- **FR-013**: Re-adding, reconnecting, relinking or resetting a session MUST NOT clear a suspension.
- **FR-014**: For unknown senders, only account ID, optional cleaned display name, last seen time, count and
  the authenticated phone number, when shared ([029](../029-show-sender-number/spec.md)), MUST be kept.
- **FR-015**: The pending list MUST hold at most 100 entries and remove the least recently seen first.
- **FR-016**: Pending entries MUST NOT contain message text or cause a replay on approval.
- **FR-017**: The daemon MUST NOT send replies, receipts, typing indicators or recovery messages to
  untrusted senders.
- **FR-018**: Terminal control characters MUST be made harmless in all output.

### Security and Failure Behavior

- **Requirements covered**: TR-1, TR-2, TR-5, TR-7, TR-8
- **Trust boundaries**: Everyone on Signal is untrusted until approved. The administrator's approval is the
  trust decision.
- **Denied cases**: Unknown, removed and suspended contacts are denied in both directions. Incorrectly
  written or unmatched numbers are refused. Group traffic stays denied until the separate M4 approvals.
- **Limits**: 100 pending entries and one number for each approval. Checks on unknown senders are limited so
  that a flood cannot stop trusted traffic.
- **Failure and restart**: Trust changes are complete or absent after a crash. If trust cannot be read,
  everything is denied.
- **Data handling**: Stores account IDs, short names and approved identities. Pending entries never contain
  text.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities

- **Trusted contact**: An approved account ID, a unique short name, the approved identity and whether it is
  suspended.
- **Pending sender**: An unknown account ID with an optional name, last seen time and count.

## Success Criteria

### Measurable Outcomes

- **SC-001**: 100% of direct messages from unknown, removed or suspended contacts are withheld from apps.
- **SC-002**: No prepared method other than verification ends a suspension.
- **SC-003**: An administrator can approve a pending contact in under one minute.
- **SC-004**: Unknown senders receive nothing from the daemon in any test.

## Assumptions

- The phone number format is required by the project owner (CONFIRMED, 2026-12-21).
- The official components cannot resolve a new number, so approval goes through `pending`
  (CONFIRMED by the project owner, 2026-12-22).
- Comparing the safety number at first approval is optional (CONFIRMED, TR-5).
- A mistaken first approval cannot be detected by the daemon (CONFIRMED, section 6).
