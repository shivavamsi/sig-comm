# Data Model: Accept Sends from Apps

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Client request

- **Fields**: App and link scope (`scope_id`), client ID, send ID, chat, content and optional quote reference.
  Delete content and quote reference at completion.
- **Rules**: The scope and client ID are unique together
- **States and lifetime**: Removed 24 hours after the result. At most 50,000, and at most 1,000 unfinished sends
  and unacknowledged results. New sends are refused with `capacity` at either limit

## Attempt record

- **Fields**: Time
- **Rules**: At most 30 in any 60 seconds
- **States and lifetime**: Removed after 60 seconds

## Challenge

- **Fields**: Reason, time
- **Rules**: Shown to the administrator. Pauses sends until the operator acts
- **States and lifetime**: Persist the hold. An explicit root confirmation allows one eligible attempt.
  Consume permission before submission. Only confirmed acceptance clears the hold.
