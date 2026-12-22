# Data Model: Vetted Dependencies

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Pinned release

- **Fields**: Component, version, commit, publication time, adoption time, exception
- **Rules**: Adoption is at least seven days after publication unless a reviewed security exception exists
- **States and lifetime**: Replaced only by a reviewed update

## Vetting record

- **Fields**: Name, purpose, license, maintenance status, what it brings in, reviewer, date
- **Rules**: Required for every direct dependency
- **States and lifetime**: Updated with each version change

## Exception

- **Fields**: Rule, reason, reviewer, date to revisit
- **Rules**: Expired exceptions fail the checks
- **States and lifetime**: Removed when no longer needed
