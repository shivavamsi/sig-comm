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

## R7. Estimate at the limits

The count limits cannot all be full within 50 MB. Without any session they already need about
62 MB. The store checks bytes before admitting work, so the budget runs out before every count
is reached. These figures come from a sample SQLite layout measured on 2026-12-22, not the final schema.

| Stored at its limit | Size | Basis |
| --- | --- | --- |
| 500 incoming texts of 65,536 bytes | 33 MB | Sample layout |
| 50,000 client keys with 128-byte IDs (6.5 MB with 36-byte IDs) | 17 MB | Sample layout |
| 500 outgoing parts and their own-device copies | 4 MB | Sample layout |
| 50,000 duplicate records | 3 MB | Sample layout |
| 100 member states for each of 500 parts | 2 MB | Sample layout |
| 10,000 acknowledged IDs, 1,000 results, 2,500 contacts and members | 1 MB | Sample layout |
| 220 one-time and 120 signed post-quantum keys | 1.6 MB | Calculated from key sizes |
| Sessions, sender keys and other protocol state | Unknown | Not measured |

Sessions are the open risk, because refusing a session change breaks that chat. With one
device and one record for each of 2,500 contacts and members, every 1 KB of record size adds
2.5 MB. 010 measures the real sizes. If they do not fit, the project owner decides whether to
raise the budget or lower a limit (NF-8).
