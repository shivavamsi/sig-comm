# Research: Group Approval and Receiving

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Group state

- **Decision**: Request `v2/groups` from Signal's storage service with a zkgroup credential, and decrypt it
  with libsignal
- **Rationale**: Signal Desktop does the same. The service uses Signal's own certificate, which libsignal
  contains
- **Alternatives considered**: Trusting the member list in a message lets a sender choose it

## R2. Network code

- **Decision**: Use libsignal-net's connection functions with its pinned certificate. The proof in step 1
  decides
- **Rationale**: It adds no second network library
- **Alternatives considered**: A general web library with Signal's certificate added is the alternative. It
  needs the owner's approval

## R3. Learning about a group

- **Decision**: A group appears in `pending` after a message in it from a trusted contact or from the
  account's own phone
- **Rationale**: The group key is inside the message, and strangers' messages are not decrypted
- **Alternatives considered**: Decrypting strangers' messages breaks the rule in 009

## R4. Current membership

- **Decision**: Accept a confirmation that is at most 60 seconds old and at least as new as the message's
  group version
- **Rationale**: Removal is noticed within a minute without a request for each message
- **Alternatives considered**: A request for every message slows busy groups. Relying on the version alone
  misses removals

## R5. Session repair for members

- **Decision**: Apply 010 repair limits only within a confirmed group. Deny revoked, suspended,
  former or unconfirmed members and any request without authenticated group context
- **Rationale**: A member's first message after approval may need its sender key again
- **Alternatives considered**: Repair only for contacts would lose their messages

## R6. Group size

- **Decision**: Refuse more than 100 members
- **Rationale**: The list stays readable for approval, and 025 sends to each member separately
- **Alternatives considered**: Signal's own limit is higher but does not suit this use

## R7. Whose messages are decrypted

- **Decision**: Extend the rule from 009 to confirmed current members of approved groups. If the sender is
  unknown and a membership confirmation is over 60 seconds old, refresh it once before deciding
- **Rationale**: A message shows its group only after decryption, so the sender must decide. Refreshing at most
  once a minute for each group keeps strangers from causing more work
- **Alternatives considered**: Decrypting everything creates state for strangers. A person who joined less than
  a minute ago may have to send the message again

## R8. Group timer

- **Decision**: Read the disappearing-message timer from the same authenticated group state as the members
- **Rationale**: It is always known when membership is known, so groups need no first message
- **Alternatives considered**: Learning it from messages, as in direct chats, could miss a change

## Sources checked

Read on 2026-12-25 and compared with the code. Nothing was copied but the definitions.

| Source | Commit | Used for |
| --- | --- | --- |
| signalapp/storage-service | `0073461a59b9db536ff8f9ff8e79e3bd866acef7` | `Groups.proto`, how the service checks who asks, what it answers |
| signalapp/Signal-Server | `6bfe101c7d9548995cde436e4c689a349d477f7b` | How group credentials are asked for |
| signalapp/Signal-Desktop | `2ad75a9dd52da7ff64b042232400183c406ed4a3` | The service's address, its public parameters and the client's steps |
