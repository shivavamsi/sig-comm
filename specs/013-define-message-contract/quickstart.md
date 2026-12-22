# Quickstart: Message Input and Output Contract

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 012, including its M1 evidence.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-contract` | Every valid example is accepted and every invalid one is refused with the listed reason |
| 2 | Run the one-hour input test | No crash, and memory stays limited |
| 3 | Send a text with emoji, combined characters and line breaks through a round trip | It is identical byte for byte |
| 4 | Give `docs/app-protocol.md` to an app author | They can write a client without reading our code |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
