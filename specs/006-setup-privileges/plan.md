# Implementation Plan: Administrator Control and Safe Startup

**Branch**: `feature/006-setup-privileges` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/006-setup-privileges/spec.md`

## Summary

Add the root-only control socket, the validated settings file, all-or-nothing reload and a daemon that stays
available for diagnosis when it cannot carry messages.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: tokio, nix, serde, serde_json, toml and clap

**Storage**: `settings.toml`, owned by root. The daemon can read it and cannot change it

**Testing**: `cargo test` with simulated caller identities, plus real root and ordinary accounts in a
separate run

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: `status` answers within one second

**Constraints**: 4 control connections, 64 KiB for each request and 5 seconds to send it

**Scale/Scope**: Two commands now (`status`, `reload`). Later specs add their own to the same path

## Constitution Check

Source: `.specify/memory/constitution.md`. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: A caller is identified by the operating system before one byte is read. Everyone except root is refused |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Connections, request size, time and settings size (256 KiB) are limited. Excess is refused |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Settings are checked completely, then replaced in one transaction |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Settings are changed only by root. `status` has a fixed format without identities |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Each refused caller and each prepared startup fault has a test that needs no root |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One small protocol shared with the app side. No web server |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core decides readiness from facts. Sockets and files stay in the adapters |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Root means effective user ID 0, as confirmed in the spec |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: Identity checks are in `platform`, with macOS and Linux versions |

**Requirements covered**: RS-6, baseline section 3

**Threat model changes**: An ordinary user or app calling administrator functions, and weak settings.
Mitigations are the separate socket, effective user ID check and file ownership check. Test: every command
is tried as each kind of caller.

## Project Structure

### Documentation (this feature)

```text
specs/006-setup-privileges/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/admin-control.md         # Administrator control path
├── contracts/settings-file.md         # Settings file
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/contract/src/
├── lines.rs                   # Size-limited JSON lines
├── client.rs                  # Verifies the daemon before sending
├── control.rs                 # Administrator requests and answers
└── status.rs                  # Status format
crates/core/src/
├── settings.rs                # Valid settings only
└── readiness.rs               # Ready or blocked, with recovery step
crates/platform/src/caller.rs  # Caller identity from the operating system
crates/daemon/src/
├── control_socket.rs
├── panic_hook.rs              # Aborts on a panic outside envelope handling
├── settings_file.rs
└── state_thread.rs            # Owns the store and all decisions
crates/cli/src/commands/       # status.rs and reload.rs
```

**Structure Decision**: Creates `contract`. The state thread from
[002](../002-design-architecture/contracts/component-boundaries.md) starts here because reload is the first
command that changes state.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Caller identity**: Test root, administrator group member, ordinary user and unidentified caller
2. **Settings**: Test unknown, repeated, conflicting and weakly protected settings. Then write the parser
3. **Control path**: Test size, time and connection limits before adding commands
4. **Reload**: Test that an invalid file changes nothing and that a forced stop leaves the old or the new
   settings
5. **Blocked state**: Test each prepared fault: missing settings, unsafe permissions, damaged data and no
   account
6. **Status**: Test the output for each fault, with a recovery step and no identity

## Complexity Tracking

No exceptions needed.
