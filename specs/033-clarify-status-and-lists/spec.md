# Feature Specification: Clearer Status, Lists and Account Advice

**Feature Branch**: `feature/033-clarify-status-and-lists` (created by the project owner)

**Created**: 2026-12-30

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: "Why does status say restarts in 24 hours?", "Should `list` be renamed to something easier to
understand?" and "Why open Signal on the phone every 30 days? Wouldn't sig-comm keep the account active?"

**Scope check**: One spec of small wording and naming changes. Depends on
[009-setup-trust](../009-setup-trust/spec.md) and [019-report-health](../019-report-health/spec.md). Changes the
command list in section 4 of the [baseline](../../docs/requirements.md).

## Clarifications

### Session 2026-12-30

- Q: Should the old `list` command be removed entirely? → A: Yes. Remove it without an alias and use
  `list-contacts` and `list-groups`.
- Q: Where should suspended group members who are not approved contacts appear? → A: In `list-groups`,
  with their account IDs and verification instructions.

## User Scenarios & Testing

### User Story 1 - List contacts and groups separately (Priority: P1)

`list-contacts` shows who is trusted and `list-groups` shows which groups are.

**Why this priority**: The name `list` does not say what it lists.

**Independent Test**: With one contact, one group and one suspended group member, run both commands.

**Acceptance Scenarios**:

1. **Given** contacts and groups, **When** the administrator runs `list-contacts`, **Then** only contacts are
   shown, with their account IDs and any suspension
2. **Given** the same, **When** the administrator runs `list-groups`, **Then** groups are shown with their state
   and member count, followed by suspended members who are not contacts, with their account IDs and
   `verify <account-id>` instructions
3. **Given** none of a kind, **When** its command runs, **Then** it says there are none of that kind
4. **Given** the replacement commands are available, **When** the administrator runs `list`, **Then** it is
   refused as an unknown command and help lists `list-contacts` and `list-groups`

### User Story 2 - Understand status and the 30-day advice (Priority: P2)

The restart line reads as a count of past restarts. The setup guide says why the phone matters.

**Why this priority**: Both read as something else today.

**Independent Test**: Read the status output and the account guide.

**Acceptance Scenarios**:

1. **Given** any status, **When** it shows restarts, **Then** the line says `Restarts in the last 24 hours`
2. **Given** the account guide, **When** a reader asks whether sig-comm keeps the account active, **Then** the
   guide answers that it cannot do so for the phone, and why that matters

## Requirements

### Functional Requirements

- **FR-001**: `list-contacts` and `list-groups` MUST replace `list`, with no compatibility alias. CLI help,
  messages and usage documentation MUST use the replacement commands and MUST NOT offer `list` as a
  supported command.
- **FR-002**: Together they MUST show everything `list` showed, including each next step for a suspended
  contact, a paused group or a left group.
  Suspended group members who are not approved contacts MUST appear in `list-groups`, with their account IDs
  and `verify <account-id>` instructions. They MUST NOT appear as contacts in `list-contacts`.
- **FR-003**: Status MUST label the restart count `Restarts in the last 24 hours`.
- **FR-004**: The account guide MUST tell users to open Signal on the primary phone at least once every
  30 days. Signal's guidance, checked on 2026-12-30, says linked devices show a warning after that interval
  and continued primary-phone inactivity can lead to account deletion. sig-comm's activity does not replace
  opening Signal on the phone. Linked devices are also unlinked "after 45 days of inactivity". Signal does not
  say whose inactivity counts, so the guide MUST NOT either. The guide MUST give both rules and link
  [Signal's page](https://support.signal.org/hc/en-us/articles/360007320551-Linked-Devices).

### Security and Failure Behavior

- **Requirements covered**: SL-2, RS-7
- **Trust boundaries**: Unchanged. Only root runs the two list commands.
- **Denied cases**: Any other caller, as for `list` today.
- **Limits**: None added.
- **Failure and restart**: Both commands only read.
- **Data handling**: They show what `list` showed. No message text.
- **Tests**: Automated tests for both commands, their refusals and the status line.

## Success Criteria

### Measurable Outcomes

- **SC-001**: `list` is refused as an unknown command. CLI help, messages and usage documentation offer only
  `list-contacts` and `list-groups` for listing trusted chats.
- **SC-002**: A reader can say from the guide why the phone must come online, without other sources.
