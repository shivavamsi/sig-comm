# Feature Specification: Development Environment

**Feature Branch**: `feature/001-setup-dev-env` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Give a contributor everything needed to build, check and test sig-comm on macOS or Linux.

**Scope check**: Part 1 of 25 in the [implementation order](../README.md). Milestone: Foundation. Depends
on: none. Sets up the computer only. The project and its check command arrive in 003.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Get ready from one guide (Priority: P1)

A contributor follows one setup guide on a clean computer and ends with every required tool installed at the
agreed version.

**Why this priority**: Nothing else can be built or checked without the tools.

**Independent Test**: Follow the guide on a clean macOS account and a clean Linux machine, then run the
verification.

**Acceptance Scenarios**:

1. **Given** a computer without the tools, **When** the contributor completes the guide, **Then** the
   verification reports every required tool as ready
2. **Given** a tool at the wrong version, **When** the contributor runs the verification, **Then** it names
   the tool, the version found and the version required
3. **Given** a tool that is not reachable from the command line, **When** the contributor runs the
   verification, **Then** it reports the tool as missing and points to the matching guide step

---

### User Story 2 - See editor and code quality findings (Priority: P2)

A contributor sees JetBrains inspections for the files they change and knows which Sonar rules the code must
follow.

**Why this priority**: The constitution requires both after every code change.

**Independent Test**: Inspect a sample file with a known problem, then find the matching Sonar rule from the
guide.

**Acceptance Scenarios**:

1. **Given** a file with a known problem, **When** JetBrains inspections run on it, **Then** the problem is
   reported with its location
2. **Given** a contributor without a Sonar account or server, **When** they follow the guide, **Then** they
   can find every Sonar rule that applies and how it is checked

### Edge Cases

- A tool is installed but its folder is missing from the command search path.
- The computer has a newer version than the agreed one.
- There is no internet connection while verifying tools that are already installed.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The project MUST define one agreed version of the language toolchain, used by contributors and
  automated checks alike.
- **FR-002**: The project MUST provide one setup guide covering macOS and Linux, including the build tools
  the official Signal library needs.
- **FR-003**: The project MUST provide one verification command that reports each tool as ready, missing,
  at the wrong version or not checked on timeout. Verification MUST work offline.
- **FR-004**: The verification MUST only read. It MUST NOT install, update or change anything.
- **FR-005**: The guide MUST ask for the contributor's action before each installation and state what it
  changes on the computer.
- **FR-006**: The guide MUST explain how to run JetBrains inspections on changed files, including through a
  connected agent.
- **FR-007**: The guide MUST link to Sonar's published rules for the project's language and explain how they
  are checked. A Sonar server, cloud service or account MUST NOT be required.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: Constitution, "After Every Code Change" and "Toolchain"
- **Trust boundaries**: Tool downloads come from outside. Only official distribution sources named in the
  guide are trusted.
- **Denied cases**: Unofficial download sources and unpinned tool versions are not accepted by the guide or
  the verification.
- **Limits**: The verification finishes within 60 seconds. A tool that does not answer in time is reported
  as not checked.
- **Failure and restart**: An interrupted setup can be resumed by following the guide again. The
  verification always shows the current state.
- **Data handling**: No Signal account, message or credential is needed or stored. Output is limited to
  tool names, versions, check outcomes and corrective guide steps.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A new contributor is ready to build within 60 minutes, excluding download time.
- **SC-002**: The verification correctly reports all four outcomes in a prepared offline test set,
  including a tool that never responds.
- **SC-003**: Running the verification changes zero files outside its own output.

## Assumptions

- Code follows Sonar's rules without running a Sonar server (CONFIRMED by the project owner, 2026-12-21).
- Contributors use macOS or Linux. Windows is deferred (CONFIRMED, PF-1).
- Contributors have permission to install software on their computer.
