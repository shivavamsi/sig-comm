# 0005 Answer status on a separate read-only socket

Adopted for the target design on 2026-12-22.

## Context

An operator needs diagnostics while an app or `listen` occupies the only messaging
connection allowed for that app.

## Decision

Verify both ends of the connection. Return only the facts this caller may see in one [status
response](../../specs/019-report-health/contracts/status-format.md) and close. Enforce the
[connection setting](../../specs/006-setup-privileges/contracts/settings-file.md)
independently of app and control capacity.

## Alternatives

Reusing the app connection blocks inspection during a live session. Control alone would
require root for ordinary diagnostics.

## Consequences

Inspection can work offline without consuming events. A burst can exhaust the status slots
briefly. Refuse extra callers and enforce the fixed deadline.
