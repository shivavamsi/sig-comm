# Research: Group Sending

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Sending method

- **Decision**: Encrypt and submit to each member separately, with the group's context
- **Rationale**: Only the approved list is used, and each answer is known. Signal Desktop can also send this
  way
- **Alternatives considered**: Sender keys need one message for all, more code and special permission tokens

## R2. When to check

- **Decision**: Request membership directly before the first member of each attempt
- **Rationale**: It leaves the shortest possible time for a change. A later change cannot be prevented, as
  TR-4 states
- **Alternatives considered**: A stored confirmation from the last minute

## R3. Members who left

- **Decision**: Remove them from the approved audience without a question only for a confirmed departure.
  If the revision change is unexplained, pause and require confirmation. Keep no membership history.
- **Rationale**: Fewer readers need no approval, as FR-007 states
- **Alternatives considered**: Asking for every departure

## R4. One member cannot be reached

- **Decision**: Report `failed` with `partly_accepted` and the counts, and skip the remaining parts
- **Rationale**: `sent` requires every required acceptance. The operator can remove the member from the
  group
- **Alternatives considered**: Ignoring the member would claim more than was accepted

## R5. Rate

- **Decision**: Count one part as one attempt, and send to one member after another
- **Rationale**: OUT-7 counts parts. Signal's own delays stop the whole send when needed
- **Alternatives considered**: Counting each member would make a group of 31 impossible
