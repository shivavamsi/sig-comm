# Feature Specification: Note to Self

**Feature Branch**: `feature/032-note-to-self` (created by the project owner)

**Created**: 2026-12-30

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: "Unable to message self number": a note sent from the account's number to itself appears nowhere,
not even in `pending`.

**Scope check**: One spec, from first-use feedback. Depends on
[030-show-own-messages](../030-show-own-messages/spec.md) and
[009-setup-trust](../009-setup-trust/spec.md).

Note to Self is Signal's chat of an account with itself. sig-comm never offers its own account for approval, so
notes are ignored today.

## Clarifications

- Removing Note to Self only removes sig-comm access to that chat. The account itself cannot be blocked.
- After approval, write a new note on the phone with disappearing messages off. The first note
  before approval only creates the pending entry.

## User Scenarios & Testing

### User Story 1 - Approve Note to Self (Priority: P1)

The administrator writes a note on the phone, finds it in `pending` and approves it like a contact.

**Why this priority**: Nothing may be delivered from a chat nobody approved.

**Independent Test**: Copy in a note from the stand-in phone, then run `pending`, approve it and list contacts.

**Acceptance Scenarios**:

1. **Given** Note to Self is not approved, **When** a note arrives, **Then** nothing is delivered, saved as
   text or counted as discarded, and `pending` lists it as your own account
2. **Given** that entry, **When** the administrator approves it with a name, **Then** the confirmation says it
   is your own account, and the contact list marks it as Note to Self
3. **Given** an approved self chat and a queued own message to another contact, **When** the administrator
   removes the self chat, **Then** that message remains deliverable and group traffic and device sync continue

### User Story 2 - Use your notes from apps and the terminal (Priority: P1)

A note typed on the phone reaches the assigned apps, and a reply appears in Note to Self.

**Why this priority**: It is how you reach your own app from your phone.

**Independent Test**: Assign the chat to one app, copy in a note and send a reply.

**Acceptance Scenarios**:

1. **Given** an approved, assigned Note to Self, **When** you write a note on another device, **Then** each
   connected, assigned app with delivery of your own messages enabled receives it once, including `terminal`
2. **Given** the same, **When** an app or the terminal sends to it, **Then** the phone shows the text in Note to
   Self
3. **Given** a reply sent by sig-comm, **When** anything is received afterwards, **Then** the reply never comes
   back as an event
4. **Given** a newly approved and assigned self chat, **When** you send before a new note establishes
   the timer, **Then** sig-comm refuses with `timer_unknown`. A fresh phone note showing that disappearing
   messages are off allows a new send

### Edge Cases

- sig-comm is linked to another account: the approval does not carry over (AC-2).
- Note to Self has a disappearing-message timer: nothing is delivered, and sending is refused.
- `untrust` removes only Note to Self access. A new note can appear in `pending` for reapproval.
- `trust contact` with the account's own number: explained as for any number, approve from `pending`.

## Requirements

### Functional Requirements

- **FR-001**: Note to Self MUST be denied until an administrator approves it (TR-1).
- **FR-002**: After a note arrives for an unapproved Note to Self, `pending` MUST list it as your own account.
- **FR-003**: It MUST be approved, assigned, renamed, listed and removed as a contact is. No safety number
  comparison is asked, because both ends are one account.
  Removing Note to Self MUST discard waiting notes and stop unsent replies for that chat only.
  sig-comm MUST NOT block its own account, revoke its group membership, pause group sends or
  remove sessions used by other devices. Other chats and their sync copies MUST continue.
- **FR-004**: Once approved, notes written on your other devices MUST reach connected, assigned apps with
  delivery of your own messages enabled, marked as yours (030 FR-002). Delivery is enabled by default for
  each app, including `terminal`, and follows the per-app setting in 030 FR-008.
- **FR-005**: A send to it MUST appear in Note to Self on your devices and follow the send limits of a contact.
  sig-comm MUST learn the disappearing-message timer from a new note after approval. It MUST refuse
  sends until the timer is known to be off (IN-6).
- **FR-006**: A message sig-comm sent MUST NOT come back as an event (030 FR-003).

### Security and Failure Behavior

- **Requirements covered**: TR-1, TR-2, TR-5, TR-6, IN-5, IN-6, OUT-7
- **Trust boundaries**: Whoever can write on your account from the phone or a linked device can give text to
  the assigned apps.
- **Denied cases**: An app not assigned to the chat, and any use before approval.
- **Limits**: Note to Self shares the global limit of 30 outbound part attempts per rolling minute,
  including retries (OUT-7). Incoming notes are exempt from the per-sender limit (030 FR-007).
- **Failure and restart**: Use the existing send rules (OUT-5). An uncertain send is `unknown` and is not repeated.
- **Data handling**: As for a contact. Logs never contain the note or the account ID.
- **Tests**: Automated tests for each scenario, denied case and edge case.

## Success Criteria

### Measurable Outcomes

- **SC-001**: A note written on the phone reaches each assigned, connected app with delivery of your own
  messages enabled once.
- **SC-002**: No reply sent by sig-comm causes another event.

## Assumptions

- A linked device receives each note as a copy of a sent message and can send one back. The plan verifies this
  with the official components.
