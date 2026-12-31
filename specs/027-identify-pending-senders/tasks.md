# Tasks: Identify a Sender Before Approval

This is the implementation record. Unchecked items require verification in the
[release validation guide](../../docs/validation.md).

**After M3** · TR-2, TR-5, TR-7, TR-8 · [Specification index](../README.md) ·
[Constitution](../../.specify/memory/constitution.md)

**Inputs** [spec.md](spec.md), [plan.md](plan.md)

**Prerequisites** [009](../009-setup-trust/tasks.md).

## Tasks

- [X] T001 Write failing tests for the command, its refusals, the changed identity and the restart in
  `crates/daemon/tests/contact_trust.rs`, the held upgrade in `crates/daemon/tests/held_start.rs` and the
  command line in `crates/cli/tests/trust_commands.rs`.
- [X] T002 Add the request in `crates/contract/src/control.rs`, the answer in `crates/contract/src/trust.rs`,
  the lookup in `crates/daemon/src/trust_commands.rs` and the output in `crates/cli/src/commands/pending.rs`.
- [X] T003 Add the steps to `docs/contacts.md` and the command to `docs/requirements.md`.
- [ ] T004 Compare the number with an official Signal app on an installed service, as [plan.md](plan.md) says.
