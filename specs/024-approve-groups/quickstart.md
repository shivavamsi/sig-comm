# Quickstart: Group Approval and Receiving

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 023. Prepare a real group with consenting members and the test account.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Write in the group from the account's phone and run `sudo sig-comm pending` | The group appears with its ID |
| 2 | Run `sudo sig-comm trust group <group-id> --as team` | All members are shown before confirmation |
| 3 | Write as a member without a contact entry | The app receives the text with `sender_alias` as `null` |
| 4 | Remove that member and let them write again | The text is withheld |
| 5 | Simulate a changed identity | The member is suspended in all groups until `sudo sig-comm verify <account-id>` |
| 6 | Block the group service | Text is withheld and `status` shows the reason |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
