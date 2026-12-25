# Feature Specification: App Connections and Chat Assignment

**Feature Branch**: `feature/014-connect-local-apps` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let Terminal and other apps receive messages from the same trusted conversation.
Each app can access only the chats the administrator assigned to it.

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

### User Story 2 - Choose which apps receive each chat (Priority: P1)

The administrator assigns trusted chats to apps, and each app sees only its own.

**Why this priority**: The operator and a local app may both need to read Sam’s messages.

**Independent Test**: Assign Sam and Alex to both Terminal and an agent. Leave a third app out.

**Acceptance Scenarios**:

1. **Given** an app without access to a chat, **When** it asks for that chat, **Then** it is refused
   without learning which apps have access
2. **Given** a chat with no assignment, **When** a message arrives, **Then** no app receives it
3. **Given** both apps list Sam and Alex, **When** settings reload, **Then** both can connect to both
   chats. A third app without those assignments cannot connect to either chat
4. **Given** a replacement account with the same name and UID, **When** it connects after restart,
   **Then** it cannot access the previous app’s work
5. **Given** Sam appears twice in one app’s list, **When** settings reload, **Then** the change is
   refused and the previous settings stay in force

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
- **FR-007**: Each enabled chat MUST have one or more explicitly assigned apps. Reject duplicate
  entries within an app. Preserve every unchanged assignment when editing another app.
  Disable unassigned chats.
- **FR-008**: A chat assignment MUST require a trusted chat and grant nothing to its members beyond that
  chat.
- **FR-009**: Removing or changing an app's account MUST end affected connections and assignments before
  further requests are accepted. What that app asked to have sent and was not yet submitted MUST end with a
  result and never be submitted. While the account cannot be checked, it MUST wait.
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
- **Denied cases**: Wrong, root, service and unknown accounts, second connections and chats outside the app's list are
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
- **Chat assignment**: One link per trusted chat and assigned app.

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
