# Quickstart: Service Release Verification

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 022. Prepare the installed release build, a test account and a consenting contact.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `scripts/tests/measure-test.sh` | Known values give the known results |
| 2 | Run `scripts/measure-idle.sh` three times | Memory is at most 30 MB and processor use below 0.5% each time |
| 3 | Run the latency test three times | The 99th percentile is below 50 ms each time |
| 4 | Run `scripts/long-run.sh` for seven days | No message is lost and none is sent twice |
| 5 | Read `docs/evidence/m3.md` | Every M3 requirement has a result. Misses are clearly named |

## Report

In `docs/evidence/m3.md` record each case separately with its result and evidence link.
A missing or skipped case blocks release.

| Task | Cases | Required outcome |
| --- | --- | --- |
| T008 | NF-1 through NF-3, NF-8, per-app shares | Three passing performance runs and bounded storage under load |
| T013 | Install, reboot, OS update restart, offline boot, logout, user switch | One service after unlock, independent of login |
| T013 | Sleep, network return, bad clock, watchdog, second instance | NF-4 deadlines, safe pause, one writer, no false restart |
| T013 | Disk full, failed sync, corrupt settings, denied database access | No false acknowledgement or erased state |
| T013 | Ordinary user access, FileVault states, diagnostics, release age | NF-5 through NF-7 pass with scoped output |
| T013 | Upgrade failure before and after permission, uninstall with retention and deletion | Correct recovery and ownership under 021–022 |
| T013 | Seven days with outages | No lost accepted work or duplicate automatic sends |
| T017 | Every applicable baseline §8 failure case | Link each result, explain exclusions and obtain owner review |

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
