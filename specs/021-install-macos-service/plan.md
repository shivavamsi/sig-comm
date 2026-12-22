# Implementation Plan: macOS Service

**Branch**: `feature/021-install-macos-service` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/021-install-macos-service/spec.md`

## Summary

Install the daemon as a macOS service under a hidden account, start it at every system start, restart it
after failures and remove it safely. An internal watchdog ends the process when it stops making progress.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: sha2 to compare program files. macOS tools `dscl`, `launchctl` and `sw_vers`

**Storage**: Program, start settings, application folder and service account

**Testing**: Path and stage rules with `cargo test`. Installation, 20 restarts and removal on a real Mac

**Target Platform**: macOS 27.0 or newer on Apple Silicon only. All earlier build and test targets remain

**Project Type**: Background service with a command-line client

**Performance Goals**: Installation takes under 10 minutes. A stalled daemon runs again within 90 seconds

**Constraints**: One start every 10 seconds and 60 seconds without progress while awake

**Scale/Scope**: One Mac

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Installation needs root, checks every path and refuses anything unexpected before changing it |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Each system tool has a fixed path, fixed arguments, no shell and a time limit |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Installation and removal are recorded steps that can be repeated after an interruption |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: The service account has no password, shell or home and can change only its own folders |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Unsafe paths and accounts are tested without root. Real results are recorded |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Only the four permitted items are added. The watchdog is one thread |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core lists the steps. Only `platform` calls macOS tools |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: macOS 27 on Apple Silicon is confirmed in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step. The administrator runs all installation commands |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: the M2 evidence from 020 must be complete before coding |

**Requirements covered**: RS-1, RS-3, RS-9

**Threat model changes**: A planted program or link during installation, and an account with the same name.
Mitigations are protected folders, checks on opened files and refusal of unknown accounts. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/021-install-macos-service/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/installation.md          # Installation
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── installation.rs            # Steps, repeat and removal
└── progress.rs                # When the watchdog must act
crates/platform/src/macos/
├── system_version.rs
├── service_account.rs
├── safe_paths.rs
└── launch_service.rs
crates/daemon/src/watchdog.rs
crates/cli/src/commands/       # install.rs and uninstall.rs
packaging/com.sig-comm.daemon.plist # Start settings
docs/install.md
docs/evidence/m3.md
```

**Structure Decision**: Adds macOS service code to `platform`. See the [installation
contract](contracts/installation.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Progress rule**: Test stalls, sleep, idle and offline in simulated time
2. **Watchdog**: Test a blocked main thread and a blocked state thread in a real process
3. **Safe paths and system check**: Test links, writable parents, old macOS and Intel before any change
4. **Installation steps**: Test an interruption after every step and a repeated run
5. **Service account**: Test an unrelated existing account and the created properties
6. **Removal**: Test both choices, and that app accounts are untouched
7. **Real Mac**: Record 20 restarts, logout, user switching, disk encryption check and removal

## Complexity Tracking

No exceptions needed.
