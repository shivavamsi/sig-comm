# Feature Specification: Build-Ready Empty Project

**Feature Branch**: `feature/003-build-empty-project` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Create an empty but complete project that builds, tests and checks itself on macOS and Linux.

**Scope check**: Part 3 of 25 in the [implementation order](../README.md). Milestone: Foundation. Depends
on: [001-setup-dev-env](../001-setup-dev-env/spec.md),
[002-design-architecture](../002-design-architecture/spec.md). Contains no Signal, storage or messaging
behavior.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build and test a fresh copy (Priority: P1)

A contributor builds the project and runs its tests from a fresh copy without extra steps.

**Why this priority**: Every later spec starts from a project that is known to work.

**Independent Test**: Copy the project to a clean folder on each platform, build it and run the tests.

**Acceptance Scenarios**:

1. **Given** a fresh copy and a ready computer, **When** the contributor builds and tests, **Then** both
   succeed without manual changes
2. **Given** the daemon and command-line programs, **When** each is started with its version option,
   **Then** it prints its version and exits successfully

---

### User Story 2 - Run every check with one command (Priority: P1)

A contributor runs one command and sees which checks passed, failed or were skipped.

**Why this priority**: The constitution requires these checks before any change is reviewed.

**Independent Test**: Introduce one formatting, lint, test and dependency problem in turn. Each must fail
the command.

**Acceptance Scenarios**:

1. **Given** a clean project, **When** the check command runs, **Then** every available check passes and is
   listed
2. **Given** a missing check tool, **When** the check command runs, **Then** the check is listed as skipped with
   its cause and the required checks do not pass
3. **Given** a failing check, **When** the check command runs, **Then** the command itself reports failure

---

### User Story 3 - Have every change checked automatically (Priority: P2)

Each proposed change is checked on macOS and Linux without anyone remembering to do it.

**Why this priority**: Prevents one platform from quietly breaking.

**Independent Test**: Propose a change that fails on one platform and confirm that it is reported.

**Acceptance Scenarios**:

1. **Given** a proposed change, **When** automated checks run, **Then** results for both platforms are shown
2. **Given** no change for a week, **When** the scheduled run starts, **Then** dependency checks run against
   current advisories

### Edge Cases

- The dependency record is out of date.
- A test passes only on one platform.
- A check tool crashes instead of reporting a result.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The project MUST contain a daemon program and a command-line program that start, report their
  version and stop cleanly.
- **FR-002**: The empty programs MUST NOT open network connections, create files or require special
  permissions.
- **FR-003**: The project structure MUST follow the approved architecture from 002.
- **FR-004**: Every project part MUST forbid memory-unsafe code and contain at least one meaningful test.
- **FR-005**: One command MUST run formatting, lint, tests, documentation and dependency checks and list
  each as passed, failed or skipped. A failed or skipped required check MUST prevent a passing result.
- **FR-006**: Shared lint settings MUST treat warnings as failures and turn off rules that demand
  documentation comments, with the reason recorded.
- **FR-007**: Release builds MUST detect arithmetic overflow.
- **FR-008**: Automated checks MUST run on macOS and Linux for every proposed change (PF-2).
- **FR-009**: Dependency checks MUST also run at least weekly without a change.
- **FR-010**: Automated checks MUST NOT need a Signal account, secrets or write access to the project.
- **FR-011**: Builds MUST fail if the recorded dependency versions would change unexpectedly.
- **FR-012**: Every published Sonar rule for the project's language MUST be listed as enforced by lint,
  checked in review or not applicable with a reason. Every rule that lint can enforce MUST be enabled.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: PF-2
- **Trust boundaries**: Proposed changes and build tools are outside input to the automated checks, which
  run with read-only access.
- **Denied cases**: A change with a failed check is reported as failed. Automated checks have no access to
  accounts or credentials.
- **Limits**: Each automated run stops after 30 minutes and is reported as failed.
- **Failure and restart**: An interrupted build or check can be repeated and gives the same result for the
  same input.
- **Data handling**: No user data exists yet. Check output contains only project information.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A fresh copy goes from download to passing checks in under 10 minutes on a ready computer.
- **SC-002**: 100% of deliberately introduced format, lint, test and dependency problems are caught.
- **SC-003**: The same commit passes on both macOS and Linux.

## Assumptions

- Sonar's rules are followed without running a Sonar server (CONFIRMED by the project owner, 2026-12-21).
- Automated checks run on the service that hosts the repository.
- Installation and service behavior are tested only on macOS (CONFIRMED, PF-2).
