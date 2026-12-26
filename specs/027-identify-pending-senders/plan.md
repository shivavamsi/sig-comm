# Implementation Plan: Identify a Sender Before Approval

**Branch**: `feature/027-identify-pending-senders` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

## Summary

`sig-comm pending <account-id>` shows the safety number of one sender who is waiting, to compare with that
person before `trust contact`. It changes nothing.

## Design

- **Daemon** (`trust_commands.rs`, `state/trust.rs`): refuses any account that is not in the pending list, asks
  Signal for its identity with the lookup that approval already uses, checks the list again, and returns the
  account ID and safety number. Nothing is saved.
- **Command line** (`commands/pending.rs`): without an ID the list says that Signal gives no name and how to
  check one. With an ID it shows the number and how to compare it.
- **Control protocol**: `{"command":"inspect_pending","account_id":"..."}`. An older daemon refuses it.
- **Held upgrade**: refused. It changes nothing, but it would reach Signal.
- No new dependency, data layout or trust boundary.

## Names

[009 R5](../009-setup-trust/research.md#r5-display-names) found no name that can be had without decrypting a
stranger's message, so no name is kept or shown. FR-001's display name stays open until Signal offers one.

## Rejected

- **Reading the approval prompt and stopping there**: it works today, but it asks for an alias first and one
  `yes` approves.
- **Saving the number that was compared**: approval looks the identity up again, so a saved one decides nothing.

## Validate

Follow [Which ID is Sam's](../../docs/contacts.md#how-do-i-know-which-id-is-sams) with two accounts waiting,
and compare the number with Signal's own app.
