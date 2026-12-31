# Implementation Plan: Show a Pending Sender's Number

**Branch**: `feature/029-show-sender-number` (owner-created) | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Show an optional number from a validated sender certificate in administrator pending views. Reuse the existing phone-number type and pending record lifecycle. Never decrypt a stranger's message body for identification.

**Dependencies**: 009 and 027 are implemented. Shares the pending record with 032.

## Technical Context

| Item | Decision |
| --- | --- |
| Language | Rust 1.100.1, edition 2024; local rustc matches the pinned MSRV. |
| Dependencies | Existing libsignal, prost, rusqlite and serde. No new dependency. |
| Storage | One bounded optional number per pending sender; pending record version 2 reads version 1. SQLite layout stays 1. |
| Testing | Existing Cargo integration tests, fake Signal transport and controllable time; targeted tests first. |
| Platform | macOS first. Keep existing Linux build/network-free CI checks; Linux distribution is deferred. Windows deferred. |
| Project | Existing seven-crate CLI and daemon; no new service. |
| Performance | Preserve NF-1/NF-2/NF-3/NF-8; no daemon background polling or budget increase. |
| Scale and limits | At most 100 shared pending sender/group entries; number at most 16 ASCII bytes. Existing disk budget applies. |

## Constitution Check

These are design checks, not claims that implementation or release tests passed. Source: the
[constitution](../../.specify/memory/constitution.md). Recheck during implementation.

| Gate | Before research | After design | Evidence |
| --- | --- | --- | --- |
| I. Security first | PASS | PASS | Validated certificate metadata only; no body, lookup, trust change or app visibility. |
| II. Official Signal only | PASS | PASS | Preserve exact existing Signal pins; no unofficial client or custom cryptography. |
| III. Safe and bounded | PASS | PASS | Reuse PhoneNumber parsing, the 100-entry eviction and existing intake bounds. Keep unsafe forbidden. |
| IV. Commit before ack | PASS | PASS | The order of saving and acknowledging a stranger's message does not change. |
| V. Least privilege | PASS | PASS | Existing service/app/root boundaries; private content and identifiers stay out of diagnostics. |
| VI. Test first | PASS | PASS | Each delivery slice starts with a failing regression or refusal test; quickstart separates fake and official evidence. |
| VII. Minimal | PASS | PASS | Reuse current crates and paths; choices and rejected alternatives are in research. No speculative features. |
| VIII. Clear boundaries | PASS | PASS | Domain decisions stay in core, OS calls in platform, Signal handling in signal; contracts document public behavior. |
| IX. Clear scope | PASS | PASS | Use the last checked message and the existing stranger-check limit. |
| X. Owner controls Git | PASS | PASS | No Git commands or branch creation. Branch above is the planned owner branch. |
| Constraints | PASS | PASS | Pinned MSRV, official components and upgrade restrictions retained. Earlier live release evidence remains a release gate. |

**Requirements covered**: TR-2, TR-7, TR-8, SP-2, NF-7, NF-8; FR-001–FR-005.

**Threat model changes**: Update T01/T02/T10 in `docs/threat-model.md`: a number is an identification hint, never an authorization key. Test forged/expired certificates, unchanged trust, no stranger-body reads and no number in diagnostics. Document that missing metadata cannot establish the sender's privacy setting.

## Project Structure

Keep the existing crate layout. The following paths are relative to the repository root.

| Path | Change |
| --- | --- |
| `crates/signal/src/envelope.rs` | Read the optional number only after sender-certificate validation; add it to FromDevice. |
| `crates/core/src/pending.rs`, `crates/core/src/phone_number.rs` | Add optional PhoneNumber to PendingSender; retain redacted Debug and existing parser. |
| `crates/store/src/trust.rs` | Extend pending serialization and pass the number to the existing `note_pending`. |
| `crates/daemon/src/state/receiving.rs`, `crates/daemon/src/state/trust.rs`, `crates/daemon/src/trust_commands.rs` | Pass the last checked number to pending storage and rechecked inspection results. |
| `crates/contract/src/trust.rs`, `crates/cli/src/commands/pending.rs` | Add nullable phone_number to the two administrator views and render its fallback. |
| `crates/signal/tests/envelope.rs`, `crates/daemon/tests/contact_trust.rs`, `crates/cli/tests/trust_commands.rs` | Add metadata-boundary, persistence and privacy regressions; extend existing store trust tests. |

Feature artifacts are [research](research.md), [data model](data-model.md),
[contract](contracts/pending-numbers.md) and [validation guide](quickstart.md).

## Delivery Order

1. First write failing privacy and certificate tests using the existing signed-number simulator fixture. Add the bounded optional metadata to FromDevice.
2. Add old-record, replacement, clearing, restart and eviction tests, then extend pending storage without changing contact records.
3. Add administrator-only contract/CLI tests, then wire list and inspection. Recheck the request after the asynchronous identity lookup.
4. Update TR-7, 009 FR-014, the pending contracts, `docs/contacts.md`, architecture and threat-model sections. Run the validation guide.

## Verification and Handoff

Follow [quickstart.md](quickstart.md). Run targeted failing-first tests, then the repository checks with
`bash scripts/check.sh --offline --all`. A skipped check is not a pass. Record live evidence in
`docs/validation.md`; do not copy simulated results into official-app evidence.

This planning run checks document structure, requirement coverage, references and cross-feature
contracts. It does not run application builds or tests.

No constitution exception is requested. Detailed executable work items belong in `tasks.md`.
