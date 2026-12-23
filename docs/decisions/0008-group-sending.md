# 0008 Submit separately to each approved group member

Adopted for the target design on 2026-12-22.

## Context

A send may succeed for only part of an audience. The operator needs accurate counts without
exposing member IDs to apps.

## Decision

Encrypt and submit to one member at a time. Include the group ID so the recipient’s app
displays the message in the group conversation. Refresh membership before each attempt. Save
progress per member and part. Sending one part to ten members counts as one attempt against
the rate limit. Track the ten answers separately.

## Alternatives

A single multi-recipient send is more efficient but requires additional protocol machinery
and hides individual acceptance. Cached membership alone can miss a new reader.

## Consequences

Cost grows with group size. Count distinct intended recipients excluding self at dispatch,
or the planned audience before dispatch. Count a member as accepted only after every part
succeeds for them. Stop on ambiguity. [025](../../specs/025-send-to-groups/spec.md) must
verify partial failure and membership races.

The rate limit counts parts, not recipients (OUT-7). At the default of 30, a group of 100
members allows about 3,000 submissions a minute. Signal's terms list auto-messaging as
impermissible, so heavy group traffic raises the
[risk of account suspension](../requirements.md#deployment-risks).
