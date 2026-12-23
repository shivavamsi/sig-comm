# Research: Send Direct Messages

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Answers from Signal

- **Decision**: Temporary: retry later and changed device list. Needs the operator: challenge. Refused:
  account not found and not authorized. Uncertain: timeout, lost connection after submission started, server
  error and anything unexpected
- **Rationale**: libsignal reports the first groups only when Signal refused the message. The last group
  cannot exclude acceptance
- **Alternatives considered**: Retrying after a server error could send twice
- **As pinned**: An authenticated send has no "not authorized" answer. libsignal reports 401 and 403
  as unexpected, so sig-comm treats them as uncertain. The classes are listed in
  [M1 evidence](../../docs/evidence/m1.md#sending-012)
- **Channel**: libsignal would send this request over gRPC on the connection's HTTP/2 transport unless
  told otherwise. sig-comm sends it over the websocket, as every other request, so there is one path with
  one set of answers

## R2. Several devices

- **Decision**: One submission carries the message for all of the contact's devices, and Signal accepts or
  refuses it as a whole
- **Rationale**: A changed device list is a refusal, so correcting the list and trying again is safe
- **Alternatives considered**: Separate submissions for each device could be partly accepted

## R3. Sender visibility

- **Decision**: Submit through the authenticated connection
- **Rationale**: It needs no profile keys. Signal's servers can see which account writes to which contact.
  The text stays encrypted
- **Alternatives considered**: Sealed sender hides this from Signal, but needs an access key for each
  contact. It can be added later

## R4. Unknown timer

- **Decision**: Refuse to send until the chat's timer is known. Any message in the chat, including one from
  the account's phone, makes it known
- **Rationale**: A linked device does not learn older timers, and FR-010 forbids sending while one is active
- **Alternatives considered**: Assuming that it is off could leave a permanent message in a disappearing
  chat

## R5. First reply to a number

- **Decision**: Include the signed link between both account identities until the contact uses the main one
- **Rationale**: A contact who found the account by number then sees one conversation. libsignal creates the
  signature
- **Alternatives considered**: Leaving it out can split the chat
