# What sig-comm protects

Protect the account keys, private conversations and each app's authority to use its
own chats. Preserve accepted work and report uncertainty honestly. The
[architecture](architecture.md) shows where each check runs. The proof column
links to **planned tests**. A valid link is evidence of coverage in the plan.
Only the owning spec can demonstrate that the control works.

## Who can reach what

* **Signal servers** carry encrypted traffic, credentials, identifiers and timing.
  Validate transport, sizes and protocol data. A server can delay or withhold traffic.
* **Senders** control text, profile fields and claimed times. Authenticate the actual
  sender. **Group members** can read replies and membership can change in flight.
* **Local apps** control frames, acknowledgements and reading speed. Authenticate
  both socket peers. **Ordinary users** may try to read files or replace a socket.
  Restrict paths, inspect ownership and reject unexpected files.
* **Administrators** own configuration, installation, linking and consent. Validate
  settings, terminal input and current confirmation details. A compromised root,
  daemon, primary phone or other linked device can expose account data.
* **Dependency authors** supply build scripts, generated formats and runtime code.
  Pin and vet the build inputs. Keep the official Signal adapter isolated.
* **Contributors** propose changes that the automated checks build and run. Treat that code
  as hostile. Give the checks read access only and no credentials.

## Entry points

| Entry point | Who can reach it | Threats |
| --- | --- | --- |
| Signal connection | Signal servers, senders and group members | T01, T02, T03, T05, T07, T09 |
| Link QR code | Anyone who can see the screen | T14 |
| `sig-comm.sock` | App accounts | T04, T05, T12 |
| `control.sock` and the settings file | Root | T02, T11 |
| `status.sock` | Configured users and administrators | T13 |
| Terminal output | Anyone whose text or name it shows | T17 |
| Stored data and logs | Local users and whoever holds the disk | T06, T10 |
| Install, uninstall and upgrade | Root | T15, T16 |
| Build inputs | Dependency authors | T08 |
| Proposed changes | Anyone who can propose one | T18 |

## Threats

T01–T07 follow [baseline section 6](requirements.md#6-threat-model-and-app-obligations)
in order. Each row names one accountable spec and a test task in its task list.

| ID | Threat and impact | Control and refusal to test | Proof | Remaining exposure |
| --- | --- | --- | --- | --- |
| T01 | Stranger or forged sender triggers an app | Reject forged or unapproved identities. No replies or recovery messages to strangers. Bound classification. | [009 T005](../specs/009-setup-trust/tasks.md) | Intake still costs CPU and bandwidth. |
| T02 | Mistaken first approval or compromised device exposes messages | Pin on approval. Suspend on change through re-add, restart and relink. Reject stale verification. | [009 T015](../specs/009-setup-trust/tasks.md) | A wrong initial approval or stolen unchanged identity can go undetected. |
| T03 | Group information disclosure to a new reader | Refresh membership, require the approved revision and stop on an unconfirmed change. | [025 T005](../specs/025-send-to-groups/tasks.md) | All current readers can see replies, including revoked triggers. Changes after dispatch can race. |
| T04 | Compromised local app impersonates another app | Reject shared UIDs, mismatched claims and duplicate connections. Bind work to the verified account and scope. | [014 T005](../specs/014-connect-local-apps/tasks.md) | A process sharing the authorized UID can use its routes. |
| T05 | Stale, malicious or repeated requests cause duplicate actions | Preserve event IDs and flag delayed replays. Require the app checks below. | [015 T015](../specs/015-deliver-to-apps/tasks.md) | Duplicate history expires. A careless app can still act twice. |
| T06 | Lost Mac or leaked diagnostics reveal keys or text | Deny ordinary file reads. Warn when FileVault is off or unknown. Restrict diagnostics as in T10. | [005 T010](../specs/005-setup-storage/tasks.md) | Operation continues. Disk recovery, app copies, shell history and terminal scrollback can expose data. |
| T07 | Protocol drift, crashes and outages cause false success or duplicate sends | Save attempts before dispatch. Interrupt submissions and require one result. Stop on ambiguity. Block incompatible versions. | [012 T012](../specs/012-send-direct-messages/tasks.md) | Upstream expiry can lose messages. An uncertain send may already have reached Signal. |
| T08 | Compromised dependency runs with build or daemon privileges | Enforce approved sources, exact pins, licenses and crate boundaries. Refuse mismatched versions, unofficial components, known advisories and releases under seven days old without a dated exception. | [004 T006](../specs/004-setup-dependencies/tasks.md) | Reviewed code can still contain malicious behavior. A reviewer can accept a bad exception, and the age check reads recorded releases only. Build scripts run with the builder's rights, and `boring-sys` also runs git. |
| T09 | Hostile input causes a crash loop | Inject an envelope panic. Roll back, commit its discard before ack and process the next envelope. | [011 T005](../specs/011-receive-direct-messages/tasks.md) | Fatal aborts can recur. A failed discard commit prevents ack. |
| T10 | Library logs leak identifiers or secrets | Inject private markers and library records. Check rotated files for leaks. Drop library records and free text. | [005 T009](../specs/005-setup-storage/tasks.md) | OS crash reports and output outside the logger can escape filtering. |
| T11 | An app reaches admin commands or changes settings, or a fake daemon takes its content | Reject non-root or unknown control peers before parsing. Refuse weakly protected settings. Refuse a false service peer before sending content. | [006 T004](../specs/006-setup-privileges/tasks.md) | A compromised administrator can replace the daemon. |
| T12 | A recycled UID or stalled reader steals or blocks events | Reject reads and acks from a recreated app. Disconnect stalled readers and preserve pending events. | [015 T005](../specs/015-deliver-to-apps/tasks.md) | Exhaustion can stall the shared upstream stream. |
| T13 | A caller reads status it has no right to, or crowds out other callers | Check the user ID before answering. Users see their own queues, only root sees totals, nobody sees identities or text. Limit connections and answer time. | [019 T004](../specs/019-report-health/tasks.md) | A configured user can fill the status connections and delay others. |
| T14 | An unintended link hands the daemon to another account | Allow one short-lived attempt, show the linked account ID and activate only after root confirms it. | [008 T006](../specs/008-link-account/tasks.md) | Root can confirm an account ID without comparing it. |
| T15 | Installing or removing the service takes over an unrelated account or path, or leaves keys readable | Refuse an unrelated account, links and unsafe folders before any change. Remove only our own items, ask before deleting data and restrict kept data to root. | [021 T004](../specs/021-install-macos-service/tasks.md) | The programs being installed are trusted as supplied. |
| T16 | A tampered or failed upgrade runs unverified code, loses data or restores old session state | Verify checksums on a root-owned copy, hold traffic until ready and restore the old version only before traffic is allowed. | [022 T005](../specs/022-upgrade-safely/tasks.md) | Checksums are not signatures, so their source must be trusted. No return once traffic is allowed. |
| T17 | Text or a name from a sender controls the operator's terminal | Escape control and direction characters in untrusted fields. Never run received text as a command. | [020 T006](../specs/020-terminal-messaging/tasks.md) | Ordinary look-alike characters can still mislead a reader. |
| T18 | A proposed change runs its code in the automated checks and gains access to the project | Give the checks read access, no secrets, no saved credentials, pinned actions and a 30-minute limit. Refuse a workflow that asks for more. | [003 T016](../specs/003-build-empty-project/tasks.md) | Someone who can already push can edit the workflow. The hosting service's settings decide what a change from a fork receives. |

Further tests cover sources, licenses, advisories, boundaries and exceptions for T08
([004 T012](../specs/004-setup-dependencies/tasks.md)).

T07 also depends on [004 T016](../specs/004-setup-dependencies/tasks.md) for schema
and API compatibility and [007 T005](../specs/007-connect-to-signal/tasks.md) for
expired versions and connection loss. Spec 012 owns the resulting send outcome. T07 and T10
also depend on [006 T003](../specs/006-setup-privileges/tasks.md), which ends the process after
a stray panic without printing its message.

Further tests cover settings protection for T11 ([006 T014](../specs/006-setup-privileges/tasks.md)),
status limits for T13 ([014 T014](../specs/014-connect-local-apps/tasks.md)), removal for T15
([021 T014](../specs/021-install-macos-service/tasks.md)), interrupted upgrades for T16
([022 T012](../specs/022-upgrade-safely/tasks.md)) and the root `pending` list for T17
([009 T003](../specs/009-setup-trust/tasks.md)).

## App obligations

Authorize by authenticated sender **and** chat ID. Bind a single-use approval to one
action, sender, chat, code and local expiry. Reject stale or repeated approvals and
make effects idempotent. Quoting, aliases, timestamps and `sent` prove no authority.
The daemon never executes text. Keep private app copies out of diagnostics.

## Residual risk decision

On 2026-12-22 the project owner accepted the remaining exposures in T01–T10 for
personal automation with the stated controls. T11 and T12 detail the local privilege
and availability boundaries of T04 and T07. T13–T18 were added after that decision, and the
owner has not yet accepted their remaining exposures. The daemon cannot control other devices,
the host administrator, upstream availability or how an app acts. Revisit this
decision if a boundary changes or a control fails. No threat relies on acceptance
alone. A failed mandatory check still blocks release.
