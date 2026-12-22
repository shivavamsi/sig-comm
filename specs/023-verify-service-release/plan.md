# Implementation Plan: Service Release Verification

**Branch**: `feature/023-verify-service-release` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/023-verify-service-release/spec.md`

## Summary

Measure memory, processor use and latency against the budgets, run the service for seven days, and collect
evidence for every M3 requirement.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: No new library. macOS `ps` for measurements

**Storage**: Evidence files without private data

**Testing**: Measurement scripts, a controlled connection and the real service

**Target Platform**: macOS 27.0 or newer on Apple Silicon only

**Project Type**: Background service with a command-line client

**Performance Goals**: At most 30 MB of memory, below 0.5% of one core and below 50 ms at the 99th
percentile

**Constraints**: 1,000 sends for each run. At 30 attempts each minute a run takes about 35 minutes

**Scale/Scope**: Three runs in a row, plus seven days

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Uses a test account and contacts who agreed |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: The service under test is the unchanged release build |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Budget, reserve and all queue limits are tested under load |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: The seven-day run counts lost and repeated messages. Both must be zero |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Evidence contains versions and measurements only |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: The calculation of peak, average and percentile is tested with known values |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: This spec measures the budgets. A missed budget is reported and needs the owner's decision |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Measuring code stays outside the service |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Start and end points of the latency measurement are exact in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: The owner reviews and commits the evidence |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 022 |

**Requirements covered**: NF-1, NF-2, NF-3

**Threat model changes**: No new exposure. Risk: private data in evidence. Mitigation: fixed evidence
fields. Test: search for prepared private values.

## Project Structure

### Documentation (this feature)

```text
specs/023-verify-service-release/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/daemon/tests/latency.rs # Controlled connection
scripts/
├── measure-idle.sh            # Memory and processor use
├── long-run.sh                # Seven days of traffic and outages
├── check-evidence.sh          # Refuses an incomplete report
└── tests/measure-test.sh      # Known values
docs/evidence/m3.md
```

**Structure Decision**: Adds measurements only. Changes to the service return to the spec that owns the
behavior.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Calculations**: Test peak, average and percentile with known numbers
2. **Idle**: Warm up, then measure each second for ten minutes. Repeat three times
3. **Latency**: Measure 1,000 sends of 1 KiB on the controlled connection. Repeat three times
4. **Real connection**: Record a small number of sends with Signal separately
5. **Storage**: Test the default and one changed budget under load, and measure the reserve
6. **Seven days**: Run with traffic, sleep and outages, then compare sent and received numbers
7. **Evidence list**: Link each M3 requirement and failure case to its result

## Complexity Tracking

No exceptions needed.
