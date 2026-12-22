# Research: Health and Status Reporting

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Previous exit

- **Decision**: Save a start record at start and complete it at a clean stop. An incomplete record means
  unknown
- **Rationale**: A crash or power loss cannot write its own reason. The watchdog writes its reason to a
  small separate file first
- **Alternatives considered**: Reading macOS logs needs more rights

## R2. Five-minute warning

- **Decision**: Count only awake time
- **Rationale**: A closed laptop would otherwise always show it after waking
- **Alternatives considered**: Calendar time

## R3. Combined updates

- **Decision**: Keep only the newest health state for each app
- **Rationale**: FR-010 allows intermediate states to be skipped
- **Alternatives considered**: A queue of states could grow

## R4. Release age

- **Decision**: Calculate from the date in `release.rs`
- **Rationale**: It works offline, and building again cannot change it
- **Alternatives considered**: Asking the internet is prohibited by 022

## R5. Pending names

- **Decision**: Show pending sender counts only to root
- **Rationale**: Even an account ID identifies a person
- **Alternatives considered**: Showing shortened IDs
