# sig-comm requirements (v2, revision 10)

Draft for review, 2026-12-24. Proposed replacement for the exploratory draft.
**v2** identifies this document. **v1** is the first software release. Security takes priority over
resource use. Section 8 defines acceptance tests. Section 9 records the policy decisions and
section 10 lists the engineering evidence still required.

## 1. Purpose and limits

`sig-commd` provides personal automation for explicitly authorized Signal conversations on one computer.
The trust list covers contacts and groups. Each send targets one mapped chat on that list.
Bulk messaging, broadcasts and recipient lists are out of scope.

A trusted contact or member of an approved group can send free text to an app. An app can reply
or initiate a notification to a mapped chat. The built-in `terminal` client lets the operator send
and receive messages without installing or integrating another app.
The daemon authenticates senders, checks chat access and relays text. Each app owns command parsing,
permissions, approvals and side effects. This supersedes the gateway command sandbox in the earlier draft.

Use a dedicated Signal account registered on a phone. Link one daemon as a secondary device.
The owner's personal account goes through the same checks as any other contact. The primary phone
and any other linked devices remain inside the account's trust boundary and can see its conversations.
The daemon cannot control what those devices send or retain.

v1 excludes remote IPC, other transports, account registration, importing history, attachments,
voice, stories, polls, reactions, edits and disappearing messages. See IN-6 for handling.

## 2. Signal integration and constraints

Use Signal's own Rust library and official protocol definitions. No third-party Signal clients or
wrappers, including signal-cli, presage or mautrix. Desktop UI automation and private database access
are excluded. The daemon needs authenticated IDs and must run without a logged-in desktop session.

**sig-comm is an unofficial client.** [libsignal at v0.110.0](https://github.com/signalapp/libsignal/blob/v0.110.0/README.md)
is the review baseline. Signal does not support external use and may change APIs without notice.
Pin exact revisions at build time and test the following responsibilities against those revisions.

| Official source | What sig-comm must demonstrate |
| --- | --- |
| [Storage interfaces](https://github.com/signalapp/libsignal/blob/v0.110.0/rust/protocol/src/storage/traits.rs) | Persist identity, device, session and key updates consistently with queue changes. |
| [Provisioning](https://github.com/signalapp/libsignal/blob/v0.110.0/rust/provisioning/src/lib.rs) | Complete QR linking, handle cancellation and recover from unlinking. |
| [Chat APIs](https://github.com/signalapp/libsignal/tree/v0.110.0/rust/net/chat/src) | Authenticate, reconnect, manage keys, receive and acknowledge, handle device changes, send and sync. |
| [Signal Desktop message schema](https://github.com/signalapp/Signal-Desktop/blob/main/protos/SignalService.proto) | Pin a compatible schema, encode text, parse supported events and isolate control traffic. |
| [Group primitives](https://github.com/signalapp/libsignal/tree/v0.110.0/rust/zkgroup) | Obtain authenticated group state, enforce membership and send to the approved audience. |

### Deployment risks

- [Signal's terms](https://signal.org/legal/) list auto-messaging among impermissible communications.
  The terms give no explicit exception for personal automation, even without bulk messaging.
  Account suspension remains a risk.
- Both [libsignal](https://github.com/signalapp/libsignal) and the [Desktop schema](https://raw.githubusercontent.com/signalapp/Signal-Desktop/main/protos/SignalService.proto)
  carry AGPL terms. Review licensing, notice and source obligations before distribution.
- Review upstream changes monthly. A stale or incompatible client may stop working even sooner.

## 3. Architecture and local privileges

```text
Signal account  <-->  sig-commd (_sigcomm)  <-->  local apps via Unix socket
                         ^
                         | privileged local administration
                      sig-comm CLI
```

- One long-running Rust process. Forbid unsafe code in project crates with `#![forbid(unsafe_code)]`.
  Dependencies may contain unsafe or native code. Pin dependencies and run `cargo audit` and `cargo deny` in CI.
- Keep Signal integration behind a small Rust trait so tests can simulate delivery, failures and time
  without a live account. No external runtime services beyond Signal. No remote management or telemetry.
- On macOS use a hidden, non-interactive service account `_sigcomm` with no usable password, login shell,
  desktop session or home directory. It must stay out of the login screen and normal user list.
  It is the only account sig-comm needs. An app may run under the person's own login, and the daemon
  installer must leave app accounts intact. See IPC-2.
- Only administrators may replace binaries, launch settings, configuration or the app-to-user mapping.
  Only the daemon writes its private state. Admin commands use a separate local control path that authenticates
  the caller's effective UID as root. No app method may reach it. A compromised administrator or daemon
  is outside this protection.

### Platforms

- **PF-1** Ship macOS first. Keep service management, paths, local IPC and caller checks in a
  `platform` module. Add Linux compatibility in later releases. Defer Windows until needed.
- **PF-2** Run build and network-free tests on macOS and Linux from M1. Test installation and
  service behavior on macOS. Record supported OS versions and architectures with release evidence.

## 4. Functional requirements

### Account and trust

- **AC-1** Start unlinked with no trusted contacts. An administrator displays a short-lived QR code
  locally and scans it with the dedicated phone. Never log the code. Cancelled, expired or failed
  attempts leave no usable partial link. Show the linked account ID for confirmation before activation.
- **AC-2** When unlinking is detected, stop both directions and require administrator relinking.
  Bind all trust, routes, protocol state, IDs and queues to the account. Never replay old work on
  a fresh link. Show affected counts and require explicit confirmation before retiring state.
  Resolve outstanding sends under OUT-5 before retiring records. Require fresh CLI approval for
  contacts and groups on a new link. Relinking the same account must not bypass an outstanding
  identity-change check. Never carry credentials or sessions between links.
- **TR-1** Default deny. Authenticate the envelope and process only what is necessary to classify it.
  Only eligible text from an authorized sender in an authorized chat may reach an app.
  Only authorized destinations may receive app content.
- **TR-2** Identify a contact by authenticated Signal account ID (ACI, a UUID) and a group by its
  authenticated group ID. Names, numbers, aliases and text confer no authority. Reject ambiguous IDs.
  Aliases are unique across contacts and groups. Never resolve queued work through an alias alone.
  The linked account's own chat (Note to Self) is denied like any other. The administrator approves
  it from `pending` under the account's own ACI, which is never inferred from a number.
  `trust contact` accepts a phone number only as `+`, country code and digits, such as `+14155550123`.
  Official components cannot resolve a new number to an ACI. Check the format, leave trust unchanged and
  direct the administrator to approve the ACI from `pending` once the contact has written. Bind trust to
  the ACI, never the number.
- **TR-3** Once the administrator approves a group, every current member may send text to its
  mapped app, including later joiners as soon as authenticated membership is confirmed. Require
  both sender and daemon to be current members. Support up to 20 groups with 100 members each.
  Group membership grants no direct-chat access.
  An explicit revocation or identity suspension still takes precedence. Use a null sender alias
  for members without a contact entry. Reject input from former members and pending invitees.
- **TR-4** Everyone in the group can read a group reply, including members barred from triggering
  the app. Show the full audience before approval. Check authenticated membership before sending
  and retrying. Block on missing or stale state. A join or rejoin pauses sends until the administrator
  approves the exact new membership revision. Cancel old queued sends on an audience expansion
  under TR-6. This pause affects outbound traffic only. Treat an unexplained revision change as
  a possible rejoin, even with identical members. Cancel old sends and pause new sends until review.
  Exclude departed members immediately on detection. If membership cannot be established, withhold delivery to the app.
  If the daemon leaves, disable the route. Membership races after submission remain possible.
- **TR-5** CLI approval immediately trusts the contact and records the authenticated identity
  presented at approval. Initial safety-number verification is optional. If the identity changes,
  suspend that contact's direct traffic and group input and block sends to groups containing them.
  Resume only after the administrator independently compares the new
  [safety number](https://support.signal.org/hc/en-us/articles/360007060632-What-is-a-safety-number-and-why-do-I-see-that-it-changed)
  and confirms the current identity with `verify`. Reject stale confirmations. Re-adding a contact,
  reconnecting or resetting a session must never clear an outstanding suspension.
  Note to Self has no safety number to compare, since both ends are one account. Removing it ends
  access to that chat only: it never blocks the account, pauses a group or forgets a device session.
- **TR-6** Apply administrator trust and routing changes atomically without restarting. Reject invalid
  updates in full and retain the previous valid configuration. Recheck before every app delivery,
  network submission and retry. On revocation, identity change or route replacement, discard affected
  unacknowledged input and stop affected pending sends. Report counts, reasons and any uncertainty
  under OUT-5. Never transfer queued work to a new app, identity or audience. Already dispatched
  data cannot be recalled. Revoking a contact does not remove them from a Signal group. Block
  group sends until the operator reviews any audience that still includes a revoked contact.
- **TR-7** For unknown senders and invitations keep only authenticated ID, optional sanitized display
  name, last seen time, count and, for a sender, the phone number Signal authenticates when they share
  it. That number is shown to the administrator alone and decides nothing. Limit to 100 entries, evict least recently seen first. No body,
  automatic group join or replay on approval. Escape terminal control characters in CLI output.
- **TR-8** No replies, delivery/read receipts, typing indicators or recovery messages to untrusted
  senders. Transport acknowledgements to Signal are separate. Approved group traffic is visible
  to the whole group. This rule covers only the daemon's own behavior.
- **TR-9** The administrator can give an approved contact another name. Approval, identity, suspension,
  sessions, chat assignments, waiting messages and queued sends stay. Refuse a name a contact has, and
  refuse while the settings file gives an app the old name without the new one.

### Operator workflow

```text
sig-comm status
sudo sig-comm link
sudo sig-comm pending [<aci>]
sudo sig-comm trust contact <+number|aci> --as <alias>
sudo sig-comm verify <alias>
sudo sig-comm trust group <group-id> --as <alias>
sudo sig-comm confirm-group <alias>
sudo sig-comm untrust <alias>
sudo sig-comm rename <alias> <new-alias>
sudo sig-comm list-contacts
sudo sig-comm list-groups
sudo sig-comm reload
```

The contact messages first. Inspect the pending ACI, approve it with `trust contact` and ensure a
route exists. New messages can flow immediately once both conditions hold. The initial request must
be resent. Use `verify` after an identity change. Accept group invitations on the primary phone,
review membership and trust the group. `confirm-group` shows changes and requires interactive
confirmation before resuming group sends. `list-contacts` shows trusted contacts and any suspension.
`list-groups` shows trusted groups, their state and suspended members who are not contacts.
`reload` validates administrator-owned configuration (app names, UIDs, routes and limits).
`status` is available to configured users and administrators. Only root sees global queue totals.
No view includes message content, identities or pending names.

### Terminal messaging

- **CLI-1** Ship `terminal` in the existing `sig-comm` CLI. Run messaging commands on demand under
  the UID configured for it, which may be the person's own login and never root or `_sigcomm`. Use the
  same socket, `hello`, trust checks, queues and limits as other apps. No extra background process,
  administrative privileges or direct database access. Document how to run as the configured UID.
- **CLI-2** The administrator explicitly maps each desired chat to `terminal` under IN-5. A standalone
  installation can map all trusted chats to it. The administrator may also assign the same chats to
  other apps. Terminal receives its own events and cannot take another app's events. Apply TR-6 on reassignment.

| Command | Behavior |
| --- | --- |
| `sig-comm send <alias> [text]` | Send one plain-text message. Read from stdin when text is omitted. Print `queued` and the accepted send ID, then exit. Leave incoming messages and results pending. |
| `sig-comm inbox` | Print pending messages and send results once, then exit at the end of replay, even if empty. |
| `sig-comm listen` | Print pending events, then live messages and send results across terminal routes until interrupted. |
| `sig-comm chat <alias>` | Show pending and live events for one authorized chat. Send each nonempty input line to that chat. Exit on local `/quit`, EOF or interrupt. Leave other chats' events pending. |

- **CLI-3** Distinguish queue acceptance from Signal acceptance. Show send results by ID with
  `sent`, `failed` or `unknown` and any reason or partial completion. Never automatically resend
  an uncertain submission. Show chat, sender alias or ACI, time and any delay warning on input.
  Escape terminal controls in untrusted fields and text. Never execute received text or interpret
  it as a local command. Keep no CLI transcript. Document that argument text may appear in shell
  history and that displayed messages may remain in terminal scrollback.
- **CLI-4** Acknowledge each message or result only after successfully writing and flushing it
  to the selected output. On interruption or output failure leave undisplayed events pending.
  Replays are possible if acknowledgement fails. Closing the CLI ends its subscription to new texts.
  Report rejected commands, output errors and a busy terminal connection with a nonzero exit
  status. Under IPC-2 only one messaging command can run at a time. Use `chat` for two-way use.

### Protocol and persistence

Three acknowledgements have different meanings.

| Boundary | Success means | If the response is lost |
| --- | --- | --- |
| Daemon acknowledges an envelope to Signal | A queue entry or deliberate disposition has committed. | Recognize a redelivery without creating another event. |
| App acknowledges an event to the daemon | The app has durably taken responsibility for that event, or the terminal has flushed it to output under CLI-4. | Repeat the acknowledgement by event ID. |
| Signal accepts an outbound submission | Signal accepted the required submission for delivery. | Apply OUT-5. Recipient delivery and reading remain unknown. |

- **SP-1** Serialize all operations that mutate the same device session or group sender state,
  including simultaneous send and receive. Distinct chats may share a session.
- **SP-2** Commit inbound protocol changes, duplicate detection and the eligible message or deliberate
  discard together before acknowledging Signal. A discard stores no body. Roll back on storage failure
  and withhold acknowledgement. Persist outbound protocol changes and the corresponding retry state
  before network submission. Test crashes on both sides of each commit.
- **SP-3** Distinguish malformed data, duplicates, changed identities and recoverable session failures.
  Never reset on arbitrary errors. Use bounded, rate-limited protocol recovery for trusted peers only.
  On exhaustion report the failure, discard the unreadable envelope and allow unrelated traffic.
  Do not claim to recover lost plaintext.
- **SP-4** Check key inventory on link, reconnect and scheduled maintenance. Replenish one-time keys
  and rotate signed keys using documented thresholds and intervals verified against the pinned client.
  Persist progress across restarts and report overdue work. Handle device-list changes and sync sent
  messages to the account's other devices. A sync failure alone must never resend to a recipient.
- **SP-5** Use libsignal for Signal cryptography. No custom cryptographic implementations.

### Inbound

- **IN-1** Deliver the original UTF-8 text, stable event ID, sender ACI and optional alias, chat kind,
  immutable chat ID and alias, sent time, first received time, `delayed` and `is_own`, which marks a text
  written on another device of the linked account (030). Use UTC epoch milliseconds.
  Never treat a quoted author, forwarded content or profile name as the sender.
- **IN-2** At each app delivery mark `delayed` if the message is over five minutes old, has waited
  locally over five minutes, or its time is missing, in the future or unreliable. Preserve original
  timestamps on replay. Sender time is untrusted. This flag alone cannot establish freshness.
- **IN-3** Suppress repeated envelopes before creating events. Keep the same event ID until app
  acknowledgement. Keep bounded, content-free duplicate records across restarts after acknowledgement.
  Use a stable upstream identifier where available. Sender and timestamp alone can collide across
  chats and devices. M1 must validate the identity rule, collision handling and retention window.
  Beyond that window the app must tolerate repeats.
- **IN-4** Accept at most 65,536 UTF-8 bytes per text and by default 20 eligible messages per sender
  across chats in a rolling 60 seconds, configurable by administrator. Count distinct messages using
  local arrival time. Discard excess or oversized messages with aggregate counters and no reply.
  Bound parsing and pending-sender work even before authorization. Texts from the account's other devices
  neither count toward this limit nor are discarded by it (030).
- **IN-5** Assign each enabled chat to one or more apps. A chat may appear once in each
  app's list. Reject a repeated chat within one list. Disable unmapped chats. A group participant
  need not have a direct route. When processing an eligible message, deliver it to every
  authorized app currently connected for that chat. Exclude assignments newer than the message. For texts
  from the account's other devices, also exclude apps whose `receive_own_messages` setting is off. It is on
  by default (030).
  If the chat has a valid assignment but no matching listener, count one `no_listener` discard,
  delete the text and never replay it. Preserve arrival order per app and chat. Count a message
  once against the sender limit regardless of the number of listeners.
- **IN-6** Only standalone text creates an app event. A text from another device of the account is one when
  its chat is approved (030). Ignore copies of what sig-comm sent, history, receipts,
  edits, deletions and unsupported content, including captions on attachments. Process necessary
  protocol control traffic separately without downloading media. Suppress disappearing content and
  block sending into chats with active or unknown disappearance timers. One message in a direct chat, even
  from the account's phone, makes its timer known. A group's timer comes with its authenticated state.
  Signal apps attach the rest of a text above 2,048 bytes as a file. Discard and count such a message in
  full. No retrospective recall of delivered text.

### Outbound

- **OUT-1** Accept one explicit chat alias per request. Reject lists, wildcards and broadcast targets.
  Resolve it within the authenticated app's routes. Reject unknown, unauthorized,
  suspended or unavailable routes before acceptance without revealing another app's mappings.
  An offline connection alone does not invalidate an authorized route.
- **OUT-2** Permit replies quoting an available inbound message only in the same app and chat.
  Validate the reference before acceptance. Reject stale or mismatched references. Never look up
  deleted plaintext to build a quote.
- **OUT-3** Require an app-generated `client_id` unique per logical send. Commit the complete request
  before returning a daemon `send_id`. Repeat submissions in the same scope with the same key return the existing
  ID without a new send. Check existing keys before resolving aliases again. Reject conflicting reuse
  while the original request is retained. Keep the key-to-ID mapping through completion and for
  24 hours afterward. Apps must never recycle keys. If the IPC response is lost, repeat the same
  request only within 24 hours of the first attempt. This recovers the ID without resubmitting to Signal.
  Every send, including a retry, carries the original `scope_id` from `hello`. It identifies the app
  on this link. Reject a stale scope before looking up client IDs or aliases.
- **OUT-4** Hold up to 500 outbound parts globally, subject to NF-8. Reserve space for all parts
  and a final result before accepting. Reject a full queue without evicting accepted work.
  Default lifetime is 24 hours from acceptance. Allow a shorter positive lifetime. Check expiry before
  each attempt including after sleep or restart. Expiry stops further attempts.
- **OUT-5** Retry only transient failures with definite non-acceptance, using bounded backoff and
  the original part timestamp until expiry. Never retry a confirmed or ambiguous submission.
  If acceptance is uncertain, including after a crash, stop the entire send, skip remaining parts
  and report `unknown`. Only the app may decide to submit a new send with a new `client_id` at
  the risk of duplication. During the OUT-3 retention window the original ID cannot restart the send.
  Emit one durable final `delivery` event with `send_id`, `client_id`, outcome, reason, confirmed
  part count and total parts. Report partial group acceptance when known. Use `sent` only when all
  required submissions were accepted. Use `failed` when completion is impossible and no outcome
  is uncertain, including expiry before submission, permanent failure or revoked access.
- **OUT-6** Support plain text and opt-in Markdown. Map `**bold**`, `_italic_`, `~~strike~~`,
  inline backticks and `||spoiler||` to Signal styles. Leave unsupported or unmatched markup literal.
  Split rendered text into at most five ordered parts within verified Signal limits, preserving Unicode
  graphemes and style spans. Reject empty, unsplittable or over-limit requests before queuing any part.
- **OUT-7** Default global limit is 30 outbound part attempts per rolling minute, including retries.
  Queue pending attempts fairly. Honor server retry delays across restarts. Report challenges requiring
  operator action. Never bypass throttles.

### Local IPC

- **IPC-1** Use `/Library/Application Support/sig-comm/run/sig-comm.sock`. Only configured users,
  administrators and the service account may traverse the run directory. Apps cannot replace the
  socket or access private storage. Clients verify the daemon peer before sending content.
- **IPC-2** Each app runs under the OS user ID (UID) configured for it. It may be a person's own
  login, an administrator's included, and several apps may share it. Reject root, the daemon UID and
  other service accounts at configuration validation. Obtain the peer UID from the OS and reject
  `hello` unless the claimed app is configured for that UID. Allow one active connection
  per app. Reject a second connection without evicting the first. On UID removal or change,
  invalidate affected connections and routes before accepting further requests. Never transfer
  another app's outstanding events to a reassigned UID.
  Keep up to 16 configured apps in memory. Preserve their scopes across restarts and ordinary reloads.
  Relinking, replacing an account or removing and re-adding an app always creates a fresh scope.
- **IPC-3** Use [JSON-RPC 2.0](https://www.jsonrpc.org/specification) with one UTF-8 object per LF-terminated
  line, at most 1,048,576 bytes excluding LF. Require named parameters and request IDs from clients.
  No batches or client notifications. Reject unknown methods, fields and duplicate keys. Close on
  oversized frames or failed handshakes. Bound connections, partial frames and output buffers.
- **IPC-4** Negotiate version 1 with `hello` first. Use standard JSON-RPC errors and stable application
  reasons for denied routes, invalid references, conflicts, unavailable service and capacity limits.
  Errors never echo message bodies. Publish exact field types, error codes and example exchanges
  with the M2 contract tests.

| Request | Required behavior |
| --- | --- |
| `hello(app, version[, chat])` | Authenticate and return version, health and `scope_id` before replay. An optional authorized alias restricts the session to that chat's immutable ID. End the session if that mapping changes. |
| `send(scope_id, client_id, chat, text[, format, quote_id, ttl_ms])` | Default to plain text. Return `send_id` only after durable acceptance. |
| `ack(event_id)` | Commit acknowledgement of a message or delivery event owned by this app. Repeats are harmless. |
| `health()` | Return current service state, warnings, counters and this app's queue usage. |

Server notifications are `message` (IN-1), `delivery` (OUT-5), `health` (current state on change)
and `replay_end`. Emit `replay_end` once after replaying events pending at handshake, even if none
were pending, before streaming new events. Only `message` and `delivery` require acknowledgement.
Each has its own stable event ID. The JSON-RPC request ID correlates a response on one connection
and cannot deduplicate a retry.

- **IPC-5** Keep up to 500 inbound events globally on disk subject to NF-8. Replay unacknowledged
  messages and results in the requested scope on reconnect after rechecking access. Leave other
  chats pending. Each listener has its own event and acknowledgement. Acknowledging,
  disconnecting or removing one app never clears another app's copy. Keep each event until
  its app acknowledges it or it is explicitly retired under AC-2 or TR-6. Content-free send
  results belong to the original app even after a chat is unmapped. Removing an app requires
  an explicit decision to discard its outstanding
  events. Delete the shared text after the final acknowledgement or retirement. A lost app acknowledgement permits redelivery. Apps must
  durably deduplicate by event ID before side effects.
- **IPC-6** Isolate slow consumers with bounded per-app buffers and fair shares of queue capacity.
  Disconnect stalled clients without losing committed events. On inbound exhaustion withhold Signal
  acknowledgement for affected traffic, raise a health warning and resume when capacity returns.
  Continue other work where the upstream stream permits. If Signal blocks the entire stream, report
  a shared interruption. Never promise unlimited buffering or silently discard accepted work.

## 5. Service lifecycle, restarts and sleep

- **RS-1** Install `com.sig-comm.daemon` as a launchd LaunchDaemon with `KeepAlive`. Start on installation
  and at boot once the data volume is available. Continue through logout, user switching and app exits.
  Throttle repeated launches to at most one per 10 seconds. No login item or terminal is required.
- **RS-2** With no network or an invalid system clock, stay running and retry with backoff. Never disable
  certificate checks. Pause time-sensitive processing when clock validity is uncertain. Recheck expiries
  and authorization before resuming. Losing connectivity alone must not stop local queue admission.
- **RS-3** An independent watchdog thread exits the process after 60 seconds of no main-loop progress
  while awake. Idle, offline and sleeping are healthy states. A fully suspended process cannot run its
  own watchdog. Recovery from OS suspension requires the OS or operator to resume or terminate it.
- **RS-4** Use a transactional store with full disk sync. A crash or power loss must preserve each
  committed inbound disposition, accepted send and unacknowledged result. Recover incomplete operations
  under SP-2 and OUT-5. This assumes working durable storage.
- **RS-5** Acquire exclusive ownership before opening state for writes or removing a stale socket.
  Never follow a symlink or replace an unexpected file. A second instance exits without affecting the first.
- **RS-6** If unlinked, misconfigured or unable to open state, stay running in a blocked state.
  Stop messaging, expose a sanitized reason and recovery action in `status` and authenticated `health`
  where available. If caller authorization cannot be established, expose diagnostics only to administrators.
  Never initialize over unreadable data. Revalidate after repair before resuming.
- **RS-7** Report start time, previous exit reason (allow `unknown` for an abrupt exit), restarts over
  the last 24 hours and current readiness. If history is unavailable, report that explicitly.
- **RS-8** A single administrator upgrade operation stops the old service, checks compatibility,
  installs and restarts. Verify readiness before saving `traffic allowed`, then enable traffic.
  Before that durable decision, restore the previous version and data on failure. Afterwards recover
  forward only, even if no traffic started. Refuse an upgrade without a safe rollback path.
- **RS-9** Installation must reject a pre-existing unrelated account or unsafe paths. Uninstall stops
  the service and removes only its own program, launch configuration and service account. Require
  explicit confirmation before destroying keys or queued data. If state is retained, restrict it to
  root before removing the account. Document unlinking the device on the phone.

### Offline limits

The daemon does not keep the Mac awake. After a reboot or OS update, [FileVault](https://support.apple.com/guide/security-pdf/managing-filevault-sec8447f5049/web)
may delay access until the volume is unlocked. Do not promise uninterrupted overnight delivery.

- **SL-1** On wake or network restoration, check the connection within five awake seconds. Apply NF-4 once the
  network and service are available. Sleep counts toward message age and expiry. Handle interrupted
  sends under OUT-5 and reassess inbound age under IN-2.
- **SL-2** Treat server storage as finite. Signal [describes a mailbox window of up to 45 days](https://signal.org/blog/a-synchronized-start-for-linked-devices/).
  Separately, [linked device guidance](https://support.signal.org/hc/en-us/articles/360007320551-Linked-Devices)
  calls for opening Signal on the phone at least every 30 days and warns of unlinking after 45 days
  of inactivity. Include these limits in setup instructions. Neither guarantees redelivery.

## 6. Threat model and app obligations

| Risk | Control and residual exposure |
| --- | --- |
| Stranger or forged sender | TR-1–TR-8. A sender can still consume connection and parsing resources. |
| Mistaken first approval or compromised device | TR-5 trusts the identity approved by the operator. A mistaken initial approval or compromise without an identity change can go undetected. |
| Group information disclosure | TR-3–TR-4. Every current member can reach the app and read group replies. Check the sender and chat before taking action. |
| Compromised local app | IPC-2 keeps apps under different UIDs apart. Any process running as an app's UID can use all routes of every app configured for that UID. |
| Stale, malicious or repeated requests | IN-2, IN-3 and IPC-5 support app checks. The daemon never authorizes an action. |
| Lost Mac or leaked diagnostics | NF-7 limits logging. With FileVault off or unverified, protection of stored keys and queued data cannot be assumed. Apps control their own copies. |
| Protocol drift, crashes and outages | SP-1–SP-5 and section 5. The daemon cannot restore messages that expired upstream. |

Apps must treat all content as untrusted, authorize by authenticated sender **and chat ID**, and
limit commands and data disclosure independently. Bind each approval to one action, sender, chat,
single-use code and local expiry. Reject stale or replayed approvals and make side effects idempotent.
Never rely on alias text, quoting, sender time or a successful send as evidence of approval.

## 7. Non-functional requirements

Measure with a release build. Record hardware, OS, build and dependency revisions, account size,
workload and results. Use decimal MB for resource budgets.

- **NF-1 Memory.** Peak idle daemon RSS at most 30 MB, target 15 MB. Measure once per second for
  ten minutes after warm-up with one linked account, one connected idle app and empty queues.
- **NF-2 CPU.** Average below 0.5% of one logical core in the same interval. No busy polling.
- **NF-3 Latency.** p99 below 50 ms over at least 1,000 single-part, 1 KiB direct sends with an
  open session, writable connection and no backlog or throttling. Measure from complete IPC frame
  to encrypted write to the transport, including durable acceptance. Use a controlled transport
  for volume testing and report live observations separately.
- **NF-4 Lifecycle.** Connect within 30 seconds of launch or restoration when linked, authorized,
  clock-valid and Signal is reachable. Retry with jittered backoff from 1 to 60 seconds. Reset
  backoff on restored connectivity, respecting server retry delays. On SIGTERM or SIGINT stop
  admitting work, preserve committed state and exit within five seconds.
- **NF-5 Health.** Report connection, readiness, versions, queue counts and bytes, oldest age,
  discards by reason, recovery failures, blocked routes and resource pressure. Notify connected apps
  on degradation and recovery, including a distinct outage warning after five minutes disconnected.
  Scope diagnostics to the caller. Support local inspection when offline.
- **NF-6 Updates.** Warn in health and status when the pinned libsignal release is over 30 days old.
  Rebuilding the same revision must not reset its age.
- **NF-7 Privacy.** Warn in `status` and `health` if FileVault is disabled or its state is unknown.
  Continue linking, messaging and queue processing. Clear the warning when protection is confirmed.
  Use private data directories (0700) and data files (0600), including journals.
  Never log bodies, identifiers of contacts or groups, credentials, keys, QR material or raw frames.
  Delete inbound content on acknowledgement or policy discard and outbound content on terminal
  outcome. Retain only bounded operational metadata. Logical deletion cannot guarantee forensic erasure.
- **NF-8 Disk.** The administrator can configure the daemon data budget, default 50 MB. Include
  queues, protocol state, duplicate records, indexes, journals and temporary writes. Reject a budget
  below current usage plus required headroom without changing the active limit or losing data.
  Rotate logs separately at 10 MB total. The two count limits are ceilings.
  At 65,536 bytes each, 500 inbound bodies alone consume 32.768 MB. Enforce byte limits
  before admission and reserve headroom for commits, acknowledgements, results and maintenance.
  Bound all persistent collections. Expose effective limits and utilization. Verify under load in M3.
  Apart from the service account, install only the program, launch definition and application directory.

## 8. Milestones and acceptance tests

Build production code from M1. No throwaway prototype. Use deterministic fault injection and a fake
transport in CI. Verify interoperability against official apps at each milestone where permitted.
Record failures and any unsupported behavior. Simulated tests alone cannot establish interoperability.

| Milestone | Evidence required to pass |
| --- | --- |
| **M1 · Direct messages** | Link, cancel, expire, unlink and relink. Exercise direct text and own-device sync. Demonstrate durable protocol storage, device changes, key refill and bounded recovery. Measure idle cost and wake behavior early. |
| **M2 · Trust, IPC and terminal** | Exercise all four terminal commands with a trusted contact and no external app. Verify mixed routing. Prove denial for strangers, wrong UIDs, stale identities, invalid frames and foreign acknowledgements. Exercise trust reload, retry, replay, rate limits, formatting and saturation. |
| **M3 · macOS service** | Verify permissions as an ordinary login. Exercise install, reboot, logout, OS update restart, sleep, offline boot, clock error, watchdog, disk failure, upgrade rollback and uninstall. Pass NF-1–NF-8 and a seven-day run with intermittent traffic and outages. |
| **M4 · Groups** | Exercise terminal messaging in a trusted group. Test current members without contact entries, unknown or stale membership, joins, departures, rejoins, identity changes, removal of the daemon and partial delivery. Confirm no newly eligible recipient receives old queued text. |

### Cases that must survive failure

| Test | Pass condition |
| --- | --- |
| Close all listeners for a mapped chat. Receive a message, then run `inbox`. | Count one `no_listener` discard and show no text. Test both single and shared assignments. |
| Interrupt `listen` during output, then reconnect | Unflushed events replay. A competing terminal command reports busy without evicting the listener. |
| Open `chat` for one alias, receive a remote `/quit` and terminal escape sequences, then exit locally | Remote text is inert. Previously queued events for other chats remain pending. No local transcript is saved. |
| Map a chat only to an external app and stop that app | The terminal cannot read, acknowledge or send on that chat. |
| Kill before and after inbound commit, Signal acknowledgement and app acknowledgement | No acknowledged eligible input disappears without a recorded disposition. Replays retain their event ID. After app acknowledgement no replay occurs within the tested duplicate window. |
| Lose the IPC acceptance response and repeat the same client ID | Return the same send ID. Only one local send exists. |
| Lose Signal's response midway through a multipart send and restart | Report one durable `unknown` result. No retry or later part is sent, even after app reconnect or repeat submission with the original ID. |
| Approve a new contact, change its identity, then attempt to re-add it | The first approval activates a mapped chat immediately. Only verification of the new identity ends suspension. |
| Join an approved group without a direct route, then leave | Group input works immediately upon confirmed membership. Direct access stays closed. Group sends pause until audience confirmation. Input stops on departure. |
| Claim an app that is not configured for the caller's UID | Reject the handshake. The caller cannot read, send or acknowledge on that app's routes. |
| Send to a trusted contact, a trusted group, then a list of both | Each authorized single chat is accepted. The list is rejected before queuing anything. |
| Revoke or remap while offline, reuse an alias, then reconnect | No old payload reaches the replacement identity, app or group. Affected sends have terminal results. |
| Send 20 then 21 messages in a minute, 65,536 then 65,537 bytes, five then six parts | Accept the boundary in independent tests. Discard excess input with counters. Reject an oversized outbound request in full. |
| Test Unicode, multiline text, malformed frames, duplicate fields and split styles | Plain text round-trips unchanged. Valid styling survives splits. Invalid requests have no side effects. |
| Sleep across expiry, change the clock, return during a server retry delay | No expired send or early retry. Replayed input reflects its age at delivery. |
| Simulate FileVault off, unknown and enabled | Status and health warn for off and unknown, then clear on recovery. Linking, messaging and queue processing continue. |
| Start at the 50 MB default, raise the budget, then lower it below usage plus headroom | Apply the valid increase. Reject the unsafe decrease without losing work or changing the active budget. |
| Start with corrupt configuration or deny access to the database | Report a blocked state without restarting repeatedly, erasing data or leaking diagnostics. Recover after repair. |
| Stop one reader, exhaust count and byte limits separately, simulate a failed sync to disk | Other apps continue where possible. No false success or premature acknowledgement. Health reports pressure and clears after recovery. |
| Repeatedly kill the daemon during traffic, freeze its loop, launch a second instance | One writer, intact queues, watchdog restart and no false watchdog trip during sleep or network failure. |
| Inspect files, logs, status and CLI output after normal and error paths | No prohibited data or terminal injection. Unauthorized users cannot access keys, configuration writes or admin methods. |

With Sam and Alex assigned to both `terminal` and `agent`, test all of the following.

- Both listen for both chats. Each receives both texts. An unassigned app receives neither.
- Only Terminal acknowledges Sam’s text. On reconnect, only the agent gets it again.
- The agent listens only for Alex. Sam’s next text goes only to Terminal, even after reconnect.
- Remove Sam from Terminal. The agent keeps its access and outstanding events.

## 9. Confirmed decisions

- Rust, official Signal components, a dedicated linked account and a separate macOS service user.
- Free text and outbound notifications. Action authorization belongs to the integrated app.
- Local CLI trust management, automatic service restart and acceptance of delays during sleep.
- Security first, then resource use. Minimum code that solves the problem. Nothing speculative.

| Decision | Agreed behavior | Requirement |
| --- | --- | --- |
| Platforms | Ship macOS first, add Linux compatibility in later releases, keep Linux CI and defer Windows until needed. | PF-1, PF-2 |
| Group senders | All current members of an approved group may participate in that group. | TR-3, TR-4 |
| Terminal messaging | Use the built-in terminal client alone or alongside other apps on shared or separate chats. | CLI-1–CLI-4 |
| Local isolation | Apps may run under a person's login and share it. A separate OS user keeps an app apart. | IPC-2 |
| Storage | Configurable data budget with a 50 MB default. | NF-8 |
| Uncertain sends | Stop and report `unknown`. The app decides whether to send again. | OUT-5 |
| Contact trust | Trust on CLI approval. Require verification after an identity change. | TR-5 |
| FileVault | Warn in status and health while continuing to operate. | NF-7 |
| Long incoming texts | Discard and count a text that arrives with an attached continuation (above 2,048 bytes). | IN-6 |
| Approval by number | Check the number, then approve the account from `pending` after the contact writes. | TR-2 |
| Unknown timers | Do not send until the chat's disappearing-message timer is known. | IN-6 |
| Group size | At most 20 groups with 100 members each. | TR-3 |
| Intended use | Personal automation within the existing trusted contacts and groups. No bulk messaging. | Section 1, OUT-1 |

## 10. Engineering evidence still required

- **M1** Record the pinned API and schema revisions, key maintenance schedule, supported message
  sizes, stable identifiers, collision tests, duplicate retention budget and observed redelivery
  behavior when an acknowledgement is withheld. Verify whether unrelated traffic can continue.
- **M2** Publish IPC fixtures and validate the proposed 24-hour send-key retention, one connection
  per app, plain-text default and exclusion of disappearing messages with integrating apps.
- **M3** Record minimum supported macOS version, verified FileVault detection as the service user,
  measured storage headroom and queue shares. Revisit the budgets explicitly if they fail.
- **M4** Demonstrate that membership can be authenticated and refreshed before group dispatch.
  If the approved audience cannot be enforced, leave group sending disabled and report the gap.
