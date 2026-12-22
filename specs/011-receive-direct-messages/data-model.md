# Data Model: Receive Direct Messages

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Incoming event

- **Fields**: Event ID, link, approval ID, sender ID, chat ID, text, sent time, first received time
- **Rules**: The event ID is random and never changes. Order is by save within a chat
- **States and lifetime**: Waiting, acknowledged or discarded. Text is deleted at the end

## Duplicate record

- **Fields**: Link, Signal's message ID, arrival time
- **Rules**: No content. At most 50,000
- **States and lifetime**: Expire after 45 days or evict the oldest at capacity. Keep the server ID on
  each waiting event until acknowledgement or retirement and check both sources for duplicates.

## Discard counter

- **Fields**: Reason, count, last time
- **Rules**: Fixed list of reasons without identities, as published in the
  [app protocol](../013-define-message-contract/contracts/app-protocol.md)
- **States and lifetime**: Survives restarts

## Chat timer

- **Fields**: Chat, timer, version
- **Rules**: A higher version replaces a lower one
- **States and lifetime**: Unknown, off or active
