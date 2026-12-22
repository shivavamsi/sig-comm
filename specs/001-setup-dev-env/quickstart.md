# Quickstart: Development Environment

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

A terminal on macOS or Linux and a copy of the project.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `scripts/tests/verify-tools-test.sh` | All four outcomes pass offline |
| 2 | Run `scripts/verify-tools.sh` before installing anything | Missing tools are named with the guide step. The exit status is not zero |
| 3 | Follow `docs/setup.md`, then run the script again | Every tool is ready and the exit status is zero |
| 4 | Open a file with a known problem in the JetBrains IDE | The inspection shows the problem and its location |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
