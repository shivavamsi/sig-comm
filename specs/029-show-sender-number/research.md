# Research: Pending Sender Numbers

The pinned libsignal can provide an authenticated number without decrypting a stranger's message body.
Research completed on 2026-12-30. No implementation or live interoperability test ran.

## R1. Read validated sender metadata

**Decision**: Read `SenderCertificate::sender_e164()` only after certificate validation in
`crates/signal/src/envelope.rs::sealed`. Carry the parsed optional number on `FromDevice`, not on the
authorization-only `Sender`.

**Rationale**: libsignal at `b248c7c0fff748b3a105cdd224e9205144996b6c` exposes this field in
`rust/protocol/src/sealed_sender.rs`. The existing code opens the sealed envelope metadata and validates
the certificate before deciding whether the inner session message may be decrypted. The certificate
binds the number to the sender's authenticated identity. This adds no lookup or network request.

**Alternatives considered**: Message-body parsing violates 027 FR-004. Directory and profile lookups are
outside scope. Unsealed envelopes have no usable number field; `sourceE164` is reserved in the pinned schema.

## R2. Missing numbers remain missing

**Decision**: Use the existing `PhoneNumber::parse` bound and privacy-safe `Debug`. A missing or invalid
field becomes `None` on the last checked message. A skipped check leaves the entry unchanged. Display
`number not shared or unavailable` for `None`.

**Rationale**: The pinned official Desktop chooses certificates with or without a number according to
its sharing policy. See its [certificate selection](https://github.com/signalapp/Signal-Desktop/blob/3a07c855faf1d584a012983462b6f7d50ac697ed/ts/util/getSendOptions.preload.ts)
and [certificate service](https://github.com/signalapp/Signal-Desktop/blob/3a07c855faf1d584a012983462b6f7d50ac697ed/ts/services/senderCertificate.preload.ts).
An absent field cannot establish a privacy setting. The spec's success criterion now follows FR-001's
authenticated-metadata condition.

**Alternatives considered**: Retaining an older number misrepresents the latest observation. Guessing a
number from text or names changes the trust boundary.

## R3. Extend the existing pending record

**Decision**: Add one optional bounded number to `PendingSender`. Write a pending-specific record version 2
and accept version 1 as having no number. Keep the current database layout and shared 100-entry eviction.

**Rationale**: `crates/store/src/trust.rs` currently uses one version constant for several unrelated records.
Only pending-sender encoding changes. Existing approval and eviction already delete its record. The raw
number adds at most 1,600 bytes across 100 senders, plus small record and allocation overhead, within the
existing disk budget.

**Alternatives considered**: A separate number table complicates deletion. A database-wide migration is
unnecessary. Old binaries cannot decode version 2; use the existing held-upgrade rollback before traffic,
and forward recovery after traffic. Never restore stale protocol state.

Keep `note_stranger` as it is apart from the number. It lists the stranger first and then remembers the
delivery, so a crash between the two can count one message twice. When storage is full it forgets the
stranger, because about 63 held messages would pause all receiving. `contact_trust.rs` already tests this:
`forgets_strangers_but_still_suspends_when_storage_is_full`. The project owner confirmed it on 2026-12-30.

## R4. Prove the metadata boundary

**Decision**: Extend `SimulatedContact::sealed_message_with_number` tests and existing pending-control tests.

**Rationale**: The simulator already creates signed sender certificates with optional numbers. Tests can
prove rejection of invalid certificates, no stranger-body decryption, replacement, clearing, old records,
restart, approval, eviction and privacy. Official Signal-app validation remains a separate release check.

**Alternatives considered**: An integration test that merely inserts a number into storage does not prove
where the number came from.
