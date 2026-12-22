# Quickstart: Message Formatting and Splitting

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 016. The visual check needs an official Signal app.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-core --release --test formatting` | All examples and 100,000 generated texts pass |
| 2 | Send the example with all styles to an official app | Each style appears as written |
| 3 | Send the same text without asking for Markdown | All marks appear as ordinary characters |
| 4 | Send 10,240 and then 10,241 bytes of plain letters | The first arrives in five parts. The second is refused completely |
| 5 | Send a text with one unmatched mark | The mark remains visible |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
