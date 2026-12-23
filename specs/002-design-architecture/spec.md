# Feature Specification: Architecture and Threat Model

**Feature Branch**: `feature/002-design-architecture` (created by the project owner)

**Created**: 2026-12-21

**Status**: Design documented. Linux validation pending.

**Input**: Agree how sig-comm is divided, who may trust whom, and which threats each part must stop, before
code exists.

**Scope check**: Part 2 of 25 in the [implementation order](../README.md). Milestone: Foundation. Depends
on: none. Produces documents and validation scripts only.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know which part owns what (Priority: P1)

A reviewer can see each part of the system, its single responsibility and what it may depend on.

**Why this priority**: Boundaries decide where checks and limits live and are costly to move later.

**Independent Test**: Give a reviewer ten baseline requirements and ask which part owns each. Every answer
matches the document.

**Acceptance Scenarios**:

1. **Given** the architecture document, **When** a reviewer looks up any baseline requirement, **Then**
   exactly one owning part is named
2. **Given** a proposed dependency from core rules to Signal, storage, a connection, the terminal or the
   operating system, **When** the reviewer checks the rules, **Then** the document forbids it

---

### User Story 2 - See every threat and its proof (Priority: P1)

A reviewer can follow each threat to its mitigation, the test that proves it and the spec that delivers it.

**Why this priority**: Security comes first, and an unlisted threat looks handled when it is not.

**Independent Test**: Trace every risk in baseline section 6 through the threat model.

**Acceptance Scenarios**:

1. **Given** a risk listed in the baseline, **When** the reviewer looks it up, **Then** a mitigation, a
   verifying test, an owning spec and the remaining exposure are recorded
2. **Given** a threat accepted without mitigation, **When** the reviewer looks it up, **Then** the reason
   and who accepted it are recorded

---

### User Story 3 - Understand costly decisions (Priority: P2)

A future maintainer can see why each hard-to-reverse choice was made and what was rejected.

**Why this priority**: Prevents repeating old debates or undoing a choice by accident.

**Independent Test**: Pick any recorded decision and confirm that it lists options, reasons and
consequences.

**Acceptance Scenarios**:

1. **Given** a hard-to-reverse decision, **When** a maintainer opens its record, **Then** the options, the
   choice and the reasons are clear without asking the author

### Edge Cases

- A requirement seems to belong to two parts.
- A mitigation depends on the operating system and differs on Linux.
- An official Signal component cannot support a planned boundary.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The architecture MUST name every part, its single responsibility and its allowed dependencies.
- **FR-002**: Core rules MUST be independent of Signal, storage, local connections, the terminal and the
  operating system.
- **FR-003**: All behavior specific to an operating system MUST belong to one part (PF-1).
- **FR-004**: The Signal connection MUST be replaceable by a simulation for testing.
- **FR-005**: Every baseline requirement MUST map to one owning part.
- **FR-006**: The threat model MUST list assets, actors, entry points and threats, each with an identifier,
  owning spec and either a mitigation with a verifying test or explicit acceptance by the project
  owner with the reason and remaining exposure.
- **FR-007**: The threat model MUST include every risk in baseline section 6 and the exposure that remains.
- **FR-008**: Every queue, buffer, connection and wait MUST be listed with its limit and the behavior when
  it is reached.
- **FR-009**: Decision records MUST cover at least storage, concurrent work, behavior after an internal
  fault, the administrator path and message format handling.
- **FR-010**: Each decision record MUST include the options rejected and why.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: PF-1, baseline sections 3 and 6
- **Trust boundaries**: Signal's servers, message senders, group members, local apps, ordinary computer
  users, administrators and dependency authors are each described separately.
- **Denied cases**: The design refuses any path from a local app to administrator functions, stored keys or
  another app's chats.
- **Limits**: Every limit in the baseline appears once, with its owner and full-queue behavior.
- **Failure and restart**: The design states what survives a crash, sleep, power loss and network loss for
  every kind of stored data.
- **Data handling**: The documents list which data is stored, why, for how long and what must never be
  logged.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of baseline requirements have exactly one owning part.
- **SC-002**: 100% of listed threats have a mitigation with a verifying test, or a recorded acceptance.
- **SC-003**: A reviewer unfamiliar with the project can review the documents in under 60 minutes.

## Assumptions

- The baseline's confirmed decisions are fixed inputs and are not reopened here (CONFIRMED, section 9).
- If an official Signal component contradicts a requirement, work pauses for the project owner's decision.

## Verification on 2026-12-22

On macOS 27.3 (Apple Silicon), `scripts/check-traceability.sh` and
`bash scripts/tests/check-traceability-test.sh` passed. The 30 faulty changes to temporary
copies were rejected as expected, including a missing PF-1 owner and a forbidden dependency.
A ticked proof task was accepted. All eight indexed decisions include context, a decision,
alternatives and consequences.

| Criterion | Result |
| --- | --- |
| SC-001 | 59 of 59 baseline IDs have exactly one crate owner. All seven dependency rows match the contract and contain no forbidden dependency. |
| SC-002 | 17 of 17 threats name a mitigation, an owning spec, a planned test and residual exposure. Runtime proofs belong to those specs. |
| SC-003 | A fresh independent AI reviewer completed the owner-approved review in 18 seconds. This measures AI review time only. It ran before the later review fixes and was not repeated. |

The reviewer traced OUT-2, NF-6, TR-8, IN-2 and OUT-5 to `core`, SP-1, RS-6, AC-1
and NF-7 to `daemon`, and SP-2 to `store`. All seven baseline risks traced to T01–T07.
The reviewer confirmed the unofficial-client notice and the seven-crate exception.

T017 remains open. No Linux runner or accessible Docker socket was available.
The Rust gates stopped before execution because 003 creates the Cargo workspace.
