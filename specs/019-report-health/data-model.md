# Data Model: Health and Status Reporting

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Run record

- **Fields**: Start, end, reason, version
- **Rules**: Reason is a fixed word or unknown
- **States and lifetime**: 100 newest. Retain the last evicted start time to detect incomplete 24-hour counts.

## Warning

- **Fields**: Name, since when, next step
- **Rules**: Fixed list
- **States and lifetime**: Appears and clears with the fact

## Health state

- **Fields**: See the app protocol
- **Rules**: Contains only the caller's own queue use
- **States and lifetime**: Only the newest is kept
