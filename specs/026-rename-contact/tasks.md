# Tasks: Rename a Contact

This is the implementation record. Unchecked items require verification in the
[release validation guide](../../docs/validation.md).

**After M3** · TR-9 · [Specification index](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** [spec.md](spec.md), [plan.md](plan.md)

**Prerequisites** [009](../009-setup-trust/tasks.md), [018](../018-handle-trust-changes/tasks.md).

## Tasks

- [X] T001 Write failing tests for the rule in `crates/core/tests/trust_rules.rs`, the command and its
  refusals in `crates/daemon/tests/contact_trust.rs`, waiting work across restarts in
  `crates/daemon/tests/handover.rs` and the command line in `crates/cli/tests/trust_commands.rs`.
- [X] T002 Add the request in `crates/contract/src/control.rs`, the rule in `crates/core/src/trust.rs`, the
  change in `crates/daemon/src/state/trust.rs` and the command in `crates/cli/src/commands/rename.rs`.
- [X] T003 Add TR-9 to `docs/requirements.md` with its owner, and the steps to `docs/contacts.md`.
- [ ] T004 Follow the validation in [plan.md](plan.md) on an installed service with a real contact.
