# Implementation Plan: Clearer Status, Lists and Account Advice

**Branch**: `feature/033-clarify-status-and-lists` (owner-created) | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Replace the public list command with list-contacts and list-groups. Reuse the root-only trusted snapshot and split its renderer. Correct the restart label and explain Signal's 30-day and 45-day rules.

**Dependencies**: 009 and 019 are implemented. This is the first feedback feature in the specification index. Keep list rendering compatible with 032's later self indicator.

## Technical Context

| Item | Decision |
| --- | --- |
| Language | Rust 1.100.1, edition 2024; local rustc matches the pinned MSRV. |
| Dependencies | Existing Clap and control-contract dependencies. No new dependency. |
| Storage | No change. Keep the current restart-count field and rolling-window calculation. |
| Testing | Existing Cargo integration tests, fake Signal transport and controllable time; targeted tests first. |
| Platform | macOS first. Keep existing Linux build/network-free CI checks; Linux distribution is deferred. Windows deferred. |
| Project | Existing seven-crate CLI and daemon; no new service. |
| Performance | Preserve NF-1/NF-2/NF-3/NF-8; no daemon background polling or budget increase. |
| Scale and limits | Existing root-only control access, bounded contact/group snapshot and frame limits. |

## Constitution Check

These are design checks, not claims that implementation or release tests passed. Source: the
[constitution](../../.specify/memory/constitution.md). Recheck during implementation.

| Gate | Before research | After design | Evidence |
| --- | --- | --- | --- |
| I. Security first | PASS | PASS | Keep root authorization before parsing and escape every displayed alias and ID. Both commands remain read-only. |
| II. Official Signal only | PASS | PASS | Preserve exact existing Signal pins; no unofficial client or custom cryptography. |
| III. Safe and bounded | PASS | PASS | No new collection, connection or wait; reuse existing control limits. Keep unsafe forbidden. |
| IV. Commit before ack | PASS | PASS | No new accepted work or commit point; list queries use the current stored snapshot. |
| V. Least privilege | PASS | PASS | Existing service/app/root boundaries; private content and identifiers stay out of diagnostics. |
| VI. Test first | PASS | PASS | Each delivery slice starts with a failing regression or refusal test; quickstart separates fake and official evidence. |
| VII. Minimal | PASS | PASS | Reuse current crates and paths; choices and rejected alternatives are in research. No speculative features. |
| VIII. Clear boundaries | PASS | PASS | Domain decisions stay in core, OS calls in platform, Signal handling in signal; contracts document public behavior. |
| IX. Clear scope | PASS | PASS | Clarified spec and resolved research; acceptance tests and interface contract define completion. |
| X. Owner controls Git | PASS | PASS | No Git commands or branch creation. Branch above is the planned owner branch. |
| Constraints | PASS | PASS | Pinned MSRV, official components and upgrade restrictions retained. Earlier live release evidence remains a release gate. |

**Requirements covered**: SL-2, RS-7, CLI-3, baseline operator workflow; FR-001–FR-004.

**Threat model changes**: No new trust boundary. Keep T11/T13/T17 controls and test non-root refusal, escaped output and no message content in either list.

## Project Structure

Keep the existing crate layout. The following paths are relative to the repository root.

| Path | Change |
| --- | --- |
| `crates/cli/src/lib.rs`, `crates/cli/src/commands/list.rs` | Replace Clap List with ListContacts/ListGroups and split renderers. Keep internal Request::List snapshot reuse; it is not a CLI alias. |
| `crates/cli/src/commands/status.rs` | Change only the restart-count label. |
| `crates/cli/tests/commands.rs`, `crates/daemon/src/trust_commands.rs`, `crates/cli/tests/group_commands.rs`, `crates/daemon/tests/status_format.rs` | Check help, removal, empty views and repair hints. Assert the label in the CLI and the numeric field in the daemon. |
| `README.md`, `docs/contacts.md`, `docs/groups.md`, `docs/terminal.md`, `docs/app-guide.md`, `docs/account.md`, `docs/validation.md` | Replace supported CLI examples and correct account advice. |
| `docs/requirements.md`, `crates/daemon/src/trust_commands.rs`, active trust/group command contracts | Update operator workflow and repair hints that still tell users to run list; preserve historical records. |

Feature artifacts are [research](research.md), [data model](data-model.md),
[contract](contracts/operator-commands.md) and [validation guide](quickstart.md).

## Delivery Order

1. Write failing CLI/help and list-output tests, then replace the public command and split the existing renderer.
2. Write a status-label regression, then update that label without changing the status wire contract.
3. Update supported usage examples, baseline command table, repair hints and the verified Signal advice. Test non-root and upgrade-held read behavior remains unchanged.

## Verification and Handoff

Follow [quickstart.md](quickstart.md). Run targeted failing-first tests, then the repository checks with
`bash scripts/check.sh --offline --all`. A skipped check is not a pass. Record live evidence in
`docs/validation.md`; do not copy simulated results into official-app evidence.

This planning run checks document structure, requirement coverage, references and cross-feature
contracts. It does not run application builds or tests.

No constitution exception is requested. Detailed executable work items belong in `tasks.md`.
