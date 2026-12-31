# Implementation Plan: Note to Self

**Branch**: `feature/032-note-to-self` (owner-created) | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Approve and assign the linked account's self chat through the existing contact model. Deliver approved own-device notes under 030's app setting. Send one sync payload to the other devices through the normal durable primary-send path.

**Dependencies**: 030 must be complete; 009 is implemented. Coordinate pending fields with 029 and contact-list output with 033.

## Technical Context

| Item | Decision |
| --- | --- |
| Language | Rust 1.100.1, edition 2024; local rustc matches the pinned MSRV. |
| Dependencies | Existing pinned Signal components, Tokio, serde and rusqlite. No new dependency. |
| Storage | Ordinary link-scoped Contact, PendingSender, route, timer and outgoing records. Self labels are derived, not stored. |
| Testing | Existing Cargo integration tests, fake Signal transport and controllable time; targeted tests first. |
| Platform | macOS first. Keep existing Linux build/network-free CI checks; Linux distribution is deferred. Windows deferred. |
| Project | Existing seven-crate CLI and daemon; no new service. |
| Performance | Preserve NF-1/NF-2/NF-3/NF-8; no daemon background polling or budget increase. |
| Scale and limits | Existing shared 100-entry pending bound and message/queue budgets. Global OUT-7 part-attempt limit; no own inbound per-sender limit. |

## Constitution Check

These are design checks, not claims that implementation or release tests passed. Source: the
[constitution](../../.specify/memory/constitution.md). Recheck during implementation.

| Gate | Before research | After design | Evidence |
| --- | --- | --- | --- |
| I. Security first | PASS | PASS | Require explicit self-chat approval and app assignment; derive own status only from the active ACI, not a number or supplied flag. |
| II. Official Signal only | PASS | PASS | Preserve exact existing Signal pins; no unofficial client or custom cryptography. |
| III. Safe and bounded | PASS | PASS | Reuse contact, pending, queue and send bounds. No alternate self store or send loop. Keep unsafe forbidden. |
| IV. Commit before ack | PASS | PASS | Unapproved-note protocol changes and pending metadata commit together. Accepted self sends use normal attempt/result transactions. |
| V. Least privilege | PASS | PASS | Existing service/app/root boundaries; private content and identifiers stay out of diagnostics. |
| VI. Test first | PASS | PASS | Each delivery slice starts with a failing regression or refusal test; quickstart separates fake and official evidence. |
| VII. Minimal | PASS | PASS | Reuse current crates and paths; choices and rejected alternatives are in research. No speculative features. |
| VIII. Clear boundaries | PASS | PASS | Domain decisions stay in core, OS calls in platform, Signal handling in signal; contracts document public behavior. |
| IX. Clear scope | PASS | PASS | A fresh note establishes the timer after approval. Use normal device lookup and send failure rules. |
| X. Owner controls Git | PASS | PASS | No Git commands or branch creation. Branch above is the planned owner branch. |
| Constraints | PASS | PASS | Pinned MSRV, official components and upgrade restrictions retained. Earlier live release evidence remains a release gate. |

**Requirements covered**: AC-2, TR-1, TR-2, TR-5, TR-6, TR-7, IN-5, IN-6, OUT-3, OUT-5, OUT-7; FR-001–FR-006.

**Threat model changes**: Update T01/T02/T04/T07 in `docs/threat-model.md`: another device of the same account can supply input only after self approval. Test pre-approval discard/no replay, disabled apps, relink, stale confirmation, active/unknown timers, unavailable device lookup and uncertain self submission. Approval is explicit even though no safety-number comparison applies.

## Project Structure

Keep the existing crate layout. The following paths are relative to the repository root.

| Path | Change |
| --- | --- |
| `crates/daemon/src/state/receiving.rs`, `crates/store/src/trust.rs` | Recognize authenticated self destinations and record pending metadata inside LinkChange without retaining the body. |
| `crates/store/src/incoming.rs`, `crates/store/src/trust.rs` | Withdraw by self chat only. Preserve group permissions, other queued events and device sessions. |
| `crates/daemon/src/state/trust.rs`, `crates/daemon/src/trust_commands.rs` | Use local own identity for approval; derive the self label and recheck active link at confirmation. |
| `crates/contract/src/trust.rs`, `crates/cli/src/commands/pending.rs`, `crates/cli/src/commands/trust.rs`, `crates/cli/src/commands/list.rs` | Show explicit self status and no safety-number comparison; preserve ordinary-contact behavior and 033 views. |
| `crates/daemon/src/state/sending.rs`, `crates/signal/src/content.rs`, `crates/signal/src/sync.rs` | Prepare the self sent-copy as the primary payload, exclude current device and skip duplicate secondary copying. |
| `crates/daemon/tests/contact_trust.rs`, `crates/daemon/tests/send_requests.rs`, `crates/daemon/tests/sending_interruptions.rs`, `crates/daemon/tests/terminal_program.rs` | Prove explicit approval, two-way notes, relink, limits, failure accounting and no echo. |

Feature artifacts are [research](research.md), [data model](data-model.md),
[contract](contracts/note-to-self.md) and [validation guide](quickstart.md).

## Delivery Order

1. Write failing own-sync pending/approval tests, then add the transaction-aware pending helper and self recognition without a saved body.
2. Write confirmation/link-race and admin-output tests, then reuse ordinary contact approval, local identity, naming and routes. Restrict removal to the self chat.
3. Write self-send payload, device-exclusion, lookup failure and uncertain-outcome tests, then specialize primary submission and suppress the redundant copy.
4. Run own-note filtering, timer, no-listener and relink tests. Update the approval baseline/contracts, account/contacts/terminal/app guides, architecture and threat model.
5. Record official phone-to-app and app-to-phone trials; block release on a missing or duplicate phone note.

## Verification and Handoff

Follow [quickstart.md](quickstart.md). Run targeted failing-first tests, then the repository checks with
`bash scripts/check.sh --offline --all`. A skipped check is not a pass. Record live evidence in
`docs/validation.md`; do not copy simulated results into official-app evidence.

This planning run checks document structure, requirement coverage, references and cross-feature
contracts. It does not run application builds or tests.

No constitution exception is requested. Detailed executable work items belong in `tasks.md`.
