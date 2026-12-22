# Research: Contact Trust

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Number lookup

- **Decision**: Do not build it. After checking the number, explain that the contact must write first
- **Rationale**: libsignal can query Signal's directory, but the request that returned account IDs without
  an access key is marked deprecated in its definition. For a new contact it would return only the number's
  own identifier, which TR-2 does not accept
- **Alternatives considered**: Building the lookup would add code that cannot succeed. Trusting the number's
  identifier would break FR-006

## R2. Unknown senders

- **Decision**: Read only the authenticated sender. Do not decrypt the message itself
- **Rationale**: 024 adds one exception for confirmed group members. No text exists that could leak, and no
  session is created. A contact's app repeats the
  session information until it receives an answer, so the next message after approval can be read
- **Alternatives considered**: Decrypting and deleting creates state for strangers

## R3. Identity at approval

- **Decision**: Ask Signal for the account's current identity when the administrator confirms
- **Rationale**: FR-014 does not allow an identity to be stored for a pending sender. Nothing is sent to the
  contact
- **Alternatives considered**: Accepting the first identity seen after approval leaves a gap

## R4. Safety numbers

- **Decision**: Use libsignal's fingerprint functions with account IDs
- **Rationale**: The result can be compared with the number shown by the official apps
- **Alternatives considered**: Showing raw keys is hard to compare

## R5. Display names

- **Decision**: Leave the name empty
- **Rationale**: Messages contain no name, and reading a profile needs a key from the message that is not
  decrypted
- **Alternatives considered**: Fetching profiles for strangers adds work that they control
