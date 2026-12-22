# Quickstart: Administrator Control and Safe Startup

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 005. Run the daemon by hand with a temporary folder. One run needs `sudo`.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `sig-comm status` with `sudo` against a daemon without an account | It shows blocked, the reason and the step to take |
| 2 | Run `reload` as an ordinary user and as an administrator without `sudo` | Both are refused and nothing changes |
| 3 | Add an unknown setting and run `sudo sig-comm reload` | It names the setting. The previous settings remain active |
| 4 | Make the settings file writable for everyone and start the daemon | It stays blocked and explains how to correct the file |
| 5 | Stop the daemon during 100 reloads | Each restart shows completely old or completely new settings |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
