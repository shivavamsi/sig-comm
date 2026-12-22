# Quickstart: App Connections and Chat Assignment

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 006, 009 and 013. The account run needs two ordinary test accounts.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Time one assignment from opening settings to successful reload, then assign a second app | First assignment takes under two minutes. Both can introduce themselves only for their own chat |
| 2 | Use the first account to claim the second app | It is refused and disconnected |
| 3 | Connect twice as one app | The second is refused and the first continues |
| 4 | Assign one chat to both apps | The reload is refused and the old settings remain |
| 5 | Stop one reader and feed prepared frames to both sockets | The healthy socket progresses. The stalled one disconnects and its saved fixtures remain |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
