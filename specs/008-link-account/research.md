# Research: Account Linking

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Linking protocol

- **Decision**: Offer the current provisioning version and support the previous one
- **Rationale**: Which one is used depends on the phone. libsignal implements both
- **Alternatives considered**: Only the newest could fail with an older phone

## R2. Device registration

- **Decision**: Send `PUT v1/devices/link` as a raw request over libsignal's connection
- **Rationale**: Signal Desktop uses this request. libsignal has no typed function for it. Secrets still use
  the verified connection
- **Alternatives considered**: A separate web client adds a second network library

## R3. Device name

- **Decision**: Send no device name if Signal accepts that
- **Rationale**: libsignal has no function to encrypt the name, and writing our own is prohibited. The live
  test decides. If Signal requires a name, stop and ask the owner
- **Alternatives considered**: Custom encryption of the name

## R4. Account secrets not needed

- **Decision**: Discard the backup key, master key and account entropy from the phone's answer
- **Rationale**: sig-comm offers no backup or PIN function, so storing them adds only risk
- **Alternatives considered**: Storing the complete answer

## R5. Phone number identity

- **Decision**: Store the account's second identity, which belongs to its phone number
- **Rationale**: People who find the account by number send their first message to that identity
- **Alternatives considered**: Ignoring it would lose first messages

## R6. Suspensions on relinking

- **Decision**: Keep unresolved suspensions until verified, even across intermediate links, keyed by our account ID and the contact ID
- **Rationale**: They are denials and give no trust. A different account does not receive them
- **Alternatives considered**: Clearing them would let relinking bypass verification
