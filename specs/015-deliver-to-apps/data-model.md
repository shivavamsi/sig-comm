# Data Model: Message Delivery to Apps

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Waiting event

- **Fields**: Event ID, app scope, chat ID, assignment ID, order, content or result
- **Rules**: Only its app may read or acknowledge it
- **States and lifetime**: Waiting, written, acknowledged or retired

## Acknowledged ID

- **Fields**: Event ID, app scope, time
- **Rules**: No content
- **States and lifetime**: Removed after 24 hours or at 10,000

## Delivery position

- **Fields**: Newest event at `hello`, last event written
- **Rules**: Belongs to one connection
- **States and lifetime**: Ends with the connection
