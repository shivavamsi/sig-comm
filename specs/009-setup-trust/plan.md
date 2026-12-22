# Implementation Plan: Contact Trust

**Branch**: `feature/009-setup-trust` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/009-setup-trust/spec.md`

## Summary

Deny everyone by default and approve contacts by authenticated account ID. Phone numbers are checked
strictly, but the official components cannot turn an unknown number into an account ID, so number approval
guides the administrator to the pending list.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-protocol for identities and safety numbers. No new library

**Storage**: Contacts, suspensions and up to 100 pending senders in the database

**Testing**: `cargo test`, property tests for numbers and names, and the simulated service

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Approving a pending contact takes under one minute

**Constraints**: 100 pending entries, 500 contacts, and 60 unknown-sender checks in any 60 seconds

**Scale/Scope**: One administrator and a small contact list

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: The only answer to an unknown ID is deny. Names, numbers and text are never compared for permission |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Sender identity comes from libsignal's certificate checks and Signal's verified connection |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Numbers, IDs and names become checked types at the edge |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Each trust change is one transaction. A stale confirmation is refused |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Unknown senders leave only an ID, time and count. Numbers are never stored |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Every refusal and every attempt to bypass a suspension has a test |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: No directory lookup code, because it cannot give a usable answer |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `trust.rs` holds the rules without I/O |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The owner confirmed approval through `pending` |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: No platform-specific code |

**Requirements covered**: TR-1, TR-2, TR-5, TR-7, TR-8

**Threat model changes**: A copied name, a reassigned number, a changed identity, a flood of strangers and
harmful terminal characters. Mitigations are ID-only permission, suspension, limits and cleaned output. Each
has a test.

## Project Structure

### Documentation (this feature)

```text
specs/009-setup-trust/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/trust-commands.md        # Trust commands
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── phone_number.rs            # Strict format
├── alias.rs                   # Unique short names
├── trust.rs                   # Approve, suspend, verify and remove
├── pending.rs                 # Limited list of unknown senders
└── safe_text.rs               # Harmless terminal output
crates/signal/src/
├── sender.rs                  # Authenticated sender without reading the message
└── identity.rs                # Current identity and safety number
crates/store/src/trust.rs
crates/cli/src/commands/       # trust.rs, untrust.rs, verify.rs, pending.rs, list.rs
```

**Structure Decision**: Adds trust rules to the core and five commands to the control path. See the [trust
commands](contracts/trust-commands.md).

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Number format**: Test the accepted form and every refused form with generated input
2. **Trust rules**: Test approve, remove, suspend and verify, including every attempted bypass
3. **Sender identity**: Test sealed, unsealed, expired and forged senders without reading the message
4. **Pending list**: Test 101 senders, a flood and that no text is ever stored
5. **Commands**: Test confirmation, stale confirmation and ambiguous names
6. **Valid number**: Test that a valid number changes nothing and explains the next step

## Complexity Tracking

No exceptions needed.
