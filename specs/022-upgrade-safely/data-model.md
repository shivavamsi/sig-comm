# Data Model: Safe Upgrades

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Upgrade record

- **Fields**: Stage, old and new version, new data layout, new checksums, and why the old daemon could not work
- **Rules**: Owned by root and saved before each stage
- **States and lifetime**: Prepared, stopped, installed, held, traffic allowed, finished or returned

## Temporary copy

- **Fields**: Database and settings from before
- **Rules**: Same protection as the original
- **States and lifetime**: Deleted at `traffic allowed` or after a return

## Hold marker

- **Fields**: None. The file either exists or not
- **Rules**: Only root can create or remove it. The daemon stays held if it exists or cannot be checked
- **States and lifetime**: Created before the old version stops. Removed after `traffic allowed` is saved or
  after a return
