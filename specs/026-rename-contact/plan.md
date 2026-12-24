# Implementation Plan: Rename a Contact

**Branch**: `feature/026-rename-contact` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)

## Summary

`sig-comm rename <alias> <new-alias>` saves the contact's record with the new name. Everything else is kept by
account ID, so nothing else moves.

## Design

- **Rule** (`core/trust.rs`, `may_rename`): the contact exists and no contact has the new name.
- **Daemon** (`state/trust.rs`): reads the settings file from disk and refuses if an app names the old name
  without the new one, then saves. The approval ID stays, so waiting messages stay deliverable.
- **Control protocol**: `{"command":"rename","alias":"...","new_alias":"..."}`. An older daemon refuses it.
- **Held upgrade**: refused, as every change is.
- No new dependency, data layout or trust boundary.

## Rejected

- **Rewriting the settings file**: the daemon never writes it, and it would lose the owner's layout.
- **Requiring the new name alone**: a restart between the edit and the rename would discard waiting messages.
- **Resolving a previous name**: an old name could then quietly point somewhere else later.

## Validate

1. Approve a contact, give an app the chat, and let a message wait.
2. Follow [Rename a contact](../../docs/contacts.md#rename-a-contact), restarting the Mac between steps.
3. The app receives the message under the new name.
