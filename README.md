# sig-comm
sig-comm is an isolated, reusable communication daemon designed to act as a secure remote interface and outbound notification gateway over the Signal protocol. It sits between remote Signal clients (e.g., authorized mobile devices) and local backend orchestrators (e.g., LangGraph host servers, automated pipelines).

sig-comm is an unofficial Signal client. Signal does not endorse or support it.

See the [application architecture](docs/architecture.md), [decision records](docs/architecture.md#decision-records)
and [threat model](docs/threat-model.md). Run `scripts/check-traceability.sh` to check their coverage.
Run `bash scripts/check.sh` while working. It leaves out the longest tests; add `--all` before a commit,
as the automated checks do. The suites in `scripts/tests` test the check itself and run when what they test
changes, and weekly.

To send and read messages from a terminal, see [terminal messaging](docs/terminal.md).

sig-comm is licensed [AGPL-3.0-only](LICENSE). See its [dependencies](docs/dependencies.md).
