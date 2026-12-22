# Quickstart: Safe Trust and Assignment Changes

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 009, 015 and 016.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Queue messages and sends for a contact, then run `untrust` | Counts are shown, text is gone and each send has one result |
| 2 | Approve the same contact again | Nothing old is delivered or sent |
| 3 | Move a chat to another app | The new app receives nothing old. The old app receives the results |
| 4 | Reload with an unrelated change | No waiting work is affected |
| 5 | Run the 1,000 changes test | No message reaches a wrong contact, app or group |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
