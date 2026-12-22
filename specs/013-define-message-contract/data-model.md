# Data Model: Message Input and Output Contract

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Request

- **Fields**: Request ID, method, named fields
- **Rules**: Request ID is text or a whole number. Null is refused
- **States and lifetime**: Answered once on the same connection

## Message notification

- **Fields**: See the contract
- **Rules**: Event ID stays the same on replay
- **States and lifetime**: Until acknowledged

## Rejection

- **Fields**: Code, short message, reason
- **Rules**: Reason comes from a fixed list
- **States and lifetime**: Sent once

## Session

- **Fields**: Waiting for `hello`, open or closed
- **Rules**: Failed `hello` closes it
- **States and lifetime**: Lives as long as the connection
