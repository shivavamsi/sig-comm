# Feature Specification: Service Release Verification

**Feature Branch**: `feature/023-verify-service-release` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Prove that the installed service meets its speed, memory and reliability promises before it is
relied upon.

**Scope check**: Part 23 of 25 in the [implementation order](../README.md). Milestone: M3 macOS service.
Depends on: [022-upgrade-safely](../022-upgrade-safely/spec.md). Adds measurements and evidence. Problems
found are fixed in the spec that owns the behavior.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Prove that it is lightweight (Priority: P1)

The project owner sees measured memory, processor and speed results for a release.

**Why this priority**: Lightweight operation is a main reason for this project.

**Independent Test**: Repeat the documented measurements on the same Mac and compare results.

**Acceptance Scenarios**:

1. **Given** a release build with one linked account and one idle app, **When** it is measured for ten
   minutes, **Then** memory and processor use are within the budgets
2. **Given** 1,000 direct sends of 1 KiB under controlled conditions, **When** they are measured, **Then**
   the 99th percentile is below 50 ms from complete request to encrypted transport write

---

### User Story 2 - Prove that it lasts (Priority: P1)

The service runs for seven days with normal use and interruptions.

**Why this priority**: Slow leaks and rare faults appear only over time.

**Independent Test**: Run the service for seven days with a recorded schedule of traffic and outages.

**Acceptance Scenarios**:

1. **Given** an installed service, **When** it runs for seven days, **Then** no accepted message is lost and
   memory use does not keep growing
2. **Given** a restart, sleep, clock error, disk failure and network outage, **When** each occurs during
   verification, **Then** the service recovers as specified

---

### User Story 3 - Decide on the release (Priority: P2)

The project owner reviews one record and accepts or rejects the release.

**Why this priority**: A decision needs complete evidence.

**Independent Test**: Review the record without asking its author.

**Acceptance Scenarios**:

1. **Given** the completed record, **When** a requirement was missed, **Then** it is shown as missed with
   its owner and the release is not accepted

### Edge Cases

- A result is close to its budget and varies between runs.
- The test account is limited or suspended by Signal.
- The computer updates its operating system during the seven days.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Peak idle memory MUST be at most 30 MB, with a target of 15 MB, measured each second for ten
  minutes after warm-up.
- **FR-002**: Average processor use MUST be below 0.5% of one core in the same period, without busy waiting.
- **FR-003**: The 99th percentile for at least 1,000 single-part direct sends of 1 KiB MUST be
  below 50 ms under NF-3. Include durable acceptance and exclude recipient delivery time.
- **FR-004**: Measurements MUST record hardware, system, build and dependency versions, account size,
  workload and results.
- **FR-005**: Results from a controlled connection and from Signal itself MUST be reported separately.
- **FR-006**: The service MUST complete a seven-day run with intermittent traffic and outages.
- **FR-007**: The storage budget and reserved space MUST be verified under load.
- **FR-008**: Every M3 behavior and applicable failure case in baseline section 8 MUST have recorded
  evidence.
- **FR-009**: Automated tests MUST NOT be presented as proof of compatibility with official Signal apps.
- **FR-010**: A missed budget MUST be reported and may change only by an explicit decision of the project
  owner.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: NF-1, NF-2, NF-3
- **Trust boundaries**: Verification uses a test account and consenting contacts. Evidence is reviewed by
  the project owner.
- **Denied cases**: A release with missing evidence or a missed requirement is not accepted.
- **Limits**: The budgets above, plus the active data budget (50 MB by default) and a separate 10 MB
  log limit. Exercise the default and a valid changed budget.
- **Failure and restart**: An interrupted measurement is discarded and repeated. An interrupted seven-day
  run starts again.
- **Data handling**: Evidence contains measurements and versions, never message text, identities or keys.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of M3 requirements have recorded evidence.
- **SC-002**: All three performance budgets pass in three consecutive runs.
- **SC-003**: The seven-day run ends with zero lost accepted messages and zero duplicate automatic sends.

## Assumptions

- Verification stays within Signal's limits and uses only personal, low-volume traffic.
- Signal does not officially support unofficial clients, so account suspension remains a risk (CONFIRMED,
  section 2).
