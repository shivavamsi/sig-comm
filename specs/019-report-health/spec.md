# Feature Specification: Health and Status Reporting

**Feature Branch**: `feature/019-report-health` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Show operators and apps whether sig-comm is working, what is wrong and what to do, without
exposing conversations.

**Scope check**: Part 19 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [016-accept-app-sends](../016-accept-app-sends/spec.md),
[018-handle-trust-changes](../018-handle-trust-changes/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Check the service (Priority: P1)

The operator runs one command and understands the current state.

**Why this priority**: Problems in a background service are otherwise invisible.

**Independent Test**: Create each prepared fault and read the status.

**Acceptance Scenarios**:

1. **Given** a working service, **When** the operator runs `sig-comm status`, **Then** connection,
   readiness, versions, queues and restarts are shown
2. **Given** disk encryption that is off or unknown, **When** the operator checks the status, **Then** a
   warning is shown and disappears when protection is confirmed
3. **Given** no network, **When** the operator runs the command, **Then** local status is still shown

---

### User Story 2 - Warn connected apps (Priority: P2)

An app learns that the service is degraded or has recovered.

**Why this priority**: Apps can then pause or inform their users.

**Independent Test**: Disconnect the service for more than five minutes and reconnect it.

**Acceptance Scenarios**:

1. **Given** a connected app, **When** the service degrades or recovers, **Then** the app receives the
   current health
2. **Given** a connection lost for five minutes, **When** it is still lost, **Then** a separate outage
   warning is sent

---

### User Story 3 - Know when to update (Priority: P2)

The operator is warned when the Signal components are getting old.

**Why this priority**: Outdated components can stop working.

**Independent Test**: Check with component ages of 30 and 31 days.

**Acceptance Scenarios**:

1. **Given** a pinned official release more than 30 days old, **When** the operator checks the status,
   **Then** a warning is shown
2. **Given** the same release built again, **When** the operator checks the status, **Then** its age is
   unchanged

### Edge Cases

- Restart history is missing or damaged.
- The previous stop was abrupt and has no known reason.
- The state changes repeatedly within seconds.
- An app asks for health while the daemon is blocked.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Health MUST report connection, readiness, versions, queue counts and sizes, oldest age,
  discards by reason, recovery failures, blocked chats and storage pressure.
- **FR-002**: Status MUST report start time, previous exit reason, restarts in the last 24 hours and current
  readiness.
- **FR-003**: Report unknown exits or incomplete history as `unknown`. If a start within the
  last 24 hours was evicted, the restart count is unknown until that gap ages out.
- **FR-004**: Apps MUST be notified when health degrades and recovers.
- **FR-005**: A separate warning MUST follow five minutes without a connection.
- **FR-006**: Both status and health MUST warn when the pinned libsignal release is over 30 days
  old, measured from its release date. Both MUST show the disk encryption warning for off or unknown
  and clear it when protection is confirmed.
- **FR-007**: Each caller MUST see only what applies to them. Apps MUST see only their own queue use.
- **FR-008**: Status MUST be available to configured users and administrators without message text,
  identities or pending names. Extend the 006 readiness view using the status contract.
- **FR-009**: Local inspection MUST work offline.
- **FR-010**: Repeated state changes MUST be combined so that they cannot flood an app.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: NF-5, NF-6, RS-7
- **Trust boundaries**: Configured users and apps may see service information but not information about
  people or other apps.
- **Denied cases**: Unconfigured callers receive nothing. Configured callers cannot see identities or other
  apps' use.
- **Limits**: Counters and history have fixed limits. Only the newest state is kept for an app that is not
  reading.
- **Failure and restart**: Restart history survives restarts. If it cannot be read, it is reported as
  unavailable.
- **Data handling**: Stores counts, times and reasons. It never stores text or identities.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An operator identifies the cause and next step of every prepared fault within one minute.
- **SC-002**: For each prepared degradation and recovery, a connected, reading app sees the current
  state. After a burst it sees the latest state, even if intermediate updates were combined.
- **SC-003**: No prohibited data appears in any status or health output.

## Assumptions

- Health is available locally only. There is no remote monitoring (CONFIRMED, section 2).
