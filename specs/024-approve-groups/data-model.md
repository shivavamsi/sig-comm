# Data Model: Group Approval and Receiving

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Group

- **Fields**: Approval ID, group ID, group key, short name, version, timer, last confirmed
- **Rules**: Name is unique across contacts and groups
- **States and lifetime**: Pending, trusted, left, removed

## Member

- **Fields**: Group, account ID, role, identity seen
- **Rules**: Only current members are eligible
- **States and lifetime**: Replaced with each confirmation

## Member suspension

- **Fields**: Account ID, identity seen
- **Rules**: Applies in every group. Ends only through `verify`
- **States and lifetime**: Survives restarts and relinking the same account
