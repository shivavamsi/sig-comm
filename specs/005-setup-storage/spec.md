# Feature Specification: Durable Private Storage

**Feature Branch**: `feature/005-setup-storage` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Keep sig-comm's keys, queues and records safe through crashes and power loss, private to the
daemon and within a fixed disk budget.

**Scope check**: Part 5 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [004-setup-dependencies](../004-setup-dependencies/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Survive a crash (Priority: P1)

The operator loses power or the daemon is killed, and everything it had confirmed is still there.

**Why this priority**: Every later promise about messages rests on this.

**Independent Test**: Kill the daemon before and after each save, restart it and compare what was confirmed
with what is stored.

**Acceptance Scenarios**:

1. **Given** a confirmed save, **When** the daemon is killed immediately afterwards, **Then** the saved data
   is present after restart
2. **Given** a save that had not been confirmed, **When** the daemon is killed, **Then** either all of that
   change is present or none of it
3. **Given** a disk that refuses to finish a save, **When** the daemon saves, **Then** it reports failure
   and never claims success

---

### User Story 2 - Keep private data private (Priority: P1)

No other ordinary user of the computer can read the daemon's stored data, and logs never contain message
content.

**Why this priority**: The store holds the account's keys.

**Independent Test**: Try to read every created file from another account and search all logs for known test
values.

**Acceptance Scenarios**:

1. **Given** stored data, **When** another ordinary user tries to read it, **Then** access is refused
2. **Given** normal and failing operations with known test values, **When** the logs are searched, **Then**
   no body, identity, key or credential appears
3. **Given** disk encryption that is off or cannot be determined, **When** the daemon checks it, **Then** a
   warning is recorded and operation continues

---

### User Story 3 - Stay within the disk budget (Priority: P2)

The administrator sets how much disk space sig-comm may use and it never uses more.

**Why this priority**: A small computer must not fill up because of a message flood.

**Independent Test**: Fill the store to its limit and confirm that new work is refused while existing work
can finish.

**Acceptance Scenarios**:

1. **Given** the default budget, **When** the administrator raises it, **Then** the new budget applies
2. **Given** current use close to the budget, **When** the administrator lowers it below use plus reserved
   space, **Then** the change is refused and the old budget stays active
3. **Given** a full budget, **When** new work arrives, **Then** it is refused before anything is stored and
   existing work can still be completed

### Edge Cases

- A second daemon starts while the first is running.
- The storage path contains a link or an unexpected file.
- The stored data is damaged or was written by a newer version.
- The disk is full although the budget is not.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A save MUST be confirmed only after the data has been fully written to the disk.
- **FR-002**: Related changes MUST be saved together or not at all.
- **FR-003**: Only one daemon MUST be able to use the store. A second one MUST exit without affecting the
  first.
- **FR-004**: The daemon MUST NOT follow links or replace unexpected files when opening its storage.
- **FR-005**: Data folders and files, including temporary ones, MUST be accessible only to the daemon's
  account (NF-7).
- **FR-006**: Damaged or unreadable data MUST NOT be erased, replaced or initialized over.
- **FR-007**: The data budget MUST default to 50 MB, be set by the administrator and include every kind of
  stored data and temporary writes.
- **FR-008**: Space MUST be reserved for completing work that was already accepted.
- **FR-009**: Every stored collection MUST have a limit.
- **FR-010**: Logs MUST be limited to 10 MB in total, separately from the data budget.
- **FR-011**: Logs MUST NOT contain bodies, contact or group identities, credentials, keys, linking codes or
  raw traffic.
- **FR-012**: The daemon MUST detect whether disk encryption is on, off or unknown, and warn for off and
  unknown without stopping.
- **FR-013**: Inbound content MUST be deleted on acknowledgement or discard, and outbound content
  on the final outcome. Documentation MUST state that deletion cannot guarantee forensic erasure.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: RS-4, RS-5, NF-7, NF-8
- **Trust boundaries**: Other computer users and their programs are untrusted. Administrators and the
  daemon's own account are trusted.
- **Denied cases**: Access by other users, a second daemon, linked or unexpected paths, and budgets below
  current use plus reserved space are refused.
- **Limits**: 50 MB of data by default and 10 MB of logs. New work is refused at the limit and accepted work
  is never evicted.
- **Failure and restart**: Unfinished changes disappear and confirmed changes remain after a crash or power
  loss, assuming the disk itself works.
- **Data handling**: Stores keys, sessions, queues and duplicate records for later specs. Nothing leaves the
  computer.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Data budget**: The administrator's limit for all stored data, with the space reserved to finish accepted
  work.
- **Store owner**: The single running daemon allowed to change the stored data.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 forced stops around saves, no confirmed data is lost and no partial change is found.
- **SC-002**: 100% of access attempts from another ordinary account are refused.
- **SC-003**: Stored data never exceeds the active budget during a sustained overload test.
- **SC-004**: No known test value from a prohibited category appears in any log.

## Assumptions

- The disk honors requests to finish writing (CONFIRMED, RS-4).
- The amount of reserved space is set during planning and measured again in 023.
