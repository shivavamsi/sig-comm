# Implementation Plan: Durable Private Storage

**Branch**: `feature/005-setup-storage` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/005-setup-storage/spec.md`

## Summary

Create the `store` crate on SQLite with fully synced transactions, one exclusive owner, private files and a
byte budget that keeps room to finish accepted work. Add the private rotating log and the disk encryption
check.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: rusqlite with its bundled SQLite, log, and nix for safe operating system calls

**Storage**: One SQLite database in `data/`, mode 0600 inside a 0700 folder. Logs in `logs/`, 10 MB in total

**Testing**: `cargo test` with temporary folders, a child process stopped at chosen points, and a second
account for access tests

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A fully synced save took 4.0 ms median and 9.1 ms at the 99th percentile on the
owner's Mac. The target for this spec is below 15 ms at the 99th percentile

**Constraints**: 50 MB by default, including the write-ahead log and temporary files. 5 MB of it is reserved

**Scale/Scope**: One database, about ten collections, each with a count limit

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The budget and every setting are parsed before use. Unreadable data denies all messaging |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code. Protocol records are stored as opaque bytes |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Size arithmetic is checked. The limits are listed in the data model |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: `commit` returns only after a full disk sync. Work that stops earlier disappears completely |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Folders use 0700 and files 0600. Log events are fixed types that cannot carry text |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: A child process is stopped 1,000 times around saves. A full disk and denied access are simulated |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: SQLite is one library compiled in, with no server. Its page cache is limited to 2 MB |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core states what to save. `store` alone knows SQL |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The reserve is a stated starting value that 023 measures again, as the spec allows |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: File locking and permissions work on macOS and Linux |

**Requirements covered**: RS-4, RS-5, NF-7, NF-8

**Threat model changes**: Another user reading files, a planted link, a second daemon and a full disk.
Mitigations are private modes, opening without following links, an exclusive lock and the reserve. Each has
a test.

## Project Structure

### Documentation (this feature)

```text
specs/005-setup-storage/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/store/
├── src/
│   ├── lib.rs                 # Open, transaction and close
│   ├── owner_lock.rs          # One daemon at a time
│   ├── schema.rs              # Versioned layout
│   └── budget.rs              # Byte accounting and reserve
└── tests/                     # Forced stops and overload
crates/platform/src/
├── private_files.rs           # Safe opening and permission checks
└── disk_encryption.rs         # On, off or unknown
crates/core/src/
├── limits.rs                  # Every shared limit
└── log_event.rs               # The only things that can be logged
crates/daemon/src/log_files.rs # Rotating writer
```

**Structure Decision**: Creates `store` and `platform`. Later specs add their tables through `schema.rs`, so
that each table arrives with its first user.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Private files**: Test that links, unexpected owners and weak modes are refused without changes. Then
   write the safe open
2. **Exclusive owner**: Test that a second daemon exits and changes nothing
3. **Transactions**: Test 1,000 forced stops, then add SQLite with full sync
4. **Damage**: Test that a damaged or newer database is refused and remains byte for byte the same
5. **Budget**: Test admission at, below and above the limit, a full disk and completion from the reserve
6. **Logs**: Test rotation at 10 MB and prove that known private test values never appear
7. **Disk encryption**: Test on, off, unknown and a check that does not answer within 5 seconds

## Complexity Tracking

No exceptions needed.
