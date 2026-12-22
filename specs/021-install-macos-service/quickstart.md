# Quickstart: macOS Service

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 020. Use a Mac that can be restarted, with FileVault on.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Follow `docs/install.md` | `status` answers within 10 minutes. The account is not on the login screen |
| 2 | Restart the Mac 20 times without opening a desktop session after unlocking | The service runs each time. The list is in `docs/evidence/m3.md` |
| 3 | Log out, switch users and close all apps | The service continues |
| 4 | Trigger the prepared stall | The process ends and runs again within 90 seconds |
| 5 | Let the Mac sleep for an hour | No restart occurs |
| 6 | Uninstall and choose to delete the data | Nothing from sig-comm remains and app accounts are unchanged |
| 7 | Uninstall and keep the data | Only root can read it |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
