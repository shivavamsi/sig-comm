# Quickstart: Account Linking

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 006 and 007. The live step needs the dedicated Signal account on a phone.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-daemon --test linking` | Every interruption leaves no usable partial link |
| 2 | Run `sudo sig-comm link` and scan the code | The account is shown. Nothing is active before confirmation |
| 3 | Decline the confirmation | `status` still shows unlinked |
| 4 | Remove the device on the phone | Both directions stop and `status` names the step to relink |
| 5 | Relink the same account with prepared records | Counts are shown. Old work is gone and suspensions remain |
| 6 | Search logs and files for the QR content | It is not found |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
