# Data Model: Group Sending

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Approved audience

- **Fields**: Group approval ID, version, exact member IDs
- **Rules**: Require the approved revision and members. Advance automatically only for proven departures.
- **States and lifetime**: Approved, paused, blocked

## Member attempt

- **Fields**: Part, member, state
- **Rules**: Saved before submission. Only definite temporary refusals are tried again
- **States and lifetime**: Waiting, attempting, accepted, refused, uncertain

## Group result

- **Fields**: Outcome, reason, parts, accepted members, total members
- **Rules**: Counts only
- **States and lifetime**: Created once
