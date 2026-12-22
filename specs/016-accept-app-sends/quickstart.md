# Quickstart: Accept Sends from Apps

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 012 and 015.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Send as an app and drop the answer, then repeat the request | The same send ID returns and one message is sent |
| 2 | Repeat with a different text | It is refused as a conflict |
| 3 | Send to another app's chat and to an invented name | Both refusals are identical |
| 4 | Queue 60 parts from three apps | At most 30 attempts occur in any 60 seconds, and all apps take turns |
| 5 | Fill the queue | New requests are refused and accepted ones finish |
| 6 | Use `client_id` handling with a real app for M2 | The result is recorded in `docs/evidence/m2.md` |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
