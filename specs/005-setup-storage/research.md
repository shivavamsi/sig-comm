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
- **As built**: The database may use the budget less 3.5 MB, which is room for the log and shared
  file. New work stops 5 MB below the budget. One change is limited to 100 records and 1 MB, so the
  log stays inside that room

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

The count limits cannot all be full within 50 MB. Without any session they already need about 67 MB.
The store checks bytes before admitting work, so the budget runs out before every count is reached.
These figures come from a sample SQLite layout measured on 2026-12-22, not the final schema, except
where the basis says otherwise.

| Stored at its limit | Size | Basis |
| --- | --- | --- |
| 500 incoming texts of 65,536 bytes | 33 MB | Sample layout |
| 50,000 client keys with 128-byte IDs (6.5 MB with 36-byte IDs) | 17 MB | Sample layout |
| 500 outgoing parts and their own-device copies | 4 MB | Sample layout |
| 50,000 duplicate records | 8.7 MB | Final schema, measured 2026-12-23 |
| 1,000 markers of discarded deliveries | under 0.2 MB | Scaled from the duplicate records |
| 100 member states for each of 500 parts | 2 MB | Sample layout |
| 10,000 acknowledged IDs, 1,000 results, 2,500 contacts and members | 1 MB | Sample layout |
| Sessions of 2,500 contacts and members, one device each | 2.4 MB | Record sizes below |
| 2,000 members' sender keys | 0.2 MB | Record sizes below |
| 500 one-time post-quantum keys for each identity, the most ever kept | 4.8 MB | Record sizes below |

Record sizes, measured 2026-12-23 with libsignal at revision `b248c7c`
(`crates/signal/tests/sessions.rs`):

| Record | Bytes |
| --- | --- |
| A new session | 638 |
| A session after 1,000 exchanges | 961 |
| A session that also holds three older ones, the most kept | 17,192 |
| A session after 2,000 messages that never arrived | 150,849 |
| A new sender key | 83 |
| A sender key after 2,000 messages that never arrived | 77,958 |
| A one-time key, a signed key | 81, 149 |
| A post-quantum key, one-time or last resort | 4,824 |

A session keeps a key for each message that never arrived. Left alone it grew to 466 KB, past the
256 KiB the store takes in one value, and the chat then stopped receiving for good. A session over
160 KiB is now dropped instead. The next send starts a new one, and a message still arriving in the
old one is asked for again.

New work stops 5 MB below the budget, at 45 MB. Sessions, sender keys and keys at the sizes above
take about 7.4 MB, which leaves 37 MB for queues, results, client keys and duplicate records. That
holds while each contact has one device and no session was started anew. Each further device adds
about 2.4 MB. If all 2,500 sessions held three older ones, they alone would need 43 MB. The project
owner decides whether that case calls for a larger budget or lower limits (NF-8).
