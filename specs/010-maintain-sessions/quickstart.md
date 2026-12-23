# Quickstart: Encryption Session Maintenance

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 009. All tests use simulated accounts.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-daemon --release --test mixed_operations -- --include-ignored` | 10,000 operations leave every session usable |
| 2 | Damage one contact's session in the test | The other contacts continue. Repairs stop at the limit |
| 3 | Run the 90-day key test | One-time keys never run out and signed keys are renewed on time |
| 4 | Fail every synchronization copy | Each recipient receives exactly one message |
| 5 | Restart during a key upload | It continues and no key is lost |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
