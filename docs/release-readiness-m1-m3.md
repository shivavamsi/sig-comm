# M1–M3 release readiness review

**Recommendation: Hold release.** A message reached a newly assigned app, an expired send
went out, and an upgrade reported success with the daemon down. Fix the high-severity findings
before starting the seven-day qualification run.

| Review detail | Scope |
| --- | --- |
| Date | 2026-12-24 |
| Revision | `main` at `421e8bfa`, release build 0.1.0 |
| Milestones | M1 direct messaging, M2 apps and terminal, M3 macOS service (specs 001–023) |
| Open findings | 8 total — 6 high, 1 medium, 1 low |
| Accepted behavior | R07 — uninstall removes the entire sig-comm `bin` directory |
| Release evidence | [51 outstanding checks and record gaps](#release-evidence) |

This review records the behavior of the reviewed revision. The [M3 evidence index](evidence/m3.md#evidence-index)
tracks release approval. The review used simulated Signal and macOS services for fault testing.
It did not install a service, link an account or send real messages. Temporary regression tests
were removed after the review. The cases below describe how to reproduce each finding and verify a fix.

## High severity

### R01 — A waiting message reaches the next app after reassignment

**M2 · Reproduced with simulated Signal.** Fill the first app's 375 available queue slots in a
two-app configuration. Send one more message and wait for the queue-full warning. Move the chat
to the second app and reload. The daemon reported 375 discarded messages. The second app then
received the message that had been waiting for space.

The daemon keeps the envelope and arrival time. On retry it looks up the current assignment,
so it loses the connection to the assignment under which the message first waited.

**Fix and verify.** Retain the original assignment when a message waits for space. If that
assignment changes, discard the held message and account for it. Repeat the test and verify
the second app receives only messages sent after the change. Also test redelivery after reconnect.

[Held envelopes](../crates/daemon/src/receiving.rs#L24) ·
[Assignment lookup](../crates/daemon/src/state/receiving.rs#L273) ·
[TR-6](requirements.md#L128)

**Resolved 2026-12-24.** Each chat assignment now records when it began, by Signal's time. A message
Signal took earlier is counted as withdrawn and acknowledged, also after a reconnect or a restart.
Assignments saved before this change have no start time and discard nothing for it. Before Signal has told
the time since a start, the computer's own clock sets the start time.
Tests: `passes_nothing_sent_before_a_chat_moved_on_to_the_app_that_has_it_now` and two clock tests in
[handover.rs](../crates/daemon/tests/handover.rs).

### R02 — An offline send survives replacement of the app's OS account

**M2 · Reproduced with a simulated host and Signal.** Queue a send while offline, stop the
daemon, replace the app's OS account while retaining its numeric user ID (UID), and restart
online. The daemon submitted the message once before the administrator approved the replacement.

Startup retains the old assignment while withholding access from the replacement account.
The sender still treats that assignment as valid.

**Fix and verify.** Invalidate outgoing authorization for missing or replaced accounts before
reconnecting. Confirm zero network submissions, a final result for the stopped send, and no
transfer of the original app's work to the replacement account.

[Startup assignment](../crates/core/src/assignment.rs#L178) ·
[Send authorization](../crates/daemon/src/state/sending.rs#L812) ·
[IPC-2](requirements.md#L296)

**Resolved 2026-12-24.** The daemon looks up the sending app's account before each part it submits. Sends
of a removed or replaced account end as `failed` with `access_removed`. While the account cannot be checked,
they wait. Tests: `stops_a_queued_send_once_its_apps_account_is_replaced_or_removed` and
`holds_a_queued_send_while_its_apps_account_cannot_be_checked` in
[send_requests.rs](../crates/daemon/tests/send_requests.rs).

### R03 — A one-minute send goes out after 25 hours

**M1/M2 · Reproduced with a simulated clock.** While offline, advance the wall clock by 25 hours
and wait for `clock_uncertain`. Submit a send with `ttl_ms=60000`, correct the clock, advance
both clocks by 25 hours of simulated elapsed time, and reconnect. Signal received one submission
and the app received `Sent`. This happened both with and without a daemon restart.

The daemon used the unconfirmed wall clock to calculate the expiry and first attempt.

**Fix and verify.** The simplest option is to refuse new time-sensitive sends while the clock
is known to be unreliable. Preserve offline queueing when the clock is valid and continue to
recognize repeat requests. Verify that an accepted send never leaves after its lifetime expires.

[Send acceptance](../crates/daemon/src/state/accepting.rs#L97) ·
[Expiry calculation](../crates/daemon/src/state/accepting.rs#L163) ·
[First attempt](../crates/store/src/outgoing.rs#L452) · [RS-2](requirements.md#L345)

**Resolved 2026-12-24.** New sends are refused as `unavailable` while the clock is in doubt, and the doubt
now survives a restart and a reload. Repeat requests are still recognized. After sleep or a clock change,
this lasts until Signal confirms the time, so an offline Mac refuses new sends until the network returns.
A clock set wrong while the daemon is off and offline cannot be detected.
Test: `takes_no_send_while_the_time_of_day_is_in_doubt_and_sends_nothing_late` in
[send_requests.rs](../crates/daemon/tests/send_requests.rs).

### R04 — A delayed terminal retry can send the same message twice

**M2 · CLI code inspection and daemon reproduction.** The terminal retries once after losing
a response. It checks the app scope but never checks the age of the first attempt. Replaying
the same request and scope after 25 simulated hours produced two network submissions in the
daemon test. The test exercised the daemon directly. It did not suspend a real terminal for a day.

The daemon may forget a completed request after 24 hours. Clients may retry only within
24 hours of the first attempt.

**Fix and verify.** Check elapsed time, including sleep, immediately before retrying. Return
`unknown` if the window has closed or the elapsed time cannot be established. Test a lost reply
just before and at the 24-hour boundary. Neither case should cause a second submission.

[Terminal retry](../crates/cli/src/commands/send.rs#L62) ·
[Daemon retention](../crates/core/src/client_request.rs#L84) ·
[Spec 016 FR-009](../specs/016-accept-app-sends/spec.md#L98)

**Resolved 2026-12-24.** The terminal reads an uptime that counts sleep, and repeats only while less than
24 hours are sure to have passed. Otherwise it reports `unknown`.
Test: `repeats_a_send_only_while_less_than_a_day_is_sure_to_have_passed` in
[terminal_session.rs](../crates/cli/tests/terminal_session.rs).

### R05 — Repair can assign an occupied UID to the service

**M3 · Reproduced with the simulated Mac.** Leave the `_sigcomm` group in place, remove its
user and mark UID 450 as occupied by another account. Rerun installation. Repair reported success
and reused UID 450. Sharing a UID could give the other account access to private service data.

**Fix and verify.** Check the user and group independently before recreating either. Refuse a
conflict before changing ownership. Test both a missing user and a missing group, with the
corresponding numeric ID occupied and free.

[ID selection](../crates/cli/src/commands/install.rs#L133) ·
[Account creation](../crates/platform/src/macos/service_account.rs#L43) · [RS-9](requirements.md#L366)

**Resolved 2026-12-24.** The installer checks the user ID and the group ID separately before it makes a
missing one again. If the number is taken, nothing changes, and the message says to uninstall with `keep`
and install again. Test: `repairs_half_an_account_only_while_the_missing_number_is_free` in
[install_steps.rs](../crates/cli/tests/install_steps.rs).

### R06 — Upgrade reports success when the restarted daemon is unavailable

**M3 · Reproduced with injected startup failure.** Let the new daemon pass its initial readiness
check while traffic is on hold. Fail traffic activation, then have the simulated Mac accept the
restart request without bringing the daemon up. The command returned `upgraded: 0.1.0 -> 0.2.0`
while the service was down.

The daemon opens app and status sockets when traffic is enabled. An earlier readiness check
cannot establish that these sockets opened successfully.

**Fix and verify.** After the fallback restart, confirm the expected version is running and
serving requests before recording completion. If that fails, report an unfinished upgrade and
retain recovery information. Once traffic has been authorized, recover forward only. Test that
recovery succeeds after the startup fault is removed.

[Upgrade completion](../crates/cli/src/commands/upgrade.rs#L585) ·
[Socket activation](../crates/daemon/src/serve.rs#L215) · [RS-8](requirements.md#L362)

**Resolved 2026-12-24.** After the fallback restart, the upgrade waits for the new version to answer with
no traffic hold. Otherwise it reports `unfinished`, keeps the recovery files and recovers forward only.
Test: `reports_an_unfinished_upgrade_while_the_new_version_does_not_serve` in
[upgrade.rs](../crates/cli/tests/upgrade.rs).

## Accepted behavior

### R07 — Uninstall removes the entire sig-comm bin directory

**M3 · Closed by owner decision.** The owner accepts removal of
`/Library/Application Support/sig-comm/bin/` and all its contents with either `keep` or `delete`.
The simulated Mac test confirmed that `keep` also removes files added there manually.
No code change is needed.

[Uninstall](../crates/cli/src/commands/uninstall.rs#L155) ·
[Recursive removal](../crates/cli/src/service_files.rs#L165)

## Medium severity

### R08 — The seven-day check accepts contradictory results

**M3 · Reproduced with synthetic records.** Supply a seven-day log with eight queued single-part
messages, a `failed` result for each, successful inbox collections, and a recipient record showing
all eight arrived. The reconciliation command reported `passed` and exited successfully. Both
memory peaks displayed zero when no samples were present.

**Fix and verify.** Flag a definite failure that conflicts with confirmed receipt. Keep
`unknown` distinct because the recipient may have received such a message. Mark missing memory
measurements as unavailable and require samples before judging memory growth. Add these cases
to the measurement tests.

[Reconciliation](../scripts/long-run.sh#L140) ·
[Measurement tests](../scripts/tests/measure-test.sh#L90)

**Resolved 2026-12-24.** A number reported as `failed` or refused that the contact received is listed as
`contradicted`, and the run fails. Without a memory sample on both the first and the last day, the peak reads
`unavailable` and the result is `incomplete`. The cases are in
[measure-test.sh](../scripts/tests/measure-test.sh).

## Low severity

### R09 — The installation guide assigns chats before approval

**M3 · Documentation and code inspection.** Following the guide on a fresh installation with
named chats can cause the first reload to fail. Reload rejects a chat whose alias is not trusted.

**Fix and verify.** Test the guide from a fresh installation in this order. Install the service,
link the account, approve contacts, assign their aliases to apps, reload, then verify terminal
messaging.

[Installation guide](install.md#L34) · [Contact approval](contacts.md#approve-a-contact) ·
[Reload validation](../crates/core/src/assignment.rs#L199)

**Resolved 2026-12-24.** The [installation guide](install.md#then) now approves contacts before it gives
their names to apps, and checks the terminal starting with a message from the contact. This order has not
been run on a fresh installation.

## Automated verification

The review compared 618 repository files with the reviewed revision. The full workspace run
recorded **1,059 passed, 1 failed and 15 ignored**. The additional fault tests above are separate
from those totals.

| Check | Result |
| --- | --- |
| Release build, manifest and both executable checksums | Passed |
| Formatting, Clippy, documentation and dependency rules | Passed |
| Offline dependency audit | Passed with [three documented warnings](dependencies.md#L125) |
| Production build excludes the Signal simulator | Passed |
| Traceability | 60 requirements, 18 threats and 8 indexed decisions |
| Forced stops | All three 1,000-stop tests passed for storage, receiving and sending |
| Terminal interruption | Sandbox blocked Perl. All 11 terminal tests passed with an equivalent Python process launcher |
| Signal protocol definitions | Sandbox blocked the Perl checksum command. Both files passed an independent SHA-256 check |
| Linux CI | Unverified. GitHub returned HTTP 403 for the check results |
| Miri | Skipped by the review tooling |

## Performance

These figures come from the repository's recorded measurements. The installed service still
needs its own measurements.

| Measurement | Target | Recorded result | Interpretation |
| --- | --- | --- | --- |
| Peak idle memory | ≤30 MB | 8.2 MB | Simulated Signal, no app connected |
| Idle CPU | <0.5% of one core | 0.023% | Same simulated workload |
| Send latency, 99th percentile | <50 ms | 36.1, 29.5 and 28.9 ms | Three controlled trials passed |
| Storage commit, 99th percentile | <15 ms | 16.0, 15.0 and 15.2 ms | Two misses. The middle run passed before rounding |
| App send acceptance, 99th percentile | <15 ms | 15.1–20.6 ms | Internal target missed in six runs |
| Continuous operation | Seven days with outages | No installed run recorded | Outstanding |

Keep durable writes enabled while investigating the two internal timing targets. They measure
different operations from the 50 ms send-latency requirement.

[M1 storage](evidence/m1.md#L7) · [M2 acceptance](evidence/m2.md#L77) ·
[M3 latency and idle measurements](evidence/m3.md#send-latency-nf-3)

## Release evidence

`bash scripts/check-evidence.sh` rejected the release. Its **51 findings** concern evidence
and sign-off. They are counted separately from the eight open review findings.

| Gap | Count | Affected records |
| --- | ---: | --- |
| Simulations only | 41 | See the [evidence index](evidence/m3.md#evidence-index) |
| Not run | 5 | PF-2, Q-1, Q-2, Q-7, Q-8 |
| Missing owner | 3 | NF-3, SL-2, C-9 |
| Missing date | 1 | C-9, the proposed M4 group exclusion |
| Missing owner review | 1 | Overall release decision |

**Account isolation decision.** The original requirement called for a separate UID per app.
The [current constitution](../.specify/memory/constitution.md#L93) permits shared logins.
Any process under a shared UID can claim any app assigned to it. Use separate accounts for
apps that must be isolated and verify that boundary with real logins.

## Release checklist

- [ ] Resolve R01–R06, R08 and R09. Retain regression tests and run the full checks on macOS and Linux.
- [ ] **M1** — Follow the [manual tests](m1-manual-tests.md) with a test account and a consenting
  contact. Verify linking, unlinking, relinking, identity changes, direct messages, device sync,
  redelivery, network interruption and wake from sleep.
- [ ] **M2** — Exercise `send`, `inbox`, `listen` and `chat` with a real contact and no integrated
  app. Then test an independent app, real UID isolation, formatting in official clients,
  mixed routing and reassignment under load. Record results in [M2 evidence](evidence/m2.md).
- [ ] **M3** — Follow the [service qualification procedure](../specs/023-verify-service-release/quickstart.md).
  Cover installation, 20 restarts, OS update, offline boot, logout, user switching, FileVault,
  sleep, watchdog recovery, disk failure, upgrade, rollback and both uninstall choices.
- [ ] Measure the installed service in three consecutive trials. Verify disk limits and per-app
  shares under load. Run the seven-day test with outages and reconcile results with the recipient.
- [ ] Review [deployment risks](requirements.md#deployment-risks), [Signal dependency pins](signal-review.md)
  and the proposed group exclusion. Record actual results, dates, evidence links and owners.
- [ ] Obtain the owner's decision after reviewing all remaining gaps. Confirm
  `bash scripts/check-evidence.sh` passes before release.
