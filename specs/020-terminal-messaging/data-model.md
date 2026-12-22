# Data Model: Terminal Messaging

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Displayed event

- **Fields**: Event ID, chat, sender, time, delay, text or result
- **Rules**: Acknowledged only after a successful flush
- **States and lifetime**: Read, written, flushed, acknowledged

## Typed message

- **Fields**: Client ID, chat, text
- **Rules**: Empty lines are not sent
- **States and lifetime**: Queued, then reported by a later result
