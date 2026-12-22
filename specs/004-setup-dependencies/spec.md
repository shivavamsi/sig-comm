# Feature Specification: Vetted Dependencies

**Feature Branch**: `feature/004-setup-dependencies` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Add the official Signal components and the few other libraries sig-comm needs, pinned, vetted and
checked automatically.

**Scope check**: Part 4 of 25 in the [implementation order](../README.md). Milestone: Foundation. Depends
on: [003-build-empty-project](../003-build-empty-project/spec.md). Adds only what the next specs need. Later
specs vet their own additions.

## Clarifications

### Session 2026-12-21

- Q: Which releases must wait seven days before adoption? → A: All dependency releases, including official Signal components, except reviewed security fixes.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build with official Signal components (Priority: P1)

A contributor builds the project with Signal's own library and message definitions on macOS and Linux.

**Why this priority**: Every messaging feature depends on them, so problems must surface first.

**Independent Test**: Build both platforms and run a test that encrypts and decrypts one sample message
locally.

**Acceptance Scenarios**:

1. **Given** the pinned official components, **When** the project builds on each platform, **Then** the
   build succeeds without an account or network at run time
2. **Given** the pinned message definitions, **When** a sample text message is encoded and decoded, **Then**
   the text is unchanged

---

### User Story 2 - Block unwanted dependencies (Priority: P1)

A risky, unknown or incorrectly licensed dependency is stopped before it enters the project.

**Why this priority**: Every dependency runs with access to the account's keys.

**Independent Test**: Propose one dependency for each forbidden case and confirm that each is refused.

**Acceptance Scenarios**:

1. **Given** a third-party Signal library, **When** it is proposed, **Then** the checks refuse it
2. **Given** a dependency from an unknown source, or without an exact version, **When** it is proposed,
   **Then** the checks refuse it
3. **Given** a dependency with a known vulnerability, **When** the checks run, **Then** the vulnerability is
   reported and the check fails
4. **Given** an otherwise eligible release, including an official Signal release, **When** checked just
   before and exactly seven days after publication, **Then** it fails the age check first and passes at
   the seven-day mark
5. **Given** a security fix less than seven days old, **When** adoption is requested, **Then** the age
   check blocks it until review and the exception record are complete. All other checks still apply

---

### User Story 3 - Keep Signal components current (Priority: P2)

The project owner reviews new official releases every month with a repeatable procedure.

**Why this priority**: Old clients can stop working.

**Independent Test**: Follow the procedure once for a newer release and record the result.

**Acceptance Scenarios**:

1. **Given** a newer official release, **When** the monthly review runs, **Then** changes, compatibility and
   the decision are recorded

### Edge Cases

- The official library and message definitions are from incompatible releases.
- An indirect dependency changes its license or source.
- A security fix is newer than the usual waiting period.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The project MUST use Signal's official library and message definitions, each pinned to an
  exact revision with its source recorded.
- **FR-002**: Third-party Signal clients, wrappers and libraries MUST be refused, including for testing.
- **FR-003**: All Signal cryptography MUST come from the official library (SP-5).
- **FR-004**: Every direct dependency MUST have a recorded purpose, license, maintenance status and list of
  what it brings in.
- **FR-005**: Checks MUST refuse unknown sources, inexact versions, disallowed licenses and known
  vulnerabilities.
- **FR-006**: An exception MUST name its reason and a date to revisit.
- **FR-007**: Every dependency release, including official Signal components, MUST be at least seven
  days old at adoption, measured from publication. Only a reviewed security fix with an exception
  recorded under FR-006 may bypass the age check.
- **FR-008**: The release date of the pinned Signal library MUST be recorded so that later warnings can use
  it.
- **FR-009**: A monthly review procedure for the Signal components MUST be documented and tried once.
- **FR-010**: The project's own license MUST be recorded as AGPL-3.0-only, with the full license text included.
  Dependencies whose licenses are incompatible with it MUST be refused.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: SP-5, baseline section 2
- **Trust boundaries**: Dependency authors and hosting services are untrusted until reviewed. Signal's
  official repositories are the only source of Signal code.
- **Denied cases**: Forbidden dependencies fail the checks with the rule that refused them.
- **Limits**: Only dependencies needed by a current spec are added.
- **Failure and restart**: A failed or withdrawn dependency leaves the previous pinned set usable.
- **Data handling**: No account or message data is used. Tests use generated sample data.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of prepared forbidden dependencies are refused.
- **SC-002**: 100% of direct dependencies have a complete vetting record.
- **SC-003**: Both platforms build from the pinned set with no unexplained warnings.

## Assumptions

- The project uses AGPL-3.0 and will very likely remain private (CONFIRMED by the project owner, 2026-12-21).
  License obligations are reviewed before any distribution.
- Official Signal components are not supported for outside use and may change without notice (CONFIRMED,
  section 2).
