# Implementation Plan: Health and Status Reporting

**Branch**: `feature/019-report-health` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/019-report-health/spec.md`

## Summary

Report readiness, connection, queues, discards, storage, versions and restart history through `status` and
`health`, limited to what each caller may see.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library

**Storage**: Newest 100 starts, last evicted start time and discard counters

**Testing**: `cargo test` with each prepared fault and a search for private values

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: `status` answers within one second, also while offline

**Constraints**: One pending health message for each app, and at most one every 5 seconds

**Scale/Scope**: About 20 facts and 12 warnings

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The caller's identity decides which facts are prepared, so hidden ones are never sent |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: The age comes from the release date recorded in 004 |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: History, counters and notifications are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Each start is saved before work begins, and a clean stop is saved at its end |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: The formats have no field that could hold a text, ID or name of a person |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Each warning has a test for appearing and clearing |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: No metrics library or remote service |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core turns facts into warnings and next steps |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Every threshold comes from the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 018. Disk encryption is checked as the service user in 021 |

**Requirements covered**: NF-5, NF-6, RS-7

**Threat model changes**: Private data in diagnostics and one app learning about another. Mitigations are
fixed formats and separate answers for each caller. Test: prepared private values never appear.

## Project Structure

### Documentation (this feature)

```text
specs/019-report-health/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/status-format.md         # Status format
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── health.rs                  # Facts to warnings and next steps
├── run_history.rs             # Starts, stops and unknown exits
└── combined_updates.rs        # Keeps only the newest state
crates/store/src/history.rs
crates/daemon/src/health_reporting.rs
crates/cli/src/commands/status.rs
```

**Structure Decision**: Completes the status socket from 014 and `status` from 006. See the [status
format](contracts/status-format.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Warnings**: Test each fault, its next step and its end
2. **Run history**: Test clean stop, crash, forced stop, unreadable history and 24-hour counts
3. **Release age**: Test 30 days exactly and one more, and that a new build does not change it
4. **Callers**: Test root, configured user, app and unconfigured user
5. **Combined updates**: Test 1,000 quick changes with a slow and a reading app
6. **Private values**: Search every output for the prepared values

## Complexity Tracking

No exceptions needed.
