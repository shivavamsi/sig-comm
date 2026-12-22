# Feature Specification: Administrator Control and Safe Startup

**Feature Branch**: `feature/006-setup-privileges` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let only an administrator control sig-comm, and keep the daemon running in a safe, explainable
state when it cannot work.

**Scope check**: Part 6 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [005-setup-storage](../005-setup-storage/spec.md). Defines who may control the daemon. Creating
the service account belongs to 021.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Control the daemon as administrator (Priority: P1)

An administrator runs a control command and the daemon verifies who is asking before doing anything.

**Why this priority**: Linking and trust decisions must never be available to an app or ordinary user.

**Independent Test**: Run every administrator command as an administrator, an ordinary user and an app
account.

**Acceptance Scenarios**:

1. **Given** an administrator, **When** they run an administrator command, **Then** the daemon carries it
   out and reports the result
2. **Given** an ordinary user or an app account, **When** it attempts an administrator command, **Then** the
   daemon refuses and changes nothing
3. **Given** a program that contacts the control path directly, **When** it claims to be an administrator,
   **Then** the daemon relies on the operating system's answer and refuses

---

### User Story 2 - Understand why it is not working (Priority: P1)

When settings or stored data are unusable, the daemon stays up, stops messaging and says how to recover.

**Why this priority**: Repeated crashes would hide the cause and could damage data.

**Independent Test**: Start with invalid settings and unreadable data, then repair each.

**Acceptance Scenarios**:

1. **Given** invalid settings at startup, **When** the administrator checks the status, **Then** it shows a
   blocked state, a safe reason and the recovery step
2. **Given** a blocked daemon, **When** the administrator repairs the cause, **Then** the daemon checks
   again and resumes without losing data

---

### User Story 3 - Change settings safely (Priority: P2)

An administrator reloads changed settings without a restart.

**Why this priority**: A mistake in a file must not take down a working service.

**Independent Test**: Reload one valid and one invalid change.

**Acceptance Scenarios**:

1. **Given** a valid change, **When** the administrator reloads, **Then** the whole change applies
2. **Given** a change containing one error, **When** the administrator reloads, **Then** nothing changes and
   the error is explained

### Edge Cases

- The settings file can be changed by someone who is not an administrator.
- The control connection stays open without sending anything.
- An administrator command arrives while the daemon is stopping.
- The daemon cannot determine who is calling.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Administrator commands MUST use a control path separate from the one apps use.
- **FR-002**: The daemon MUST accept control requests only when the operating system reports the
  caller's effective UID as root. Membership in an administrator group alone is insufficient.
- **FR-003**: No app request MUST be able to reach an administrator function.
- **FR-004**: Settings, programs and app assignments MUST be changeable only by an administrator. Settings
  with weaker protection MUST be refused.
- **FR-005**: Settings MUST be validated completely before use. Unknown or conflicting entries MUST be
  refused.
- **FR-006**: `sig-comm reload` MUST apply all of a valid change or none of an invalid one.
- **FR-007**: `sig-comm status` MUST show readiness, blocked reasons, recovery steps and storage warnings
  without message content or identities. This is the minimal root view. Spec 019 extends it.
- **FR-008**: If unlinked, misconfigured or unable to open its data, the daemon MUST stay running in a
  blocked state with messaging stopped (RS-6).
- **FR-009**: An unidentified caller MUST receive no diagnostics. If configured users cannot be
  validated, only a separately authenticated root caller may inspect the fault.
- **FR-010**: The daemon MUST NOT offer remote control or send usage data.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: RS-6, baseline section 3
- **Trust boundaries**: Apps and ordinary users are untrusted. The operating system's caller identity is
  trusted. A compromised administrator is outside this protection.
- **Denied cases**: Every non-administrator control request, weakly protected settings and invalid reloads
  are refused without side effects.
- **Limits**: Control connections, request size and waiting time are limited. Excess connections are
  refused. The 64-slot state queue MUST refuse new work immediately when full without losing admitted work.
- **Failure and restart**: A command interrupted before completion has either applied fully or not at all,
  and an administrator can check the resulting state without exposing identities in `status`.
- **Data handling**: Settings contain app names, account numbers of local users, chat assignments and
  limits. They contain no keys or messages.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Administrator command**: A control request accepted only from an administrator.
- **Blocked state**: The daemon is running, messaging is stopped, and a reason and recovery step are
  available.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of administrator commands are refused for ordinary users and app accounts.
- **SC-002**: Every prepared startup fault leads to a blocked state with a recovery step, with no restart
  loop and no data erased.
- **SC-003**: An administrator can identify the cause of each prepared fault from `status` within one
  minute.

## Assumptions

- Until 021 installs the service, the daemon is started by hand for testing.
- Ordinary configured users gain access to `status` when apps are configured in 014.
