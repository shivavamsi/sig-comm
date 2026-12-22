# Data Model: Development Environment

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Tool rule

- **Fields**: Name, command, version rule (exact or range), guide step
- **Rules**: Name is unique. Every rule has a guide step
- **States and lifetime**: Read each time. Changed only by review

## Tool result

- **Fields**: Tool name, outcome, version found, version required, guide step
- **Rules**: Outcome is ready, missing, wrong version or not checked
- **States and lifetime**: Printed once and never stored
