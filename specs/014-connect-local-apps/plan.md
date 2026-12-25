# Implementation Plan: App Connections and Chat Assignment

**Branch**: `feature/014-connect-local-apps` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/014-connect-local-apps/spec.md`

## Summary

Open the app socket, identify each app by its operating system account, check each app’s chat list and
keep slow or hostile apps from affecting others.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: tokio and nix. No new library

**Storage**: App names, user IDs and chat assignments, applied from the settings file

**Testing**: `cargo test` with simulated identities, plus real accounts in a separate run

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Connection and `hello` answer within 100 ms

**Constraints**: 16 apps, one connection each, 8 connections waiting for `hello` for up to 5 seconds, and 30
seconds without reading before disconnection

**Scale/Scope**: Up to 16 apps on one computer

## Constitution Check

Source: `.specify/memory/constitution.md`. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The operating system names the caller. The claimed app name is only compared with it |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: No Signal code |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Connections, partial lines, output and queue shares are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: A changed assignment is one transaction and ends affected connections before new requests |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: The run folder admits only configured users, administrators and the service. Settings are not readable by apps |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Wrong, service and unknown accounts each have a refusal test, and apps sharing an administrator's login have one of their own |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Operating system permissions do the work. No tokens or passwords |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `assignment.rs` and `fair_share.rs` hold the rules without sockets |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: One connection for each app is confirmed for M2 validation |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 013. Folder access rules are specific to macOS and stay in `platform` |

**Requirements covered**: IN-5, IPC-1, IPC-2, IPC-6

**Threat model changes**: A caller acting as an app of another account, replacing the socket or filling the
queue. Mitigations are the caller identity, a protected folder and guaranteed shares. Test: every attempt
outside the connected app's chats is refused.

## Project Structure

### Documentation (this feature)

```text
specs/014-connect-local-apps/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/local-sockets.md         # Local sockets
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── assignment.rs              # One assignment per app and chat
└── fair_share.rs              # Queue space for each app
crates/platform/src/
├── local_accounts.rs          # Ordinary, administrator or service account
└── socket_folder.rs           # Who may reach the sockets
crates/daemon/src/
├── app_socket.rs
├── app_connection.rs          # One task for each app
└── status_socket.rs           # Status for configured users
crates/contract/src/client.rs  # From 006, now also for the app and status sockets
crates/store/src/assignments.rs
```

**Structure Decision**: Adds two sockets beside the control socket. See the [local
sockets](contracts/local-sockets.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Assignments**: Test conflicts, untrusted chats, shared accounts and removed apps.
   Check scope continuity across restart and replacement under the same UID
2. **Folder access**: Test that an unconfigured user cannot reach a socket and an app cannot replace one
3. **Connections**: Test wrong identity, second connection, silent caller and restart
4. **Daemon verification**: Test that the client refuses a false daemon
5. **Fair shares**: Test one full app while others continue
6. **Slow apps**: Test disconnection after 30 seconds without losing an event
7. **Full queue**: Test that messages stay unacknowledged and continue later, with a warning

## Complexity Tracking

No exceptions needed.
