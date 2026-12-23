# 0004 Reserve a separate control socket for root

Adopted for the target design on 2026-12-22.

## Context

An app can supply arbitrary bytes. It must never reach linking, trust, settings or upgrade
commands.

## Decision

Use a private [control socket](../../specs/006-setup-privileges/contracts/admin-control.md).
Ask the operating system for the caller’s effective user ID (UID). Require root (UID 0)
before reading the request. Bind one-time confirmation to the displayed state. Clients
verify the service account first.

## Alternatives

One parser with roles exposes admin methods to app input. Files or process signals cannot
exchange a live confirmation tied to the current facts.

## Consequences

The CLI can administer the service without opening private state. Root remains trusted. A
stale or expired confirmation requires another review.
