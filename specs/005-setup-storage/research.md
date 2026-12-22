# Research: Durable Private Storage

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Durability

- **Decision**: Write-ahead logging with `synchronous=FULL` and `fullfsync=ON`
- **Rationale**: macOS needs a full sync to reach the disk itself. Measurement in
  [002](../002-design-architecture/research.md) shows that the cost fits the 50 ms budget
- **Alternatives considered**: `synchronous=NORMAL` can lose confirmed saves after a power loss

## R2. Budget

- **Decision**: Count the database, write-ahead log and shared file. Set SQLite's page limit from the budget
  and shorten the log after 1 MB
- **Rationale**: The database then cannot exceed the limit even if our own accounting is wrong
- **Alternatives considered**: Counting only message sizes misses indexes and journals

## R3. Reserve

- **Decision**: Keep 5 MB for acknowledgements, results, session changes and maintenance
- **Rationale**: 1,000 results and acknowledgements need under 1 MB. The remainder covers key renewal and the
  write-ahead log
- **Alternatives considered**: A percentage gives too little room for small budgets

## R4. Deleted text

- **Decision**: Turn on `secure_delete`
- **Rationale**: SQLite then overwrites deleted content in its own file. Documentation still states that
  this is not forensic erasure
- **Alternatives considered**: Rewriting the whole file after each deletion is slow and needs double the
  space

## R5. Disk encryption

- **Decision**: Run `/usr/bin/fdesetup status` with a fixed path, no shell and a 5-second limit, at start
  and once a day
- **Rationale**: It works without administrator rights on the owner's Mac. The service account is verified
  in 021. Linux reports unknown
- **Alternatives considered**: Private system libraries would need unsafe code

## R6. Exclusive owner

- **Decision**: Lock a separate file before opening the database
- **Rationale**: The lock disappears when the process ends, so no cleanup is needed after a crash
- **Alternatives considered**: A file with a process number can be stale or reused
