# Implementation Plan: Vetted Dependencies

**Branch**: `feature/004-setup-dependencies` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/004-setup-dependencies/spec.md`

## Summary

Add libsignal and Signal's message definitions as exact, matching revisions, and make the checks refuse
anything outside the rules. Prove both with a local encryption test and a text round trip.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-protocol, libsignal-net and libsignal-net-chat (git, exact commit),
prost and prost-build. Test only: proptest, rand, serde_json and toml_edit

**Storage**: None. Release details are recorded in the source tree

**Testing**: `cargo test` with libsignal's in-memory stores, plus one prepared bad dependency for each rule

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: A clean build stays within the 30-minute automated limit

**Constraints**: No account and no network at run time. Only libraries that a current spec needs

**Scale/Scope**: libsignal's own lock file lists 629 packages. Ours will contain the part we use

## Constitution Check

Source: `.specify/memory/constitution.md`. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Unknown sources, licenses and versions are refused by default |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | OPEN: matching versions unknown | PASS: Code and schemas come only from `github.com/signalapp`, and `cargo deny` bans known third-party clients |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Project code stays free of unsafe code. Generated code is checked by the same lint |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | N/A: nothing is stored |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Tests use generated sample data only |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Each refusal rule has a prepared dependency that must fail |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: Nine direct dependencies, each with a vetting record. Memory is first measured in 012 |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Only `signal` may depend on libsignal |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: License, waiting period and exception rules are confirmed |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: The owner reviews and commits lock file changes. Only the `boring-sys` build runs git (constitution 1.5.0) |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: AGPL-3.0-only and its full text are added. A monthly review procedure is written |

**Requirements covered**: SP-5, baseline section 2

**Threat model changes**: A malicious or compromised dependency. Mitigation: seven-day wait, exact versions,
allowed sources and lock file review. Test: each prepared bad dependency is refused.

## Project Structure

### Documentation (this feature)

```text
specs/004-setup-dependencies/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                       # Exact versions and Signal's patched libraries
.cargo/config.toml               # Seven-day waiting period
deny.toml                        # Signal sources, licenses and boundary rules
LICENSE                          # AGPL-3.0-only
crates/signal/
├── Cargo.toml
├── build.rs                     # Generates code from the message definitions
├── protos/                      # Copied from one Signal Desktop release, unchanged
└── src/
    ├── lib.rs
    └── release.rs               # Pinned versions and publication times
crates/signal/tests/             # Encryption, text round trip and release age
docs/dependencies.md             # Vetting record for each direct dependency
docs/signal-review.md            # Monthly review procedure and log
```

**Structure Decision**: Creates the `signal` crate. The message definitions sit beside the only code that
uses them.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Release rules**: Test the age rule one millisecond before and exactly at seven days, and with a
   recorded security exception
2. **Pinned components**: Choose the pair by rule R1. Test local encryption, decryption and an unchanged
   text round trip on both platforms
3. **Refusal rules**: Prepare one dependency for each forbidden case. Then complete `deny.toml`
4. **Records**: Write the vetting records, license and sources. Test that every direct dependency has a
   record
5. **Monthly review**: Write the procedure and carry it out once for a newer release

## Complexity Tracking

No exceptions needed.
