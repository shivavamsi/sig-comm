# Feature Specification: Safe Upgrades

**Feature Branch**: `feature/022-upgrade-safely` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Upgrade sig-comm with one administrator operation that either works or returns to the previous
version.

**Scope check**: Part 22 of 25 in the [implementation order](../README.md). Milestone: M3 macOS service.
Depends on: [021-install-macos-service](../021-install-macos-service/spec.md).

## Clarifications

### Session 2026-12-21

- Q: How are upgrades initiated? → A: Manual upgrades only. Warn locally when the pinned libsignal release is over 30 days old.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Upgrade in one step (Priority: P1)

The administrator runs one operation and the new version continues with existing trust and messages.

**Why this priority**: Regular updates are required to stay compatible with Signal.

**Independent Test**: Upgrade an installation with waiting work and compare its state.

**Acceptance Scenarios**:

1. **Given** a compatible new version, **When** the administrator upgrades, **Then** the old service stops,
   the new one starts and traffic resumes after a readiness check
2. **Given** waiting messages and trusted contacts, **When** the upgrade completes, **Then** they are
   unchanged
3. **Given** the pinned libsignal release reaches 30 days old, **When** it passes that threshold,
   **Then** `status` and `health` warn locally without checking for releases, downloading an update,
   installing software or restarting the service

---

### User Story 2 - Return after a failure (Priority: P1)

A new version does not become ready and the previous one is restored.

**Why this priority**: A failed update must not end the relay.

**Independent Test**: Make each upgrade step fail once.

**Acceptance Scenarios**:

1. **Given** a new version that does not become ready, **When** the check fails, **Then** the previous
   program and compatible data are restored before traffic resumes
2. **Given** a saved `traffic allowed` decision, **When** a failure occurs even before the first
   message, **Then** old session data is never restored

---

### User Story 3 - Refuse an unsafe upgrade (Priority: P2)

The administrator is told in advance when an upgrade cannot be undone safely.

**Why this priority**: Restoring old encryption state can break conversations.

**Independent Test**: Try an upgrade without a safe way back.

**Acceptance Scenarios**:

1. **Given** an upgrade without a safe way back, **When** the administrator starts it, **Then** it is
   refused and nothing changes

### Edge Cases

- The computer loses power during the upgrade.
- There is not enough disk space for a safe way back.
- The new program is damaged or not from the expected source.
- The administrator selects an older version.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: One administrator operation MUST run preflight checks, stop the old service only if
  they pass, install the new version and restart.
- **FR-002**: Compatibility and available space MUST be checked before anything is changed.
- **FR-003**: The new program's integrity MUST be verified before installation.
- **FR-004**: Verify readiness, durably save `traffic allowed`, then enable traffic in that order.
- **FR-005**: If installation or readiness fails before `traffic allowed` is saved, restore the previous
  program and compatible state before resuming traffic.
- **FR-006**: An upgrade without a safe way back MUST be refused.
- **FR-007**: Once `traffic allowed` is saved, recover forward only, even before the first message.
- **FR-008**: An interrupted upgrade MUST be recognized at the next start and completed or undone safely.
- **FR-009**: The operation MUST report the old version, new version and outcome.
- **FR-010**: Only an explicit administrator action may initiate an upgrade. The installed software
  MUST NOT automatically check for new releases, download updates or initiate installation. The
  local age warning in 019 MUST NOT start an upgrade. Recovery of an administrator-started upgrade
  under FR-008 remains automatic.

- **FR-011**: While an upgrade is unfinished and `traffic allowed` is not saved, every start of the daemon MUST
  stay without traffic, including a restart by the operating system.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: RS-8
- **Trust boundaries**: Only an administrator may upgrade. New program files are untrusted until verified.
- **Denied cases**: Unverified, incompatible or irreversible upgrades and non-administrator callers are
  refused without changes.
- **Limits**: The readiness check has a time limit. When it is exceeded, the upgrade is undone.
- **Failure and restart**: After an interruption, exactly one compatible version runs with its matching
  data.
- **Data handling**: A temporary copy needed for the way back is as private as the original and removed once
  no longer safe or needed.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Every prepared failure before saving `traffic allowed` leaves the previous version working
  without losing accepted work. After that save, SC-003 applies.
- **SC-002**: A successful upgrade interrupts messaging for less than two minutes.
- **SC-003**: No test restores old session data after `traffic allowed` is saved.

## Assumptions

- Spec 019 computes the warning from the pinned release date recorded in 004 (NF-6).
