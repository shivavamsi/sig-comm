# Quickstart: Send Direct Messages

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 011. The evidence step needs official Signal apps for both accounts.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-daemon --release --test sending_interruptions` | 1,000 interruptions cause no second copy and one result each |
| 2 | Lose the answer after acceptance in the simulation | The result is `unknown` and nothing is sent again |
| 3 | Withdraw trust while a send waits | It ends as `failed` with the reason and is never submitted |
| 4 | Exchange one message with an official app | It arrives once and also appears on the account's phone |
| 5 | Read `docs/evidence/m1.md` | Every M1 item in baseline section 10 has a recorded result |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
