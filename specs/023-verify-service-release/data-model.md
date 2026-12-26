# Data Model: Service Release Verification

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Measurement

- **Fields**: Kind, hardware, system, versions, account size, workload, values, result
- **Rules**: Incomplete runs are not used. An idle run needs a sample in 95 of every 100 seconds. A seven-day
  run needs an accepted send and a read inbox at least once a day
- **States and lifetime**: One for each run

## Evidence entry

- **Fields**: Requirement, result, date, link
- **Rules**: Every M3 requirement has one and none may be excluded. The group case could be until
  groups were built
- **States and lifetime**: Reviewed by the owner
