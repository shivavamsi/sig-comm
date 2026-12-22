# Data Model: Administrator Control and Safe Startup

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Settings

- **Fields**: Data budget, sender limit, apps with name, user ID and chats
- **Rules**: Checked completely before use. Changes are applied together
- **States and lifetime**: Active until the next valid reload

## Readiness

- **Fields**: Ready or blocked, reasons, recovery steps, warnings
- **Rules**: Blocked if any reason exists
- **States and lifetime**: Recomputed on each change

## Control request

- **Fields**: Command, typed fields
- **Rules**: Root only. Refused if anything is unknown
- **States and lifetime**: Ends with one answer
