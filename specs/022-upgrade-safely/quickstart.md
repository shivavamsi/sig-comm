# Quickstart: Safe Upgrades

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 021. Prepare a second release build with a higher version number.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run the upgrade with a wrong checksum | It is refused and the service never stops |
| 2 | Upgrade with a valid build | Old version, new version and outcome are shown. The interruption is under two minutes |
| 3 | Use the build that never becomes ready | The old version runs again and waiting work is intact |
| 4 | Force a restart at each stage | One version runs with matching data |
| 5 | Crash just after saving `traffic allowed`, then repeat after the first message | The old data is not restored and the next step is shown |
| 6 | Watch the network for a day without an upgrade | The service contacts only Signal |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
