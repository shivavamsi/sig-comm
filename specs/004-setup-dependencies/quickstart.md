# Quickstart: Vetted Dependencies

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 003. Internet access is needed for the first download.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-signal` on macOS and Linux | One message is encrypted and decrypted, and a sample text is unchanged |
| 2 | Add each prepared forbidden dependency in a temporary copy and run the checks | Each fails and names the rule |
| 3 | Set the publication time to just under seven days ago in the age test | The check refuses it, then passes at exactly seven days |
| 4 | Compare `docs/dependencies.md` with the direct dependencies | Every one has a complete record |
| 5 | Follow `docs/signal-review.md` for a newer release | Changes, compatibility and the decision are recorded |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
