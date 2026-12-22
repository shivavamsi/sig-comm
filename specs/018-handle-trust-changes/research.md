# Research: Safe Trust and Assignment Changes

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Identifying old permission

- **Decision**: Each approval and each assignment gets a new ID. Waiting work stores both
- **Rationale**: Approving again creates another ID, so old work can never match
- **Alternatives considered**: Comparing names or account IDs would revive old work

## R2. Delivery in progress

- **Decision**: Stop the writer before reporting success. If a line was partly written, close the connection
- **Rationale**: The app then never receives a complete withdrawn message after success
- **Alternatives considered**: Waiting for a slow app would delay the change

## R3. Submission in progress

- **Decision**: Wait up to one second for its answer. Without one, the result is `unknown`
- **Rationale**: It is impossible to know whether Signal accepted it
- **Alternatives considered**: Reporting `failed` would be a guess

## R4. Unchanged settings

- **Decision**: Compare old and new assignments and touch only the differences
- **Rationale**: A reload for another reason must not discard work
- **Alternatives considered**: Replacing everything on each reload
