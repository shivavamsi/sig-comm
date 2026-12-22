# Implementation Plan: Architecture and Threat Model

**Branch**: `feature/002-design-architecture` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/002-design-architecture/spec.md`

## Summary

Write the architecture, threat model and decision records before application code. This plan fixes the shared design
that all later plans link to: seven crates around a rules-only core, one thread that owns all state, and
SQLite for durable storage.

## Technical Context

**Language/Version**: Markdown documents. The design targets Rust 1.100.1, edition 2024

**Primary Dependencies**: None for this spec. The design selects libsignal, tokio, rusqlite, serde and a few
small libraries for later specs

**Storage**: Documents under `docs/`. The design selects one SQLite database for the daemon

**Testing**: A traceability script checks that every requirement and threat has exactly one owner

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Design documents

**Performance Goals**: A new reviewer finishes in under 60 minutes

**Constraints**: Only documentation validation scripts may contain code. Confirmed baseline decisions are not reopened

**Scale/Scope**: 59 requirements, 7 baseline risks, 7 crates and 8 decision records

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Every entry point is listed with its check. No path leads from an app to administrator functions |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | OPEN: library support unknown | PASS: Only one crate may use libsignal, enforced by a dependency rule |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: The limits table lists every queue, buffer and wait with its full behavior |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | OPEN: libsignal's storage model unknown | PASS: One state thread makes each protocol change and its queue change one transaction |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Each part has one OS user, and log events are fixed types that cannot hold text |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Every threat names its verifying test. Signal, time and OS are replaceable |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One process and one database. Seven crates are justified below |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core has no I/O. All dependencies point to it |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Baseline decisions are confirmed. Findings that affect requirements are listed in research |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: Documents only. No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: OS-specific code stays in one crate. AGPL-3.0-only is recorded |

**Requirements covered**: PF-1, baseline sections 3 and 6

**Threat model changes**: Creates the threat model. It covers all seven risks in baseline section 6 plus
dependency authors, crash loops from hostile input and private data in library logs.

## Project Structure

### Documentation (this feature)

```text
specs/002-design-architecture/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/component-boundaries.md  # Component boundaries
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
docs/architecture.md           # Parts, dependencies, data flow, limits and requirement owners
docs/threat-model.md           # Assets, actors, entry points and threats
docs/decisions/                # 0001-storage.md to 0008-group-sending.md
scripts/check-traceability.sh  # Every requirement and threat has one owner
crates/                        # Target layout, created by the spec that first needs each part
├── core/                      # Domain rules only
├── contract/                  # App, control and status message formats
├── store/                     # SQLite storage
├── signal/                    # The only user of libsignal
├── platform/                  # The only operating system code
├── daemon/                    # Builds sig-commd
└── cli/                       # Builds sig-comm
```

**Structure Decision**: Seven small crates let the compiler enforce the boundaries. See [component
boundaries](contracts/component-boundaries.md) for responsibilities and allowed dependencies.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Architecture**: Turn [component boundaries](contracts/component-boundaries.md) into
   `docs/architecture.md` and assign all 59 requirements
2. **Limits and stored data**: Add the limits table and the stored-data catalog from
   [data-model.md](data-model.md)
3. **Threat model**: Cover each baseline risk and entry point with a mitigation, test, owning spec and
   remaining exposure
4. **Decision records**: Write one record for each decision in [research.md](research.md) that is costly to
   reverse
5. **Traceability check**: Write the script. Prove that it fails when an owner is missing or duplicated

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Seven crates (Principle VII) | Enforces that only `signal` uses libsignal, only `store` uses SQLite and the CLI includes neither | Modules in one crate depend on review alone, and the root-run CLI would contain the key-handling code |
