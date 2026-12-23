# Quickstart: Durable Private Storage

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 004. The access test runs as the built-in `nobody` account and needs `sudo`. It is reported as
skipped without it.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `cargo test -p sig-comm-store --release --test forced_stops` | 1,000 forced stops lose no confirmed save and show no partial change |
| 2 | Start two daemons with the same folder | The second exits with a clear reason. The first continues |
| 3 | As `nobody`, try to read `data/` and `logs/` | Every attempt is refused |
| 4 | Change one byte in a copy of the database header and start with it | The daemon refuses it and the file is unchanged |
| 5 | Run the overload test with the default budget | Use never exceeds 50 MB and accepted work still completes |
| 6 | Search all logs for the prepared private values | None is found |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
