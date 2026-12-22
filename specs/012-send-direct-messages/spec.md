# Feature Specification: Send Direct Messages

**Feature Branch**: `feature/012-send-direct-messages` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Send a text to one trusted contact and always report truthfully whether Signal accepted it.

**Scope check**: Part 12 of 25 in the [implementation order](../README.md). Milestone: M1 Direct messages.
Depends on: [011-receive-direct-messages](../011-receive-direct-messages/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know the result of a send (Priority: P1)

Every accepted send ends with one clear result: sent, failed or unknown.

**Why this priority**: An app must know whether to act, and a guess could cause duplicates.

**Independent Test**: Fail the connection at each step of a send and compare the result with what Signal
received.

**Acceptance Scenarios**:

1. **Given** a trusted contact, **When** a text is sent and Signal accepts it, **Then** the result is `sent`
2. **Given** a temporary failure where Signal definitely did not accept, **When** time remains, **Then** the
   daemon tries again with growing waits
3. **Given** a send that expires or is permanently refused, **When** no part has an uncertain result,
   **Then** the result is `failed` with a reason

---

### User Story 2 - Never send twice by guessing (Priority: P1)

When the answer from Signal is lost, the daemon stops and reports `unknown`.

**Why this priority**: A repeated message can trigger a repeated action.

**Independent Test**: Lose the answer halfway through a send with several parts and restart.

**Acceptance Scenarios**:

1. **Given** a lost answer from Signal, **When** the daemon notices or restarts, **Then** the result is
   `unknown`, nothing is sent again and remaining parts are skipped
2. **Given** some parts already accepted, **When** the send stops, **Then** the confirmed and total number
   of parts are reported

---

### User Story 3 - Keep other devices in step (Priority: P3)

A message sent by the daemon appears on the account's phone.

**Why this priority**: The owner can review what was sent.

**Independent Test**: Send a text and check the phone.

**Acceptance Scenarios**:

1. **Given** a successful send, **When** synchronization fails, **Then** the recipient does not receive the
   message again and the failure is recorded

### Edge Cases

- The contact is removed or their identity changes between two parts.
- The daemon stops immediately before or after handing a part to Signal.
- The chat has a disappearing-message timer.
- The send expires while the computer sleeps.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Trust and expiry MUST be checked before every attempt, including retries.
- **FR-002**: Session changes and retry state MUST be saved before each network attempt.
- **FR-003**: Only temporary failures with definite non-acceptance MUST be retried, with growing waits and
  the original message time.
- **FR-004**: Waits requested by Signal MUST be respected.
- **FR-005**: Confirmed or uncertain attempts MUST NOT be retried.
- **FR-006**: An uncertain attempt MUST stop the whole send, skip remaining parts and produce `unknown`.
- **FR-007**: `sent` MUST be used only when every required part was accepted.
- **FR-008**: `failed` MUST be used only when completion is impossible and no part is uncertain.
- **FR-009**: Every send MUST produce exactly one lasting result with its IDs, reason, confirmed parts and
  total parts.
- **FR-010**: Sending into a chat with an active or unknown disappearing-message timer MUST be refused.
- **FR-011**: Delete outgoing content with the final result. Only separately encrypted sync work
  under 010 FR-011 may remain until its own completion or expiry.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: OUT-5
- **Trust boundaries**: Signal's acceptance is the only proof of sending. It says nothing about delivery to
  or reading by the recipient.
- **Denied cases**: Untrusted or suspended contacts, groups and chats with a disappearing-message timer are
  refused.
- **Limits**: Each send has an expiry, 24 hours by default. Retries stop at expiry.
- **Failure and restart**: On restart, resume only authorized, unexpired work known to be unsent or
  definitely rejected for a temporary reason. If submission cannot be ruled out and no answer was
  recorded, stop with `unknown`.
- **Data handling**: Text is kept only until the result is final. Results contain no text.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Send**: One logical message to one chat, with one or more ordered parts.
- **Result**: The single final outcome, reason and part counts of a send.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 forced interruptions, no recipient receives a part twice because of an automatic
  retry.
- **SC-002**: 100% of accepted sends end with exactly one result.
- **SC-003**: The reported result never claims success that the simulated service did not confirm.
- **SC-004**: Before M2, record a direct exchange and sent-message sync with official apps, early idle
  memory and CPU measurements, wake recovery and the M1 evidence in baseline section 10.

## Assumptions

- Sending waits until one message in the chat shows its timer (CONFIRMED by the project owner, 2026-12-22).
- Sends are started by automated tests until apps connect in M2.
- Accepting requests from apps, queue limits and overall rate limits belong to 016.
