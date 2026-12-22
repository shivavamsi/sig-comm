# Data Model: macOS Service

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Installation record

- **Fields**: Steps done, version, program checksums
- **Rules**: Owned by root
- **States and lifetime**: Partly installed, installed, removing, removed

## Progress counter

- **Fields**: Thread, last change in awake time
- **Rules**: One for the main and one for the state thread
- **States and lifetime**: Memory only
