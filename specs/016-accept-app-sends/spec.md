# Feature Specification: Accept Sends from Apps

**Feature Branch**: `feature/016-accept-app-sends` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let apps queue replies and notifications to their own chats without duplicates, floods or lost
results.

**Scope check**: Part 16 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [012-send-direct-messages](../012-send-direct-messages/spec.md),
[015-deliver-to-apps](../015-deliver-to-apps/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send from an app (Priority: P1)

An app sends a text to one of its chats and receives an ID and later one final result.

**Why this priority**: It completes two-way communication.

**Independent Test**: Send a reply and a new notification from a test app.

**Acceptance Scenarios**:

1. **Given** an assigned, trusted chat, **When** the app sends a text, **Then** it receives a send ID only
   after the request is saved
2. **Given** a final outcome, **When** the app is connected or reconnects, **Then** it receives one
   `delivery` event
3. **Given** a request naming several chats, **When** the app sends it, **Then** the whole request is
   refused before anything is queued

---

### User Story 2 - Repeat safely after a lost answer (Priority: P1)

An app that did not receive an answer repeats its request and does not cause a second message.

**Why this priority**: Lost answers are normal when programs restart.

**Independent Test**: Drop the answer, repeat the request and count messages at the recipient.

**Acceptance Scenarios**:

1. **Given** a request already accepted in the current scope, **When** the app repeats it with the same client ID, **Then** it
   receives the same send ID and nothing new is sent
2. **Given** a retained request, **When** the app reuses its client ID with different content, **Then**
   the daemon refuses the conflict
3. **Given** a send with an `unknown` result, **When** the app repeats the original client ID, **Then** the
   send does not start again
4. **Given** a lost reply followed by relinking and alias reuse, **When** the original request is repeated,
   **Then** it is refused without another send or disclosure of the old ID

---

### User Story 3 - Prevent flooding (Priority: P2)

Sends from all apps are paced fairly and stay within a global limit.

**Why this priority**: Bursts endanger the account and can starve other apps.

**Independent Test**: Send at and above the limits from two apps.

**Acceptance Scenarios**:

1. **Given** 30 attempts within a minute, **When** more sends are waiting, **Then** they wait and are sent
   fairly later
2. **Given** a full queue, **When** an app sends, **Then** the request is refused and accepted sends remain

### Edge Cases

- The chat's short name is reused for another contact before a request is repeated.
- A send expires while the computer sleeps.
- The quoted message was already acknowledged and deleted.
- Signal requires an action by the operator before more messages can be sent.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Each request MUST name exactly one chat. Lists, patterns and broadcasts MUST be refused.
- **FR-002**: The chat MUST be found only among the app's own assignments, and refusals MUST NOT reveal
  other assignments.
- **FR-003**: Being offline alone MUST NOT cause a refusal.
- **FR-004**: A quoted message MUST be available and belong to the same app and chat, or the request is
  refused.
- **FR-005**: Deleted text MUST NOT be recovered to build a quote. At acceptance save only the original
  author ID and message timestamp for the quote. Reject missing or ambiguous references. Use these
  fields even after inbound acknowledgement and delete them with the outgoing text.
- **FR-006**: Every request MUST carry a client ID that is unique for each logical send.
- **FR-007**: A send ID MUST be returned only after the complete request is saved.
- **FR-008**: Check the original `scope_id` against the current app and link in the acceptance
  transaction. Reject a mismatch before any lookup. Within that scope check a retained ID before resolving
  the alias again. While the request exists, refuse conflicting reuse. After content deletion return
  only the original send ID for that key. Neither case may start a second send.
- **FR-009**: Remember the mapping through completion and for 24 hours afterwards. Apps MUST NOT
  recycle IDs and may repeat a lost-response request only within 24 hours of the first attempt.
- **FR-010**: Apply the global 500-part ceiling, the disk budget and global limits of 1,000 results, counting
  unfinished sends and unacknowledged results, and 50,000 remembered client IDs. Share the last two between
  apps as in 014. Reserve space for every part and the final result before accepting any part. At any limit
  refuse new sends and evict nothing.
- **FR-011**: Sends MUST expire after 24 hours by default. Apps MAY choose a shorter positive time.
  Check expiry before each attempt. Refuse a new send while the clock is in doubt, since its lifetime
  could not be counted. The doubt MUST outlast a restart.
- **FR-012**: The default global limit MUST be 30 part attempts in a rolling 60 seconds, including
  retries, with fair turns for waiting sends.
- **FR-013**: Waiting times requested by Signal MUST be respected across restarts and never bypassed.
- **FR-014**: A challenge that needs the operator MUST be reported. Pause sends across restarts.
  After following Signal’s instructions, the administrator may confirm one attempt on `reload`.
  Use only the next eligible send, honoring expiry, rate limits and server waits. Clear the hold on
  confirmed acceptance. Otherwise stay paused and apply 012 to the attempt. Never retry uncertainty.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: OUT-1, OUT-2, OUT-3, OUT-4, OUT-7
- **Trust boundaries**: An app may send only to chats assigned to it. The daemon does not judge whether the
  content is appropriate.
- **Denied cases**: Unknown, unassigned, suspended or multiple chats, chats with an active or unknown timer,
  invalid quotes, conflicting repeats and requests above capacity are refused before queuing.
- **Limits**: 500 waiting parts, 1,000 results, 50,000 client IDs and 30 attempts per minute.
  A full queue refuses new requests and evicts
  nothing.
- **Failure and restart**: Accepted sends survive restarts. Uncertain attempts end as `unknown` under 012.
- **Data handling**: Text is stored until the final result. Client and send IDs remain for 24 hours without
  text.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **Client ID**: The app's own permanent name for one logical send.
- **Send ID**: The daemon's name for the accepted send.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 1,000 repeated requests after lost answers, no additional message is created.
- **SC-002**: The global limit is never exceeded in any 60-second period of a sustained test.
- **SC-003**: Every accepted send leads to exactly one result for the app.

## Assumptions

- Until 017 adds splitting, a text that needs more than one part is refused.
- An app that wants to send again after `unknown` uses a new client ID and accepts possible duplication
  (CONFIRMED, OUT-5).
- M2 verifies the OUT-3 retention window with an app, including a lost response, alias reuse and
  a repeat after content deletion.
