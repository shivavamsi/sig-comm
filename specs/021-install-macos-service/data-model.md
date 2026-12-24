# Data Model: macOS Service

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Installation record

- **Fields**: State, version, service account ID, program checksums
- **Rules**: Owned by root and readable by root alone. Every step can be taken again, so single steps are
  not recorded
- **States and lifetime**: Partly installed, installed, removing, removed

## Progress counter

- **Fields**: Thread, last change in awake time
- **Rules**: One for the main and one for the state thread
- **States and lifetime**: Memory only
