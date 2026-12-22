# Implementation Plan: Account Linking

**Branch**: `feature/008-link-account` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/008-link-account/spec.md`

## Summary

Link the daemon to the dedicated account with a QR code, confirm the identity before saving anything as
active, and retire old state completely when relinking. Registration of the new device uses Signal's own
endpoint through libsignal, because libsignal has no ready function for it.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-net-chat and libsignal-protocol, the provisioning code in libsignal, and
qrcode for terminal output

**Storage**: Account identity keys, credentials and link number in the private database

**Testing**: `cargo test` with the simulated service, then one real linking test with the owner's test
account

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Under three minutes including the phone steps

**Constraints**: One attempt at a time. Each QR code lasts 45 seconds and an attempt ends after 5 minutes

**Scale/Scope**: One account

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Only root can link. The account is shown and confirmed before activation |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Provisioning and key code come from libsignal. The one missing request follows Signal Desktop's definition |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Provisioning data is limited in size and parsed before use. Every wait has a limit |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Activation is one transaction. A lost registration answer leaves the daemon unlinked and tells the administrator to check the phone |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: QR content and keys exist only in memory until activation and never reach a log |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Cancel, expiry, refusal and a stop at each stage run against the simulation |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One small QR library. Unneeded account secrets are not stored |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core owns the linking stages. Network and terminal code stay outside |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The scope is one account, with no registration or history |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: The live test is recorded as M1 evidence |

**Requirements covered**: AC-1, AC-2, SL-2

**Threat model changes**: Someone photographs the QR code, or a wrong account is linked. Mitigations are
short life, local display and confirmation. Test: expired and reused codes fail, and declining leaves
nothing.

## Project Structure

### Documentation (this feature)

```text
specs/008-link-account/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/link-command.md          # Link command
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/link.rs            # Stages, confirmation and retirement
crates/signal/src/
├── provisioning.rs                # QR session and encrypted answer
└── register_device.rs             # The one request that libsignal lacks
crates/store/src/account.rs        # Active link and retirement
crates/cli/src/commands/link.rs    # QR code and confirmation
docs/account.md                    # Phone preparation, limits and unlinking
```

**Structure Decision**: Adds linking to the control path from 006. See the [link
command](contracts/link-command.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Stages**: Test every order of scan, cancel, expiry and confirmation in the core
2. **Provisioning**: Test a valid, altered, oversized and late answer from the phone
3. **Registration**: Test the request against the simulation, including a lost answer
4. **Activation**: Test forced stops before and after confirmation
5. **Unlinking**: Test that Signal's refusal stops both directions and survives a restart
6. **Relinking**: Test counts, confirmation, final results for unfinished sends, and account-specific suspensions
   across A → B → A
7. **Real account**: Link once with the test account and record the result

## Complexity Tracking

No exceptions needed.
