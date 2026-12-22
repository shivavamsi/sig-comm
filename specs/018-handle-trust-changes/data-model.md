# Data Model: Safe Trust and Assignment Changes

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Change

- **Fields**: Kind, approval or assignment, counts
- **Rules**: Applied completely or not at all
- **States and lifetime**: Reported once

## Effect

- **Fields**: Discard message, stop send, end connection
- **Rules**: Results always stay with the original app
- **States and lifetime**: Applied in the same transaction
