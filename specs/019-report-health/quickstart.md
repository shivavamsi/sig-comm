# Quickstart: Health and Status Reporting

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 018.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Create each prepared fault and run `sig-comm status` | The cause and next step are shown within a minute |
| 2 | Disconnect for six minutes and reconnect | A connected app sees the outage warning and then recovery |
| 3 | Stop the process by force and start it again | The previous exit is shown as unknown and the restart is counted |
| 4 | Run `status` as an unconfigured user | It is refused without details |
| 5 | Search all outputs for prepared texts, IDs and names | None is found |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
