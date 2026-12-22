# Data Model: Service Release Verification

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Measurement

- **Fields**: Kind, hardware, system, versions, account size, workload, values, result
- **Rules**: Incomplete runs are not used
- **States and lifetime**: One for each run

## Evidence entry

- **Fields**: Requirement, result, date, link
- **Rules**: Every M3 requirement has one
- **States and lifetime**: Reviewed by the owner
