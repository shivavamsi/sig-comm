# Feature Specification: macOS Service

**Feature Branch**: `feature/021-install-macos-service` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Install sig-comm as a macOS service that starts by itself, recovers from freezes and can be
removed cleanly.

**Scope check**: Part 21 of 25 in the [implementation order](../README.md). Milestone: M3 macOS service.
Depends on: [020-terminal-messaging](../020-terminal-messaging/spec.md).

## Clarifications

### Session 2026-12-21

- Q: Which Macs does v1 support? → A: macOS 27 and newer on Apple Silicon only.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Install once and forget (Priority: P1)

The administrator installs sig-comm and it runs after every restart without anyone logging in.

**Why this priority**: A relay is only useful when it is always there.

**Independent Test**: Install on a clean Mac, restart it and check the service before logging in.

**Acceptance Scenarios**:

1. **Given** a supported Mac, **When** the administrator installs sig-comm, **Then** the service starts and
   stays active through logout and user switching
2. **Given** an installed service, **When** the Mac restarts and its data volume is available, **Then** the
   service starts without a login
3. **Given** the login screen and normal user list, **When** the operator looks at them, **Then** the
   service account does not appear
4. **Given** Apple Silicon running macOS 26 or an Intel Mac, **When** installation is attempted,
   **Then** the installer reports the platform requirement before making any changes
5. **Given** Apple Silicon running macOS 27.0, **When** installation is attempted, **Then** the
   platform check passes

---

### User Story 2 - Recover from a freeze or crash (Priority: P1)

The daemon stops responding and is restarted automatically.

**Why this priority**: Nobody is watching a background service.

**Independent Test**: Freeze and kill the daemon and measure the recovery.

**Acceptance Scenarios**:

1. **Given** a daemon that makes no progress for 60 seconds while awake, **When** the watchdog notices,
   **Then** the daemon exits and is started again
2. **Given** an idle, offline or sleeping daemon, **When** time passes, **Then** the watchdog does not act
3. **Given** a daemon that stops repeatedly, **When** it is started again, **Then** starts are at least 10
   seconds apart

---

### User Story 3 - Remove it cleanly (Priority: P2)

The administrator uninstalls sig-comm and only its own parts are removed.

**Why this priority**: Removal must be safe for other apps and data.

**Independent Test**: Uninstall while keeping data, and again while deleting it.

**Acceptance Scenarios**:

1. **Given** an installed service, **When** the administrator uninstalls it, **Then** only its program,
   start settings and service account are removed
2. **Given** stored keys or messages, **When** the administrator uninstalls, **Then** they are deleted only
   after explicit confirmation and otherwise restricted to root

### Edge Cases

- An unrelated account named `_sigcomm` already exists.
- An installation path is a link or can be changed by another user.
- Disk encryption delays access to the data after a restart.
- Installation stops halfway.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Installation MUST create a hidden service account without a usable password, login shell,
  desktop session or home folder.
- **FR-002**: Installation MUST refuse an unrelated existing account and unsafe paths without changing them.
- **FR-003**: The service MUST start on installation and at every system start once the data volume is
  available, without a login.
- **FR-004**: It MUST continue through logout, user switching and app exits and be restarted after it stops.
- **FR-005**: Repeated starts MUST be at least 10 seconds apart.
- **FR-006**: An independent watchdog MUST end the daemon after 60 seconds without progress while awake.
- **FR-007**: Idle, offline and sleeping states MUST NOT trigger the watchdog.
- **FR-008**: Programs, settings and start settings MUST be changeable only by administrators.
- **FR-009**: App accounts MUST remain untouched by installation and removal.
- **FR-010**: Installation MUST add only the program, start settings, application folder and service
  account.
- **FR-011**: Removal MUST require explicit confirmation before deleting keys or queued data. Kept data MUST
  be restricted to root before the service account is removed.
- **FR-012**: Instructions MUST explain unlinking the device on the phone and possible delays caused by disk
  encryption.
- **FR-013**: The v1 service MUST support macOS 27.0 and newer on Apple Silicon only. Reject older
  systems and Intel Macs before changing accounts, files or service settings. Record the exact OS
  version and processor tested in the release evidence for 023.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: RS-1, RS-3, RS-9
- **Trust boundaries**: The administrator performs installation. The service account can change only the
  daemon's own private data.
- **Denied cases**: Installation without administrator rights, onto unsafe paths or over unrelated accounts
  is refused.
- **Limits**: One start per 10 seconds and a 60-second progress limit while awake.
- **Failure and restart**: An interrupted installation or removal can be repeated safely. A fully suspended
  daemon needs the system or operator to act.
- **Data handling**: Installation stores no message content. Private data is accessible only to the service
  account.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Service account**: The hidden macOS account that runs only the daemon.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An administrator completes installation in under 10 minutes using the guide.
- **SC-002**: After all 20 restarts the service runs once the data volume is unlocked, without
  requiring a desktop session.
- **SC-003**: All prepared main-loop stalls with a runnable watchdog lead to a restart within 90
  seconds. Sleep and network loss cause no false restart. Test full process suspension separately.
- **SC-004**: After removal with confirmed data deletion, no file or account created by sig-comm
  remains. With retention selected, only root-protected data remains.

## Assumptions

- The service account has no home folder, desktop session or user profile (CONFIRMED, section 3).
- This deployment requirement leaves macOS and Linux builds and network-free CI tests unchanged (PF-2).
