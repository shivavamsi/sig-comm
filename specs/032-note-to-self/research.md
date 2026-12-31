# Research: Note to Self

Use the existing contact model and send state machine. Research completed on 2026-12-30. This design
depends on [030](../030-show-own-messages/plan.md). No official-app trial ran.

## R1. Derive the self chat from the linked ACI

**Decision**: An authenticated own-device sent copy whose direct destination equals the active account is
Note to Self. Store approval as an ordinary `Contact` under that ACI and link. Derive the self label.

**Rationale**: The ordinary contact and route records already enforce aliases, assignment, removal and
link isolation. No second chat store or user-supplied phone-number identity is needed.

**Alternatives considered**: Automatically trusting the self chat contradicts FR-001. A global self alias
would carry approval across account links.

Removing the self chat requires a narrower path. Ordinary contact removal revokes group input, clears
device sessions and withdraws all events by that author. Use the chat ID for the self case and keep
the existing contact path for other people. The owner confirmed this boundary.

## R2. Keep the pre-approval body out of storage

**Decision**: Add a `LinkChange` path to the existing pending-entry helper, so pending metadata, session
changes and remembered delivery commit together. Unapproved notes leave no body and are never replayed.

**Rationale**: A self note is known only after decrypting the already-authenticated own-device sync. The
existing stranger helper uses a separate transaction and cannot safely nest inside the protocol step.
Reuse the same 100-entry sender/group eviction calculation and pending record, including 029 if installed.

**Alternatives considered**: Saving the body until approval violates TR-7. An out-of-transaction pending
update could acknowledge a note whose pending entry or protocol state was never committed.

The pre-approval note establishes only the pending entry. Use the existing direct timer rule on the
next note after approval. This avoids storing extra metadata for a pending chat.

## R3. Show self identity without a fake safety comparison

**Decision**: Derive `is_this_account` in pending, inspection, approval and contact-list responses from the
active linked ACI. Make safety-number output absent for that case, with an explicit own-account explanation.
Use the persisted own public identity for approval and bind confirmation to the link and identity.

**Rationale**: Both ends are one account. The existing confirmation must still prevent stale approval
after relinking. Non-self safety-number behavior remains unchanged.

**Alternatives considered**: Inventing a safety number or silently skipping the approval prompt would
mislead the administrator. Fetching the own identity from the network is unnecessary.

## R4. Send one sync payload through the normal primary-send path

**Decision**: In `state/sending.rs::prepare_submission`, self sends build `content::sent_copy` addressed to
the own ACI. Encrypt with `sync::copy_for_our_devices`, then use the existing primary submission and durable
outcome path. Skip `keep_copy` after acceptance because the primary payload already is the sent copy.

**Rationale**: Existing ordinary sends already submit this payload to the own devices as a secondary
copy. `sessions.rs` excludes the current daemon device. Reusing the primary path preserves accepted-send
durability, the global part-attempt limit (OUT-7), retry restrictions and `unknown` outcomes. The primary phone is
part of the linked account. An unsuccessful lookup or a missing session is a send preparation failure.
Use the ordinary lookup backoff and expiry for temporary failures. A definite refusal follows OUT-5.
Never loop immediately on `NoSession` or report success without submission.

**Alternatives considered**: An ordinary self `DataMessage` plus a second sync risks duplicate or wrongly
classified phone messages. Treating this as best-effort secondary copying would lose the primary send result.

## R5. Treat official interoperability as a release gate

**Decision**: Use the pinned schema and current production sync-submission helper. Validate both phone-to-app
and app-to-phone behavior against an official app before calling the feature release-ready.

**Rationale**: The schema proves the fields exist, not how an official app displays a self send. A remote
Desktop source URL attempted during research was unavailable. Local simulator results cannot substitute
for that evidence. An unexpected official-app result blocks release and requires revising this design.

**Alternatives considered**: Adding another Signal client for testing violates the constitution. Claiming
interoperability from generated protobuf or a stand-in phone would be false.
