# Data Model: Account Linking

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Link

- **Fields**: Number, account IDs, device ID, credentials, both identity keys, time
- **Rules**: Exactly one is active. Every later record carries its number
- **States and lifetime**: Preparing, active, unlinked, retired

## Linking attempt

- **Fields**: Stage, expiry, code content
- **Rules**: Memory only. One at a time
- **States and lifetime**: Waiting for scan, received, awaiting confirmation, finished or cancelled

## Retirement summary

- **Fields**: Counts of approvals, waiting events and unfinished sends
- **Rules**: Must be confirmed with unchanged counts
- **States and lifetime**: Shown once
