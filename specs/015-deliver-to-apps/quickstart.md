# Quickstart: Message Delivery to Apps

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 011 and 014.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Connect, receive three messages, disconnect without acknowledging and reconnect | They arrive in order, then `replay_end` |
| 2 | Disconnect without acknowledging and connect again | The same events return with the same IDs |
| 3 | Acknowledge twice | Both answers succeed and the text is gone from the store |
| 4 | Limit a session to one chat | Existing events of the other chat remain waiting. New texts from it skip this session |
| 5 | Run the delay tests | Every case around five minutes is marked correctly |
| 6 | Run the 1,000 disconnections | No unacknowledged event is lost |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
