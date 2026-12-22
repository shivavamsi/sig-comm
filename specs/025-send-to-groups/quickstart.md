# Quickstart: Group Sending

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 024, including its real group evidence.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Send to the approved group from the terminal | Every member receives it once and the result is `sent` |
| 2 | Add a member while a send waits | It ends as `failed` with `audience_changed`. Receiving continues |
| 3 | Run `sudo sig-comm confirm-group team` | The new member is shown. Sending works after confirmation |
| 4 | Change the group while the question is open | The confirmation is refused |
| 5 | Lose one member's answer in the simulation | The result is `unknown` and nobody receives it twice |
| 6 | Suspend a group-only member | Sends to every group with that member are blocked |
| 7 | Turn on disappearing messages while a send waits | It ends as `failed` with `timer_active`, and new sends are refused |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
