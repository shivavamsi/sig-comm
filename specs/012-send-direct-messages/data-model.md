# Data Model: Send Direct Messages

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Send

- **Fields**: Send ID, link, approval ID, chat ID, created, expires, total parts
- **Rules**: Belongs to permanent IDs, never to a short name
- **States and lifetime**: Queued, active, finished

## Part

- **Fields**: Number, content, original message time, state, next attempt
- **Rules**: Parts run in order. The original time never changes
- **States and lifetime**: Waiting, attempting, accepted, refused, uncertain, skipped

## Result

- **Fields**: Event ID, send ID, outcome, reason, confirmed parts, total parts
- **Rules**: `sent` needs all parts. `unknown` if any is uncertain. Otherwise `failed`
- **States and lifetime**: Created once with the last change
