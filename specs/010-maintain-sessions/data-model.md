# Data Model: Encryption Session Maintenance

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Session record

- **Fields**: Link, identity used, peer ID, device, opaque bytes
- **Rules**: Written only by libsignal through one transaction
- **States and lifetime**: One current and up to four older sessions per device, five total under 005

## Own keys

- **Fields**: Kind, number, creation time, uploaded or not, opaque bytes
- **Rules**: A private key is saved before its public part is uploaded
- **States and lifetime**: New, uploaded, replaced, removed

## Repair allowance

- **Fields**: Peer device, times of recent repairs
- **Rules**: At most 1 per hour and 5 per contact each day
- **States and lifetime**: Entries older than a day are removed

## Maintenance progress

- **Fields**: Task, last success, next due, last failure
- **Rules**: Overdue work is reported in `status`
- **States and lifetime**: Survives restarts

## Own-device copy

- **Fields**: Link, part, encrypted payload, expiry, pending or attempting
- **Rules**: Share the 500-part limit. Save attempting before dispatch. On restart resume only pending
  copies for the current link before expiry. Count interrupted attempts as uncertain and delete
  completed, failed, uncertain, expired or retired copies under FR-011.
