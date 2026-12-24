# Data Model: Safe Upgrades

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Upgrade record

- **Fields**: Stage, old and new version, new data layout, new checksums, why the old daemon could not work,
  and one checksum of the data and settings from before they were copied
- **Rules**: Owned by root and saved before each stage
- **States and lifetime**: Prepared, stopped, installed, held, traffic allowed, finished or returned

## Temporary copy

- **Fields**: Database and settings from before
- **Rules**: Same protection as the original. Restored only if it matches the checksum in the record
- **States and lifetime**: Deleted at `traffic allowed` or after a return

## Hold marker

- **Fields**: None. The file either exists or not
- **Rules**: Only root can create or remove it. The daemon stays held if it exists or cannot be checked
- **States and lifetime**: Created before the old version stops. Removed after `traffic allowed` is saved or
  after a return
