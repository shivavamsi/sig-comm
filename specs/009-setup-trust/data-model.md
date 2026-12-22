# Data Model: Contact Trust

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Contact

- **Fields**: Approval ID, account ID, short name, approved identity, suspended or not
- **Rules**: Name is unique across contacts and groups. A new approval gets a new approval ID
- **States and lifetime**: Trusted, suspended, removed

## Suspension

- **Fields**: Our account ID, contact ID, identity seen
- **Rules**: Ends only through `verify` with the current identity
- **States and lifetime**: Survives removal, new approval and intermediate links. Charge the disk budget.
  If a new denial cannot be saved, block messaging until it can be enforced.

## Pending sender

- **Fields**: Account ID, last seen, count
- **Rules**: Never contains text or an identity
- **States and lifetime**: Least recently seen is removed at 100

## Phone number

- **Fields**: `+` and at most 15 ASCII digits, first digit 1 to 9
- **Rules**: Anything else is refused and never corrected
- **States and lifetime**: Memory only
