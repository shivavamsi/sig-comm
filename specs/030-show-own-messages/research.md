# Research: Messages From Other Devices

Reuse the existing sender/chat representation and delivery pipeline. Research completed on 2026-12-30.
No code or live interoperability test ran.

## R1. Read authenticated sent copies

**Decision**: Extend `crates/signal/src/content.rs::sent_by_us` to return the nested message's ordinary
text/discard/control meaning, destination and original timestamp. Continue accepting sync messages only
from `Writer::OurDevice`. Ignore recipient updates, history and own-account ordinary `DataMessage` bodies.

**Rationale**: The pinned `SignalService.proto` defines `SyncMessage.Sent` with destination, timestamp,
message and `isRecipientUpdate`. `meaning_of` already rejects unsupported and disappearing content.
Validate required nested timestamps and their consistency without assuming a sync envelope's transport
timestamp is the original message timestamp. A group comes from its authenticated group context and
confirmed membership; a direct destination must parse as an ACI.

**Alternatives considered**: Treating the outer envelope sender as the direct destination misroutes the
message. Implementing a second standalone-text parser risks different content rules.

## R2. Suppress daemon echoes by device identity

**Decision**: Require the authenticated source ACI to equal the linked account and source device to differ
from the persisted daemon device ID. Own-device ordinary data and recipient-update copies stay housekeeping.

**Rationale**: `envelope.rs::FromDevice` already carries the source device. Sealed envelopes use the validated
certificate; identified envelopes use the authenticated server delivery. The link persists its own device
ID. `sessions.rs::write_to_devices` excludes that device when copying a send. This distinction survives
restart without matching bodies or retaining an unbounded send ledger.

**Alternatives considered**: Text/timestamp matching can suppress a legitimate repeated message and requires
retaining private data. Other-device text deliberately written anew is a new message, not a daemon echo.

## R3. Keep the saved format

**Decision**: Save author as the own ACI and direct chat as the destination ACI. Derive the published
`is_own` flag from the saved author and the current link. Reuse incoming record version 3 and its index.

**Rationale**: `crates/store/src/incoming.rs::event_record` already saves a separate chat when it differs from the
sender. Its reader imposes no group-only meaning. Rename misleading group-only terminology rather than
adding a record field. Delivery and withdrawal must resolve contact trust by the destination chat, never
by `chat != sender` or by the author alone.

**Alternatives considered**: New origin/kind fields and a migration duplicate facts available from the
link and trusted chat records. Merely changing the content reader leaves replay and suspension unsafe.

## R4. Filter each app independently

**Decision**: Add the administrator setting `apps.<name>.receive_own_messages`, a boolean defaulting to
`true`. Filter before recipient selection and recheck before delivery. A successful disable retires that
app's outstanding own-message copies with discard accounting; other messages, apps and send results stay.

**Rationale**: The owner chose a per-app setting including `terminal`. Apply it as an input-delivery
permission using the existing atomic reload and withdrawal rules. Enabling it creates no historical events.
Keep scopes and assignments stable for a setting-only change. Invalid TOML/types retain the whole old config.

**Alternatives considered**: A global toggle contradicts the answer. Rotating the app scope would disturb
unrelated accepted sends. Hiding old copies indefinitely would leave storage occupied and permit later replay.

## R5. Preserve durability and budgets

**Decision**: Bypass only the per-sender rate records for own messages. Keep approval, timers, assignments,
online listeners, queue shares, duplicate retention and transaction-before-Signal-ack rules.

**Rationale**: Own traffic adds no new queue. The new API boolean adds a few bytes per serialized event and
must remain within the existing frame limit. No-listener or disabled-only cases save no body. A full eligible
queue holds the upstream envelope, rolling back the protocol step, as today.

**Alternatives considered**: Raising the rate ceiling is not an exemption. A separate queue changes order,
fairness and failure behavior. Note to Self stays denied until spec 032 supplies explicit approval.

## R6. Protocol and release evidence

**Decision**: Keep protocol version 1 and always publish `is_own`. Update fixtures, example apps and guides.

**Rationale**: The owner confirmed there are no existing integrations or official releases. Apps need one
explicit field to avoid answering their owner's texts. Fake-transport tests cover refusal and crashes;
official phone and second-linked-device trials must separately prove interoperability before release.

**Alternatives considered**: Client opt-in and a version bump were rejected during clarification.
