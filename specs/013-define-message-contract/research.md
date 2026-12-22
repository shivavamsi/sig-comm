# Research: Message Input and Output Contract

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Reading JSON

- **Decision**: Use serde types that refuse unknown fields
- **Rationale**: Repeated and unknown fields are refused by the library, and types cannot hold invalid
  requests
- **Alternatives considered**: A general JSON value would accept repeated fields silently

## R2. Error codes

- **Decision**: Use the standard JSON-RPC codes for format errors and -32000 with a fixed `reason` for all
  others
- **Rationale**: Apps can decide by one stable word
- **Alternatives considered**: Many custom numbers are harder to remember

## R3. Missing values

- **Decision**: `sender_alias` and `sent_at_ms` are always present and may be `null`
- **Rationale**: A missing field can then never be confused with an older version
- **Alternatives considered**: Leaving fields out

## R4. Malformed input testing

- **Decision**: Use proptest on the agreed stable toolchain for one hour
- **Rationale**: It needs no other Rust version
- **Alternatives considered**: cargo-fuzz finds more paths but needs a nightly toolchain. It can be added if
  the owner agrees

## R5. Account ID as chat ID

- **Decision**: Direct chats use the contact's account ID and groups use the group ID
- **Rationale**: Both are permanent and already authenticated
- **Alternatives considered**: An invented ID needs another table
