# 0007 Write only fixed operational events

Adopted for the target design on 2026-12-22.

## Context

A dependency can log message timestamps or raw input during error handling. Rotation alone
cannot protect private data.

## Decision

Define a fixed set of events in `core`. Use Rust’s `log` library to send them to a writer
that replaces the oldest file when the log budget fills. Discard all log entries from
libsignal. Only event type, time, reason and counts may reach files. Keep bodies, contact
and group IDs, raw frames, QR material, credentials and keys out of logs, errors and debug
output.

## Alternatives

Filtering free text after formatting can miss secrets. Adding the Rust diagnostics library
`tracing` brings additional dependencies without restricting event contents.

## Consequences

Troubleshooting depends on counters and scoped status. Test every rotated file and panic
path with private markers. Review new event fields before adding them.
