# Feature Specification: Show a Pending Sender's Number

**Feature Branch**: `feature/029-show-sender-number` (created by the project owner)

**Created**: 2026-12-30

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: "It would be still nice to show phone number or username when available for pending contacts."

**Scope check**: One spec, from first-use feedback. Depends on
[009-setup-trust](../009-setup-trust/spec.md) and
[027-identify-pending-senders](../027-identify-pending-senders/spec.md). Changes TR-7 and 009 FR-014: a pending
entry may also keep the sender's phone number.

A number appears only when the sender shares it, and Signal
[hides it by default](https://support.signal.org/hc/en-us/articles/6712070553754). A username cannot be shown:
no message carries one, and an account ID does not lead back to it.

## User Scenarios & Testing

### User Story 1 - Recognize who is waiting (Priority: P1)

An administrator reads `pending` and sees each number available from the last checked message.

**Why this priority**: An account ID alone names nobody.

**Independent Test**: Receive from two unapproved stand-in senders, one who shares a number and one who does
not, and read `pending`.

**Acceptance Scenarios**:

1. **Given** a checked message with a valid authenticated number, **When** the administrator runs `pending`, **Then**
   the entry shows the account ID and the number
2. **Given** a checked message without a usable number, **When** `pending` runs, **Then** the entry shows the account ID
   and says `number not shared or unavailable`
3. **Given** a shown number, **When** the administrator runs `pending <account ID>`, **Then** the number
   appears beside the safety number and nothing changes
4. **Given** a sender who shares no number but writes one in the message, **When** `pending` runs, **Then** no
   number is shown

### Edge Cases

- The last checked message replaces or clears the number. A message beyond the existing limit of
  60 unknown-sender checks per minute leaves the entry unchanged.
- The entry is approved, or removed because the list is full: its number is deleted with it.
- Two accounts show the same number, for example after it changed owners: both are listed, and only the safety
  number check tells them apart.
- The number is not `+` followed by digits: it is neither shown nor kept.

## Requirements

### Functional Requirements

- **FR-001**: `pending` and `pending <account ID>` MUST show the sender's number when the sender information
  Signal authenticates carries it. Both views MUST identify the number as coming from the last checked
  message. If that message lacks a valid number, clear the previous number and show the fallback.
- **FR-002**: The number MUST NOT come from message text, a display name or a directory lookup.
- **FR-003**: The number MUST NOT decide anything. Trust, routing and sending stay bound to the account ID
  (TR-2).
- **FR-004**: The number MUST be kept only with its pending entry and deleted with it.
- **FR-005**: Finding the number MUST NOT open a stranger's message (027 FR-004).

### Security and Failure Behavior

- **Requirements covered**: TR-2, TR-7
- **Trust boundaries**: The number comes from the sender through Signal and is shown only to the administrator.
- **Denied cases**: App events, terminal messaging commands and `status` never receive it. Only the
  administrator's `pending` commands show it.
- **Limits**: At most one number for each of the 100 pending entries. Keep the existing check limit.
- **Failure and restart**: A saved entry keeps its number through a restart. An entry saved before this feature
  has none until the sender writes again. Full storage behaves as today: the stranger is not listed and their
  message is acknowledged, so that strangers cannot hold up trusted messages. The number changes nothing else
  about when a stranger's message is saved or acknowledged.
- **Data handling**: Stored with the entry. It MUST NOT appear in logs, status, events to apps or errors.
- **Tests**: Automated tests for each scenario, denied case and edge case.

## Success Criteria

### Measurable Outcomes

- **SC-001**: Every pending sender whose last checked message carries a valid authenticated number
  is listed with it. Missing numbers are shown as `number not shared or unavailable`.
- **SC-002**: After a test run, no log, status answer or app event contains a number.

## Assumptions

- Signal gives a recipient the number only when the sender shares it. The plan verifies with the official
  component which field carries it. If none does, this spec stops and returns to the owner.
- Sharing does not guarantee the number is present on every transport. Missing metadata does not prove
  which privacy setting the sender chose.
- Looking up a username that the administrator types is not part of this spec.
