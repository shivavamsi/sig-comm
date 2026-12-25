# Data Model: Signal Connection

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Connection state

- **Fields**: Disconnected, waiting, connecting, connected or blocked, since when
- **Rules**: Only one connection
- **States and lifetime**: Not stored

## Requested delay

- **Fields**: Time until which no attempt is allowed
- **Rules**: Never shortened by a reset or restart
- **States and lifetime**: Stored until it has passed

## Clock state

- **Fields**: Last trusted time, certain or uncertain
- **Rules**: Uncertain pauses expiry, rate limits and delivery decisions, and refuses new sends
- **States and lifetime**: Certain again after agreement with Signal. Uncertainty is saved and outlasts a
  restart
