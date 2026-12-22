# Quickstart: Architecture and Threat Model

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Read `docs/requirements.md`. No tools are needed apart from Bash.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Pick ten requirement IDs at random and look each up in `docs/architecture.md` | Each has exactly one owning part |
| 2 | Run `scripts/check-traceability.sh` | All 59 requirements and all threats have an owner |
| 3 | Remove one owner in a temporary copy and run it again | The script fails and names the requirement |
| 4 | Trace each row of baseline section 6 through `docs/threat-model.md` | Each has a mitigation, test, spec and remaining exposure |
| 5 | Give the documents to someone new to the project | They finish in under 60 minutes |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
