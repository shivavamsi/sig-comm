# Tasks: Group Approval and Receiving

**M4 Groups** · TR-3 · [Implementation order](../README.md) · [Constitution](../../.specify/memory/constitution.md)

**Inputs** — [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/group-commands.md](contracts/group-commands.md), [quickstart.md](quickstart.md)

**Prerequisites** — [020](../020-terminal-messaging/tasks.md). Paths in tasks are relative to the repository root.

**Before coding** — Resolve the pending checks in the plan.

- `zkgroup` and official definitions are available. The connection to the group service must be proven with libsignal's own network code before coding.
- The M3 evidence from 023 must be complete.

## Status on 2026-12-25

Built against a simulated group service, as the owner chose with the M3 gate still open
([m4.md](../../docs/evidence/m4.md)). T002, T022 and T023 are open: they need a real group and a Linux machine.

- Signal's group code is in `crates/signal/src/groups.rs` and `groups/storage.rs`, not the files T008 and T009
  name. Tests for bad credentials and group answers (T003) are in `groups.rs`.
- Stories were checked together, not one at a time (T010, T015, T020).
- A group is picked by its ID, never its title, so titles that look alike cannot approve the wrong one.
- While Signal cannot be reached about a group, it is asked again every 10 seconds, not once a minute.
- `replay_end` (015 FR-003) waits up to 30 seconds for a waiting message of a group Signal has not confirmed,
  then goes without it. Waiting for longer would stop an app's other chats during an outage.

## Phase 1: Setup

- [X] T001 Verify prerequisites in `specs/README.md`. Verify the M3 gate in `docs/evidence/m3.md`. Check `specs/024-approve-groups/spec.md` and `specs/024-approve-groups/plan.md` against `docs/requirements.md`. Resolve conflicts and obtain owner confirmation for any open behavior, security or storage assumptions before coding.
- [ ] T002 Before feature coding obtain recorded proof in `docs/evidence/m4.md` that the pinned official network and group components can authenticate and read a consenting test group. Stop and report if unavailable.

## Phase 2: Foundation (blocking)

Use isolated tests until membership, revocation and suspension checks pass. Only then enable group delivery to apps.

- [X] T003 Verify the 004 pin and approved proof. Create failing tests in `crates/signal/tests/group_state.rs` for malformed credentials, wrong version and stale or unauthenticated membership.
- [X] T004 Add unchanged `crates/signal/protos/Groups.proto` to `crates/signal/build.rs` only after the gate.

**Rules** — Principles III, VI and VII and [After Every Code Change](../../.specify/memory/constitution.md#after-every-code-change) apply to every task.

**Focused checks** — Run `cargo test --locked --workspace --test group_commands` and `cargo test --locked --workspace --test group_receiving`. Limit each run to implemented stories and the current failing case while developing.

## Phase 3: User Story 1 - Approve a group (Priority: P1) — MVP

**Goal** — The administrator reviews a group's members and approves it under a short name.

**Requirements** — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006, FR-012, FR-013, FR-016

**Independent test** — Approve a test group and send from several members.

### Tests for User Story 1

- [X] T005 [P] [US1] Add contract tests for `specs/024-approve-groups/contracts/group-commands.md` in `crates/cli/tests/group_commands.rs`. Test pending invitations, trust group confirmation, sanitized title collisions, and alias reuse. Refuse changed membership during approval.
- [X] T006 [P] [US1] Add integration tests in `crates/daemon/tests/group_receiving.rs`. Check the trusted contact and own-phone discovery paths, current and later members, nullable sender alias, sender keys, shared direct plus group rate limits, 20/21 groups and 100/101 members. Check that a timer change is saved with the next confirmation. Verify incomplete safeguards keep group delivery to apps disabled.

### Implementation for User Story 1

- [X] T007 [US1] Model group and member records, identities, roles, version, timer and approval lifecycle in `crates/core/src/group.rs`. Store authenticated snapshots and pending group metadata in `crates/store/src/groups.rs` within the shared cap.
- [X] T008 [US1] Obtain credentials with libsignal in `crates/signal/src/groups/credentials.rs` and fetch authenticated membership and the timer in `crates/signal/src/groups/membership.rs`. Limit to one request per group and ten seconds. Never join automatically.
- [X] T009 [US1] Wire `crates/cli/src/commands/trust_group.rs` through `crates/daemon/src/control_socket.rs` to display and recheck all members. Persist the approved initial audience and integrate eligible inbound sender-key traffic via `crates/signal/src/groups/messages.rs` and `crates/daemon/src/receiving.rs`.
- [X] T010 [US1] Run both focused checks and the independent test for US1 in `specs/024-approve-groups/spec.md`. Verify scenarios 1–3 in isolation.

## Phase 4: User Story 2 - Refuse everyone else (Priority: P1)

**Goal** — Former members, invited people and strangers cannot reach the app through the group.

**Requirements** — FR-003, FR-005, FR-007, FR-009, FR-010, FR-011, FR-017

**Independent test** — Send from every kind of non-member.

### Tests for User Story 2

- [X] T011 [P] [US2] Add contract tests for `specs/024-approve-groups/contracts/group-commands.md` in `crates/cli/tests/group_commands.rs`. Check pending invitees, strangers, duplicate titles, missing membership, stale revisions and confirmations exactly 60 seconds old and beyond.
- [X] T012 [P] [US2] Add integration tests in `crates/daemon/tests/group_receiving.rs`. Remove the sender or daemon before delivery, restart with a stale snapshot and block the service. Require denial, disabled routes on exit and no direct permission. Require that strangers, revoked and suspended members are never decrypted, that a direct text from a group-only member is discarded and counted, and at most one refresh per group each minute under a flood.

### Implementation for User Story 2

- [X] T013 [US2] Validate both memberships, minimum message revision and freshness in `crates/core/src/group.rs`. Decide there whether a sender may be decrypted under FR-017 and apply it in `crates/signal/src/sender.rs`. Refresh after restart and withhold unconfirmed text on receipt and replay in `crates/daemon/src/delivering.rs`.
- [X] T014 [US2] Disable departed group assignments in `crates/store/src/groups.rs`. Extend `crates/cli/src/commands/untrust.rs` and `crates/cli/src/commands/pending.rs` without leaving groups or granting direct access. Retire group approvals and members with their link in `crates/store/src/account.rs`, keeping suspensions.
- [X] T015 [US2] Run both focused checks and the independent test for US2 in `specs/024-approve-groups/spec.md`. Verify scenarios 1–3 in isolation and rerun earlier stories for regressions.

## Phase 5: User Story 3 - Respect individual blocks (Priority: P2)

**Goal** — A person who was removed or suspended stays blocked inside an approved group.

**Requirements** — FR-007, FR-008, FR-014, FR-015

**Independent test** — Change the identities of a trusted contact and a group-only member separately. Try stale verification, then verify each current identity and test both direct and group access.

### Tests for User Story 3

- [X] T016 [P] [US3] Add contract tests for `specs/024-approve-groups/contracts/group-commands.md` in `crates/cli/tests/group_commands.rs`. Verify account-ID verification rejects unknown, ambiguous, stale and direct-contact cases. Confirm list exposes suspensions only to an administrator.
- [X] T017 [P] [US3] Add integration tests in `crates/daemon/tests/group_receiving.rs`. Change one identity in multiple groups, restart and relink the same account. Preserve individual revocations, suppress affected input and prove verification never creates direct trust. Test group-only repair, direct refusal and refusal on missing context, revocation or suspension.

### Implementation for User Story 3

- [X] T018 [US3] Persist cross-group suspension and current identity in `crates/core/src/member_identity.rs` and `crates/store/src/groups.rs`. Apply withdrawal effects to affected work and restrict repair to eligible current members.
- [X] T019 [US3] Extend `crates/cli/src/commands/list.rs` and `crates/cli/src/commands/verify.rs` to show suspended IDs and verify only a confirmed current safety number. Never lift audience restrictions. Enable group delivery to apps only after membership, revocation and suspension checks pass.
- [X] T020 [US3] Run both focused checks and the independent test for US3 in `specs/024-approve-groups/spec.md`. Verify scenarios 1–4 in isolation and rerun earlier stories for regressions.

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T021 Check `docs/threat-model.md` against the refusal tests and update any changed trust boundaries. Verify identity suspension across groups and deny membership on stale, forged or unavailable group data.
- [ ] T022 Run `scripts/check.sh` on macOS and Linux with locked builds and network-free tests. Follow `specs/024-approve-groups/quickstart.md` on the designated targets and report measured results for SC-001, SC-002, SC-003 in `specs/024-approve-groups/spec.md`. List failures and skipped checks with reasons.
- [ ] T023 Record a real join, departure and exchange with an official app, a review under two minutes, and refusal when the group service is unavailable in `docs/evidence/m4.md`. Do not enable outbound group traffic here.

## Dependencies & Execution Order

Setup → Foundation → US1 → US2 → US3 → Polish.

Start with authenticated snapshots. Test membership loss and individual blocks separately before enabling inbound group delivery.

## Parallel Examples

After the foundation, write each row’s two `[P]` tests in parallel. Run both before implementation. Finish one row before the next because the stories reuse test files.

| Story | First test task | Second test task |
| --- | --- | --- |
| US1 | T005 in `group_commands.rs` | T006 in `group_receiving.rs` |
| US2 | T011 in `group_commands.rs` | T012 in `group_receiving.rs` |
| US3 | T016 in `group_commands.rs` | T017 in `group_receiving.rs` |

## Implementation Strategy

Start with US1 (Approve a group). Demonstrate its independent test, then add one story at a time. Keep incomplete paths disabled. Finish all stories before closing this spec. Record its evidence before advancing to the next milestone.
