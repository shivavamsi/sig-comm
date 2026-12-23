# 0001 Commit related changes in one SQLite database

Adopted for the target design on 2026-12-22.

## Context

Decrypting a Signal message can change the keys needed for the next one. If the daemon saves
the new keys and crashes before saving the text, it may be unable to decrypt the same
message when Signal sends it again.

## Decision

Use `rusqlite`, the Rust library that connects the daemon to its bundled SQLite database.
Save the encryption changes and the queue update in one transaction. SQLite records changes
in a recovery file before updating the main database (write-ahead logging). Request full
disk synchronization with `synchronous=FULL` and `fullfsync=ON`. Enable `secure_delete` to
overwrite deleted data in the database file. The [Mac
measurement](../../specs/002-design-architecture/research.md#r3-storage) supports testing
this under the latency budget.

## Alternatives

Separate files need a recovery protocol for multi-record updates. `redb` avoids native code
but lacks the required page limit. Normal sync can lose confirmed saves on power loss.

## Consequences

One writer can recover all committed state together. Budget the journal and temporary writes
as well as rows. Native code needs vetting. Deleting a row cannot guarantee forensic
erasure.
