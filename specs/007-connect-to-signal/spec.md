# Feature Specification: Signal Connection

**Feature Branch**: `feature/007-connect-to-signal` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Connect securely to Signal and recover by itself after sleep, network loss or a wrong clock.

**Scope check**: Part 7 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [005-setup-storage](../005-setup-storage/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Stay connected (Priority: P1)

The operator starts the daemon and it connects without attention, and connects again after an interruption.

**Why this priority**: No message can move without a connection.

**Independent Test**: Interrupt and restore the network repeatedly and measure the time to reconnect.

**Acceptance Scenarios**:

1. **Given** an authorized link, valid clock, reachable Signal and no requested wait, **When** the daemon
   starts, **Then** it connects within 30 seconds
2. **Given** a lost connection, **When** the network returns, **Then** the daemon connects again within 30
   seconds, unless Signal asked it to wait longer
3. **Given** a computer that was asleep, **When** it wakes, **Then** the daemon checks its connection
   within five awake seconds

---

### User Story 2 - Wait safely when conditions are wrong (Priority: P1)

With no network or a wrong clock, the daemon keeps running and never weakens its security checks.

**Why this priority**: Shortcuts here would expose the account.

**Independent Test**: Test with no network, a wrong clock and an invalid server certificate.

**Acceptance Scenarios**:

1. **Given** a server with an invalid certificate, **When** the daemon connects, **Then** the connection is
   refused every time
2. **Given** an uncertain clock, **When** time-dependent work is waiting, **Then** it stays paused until the
   clock is valid and is checked again before resuming

---

### User Story 3 - Stop cleanly (Priority: P2)

The operator stops the daemon and it finishes quickly without losing saved work.

**Why this priority**: Restarts and upgrades depend on it.

**Independent Test**: Stop the daemon while connecting, connected, idle and waiting.

**Acceptance Scenarios**:

1. **Given** a daemon in any state, **When** it is asked to stop, **Then** it accepts no new work and exits
   within five seconds

### Edge Cases

- The network appears available but Signal cannot be reached.
- The connection fails repeatedly right after succeeding.
- Signal asks for a delay longer than the normal retry limit.
- The clock jumps forwards or backwards while connected.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The daemon MUST connect only through the official Signal components and verify the server on
  every connection.
- **FR-002**: There MUST be no option to disable server verification.
- **FR-003**: Reconnection MUST use randomized waits growing from 1 to 60 seconds.
- **FR-004**: Waits MUST reset when connectivity returns, but a delay requested by Signal MUST always be
  respected, including after a restart.
- **FR-005**: The connection MUST be checked within five awake seconds of wake or network restoration,
  including after short sleeps. This time counts toward the 30-second connection target.
- **FR-006**: Time asleep MUST count towards message age and expiry.
- **FR-007**: Loss of the network alone MUST NOT stop the daemon or its local functions.
- **FR-008**: When the clock is uncertain, time-dependent work MUST pause. Expiry and permission MUST be
  checked again before it resumes.
- **FR-009**: A stop request MUST stop admission of new work, preserve committed state and end the
  daemon within five seconds.
- **FR-010**: The connection MUST be replaceable by a simulation that can delay, drop, reorder and fail
  traffic.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: RS-2, SL-1, NF-4
- **Trust boundaries**: The network is untrusted. Signal's servers are trusted only after verification, and
  everything received is still checked.
- **Denied cases**: Unverified servers and any attempt to turn off verification are refused.
- **Limits**: One active account connection, bounded incoming and outgoing buffers and a time limit on every
  network wait. Pending envelopes across transport and daemon MUST stay within 64 envelopes and 4 MB.
  Pause intake or disconnect without acknowledging unsaved work before exceeding either limit.
- **Failure and restart**: Connection loss changes no stored message. Restart begins a new connection and
  keeps any delay requested by Signal.
- **Data handling**: Keep connection state in memory. Save only requested delays and the last trusted time.
  Logs record connection events without addresses, credentials or raw traffic.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: The initial launch and all 200 simulated restorations connect within 30 seconds under
  the conditions in NF-4. Test server-requested waits separately and verify no early attempt.
- **SC-002**: 100% of connections to a server with an invalid certificate are refused.
- **SC-003**: 100% of stop requests complete within five seconds.
- **SC-004**: The daemon uses no measurable busy waiting during a one-hour outage.

## Assumptions

- Connections for a real linked account are verified in 008, because no account exists yet.
- The daemon does not keep the computer awake (CONFIRMED, section 5).
