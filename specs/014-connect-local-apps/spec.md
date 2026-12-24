# Feature Specification: App Connections and Chat Assignment

**Feature Branch**: `feature/014-connect-local-apps` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let configured local apps connect securely, isolated from each other, with every chat assigned to
exactly one app.

**Scope check**: Part 14 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [006-setup-privileges](../006-setup-privileges/spec.md),
[009-setup-trust](../009-setup-trust/spec.md),
[013-define-message-contract](../013-define-message-contract/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Connect as the right app (Priority: P1)

A configured app connects from the computer account set for it. Another account cannot be it.

**Why this priority**: A program must not reach the chats of an app set up for another account.

**Independent Test**: Connect with the correct and wrong accounts, and as two apps that share an
administrator's login.

**Acceptance Scenarios**:

1. **Given** an app running under its assigned account, **When** it introduces itself, **Then** it is
   accepted
2. **Given** a caller that claims an app of another account, **When** it introduces itself, **Then** it is
   refused
3. **Given** an app that is already connected, **When** a second connection introduces itself, **Then** the
   second is refused and the first continues
4. **Given** two apps set up for one account, **When** each introduces itself, **Then** each is accepted
   and gets only its own chats

---

### User Story 2 - Assign each chat to one app (Priority: P1)

The administrator assigns trusted chats to apps, and each app sees only its own.

**Why this priority**: Two owners of one conversation would cause leaks and conflicting replies.

**Independent Test**: Assign chats to two apps and test access across them.

**Acceptance Scenarios**:

1. **Given** a chat assigned to one app, **When** another app uses it, **Then** it is refused without
   learning who owns the chat
2. **Given** a chat with no assignment, **When** a message arrives, **Then** no app receives it
3. **Given** a chat assigned to two apps, **When** the administrator reloads the settings, **Then** the
   change is refused
4. **Given** a replacement account with the same name and UID, **When** it connects after restart,
   **Then** it cannot access the previous app’s work

---

### User Story 3 - Contain a slow app (Priority: P2)

An app that stops reading is disconnected without affecting others or losing saved messages.

**Why this priority**: One faulty app must not stop the relay.

**Independent Test**: Stop one reader while another receives prepared frames. Verify live replay in 015.

**Acceptance Scenarios**:

1. **Given** an app that stops reading, **When** its buffer is full, **Then** it is disconnected, its saved
   events remain and other apps continue

### Edge Cases

- Two apps are configured with the same computer account.
- An app's computer account is removed or changed while it is connected.
- A program tries to replace the connection point with its own.
- The connection point is left behind after a crash.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Each app MUST be set up with one computer account. It MAY be a person's, an administrator's
  included, and apps MAY share it. Root, service and unknown accounts MUST be refused when settings are
  checked.
- **FR-002**: The caller's account MUST be obtained from the operating system and match the claimed app
  before `hello` succeeds.
- **FR-003**: Each app MUST have at most one active connection, and a second MUST NOT displace the first.
- **FR-004**: Only configured users, administrators and the service account MUST be able to reach the
  connection point.
- **FR-005**: Apps MUST NOT be able to replace the connection point or access private storage.
- **FR-006**: Client programs MUST verify that they reached the daemon before sending content.
- **FR-007**: Each enabled chat MUST be assigned to exactly one app. Conflicts MUST be refused and
  unassigned chats disabled.
- **FR-008**: A chat assignment MUST require a trusted chat and grant nothing to its members beyond that
  chat.
- **FR-009**: Removing or changing an app's account MUST end affected connections and assignments before
  further requests are accepted.
- **FR-010**: Outstanding events, results and client IDs MUST stay with the original app and link.
  Keep the same scope on restart or an unchanged reload. Replace it on relink, app removal and
  re-addition, or account replacement, even if the name and UID are reused. A changed OS account
  requires administrator approval before access.
- **FR-011**: Buffers MUST be limited for each app and queue space shared fairly.
- **FR-012**: Stalled apps MUST be disconnected without losing saved events.
- **FR-013**: When incoming capacity is used up, affected messages MUST be left unconfirmed to Signal, a
  warning raised and processing resumed when space returns.
- **FR-014**: An interruption shared by all apps MUST be reported as shared.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: IN-5, IPC-1, IPC-2, IPC-6
- **Trust boundaries**: An account reaches only the apps set up for it. Any program running under it can act
  as any of them.
- **Denied cases**: Wrong, root, service and unknown accounts, second connections and other apps' chats are
  refused.
- **Limits**: At most 16 configured apps in memory, one connection each. Bound pending
  connections, partial input and unread output.
- **Failure and restart**: Connections end on restart. Saved events and assignments remain. A leftover
  connection point is replaced only by the daemon that owns the store.
- **Data handling**: Keep only name and UID in the active app list. Save the scope and stable OS account
  ID with the binding to verify ownership after restart. Count refusals without identities.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

### Key Entities *(include if feature involves data)*

- **App**: A named local program that runs under one computer account.
- **Chat assignment**: The single link between a trusted chat and an app.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of attempts to read, send or acknowledge outside the connected app's chats, or to
  connect as an app of another account, are refused.
- **SC-002**: With one stalled app, other apps continue to exchange all their messages where Signal permits.
- **SC-003**: An administrator can assign a chat to an app in under two minutes.

## Assumptions

- sig-comm never creates or removes app accounts (CONFIRMED, section 3). Apps may use the person's own
  login, so none need be created.
- One active connection per app is required by IPC-2. Verify concurrent connection refusal with an
  integrating app in M2.
