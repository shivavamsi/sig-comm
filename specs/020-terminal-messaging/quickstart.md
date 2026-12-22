# Quickstart: Terminal Messaging

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 017 and 019. Create one ordinary account and assign it as `terminal`.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `sig-comm chat alex` and exchange messages | Both directions work in under five minutes after setup |
| 2 | Run `sig-comm send alex "Hello"` | It prints `queued` with the send ID. `inbox` later shows the result |
| 3 | Close the output while `listen` prints | The event is shown again next time |
| 4 | Receive the prepared control sequences | They appear as text and the terminal does not change |
| 5 | Run `listen` twice at the same time | The second ends with a failure status |
| 6 | Search the account's files afterwards | No transcript exists, apart from the shell's own history |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
