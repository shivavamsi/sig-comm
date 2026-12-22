# Data Model: Durable Private Storage

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Budget

- **Fields**: Limit in bytes, reserve, bytes in use
- **Rules**: Minimum is current use plus the reserve. A lower value is refused and the old limit remains
- **States and lifetime**: Changed by reload

## Schema version

- **Fields**: Number, program version that wrote it
- **Rules**: A newer number is refused without changes
- **States and lifetime**: Raised only by an upgrade

## Log file

- **Fields**: Fixed event name, time, counts, reason
- **Rules**: No free text. Five files of 2 MB
- **States and lifetime**: Oldest file is replaced

## Collection limits

- **Fields**: Incoming messages 500, outgoing parts 500, pending senders 100, duplicate records 50,000,
  results 1,000, client IDs 50,000, acknowledged IDs 10,000, contacts 500, sessions 5 per peer device
  (current plus up to 4 older sessions)
- **Rules**: At capacity refuse new work unless the collection has a replacement rule. Rotate session
  history under 010, pending entries under 009 and duplicate records under 011. Preserve waiting events.
- **States and lifetime**: Fixed in `limits.rs`
