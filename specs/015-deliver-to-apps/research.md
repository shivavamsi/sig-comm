# Research: Message Delivery to Apps

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. End of replay

- **Decision**: Record the newest saved event when `hello` succeeds. Send `replay_end` after passing it
- **Rationale**: Messages that arrive meanwhile are clearly after the marker
- **Alternatives considered**: Sending it when the queue is empty may never happen on a busy chat

## R2. Waiting for acknowledgement

- **Decision**: Do not wait for one before sending the next event
- **Rationale**: An app may need several messages together. Memory stays limited because each is read from
  the store
- **Alternatives considered**: One unacknowledged event at a time blocks the app

## R3. Old acknowledgements

- **Decision**: Remember 10,000 acknowledged IDs for 24 hours. Later repeats return `unknown_event`
- **Rationale**: Repeats after a lost answer happen quickly
- **Alternatives considered**: Keeping all IDs breaks NF-8

## R4. Removing an app

- **Decision**: Refuse a reload that removes an app with waiting events unless the administrator confirms
  the shown counts
- **Rationale**: It uses the confirmation step of the control path
- **Alternatives considered**: A setting in the file could be left there by mistake
