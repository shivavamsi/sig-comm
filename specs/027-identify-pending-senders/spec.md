# Feature Specification: Identify a sender before approval

**Created**: 2026-12-24

**Status**: Implemented. See [release validation](../../docs/validation.md) for verification results.

**Input**: An account ID, a count and a time give the administrator too little information
to decide which pending request belongs to Sam.

**Scope check**: One change to [contact approval](../009-setup-trust/spec.md). Help the
administrator check a pending sender without granting access. Approval rules stay the same.

## User Scenarios & Testing

### User Story 1 - Find Sam among several pending senders (Priority: P1)

I want to check a request with Sam before I give the sender a trusted name.

**Why this priority**: Anyone can write at the same time as Sam or use Sam's name.

**Independent Test**: Have two accounts write before approval. Identify Sam by comparing
the safety number with Sam over a known channel. Exit without trusting either account.

**Acceptance Scenarios**

1. **Given** a pending sender with an available display name, **when** I list requests,
   **then** I see the cleaned name marked unverified beside the full account ID, count and age.
2. **Given** two identical names or no names, **when** I inspect one pending ID,
   **then** I see that ID and its current safety number with instructions to compare every
   digit with the person in Signal. I can do this without choosing an alias or approving anyone.
3. **Given** a missing name, **when** I list requests, **then** I see that the name is
   unavailable and how to check the ID. The list still works offline.
4. **Given** a mismatch or a cancelled check, **when** I leave, **then** neither sender
   is approved. Inspection never changes trust, even on a match.
5. **Given** a checked sender whose identity changes, **when** I later start approval,
   **then** I see the current safety number and an earlier check cannot confirm it.

### Edge Cases

- A name contains a newline, a terminal command or text that reverses the direction of display.
  It cannot change a row, hide the ID or imitate a verified label.
- The selected request has expired from the list, the account was relinked or the identity
  cannot be checked. Explain how to retry. Never substitute another request or a cached number.
- A stranger sends a name that matches a trusted alias. The two accounts remain distinct.

## Requirements

### Functional Requirements

- **FR-001**: Keep the existing pending list. Show a display name only when available
  from permitted sender information. Label it unverified. Show a clear fallback otherwise.
- **FR-002**: Offer a read-only check of a single pending account ID. Show the current
  safety number and explain where the contact can find it and how to compare it. Direct
  the administrator to stop on mismatch or uncertainty.
- **FR-003**: Keep approval separate. Recheck the ID and identity during approval under
  TR-5. Never prefill a trusted alias from a sender's name.
- **FR-004**: Do not decrypt a stranger's message for identification, preview text,
  fetch profiles automatically, look up phone numbers or usernames, or contact the sender.

### Security and Failure Behavior

- **Requirements covered** [TR-2, TR-5, TR-7 and TR-8](../../docs/requirements.md#4-functional-requirements).
- **Trust boundaries** Only the administrator may list or inspect requests. A sender
  controls their display name. Only the authenticated account ID identifies the request.
- **Denied cases** Apps and unprivileged users learn nothing. Reject a partial,
  unknown or no longer pending ID. An unavailable check must never imply a match.
- **Limits** Keep the 100 most recently seen pending senders. The 101st distinct sender
  evicts the least recent. Apply the existing approval timeout to a single identity check.
  Keep names on one line, escape unsafe characters and omit names that cannot be shown safely.
- **Failure and restart** On timeout, disconnect or restart, leave trust unchanged.
  Check the current request again on retry. Do not save a successful comparison.
- **Data handling** Keep only TR-7 fields. Never log names, IDs or safety numbers.
  No pending text reaches an app, even after approval.
- **Tests** Automate all scenarios, denials, limits and restart cases. Compare the
  displayed number against an official Signal app before claiming interoperability.

### Key Entities

- **Pending sender** An authenticated account ID with count, last seen time and optional
  unverified display name.
- **Safety number** The digits both people compare for this pair of Signal accounts.

## Success Criteria

### Measurable Outcomes

- **SC-001**: With two same-name requests and again with two unnamed requests, an
  administrator can select the correct ID in both trials by comparing with Sam.
- **SC-002**: All 100 requests remain distinguishable by full ID, each on one line, even
  with hostile names. The 101st request replaces only the least recently seen entry.
- **SC-003**: Inspection creates zero approvals, sends zero messages to contacts and
  reveals zero message bodies. All failed checks leave trust unchanged.

## Assumptions

- [The current Signal integration](../009-setup-trust/research.md#r5-display-names) supplies
  no display name without decrypting a stranger's message. The safety-number check must work
  with no name. A name cannot be promised for every request.
- The administrator has a separate way to reach Sam. Without one, leave the request pending.
- The entry for your own account is the exception: it is named as yours and has no safety number to
  compare ([032](../032-note-to-self/spec.md)).
