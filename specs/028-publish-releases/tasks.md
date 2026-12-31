# Tasks: Publish Downloadable GitHub Releases

This is the implementation record. Unchecked items require verification in the
[release validation guide](../../docs/validation.md).

**After M3** · PF-1, RS-1, RS-8 · [Specification index](../README.md) ·
[Constitution](../../.specify/memory/constitution.md)

**Inputs** [spec.md](spec.md), [plan.md](plan.md)

**Prerequisites** [021](../021-install-macos-service/tasks.md), [022](../022-upgrade-safely/tasks.md),
[023](../023-verify-service-release/tasks.md).

## Tasks

- [X] T001 Test success, refusals and interruptions with a simulated publisher in
  `scripts/tests/publish-release-test.sh`.
- [X] T002 Build, check, tag and publish in `scripts/publish-release.sh`.
- [X] T003 Add the owner's steps to `docs/install.md`.
- [ ] T004 Publish a preview and install it on a supported Mac. Only the project owner can.
