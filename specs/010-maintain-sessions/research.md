# Research: Encryption Session Maintenance

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Order

- **Decision**: Let the state thread perform every protocol step
- **Rationale**: It also covers chats that share a session and later group state, without a lock for each
  session
- **Alternatives considered**: Locks for each session allow more parallel work that this volume does not
  need

## R2. One-time keys

- **Decision**: Upload 100 when fewer than 10 remain, for both kinds of key and both account identities
- **Rationale**: Signal Desktop uses these values
- **Alternatives considered**: Checking only after linking could exhaust the supply

## R3. Signed keys

- **Decision**: Renew every 36 hours, keep at least 5 and remove others after 90 days. Report as overdue
  after 14 days
- **Rationale**: Signal Desktop uses these values. Old keys are needed for delayed messages
- **Alternatives considered**: Monthly renewal exposes more messages if a key is stolen

## R4. Schedule

- **Decision**: Check on linking, on each connection and every 6 hours
- **Rationale**: A failed check has several chances before keys become old
- **Alternatives considered**: One daily check could be missed by a sleeping computer

## R5. Repair

- **Decision**: Send libsignal's decryption error message and start a new session. Discard the unreadable
  message and count it
- **Rationale**: Official apps use the same message, and their app may send the text again
- **Alternatives considered**: Resetting on every error lets a stranger or damaged message destroy sessions

## R6. Synchronization

- **Decision**: Commit an encrypted copy and its session changes with recipient acceptance under FR-011.
  If preparation fails, record a sync failure and preserve the recipient outcome
- **Rationale**: Its failure can then never affect the recipient's result
- **Alternatives considered**: Sending both together mixes two results

## R7. Compared with the pins

Read on 2026-12-23: Signal Desktop's `AccountManager`, `handleRetry` and `MessageReceiver` at the pinned
commit, the pinned libsignal, and `KeysController` on Signal-Server's main branch (the server has no pin).

| Ours | Official | Kept |
| --- | --- | --- |
| Refill below 10 (R2) | Desktop also uploads when the server holds more than 200 | Ours. An upload replaces the stored keys |
| Remove signed keys beyond 5 after 90 days (R3) | Desktop removes them once older than the time Signal keeps messages | Ours, which keeps them longer |
| Nothing on one-time keys | Desktop removes those beyond the newest 200 once older than 90 days | Desktop's |
| Nothing on one-time keys | Desktop sets no hard limit | 500 of each kind for each identity, the oldest removed first. See below |
| Start a new session after asking for a resend (R5) | Desktop leaves its own session and lets the sender archive theirs | R5: archive ours, so the next message starts a new one |
| 5 sessions per device (plan) | libsignal keeps the current one and 3 older ones | libsignal's 4, which is within the limit |

A sender whose app cannot read our message sends the same kind of request. Desktop archives its session when
the request's ratchet key matches it, and so does sig-comm. It keeps no sent text, so it resends nothing.

Keys and sessions share the 10,000 protocol records. Someone who keeps taking our one-time keys without
writing makes the daemon upload new ones, and by Desktop's rule alone the private halves would stay for 90
days and could fill those records. The limit of 500 keeps them to 2,000 records for both identities. A first
message that names a removed key cannot be read and is handled as R5 says.
