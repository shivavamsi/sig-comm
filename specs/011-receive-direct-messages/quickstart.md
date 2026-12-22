# Quickstart: Receive Direct Messages

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 009 and 010. The last step needs the test account and a consenting contact.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-daemon --release --test receiving_forced_stops` | 1,000 stops leave no acknowledged message without a recorded outcome |
| 2 | Deliver one message ten times, with restarts between | One event with one ID exists |
| 3 | Send 25 messages from one contact and one from another | 20 plus 1 are accepted and 5 are counted as discarded |
| 4 | Send every unsupported kind from an official app | No event is created and nothing is answered |
| 5 | Withhold acknowledgements on a real connection | `docs/evidence/m1.md` records what is delivered again and when |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
