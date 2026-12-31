# Implementation Plan: Show Messages You Send From Other Devices

**Branch**: `feature/030-show-own-messages` (owner-created) | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Read authenticated sent copies from other devices and deliver eligible text through the existing queue. Preserve the actual author and destination separately. Publish is_own and default each app's receive_own_messages setting to true.

**Dependencies**: 015 and 020 are implemented. Build after the terminal presentation work if following the index. Keep self destinations denied until 032.

## Technical Context

| Item | Decision |
| --- | --- |
| Language | Rust 1.100.1, edition 2024; local rustc matches the pinned MSRV. |
| Dependencies | Existing pinned Signal components, Tokio, serde, toml and rusqlite. No new dependency. |
| Storage | Existing incoming record version 3 and index already represent independent sender/chat IDs. No new stored field or database layout. |
| Testing | Existing Cargo integration tests, fake Signal transport and controllable time; targeted tests first. |
| Platform | macOS first. Keep existing Linux build/network-free CI checks; Linux distribution is deferred. Windows deferred. |
| Project | Existing seven-crate CLI and daemon; no new service. |
| Performance | Preserve NF-1/NF-2/NF-3/NF-8; no daemon background polling or budget increase. |
| Scale and limits | Existing 16-app, text, frame, queue-share and disk bounds. Own text alone bypasses per-sender rate accounting. |

## Constitution Check

These are design checks, not claims that implementation or release tests passed. Source: the
[constitution](../../.specify/memory/constitution.md). Recheck during implementation.

| Gate | Before research | After design | Evidence |
| --- | --- | --- | --- |
| I. Security first | PASS | PASS | Authenticate own ACI and non-current source device, then authorize destination chat and each app. Preserve group policy. |
| II. Official Signal only | PASS | PASS | Preserve exact existing Signal pins; no unofficial client or custom cryptography. |
| III. Safe and bounded | PASS | PASS | Reuse existing queues, text/parser limits and bounded duplicate retention; no echo-history ledger. Keep unsafe forbidden. |
| IV. Commit before ack | PASS | PASS | Protocol changes, event copies or discard outcome and duplicate identity commit before Signal acknowledgement. |
| V. Least privilege | PASS | PASS | Existing service/app/root boundaries; private content and identifiers stay out of diagnostics. |
| VI. Test first | PASS | PASS | Each delivery slice starts with a failing regression or refusal test; quickstart separates fake and official evidence. |
| VII. Minimal | PASS | PASS | Reuse current crates and paths; choices and rejected alternatives are in research. No speculative features. |
| VIII. Clear boundaries | PASS | PASS | Domain decisions stay in core, OS calls in platform, Signal handling in signal; contracts document public behavior. |
| IX. Clear scope | PASS | PASS | Clarified spec and resolved research; acceptance tests and interface contract define completion. |
| X. Owner controls Git | PASS | PASS | No Git commands or branch creation. Branch above is the planned owner branch. |
| Constraints | PASS | PASS | Pinned MSRV, official components and upgrade restrictions retained. Earlier live release evidence remains a release gate. |

**Requirements covered**: TR-1, TR-5, TR-6, IN-1–IN-6, SP-2, IPC-5; FR-001–FR-008.

**Threat model changes**: Update T02/T04/T07/T10/T12 in `docs/threat-model.md`: text from another own device now reaches assigned apps by default. Mitigations are the explicit is_own flag, the manual agent’s read-only behavior and the guide’s reply check, per-app filtering, destination-based authorization and device-origin echo suppression. Test every denial on intake and replay, including unsaved suspension state.

## Project Structure

Keep the existing crate layout. The following paths are relative to the repository root.

| Path | Change |
| --- | --- |
| `crates/signal/src/content.rs`, `crates/core/src/admission.rs` | Replace timer-only own-sent reading with ordinary content meaning plus direct destination/original-time metadata. Preserve group context and timer learning. |
| `crates/daemon/src/state/receiving.rs` | Compare the authenticated device with the active link. Select destination approval, bypass only sender-rate records and filter enabled online recipients before saving. |
| `crates/store/src/incoming.rs`, `crates/daemon/src/state/delivering.rs` | Use destination-aware direct authorization/withdrawal and replay. Keep serialized bytes and existing old-record readers. |
| `crates/core/src/settings.rs`, `crates/daemon/src/settings_file.rs`, `crates/daemon/src/state/apps.rs`, `crates/daemon/src/state/trust.rs` | Parse the per-app flag and retire disabled copies with counts. |
| `crates/daemon/src/state.rs`, `crates/daemon/src/app_connection.rs` | Apply the policy at reload and startup. Stop stale or partial writes before reporting success. |
| `crates/contract/src/notification.rs`, `crates/contract/examples/`, `crates/cli/src/display.rs`, `crates/cli/tests/agent_example.rs` | Publish is_own, show me for owner events and test the example’s display and acknowledgement without automatic replies. |
| `crates/signal/tests/content.rs`, `crates/daemon/tests/delivery.rs`, `crates/daemon/tests/group_receiving.rs`, `crates/daemon/tests/receiving_forced_stops.rs` | Prove device origin, target routing, eligibility, filtering, queue failure and replay. |

Feature artifacts are [research](research.md), [data model](data-model.md),
[contract](contracts/own-messages.md) and [validation guide](quickstart.md).

## Delivery Order

1. Write failing content/device-origin tests, then decode supported sent copies and preserve original timestamp and timer semantics.
2. Write destination, withdrawal, multi-app, interrupted write, crash and privacy tests before enabling delivery. Keep self destinations denied.
3. Wire the existing queue, destination checks and app flag together. Retire disabled copies and preserve scopes and assignments.
4. Verify message fixtures, terminal display and the manual agent. Check IN-1, IN-4, IN-5 and IN-6. Update the settings and app contracts, app guides, architecture and threat model.
5. Run crash/restart, privacy and bounded-load checks, then record official phone and second-linked-device interoperability before release.

## Verification and Handoff

Follow [quickstart.md](quickstart.md). Run targeted failing-first tests, then the repository checks with
`bash scripts/check.sh --offline --all`. A skipped check is not a pass. Record live evidence in
`docs/validation.md`; do not copy simulated results into official-app evidence.

This planning run checks document structure, requirement coverage, references and cross-feature
contracts. It does not run application builds or tests.

No constitution exception is requested. Detailed executable work items belong in `tasks.md`.
