# Feature Specification: Rename a Contact

**Feature Branch**: `feature/026-rename-contact` (created by the project owner)

**Created**: 2026-12-24

**Status**: Draft

**Input**: "Try to accommodate renaming of trusted contact."

**Scope check**: Added after the 25 planned specs, see the [implementation order](../README.md).
Depends on: [009-setup-trust](../009-setup-trust/spec.md),
[018-handle-trust-changes](../018-handle-trust-changes/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Give a contact another name (Priority: P1)

The administrator changes a contact's short name and loses nothing.

**Why this priority**: The only other way, `untrust` and a new approval, discards waiting messages, unsent
messages and the encryption session.

**Independent Test**: Rename a contact with a waiting message and a queued send, restarting the daemon on
the way.

**Acceptance Scenarios**:

1. **Given** an approved contact, **When** the administrator renames them, **Then** their approval, identity
   and any suspension stay, and only the name changes
2. **Given** a waiting message and a queued send, **When** the contact is renamed and the daemon restarts,
   **Then** the app receives the message under the new name and the send goes out once
3. **Given** a name that a contact has, or a contact that does not exist, **When** the rename is asked for,
   **Then** it is refused and nothing changes
4. **Given** a settings file that gives an app the old name without the new one, **When** the rename is asked
   for, **Then** it is refused, because a restart would take the chat from that app

### Edge Cases

- The settings file cannot be read: refused.
- The daemon restarts at any step of the documented change: nothing is discarded.
- An app keeps sending to the old name after the change: refused as `denied_chat`.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: An administrator MUST be able to rename an approved contact with one command.
- **FR-002**: The rename MUST keep the approval, identity, suspension, sessions, chat assignments, waiting
  messages and queued sends.
- **FR-003**: A name is 1 to 32 lowercase letters, digits or hyphens, and no contact may already have it.
- **FR-004**: The rename MUST be refused while the settings file gives an app the old name without the new
  one, or cannot be read.
- **FR-005**: The daemon MUST NOT write the settings file.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: TR-9
- **Trust boundaries**: Only root reaches the command, as for every change of trust.
- **Denied cases**: Any other caller, an unknown, taken or malformed name, a held upgrade, a settings file as
  in FR-004.
- **Failure and restart**: One saved change. A failed save leaves the old name.
- **Data handling**: The log says that a contact was renamed, not who or what the names are.
- **Tests**: Automated tests for each scenario and refusal.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A rename discards no message and stops no send, with a restart before and after it.

## Assumptions

- Editing the settings file stays the administrator's step, as for every assignment.
- Groups are not renamed by this command. That belongs to 024 if it is wanted.
