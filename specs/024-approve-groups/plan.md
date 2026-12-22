# Implementation Plan: Group Approval and Receiving

**Branch**: `feature/024-approve-groups` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/024-approve-groups/spec.md`

## Summary

Approve groups by authenticated group ID and accept text from confirmed current members. The daemon reads
group state itself with Signal's credentials and definitions, because libsignal has no ready client for it.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: zkgroup and libsignal-net from libsignal, and Signal's `Groups.proto`

**Storage**: Groups, confirmed members, their identities and suspensions

**Testing**: `cargo test` with a simulated group service, then a real group for the M4 evidence

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Review and approval take under two minutes

**Constraints**: 20 groups, 100 members in each, one membership request at a time for each group and 10
seconds for an answer

**Scale/Scope**: A few personal groups

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Each sender must be a confirmed current member and not suspended or revoked. Without confirmation the text is withheld |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | OPEN: no ready group client | PENDING: zkgroup and official definitions are available. The connection to the group service must be proven with libsignal's own network code before coding |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Group size, group count, answers and requests are limited |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Membership is confirmed before the transaction, and the event stores its version |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Titles, members and IDs never reach a log. Titles are cleaned before display |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: The simulated service covers joins, departures, invitations, old answers and failures |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One request type is added. No group management is offered |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: `group.rs` holds the rules without I/O |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Receiving is separate from sending in 025 |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: the M3 evidence from 023 must be complete |

**Requirements covered**: TR-3

**Threat model changes**: A former member who still writes, a copied title and a member with a changed
identity. Mitigations are confirmed membership, group ID and suspension. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/024-approve-groups/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
├── contracts/group-commands.md        # Group commands
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── group.rs                   # Approval, members and eligibility
└── member_identity.rs         # Suspension without a contact
crates/signal/src/groups/
├── credentials.rs             # Daily credentials from Signal
├── membership.rs              # Request and check of group state
└── messages.rs                # Group messages and sender keys
crates/signal/protos/Groups.proto
crates/store/src/groups.rs
crates/cli/src/commands/trust_group.rs
docs/evidence/m4.md
```

**Structure Decision**: Adds a `groups` folder to `signal`. See the [group
commands](contracts/group-commands.md).

## Implementation Outline

Use isolated tests until membership, revocation and suspension checks pass. Only then enable group delivery to apps.

Each step starts with its failing tests and ends with all checks passing.

1. **Connection proof**: Read one real group with the test account through official components. Stop and
   report if this is impossible
2. **Eligibility**: Test members, later joiners, former members, invitees, revoked and suspended people. Test that nobody
   else is decrypted
3. **Membership**: Test new, old, missing, oversized and wrong answers, and a changed timer
4. **Receiving**: Test group messages, sender keys and the shared sender limit
5. **Approval**: Test the complete audience, a change during confirmation and 101 members
6. **Suspension**: Test `verify <account-id>`, and that it creates no contact
7. **Leaving**: Test that the chat assignment is disabled
8. **Evidence**: Record a real exchange, a join and a departure

## Complexity Tracking

No exceptions needed.
