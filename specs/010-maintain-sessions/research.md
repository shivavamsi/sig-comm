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
