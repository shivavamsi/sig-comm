# Quickstart: App Connections and Chat Assignment

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 006, 009 and 013. The wrong-account step needs a caller under an account no app is set up for. Use `nobody`.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Time one assignment from opening settings to successful reload, then assign a second app | First assignment takes under two minutes. Both can introduce themselves only for their own chat |
| 2 | As `nobody`, try to connect as one of the apps | The folder or the daemon refuses it |
| 3 | Connect twice as one app | The second is refused and the first continues |
| 4 | Assign Sam and Alex to both apps | Reload succeeds. Both can open either chat |
| 4a | Repeat Sam twice in one app’s list | Reload fails. Both apps keep their previous assignments |
| 5 | Stop one reader and feed prepared frames to both sockets | The healthy socket progresses. The stalled one disconnects and its saved fixtures remain |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
