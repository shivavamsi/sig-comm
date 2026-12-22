# Quickstart: Build-Ready Empty Project

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete the setup guide from 001.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `scripts/check.sh` in a fresh copy | Every check is listed as passed within 10 minutes |
| 2 | Run `cargo run -p sig-comm-daemon -- --version` and the same for `sig-comm-cli` | Each prints its version and exits with status zero |
| 3 | Run `scripts/tests/check-test.sh` | Every introduced fault makes the check command fail |
| 4 | Hide `cargo-deny` from the search path and run the checks | It is listed as skipped and the command fails |
| 5 | Open the automated results for a proposed change | macOS and Linux results are both shown |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
