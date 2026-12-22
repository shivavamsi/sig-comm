# Quickstart: Contact Trust

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 008.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Try `4155550123`, `+1 415 555 0123`, `+0155550123` and `+14155550123` | The first three are refused. The last explains that the contact must write first |
| 2 | Write from an unknown account and run `sudo sig-comm pending` | The ID, time and count appear without text. The sender receives nothing |
| 3 | Approve that ID with a short name | The current identity is shown and recorded after confirmation |
| 4 | Simulate a changed identity, then remove, approve and relink | The contact stays suspended until `verify` |
| 5 | Write from 101 unknown accounts | 100 remain and the least recently seen is gone |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
