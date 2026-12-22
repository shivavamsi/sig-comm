# Quickstart: Signal Connection

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 005. No account is needed.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-daemon --test restorations` | All 200 connect within 30 simulated seconds and respect requested delays |
| 2 | Run the false certificate test | Every connection is refused |
| 3 | Start the daemon without a network and wait for an hour | The simulated readiness observer remains responsive and CPU use is not measurable |
| 4 | Send SIGTERM and SIGINT in each state | The process ends within five seconds every time |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
