# Research: Lists, Status and Account Advice

Split the CLI presentation while keeping the existing root-only list request. Research completed on
2026-12-30. No code or release check ran.

## R1. Reuse the control response

**Decision**: Replace the public CLI command with `list-contacts` and `list-groups`. Both use the existing
internal `Request::List` and `ContactList` snapshot. Filter only when rendering.

**Rationale**: `crates/contract/src/trust.rs::ContactList` already contains contacts, groups and suspended
group-only member IDs. `crates/cli/src/commands/list.rs::table` already renders all required repair hints.
Splitting this renderer and the Clap variants meets the request without a wire-format change or a second
daemon query path. The internal control request is not a supported CLI alias.

**Alternatives considered**: Two new control request variants would duplicate authorization and dispatch
for no new capability. Keeping a public `list` alias contradicts the owner's answer.

## R2. Keep security and bounds unchanged

**Decision**: Preserve root-only control access, escaped aliases and IDs, existing frame and collection
limits, and read-only operation. Group-only suspensions appear only in the group view.

**Rationale**: Listing a group-only member as a trusted contact could imply direct permission. Rendering
must retain the existing `verify`, `confirm-group` and `untrust` instructions, including empty views.

**Alternatives considered**: Adding group membership fetches would make a local diagnostic depend on the
network and change this feature's scope.

## R3. Correct wording, preserve facts

**Decision**: Change the restart label in `crates/cli/src/commands/status.rs`, retaining the
`restarts_in_last_day` field and existing rolling-window calculation.

**Rationale**: This is a presentation defect. The status data does not need migration or a new field.

**Alternatives considered**: Renaming the wire field would add compatibility work without changing meaning.

## R4. State Signal's documented inactivity rules accurately

**Decision**: The account guide follows [Signal's linked-device guidance](https://support.signal.org/hc/en-us/articles/360007320551-Linked-Devices),
checked on 2026-12-30. Open Signal on the primary phone at least every 30 days. After that interval linked
devices show a warning; continued phone inactivity can lead to account deletion. Linked devices "will also
become unlinked after 45 days of inactivity". The page does not say whose inactivity it means.

**Rationale**: The original draft incorrectly promised automatic unlinking at 30 days. The spec now
gives both rules in Signal's words. sig-comm's connection does not replace opening the phone app.

**Alternatives considered**: Inferring account health from the daemon's uptime would mislead the operator.

## R5. Update current instructions without rewriting history

**Decision**: Update supported command examples in README, user guides, the requirements baseline and
active command contracts. Leave historical clarification questions and implementation records unchanged.

**Rationale**: The spec requires current help and usage documents to stop offering `list`. It does not
require erasing the command name from the record of its removal.

**Alternatives considered**: Blind global replacement could corrupt JSON keys, Rust's collection methods
and unrelated references to lists.
