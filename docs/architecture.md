# How sig-comm works

Two programs let local apps exchange messages with trusted Signal contacts and
groups on a Mac.

* **`sig-commd`** is the background service, also called the daemon. It connects
  to a dedicated Signal account, checks who can reach each app and delivers new texts
  to matching online listeners.
* **`sig-comm`** is the command-line interface (CLI). Run it to read or send
  messages, check service status or administer the service. Its built-in terminal
  can handle a chat on its own. Other apps can listen to the same chat.

The daemon decides **who may communicate**. Each app decides **what a message
may do**. A send always targets one trusted chat.

This guide describes the target design through the groups milestone (M4).
sig-comm is an unofficial client. [Release gates](requirements.md#8-milestones-and-acceptance-tests)
require evidence from official apps before production use.

## Follow one message

Suppose you assign Sam to Terminal and a calendar app. Sam asks about tomorrow's schedule.

1. The daemon authenticates Sam and checks the chat. Each app becomes a listener when its
   `hello` succeeds. Closing the socket ends that subscription. A session limited to Alex
   cannot receive messages from Sam.
2. If neither app is listening for Sam, the daemon counts one `no_listener` discard.
   If only Terminal listens, only Terminal gets the message. If both listen, each gets
   a separate event ID. An app connecting later cannot claim a missed message.
3. The daemon saves the session change and all selected events in one database transaction
   before it acknowledges Signal. The events share one copy of the text to stay within
   the write limit even for 16 listeners. Each event counts toward its app's queue limit.
4. Each app acknowledges its own event. A crash before acknowledgement leaves that
   event available for replay to the same app. Removing a route retires only that
   assignment's event. The daemon deletes the text once no events refer to it.
5. Both apps can reply. Only the sending app sees its send result. Two apps can take
   the same action, so choose deliberately which ones should act on Sam's texts.

A reply marked `queued` is saved locally. A later `sent` means Signal accepted
all required submissions. The daemon cannot tell whether anyone read it. If the
connection breaks after submission and acceptance is uncertain, the daemon reports
`unknown` and stops. The app decides whether to risk a duplicate.

For integration details, see [message paths](#message-paths) and the
[app protocol](../specs/013-define-message-contract/contracts/app-protocol.md).
For access checks and their limits, see the [threat model](threat-model.md).

## What runs on the Mac

The box below is one process running under a dedicated user account, `_sigcomm`.
Its three threads divide the work. The main thread handles connections, the state
thread changes saved data, and the watchdog checks that both keep making progress.
The three `.sock` files are local communication channels called **Unix sockets**.
Each channel accepts a different set of requests.

```text
Dedicated phone and linked devices
              ↕
        Signal service
              ↕ authenticated connection
┌────────── sig-commd (_sigcomm) ──────────────────────┐
│ main thread  →  bounded commands  →  state thread    │
│ connections  ←  committed results ←  rules + Signal  │
│ and timers                           protocol  ↕     │
│ watchdog reads both progress counters       SQLite   │
└──────┬───────────────────┬───────────────────┬───────┘
       ↕                   ↕                   ↕
 sig-comm.sock        control.sock         status.sock
 apps or terminal     root commands        one read only
 known by user ID     via sig-comm         scoped by user
```

## Crates and dependencies

A **crate** is a unit of Rust code that the compiler builds separately. The
project has seven crates. Five supply libraries. The other two,
`daemon` and `cli`, build the programs described above. A library runs inside the
program that uses it and needs no separate installation or network connection.

Read **May depend on** as “which components or libraries can this code call
directly?” For example, `store` can use the rules in `core` and the SQLite library
`rusqlite`. It cannot call `signal` to send a message. The daemon coordinates
those steps. This table describes code dependencies. Messages can flow both ways.

The [component contract](../specs/002-design-architecture/contracts/component-boundaries.md)
also applies to tests, apart from test tools.

| Crate | Single responsibility | May depend on |
| --- | --- | --- |
| `core` | Decide: trust, admission, limits, delays, send outcomes, formatting, health | Standard library, `unicode-segmentation` (017) |
| `contract` | Define and check the app, control and status message formats, and the records of an installation (021) and an upgrade (022) | `core`, `serde`, `serde_json` |
| `store` | Save and load state in transactions, within the budget | `core`, `rusqlite` |
| `signal` | Talk to Signal and run protocol steps | `core`, libsignal, `prost`, `tokio`, `http`, `serde_json`, `base64`, `rand`, `async-trait` |
| `platform` | Everything specific to an operating system | `core`, `nix` |
| `daemon` | Connect the parts, own threads, tasks and shutdown. Builds `sig-commd` | All crates except `cli`, plus `tokio`, `toml` and `log` |
| `cli` | Terminal and administrator commands. Builds `sig-comm` | `core`, `contract`, `platform`, `clap`, `qrcode`, `sha2` |

Separate crates let the build reject forbidden connections. With modules inside
one crate, reviewers would have to catch those mistakes. An administrator runs the
CLI as **root**, the most privileged local account.
The CLI contains neither SQLite nor Signal's encryption library, `libsignal`.
It asks the daemon to perform operations without opening the account database.

Only `platform` calls operating-system-specific APIs. Only `signal` imports
official Signal code fixed to a reviewed revision. Neither `store` nor `signal`
can call the other directly. The rules in `core` never read files, access the
network or interact with the terminal. [Spec 003](../specs/003-build-empty-project/plan.md)
checks the actual dependencies. Tests involving several components run in
`daemon`. CLI tests simulate the daemon's replies.

### How tests replace the outside world

A Rust **trait** plays the role of an interface. It describes operations that
different implementations can provide. For example, a test clock can advance
a day instantly to check expiry. The same rules run in production and in tests.

| Interface in `core` | What it provides | What a test can simulate |
| --- | --- | --- |
| `SignalService` | Account linking, keys, connections, sending, receiving and acknowledgements | A lost or reordered reply |
| `ProtocolRecords` | Read and write encryption records as part of the current database transaction without interpreting their contents | A storage failure on any call |
| `Clock` | Calendar time, time spent awake and whether the clock is reliable | Sleep or a sudden clock change |
| `HostSystem` | Caller identity, file permissions, disk encryption and network availability | An unavailable operating system check |

The project targets Rust 1.100.1, edition 2024. Each crate forbids Rust's
`unsafe` escape hatch. Release builds check for arithmetic overflow. At each
entry point, check input sizes before allocating memory and parse untrusted
data once.

## Requirement owners

Each [requirement](requirements.md) has one component responsible for enforcing
it. The [specification index](../specs/README.md) identifies the spec that
delivers it. For example, SP-2 requires the encryption session and message to
be saved together. The `signal` component supplies the updated session and
`daemon` acknowledges receipt, but `store` ensures both changes succeed or
fail together. That makes `store` the owner.

| Owner | Requirement IDs |
| --- | --- |
| platform | PF-1 IPC-1 RS-1 RS-5 RS-9 |
| core | TR-1 TR-2 TR-3 TR-4 TR-5 TR-6 TR-7 TR-8 TR-9 IN-2 IN-4 IN-5 IN-6 OUT-1 OUT-2 OUT-4 OUT-5 OUT-6 OUT-7 NF-5 NF-6 |
| contract | IN-1 IPC-3 IPC-4 |
| store | SP-2 IN-3 OUT-3 IPC-5 RS-4 RS-7 NF-8 |
| signal | SP-3 SP-4 SP-5 |
| daemon | PF-2 AC-1 AC-2 SP-1 IPC-2 IPC-6 RS-2 RS-3 RS-6 RS-8 SL-1 SL-2 NF-1 NF-2 NF-3 NF-4 NF-7 |
| cli | CLI-1 CLI-2 CLI-3 CLI-4 |

## Startup and control

On Apple Silicon Macs with macOS 27 or later, the macOS service manager
(`launchd`) starts the daemon as `_sigcomm` once the disk unlocks. The service
account cannot log in interactively. Login and logout have no effect. Linux compatibility
is planned for later releases. Windows is deferred. The daemon acquires the exclusive lock before
opening state for writes or clearing a known stale socket. A second instance exits.
Refuse symlinks and unexpected files. Validate settings, permissions, schema, link
and upgrade state. If blocked, keep diagnostics available, report the repair and
revalidate before resuming. Never initialize over unreadable state.

All [local sockets](../specs/014-connect-local-apps/contracts/local-sockets.md)
live under `/Library/Application Support/sig-comm/run/`. Clients verify the service
user before writing. The daemon uses the operating system's effective user ID (UID).

* **Control** accepts root only, before parsing. Bind each single-use confirmation
  to the facts displayed. Validate the whole settings file before atomic reload.
  Scan a local QR code and confirm the account before activating a link.
* **Status** answers once, even offline or during `listen`. Root sees totals,
  configured users see their own queues, other administrators see service facts.
  If settings cannot authenticate callers, restrict inspection to root. No identities
  or bodies appear in [status](../specs/019-report-health/contracts/status-format.md).
* **App** runs under the UID set for it, `terminal` included. It may be a person's
  login, an administrator's included, and apps may share it. Reject service and root
  accounts. Match `hello` to its verified OS account and optional chat. Return version 1,
  health and a `scope_id` before replaying saved events.
  This ID ties the app to the current account link.
  End affected sessions on reassignment. Never transfer work to a replacement UID.

## Message paths

Tokio is the Rust library that lets the main thread handle many connections
while it waits for network data or timers. The state thread handles database
and encryption changes one command at a time, even across different chats.
This prevents two messages from updating the same encryption session at once.

A **transaction** groups database changes into one operation. A **commit** makes
the changes durable. A **rollback** cancels them together. Each command produces
one result. If the caller disconnects while waiting, the transaction continues.
Code releases locks before each asynchronous wait (`.await` in Rust).

A **panic** means Rust has encountered an unexpected internal failure. The
daemon [isolates a panic while processing one envelope](decisions/0003-faults.md).
A panic anywhere else aborts the whole process, so macOS can restart it.

### From Signal to an app

1. Bound intake before decryption and use the link and server ID to detect repeats.
2. In one transaction decrypt, apply protocol changes and authenticate the sender's account
   ID (ACI). Sealed sender, Signal's way of hiding who sent a message, reveals it only now.
   Check eligibility, chat, identity, timer, rate and assignment, then save the original
   standalone text or a record of why it was discarded, with its ID but no text. Separate
   protocol control from app input. Ignore what the daemon's own device sent and unsupported
   or disappearing content. A text from another device of the account becomes an event only
   in an approved chat, judged by where it was sent, marked as the owner's, and only for apps
   that have not turned `receive_own_messages` off. Unknown contacts can appear in `pending`. Never reply, fetch media or replay
   their text on approval.
3. Acknowledge Signal only after commit. A failed save rolls back. A crash after
   commit can bring the envelope back, so reuse the saved decision.
4. Recheck access before writing each event. Offer pending events in durable order
   per chat, then `replay_end` even if empty, then live events. Recompute `delayed`
   from original timestamps. The app records event IDs on disk and checks for
   repeats before taking action.
   The terminal escapes controls and flushes output before `ack`. Commit that ack
   separately. A broken pipe or lost ack can cause replay with the same ID.

### From an app to Signal

The app supplies a unique `client_id` for each logical send. The daemon returns
a `send_id` once it saves the request. These IDs let the app recover a lost
response without sending the message twice.

1. Check `scope_id` before looking up `client_id` and before resolving the alias.
   Return the saved send ID on a repeat. Reject conflicting retained requests.
   A caller missing the reply may repeat the same request within 24 hours of the
   first try. Never recycle a key.
2. Resolve one mapped chat. Check trust, identity and a known inactive disappearance
   timer. Quotes require a live event in this app and chat. Save only author ID and
   timestamp for the reference. Render and reserve every part and the final result
   atomically. Return `queued` with the send ID after commit. Offline admission is allowed.
3. Schedule fairly. Reserve capacity for the completion. Before each submission or
   retry recheck authorization, assignment, audience, expiry and server delays.
   Commit encryption state with `attempting` before handing off to the network.
   Invalidate prepared work on policy changes before dispatch.
4. Commit the answer. Retry only definite transient refusals with the original
   timestamp. On an ambiguous answer or interrupted attempt, including `attempting`
   at restart, stop all remaining work and report `unknown`. Only the app can risk
   a duplicate with a fresh key. Never resend a confirmed part or member submission.
5. Commit one durable `delivery` result with IDs, reason and counts. `sent` means all
   required submissions were accepted by Signal. A definite incomplete send is
   `failed`. Recipient reading is unknown. Sync to other linked devices separately.
   A failed sync never changes the recipient result.

### Changes during traffic

Approval pins the presented identity immediately. A change suspends direct traffic,
group input and sends to groups containing that contact until independent safety
number verification. Even a return to the old key needs verification. On revocation,
identity change or remapping, discard affected pending input, stop pending sends and
report counts and uncertainty. A result stays with the original app even after unmapping.
Turning `receive_own_messages` off for an app discards and counts only the owner's texts
that wait for that app, and stops any half-written one before the reload ends.

A waiting sender's entry keeps the phone number of the last message looked at, read from the sender
certificate after it is validated. It is shown to the administrator only and decides nothing; see the
[contract](../specs/029-show-sender-number/contracts/pending-numbers.md).

Note to Self is a contact under the account's own ID, listed for approval once a note arrives. A send to
it is the copy of a sent message, written to the account's other devices, and removing it ends that chat
alone.
Require explicit disposal on app removal. Dispatched data cannot be recalled.

An approved group admits current members, including later joiners, only while the
daemon is also a member. Deny revoked and suspended senders. Membership grants
no direct access. Refresh before every outbound attempt. Proven departures shrink
the audience. A join, rejoin or unexplained revision cancels old work and pauses
sends until root approves that exact revision. A revoked member can still read
group replies, so require review before sending again. Disable the route on daemon
removal. [Group sending](decisions/0008-group-sending.md) stays disabled if M4
cannot prove audience enforcement.

## Limits and recovery

MB is decimal. Disk and count ceilings apply together. Reject new work before
displacing accepted work. Saved rows below survive sleep, disconnect, restart and
power loss on working storage. Process buffers disappear at exit. Rebuild from
committed rows and recheck deadlines and authority before resuming.

### Connections and waits

| Owner | Resource and bound | At the boundary |
| --- | --- | --- |
| daemon | 64 state commands, one result each | Immediately refuse control with `busy` and apps with `capacity`. Leave unsaved envelopes unacknowledged. Reserve completion slots before dispatch. |
| signal | One account connection, 30 s per network wait, reconnect within 30 s when eligible including wake checks | On loss discard transient connection state. Retry with jitter from 1 to 60 s. Reset on network return, preserving saved server holds. Block on expired version. |
| signal | 256 KiB per envelope, 64 envelopes or 4 MB total including library queues | Reject oversized input. Pause intake at either aggregate bound or disconnect without ack until drained. Block activation if the adapter cannot enforce this. |
| daemon | One active link attempt, QR renews every 45 s for up to 5 min | Reject concurrent attempts. Expiry, cancellation or failure clears provisional secrets. |
| daemon | 4 control connections, 65,536 bytes per request, 5 s to submit, 5 min to confirm | Refuse excess. Close late or oversized requests without changes. |
| daemon | [Status connections](../specs/006-setup-privileges/contracts/settings-file.md) default 4, root sets 1–16. One second per answer | Close excess or timed-out connections. A lower limit gates new connections while existing answers finish. |
| daemon | 8 pending introductions for 5 s, one live connection per configured app | Close late or extra clients. Keep the first connection. |
| contract | One LF-terminated JSON object, 1,048,576 bytes before LF, depth 4. [Field limits](../specs/013-define-message-contract/contracts/app-protocol.md) | Reject malformed requests, batches, duplicate or unknown fields. Close oversized, too deep or failed handshakes. |
| daemon | Per connection one partial line and one pending output frame. Per app 16 waiting requests | Pause producer when output waits and reads at request capacity. Close after 30 s on a partial app line or stalled output. Replay committed events. |
| cli | One terminal messaging command, same app limits | Busy or failed output exits nonzero. Leave unflushed events pending. Keep no local transcript. |
| daemon | One pending health change per app, at most one every 5 s | Coalesce changes. Report degradation, recovery and a distinct outage after 5 awake minutes. |
| core | 60 unknown sender checks per rolling minute | Skip excess checks. Never send a response to strangers. |
| signal | One membership lookup per group, 10 s deadline | Share the lookup. Withhold access on failure. For input require proof at most 60 s old and at least as recent as the message. Limit stranger-triggered refresh to once per minute per group. |
| platform | Check network and wake within 5 awake seconds. FileVault query timeout 5 s | Revalidate clock after gaps over 10 s. Unknown or disabled encryption warns without stopping. |
| daemon | Watchdog samples every 5 s, 60 awake seconds without main or state progress | Exit on a stall. Idle and offline still tick. Sleep pauses the watchdog. Full suspension needs OS or operator intervention. |
| platform | Starts at least 10 s apart. Install waits 30 s for status. Shutdown target 5 s, launchd grace 10 s | Report failed start. On SIGTERM or SIGINT stop admission, preserve commits and exit. Recover interrupted work as above. |

### Stored records and retention

Only the daemon writes private data. Use 0700 directories and 0600 files including
journals. Restrict settings to root writes and service reads. See
[storage](decisions/0001-storage.md) and [logging](decisions/0007-logging.md).
The count limits below add up to more than 50 MB, so the byte budget can refuse work
first. Session sizes are not yet measured. See the
[estimate](../specs/005-setup-storage/research.md#r7-estimate-at-the-limits).

Removing a message overwrites it in the database and empties the write-ahead log. This
is not forensic erasure: the disk can keep old blocks, and a backup or snapshot can
hold the earlier files.

| Owner | What is kept and why | Lifetime and overflow |
| --- | --- | --- |
| store | Schema, active budget and all database pages, indexes, shared files, journals and temporary writes. Default 50 MB including 5 MB for commits, acks, results and maintenance | Keep until replaced. Shorten write-ahead log after 1 MB. Refuse budgets below usage plus reserve. On write failure withhold success and signal pressure. |
| daemon | Root settings up to 256 KiB. Rebuild up to 16 app names and UIDs in memory. Save stable OS identity, scope and one assignment per app and chat | Invalid reload keeps old state. Ordinary edits preserve unchanged bindings. Replace scope on app removal and recreation, account replacement or relink. |
| store | One link with account and device IDs, credentials and identity keys | Unlink stops traffic. Resolve sends and confirm affected counts before retirement. Never reuse sessions, routes, approvals, keys or work on another link. |
| core | Up to 500 contacts, 20 groups of 100 members, current approvals, timers, audience revision and denials | Refuse excess. Replace membership on authenticated refresh. Only outstanding identity suspensions follow the same account across relinks. |
| core | 100 pending IDs with optional clean name, count and last seen | Evict least recently seen. No body, identity key, auto-join or replay. |
| signal | Session and sender keys, known identities and maintenance progress per link. Current plus 3 older sessions per peer device, at most 160 KiB in all | Rotate oldest history. Drop a larger session and start anew. Check on link, reconnect and every 6 h. Below 10 one-time keys refill 100 per kind and account identity. Renew signed keys every 36 h, flag overdue after 14 days and prune after 90 days while retaining at least 5. Verify against the pin in [010](../specs/010-maintain-sessions/research.md). |
| core | Trusted repair times, one per device per hour and five per contact per day | Age out after a day. On exhaustion count and discard unreadable input. Never reset arbitrary errors. Require eligible authenticated context for group repair. |
| core | 65,536 UTF-8 bytes per incoming body, default 20 distinct messages per sender across chats in 60 s, configurable 1–1,000 | Count and discard excess without reply. Mark delayed at delivery if either age exceeds 5 min or sender time is missing, future or unreliable. |
| store | 500 incoming events with ID, assignment, sender, chat, text and times. Reserve half the slots and bytes equally across apps, share the rest | Delete on ack or authorized discard. At capacity withhold Signal ack, warn and continue other traffic where possible. Report shared stalls. |
| store | 50,000 trusted duplicate records with link, server ID and arrival | Expire after 45 days or evict oldest first. Preserve server ID on waiting events. Later repeats are possible. |
| store | 10,000 acknowledged event IDs | Forget after 24 h or at capacity. Later repeats return `unknown_event`. |
| core | Plain or opt-in Markdown, up to five ordered parts of 2,048 bytes each | Reject empty, unsplittable or oversized sends in full. Preserve graphemes and style spans. |
| store | 500 unfinished parts globally including encrypted own-device copies. Save send ID, scope, destination, parts, per-member progress and attempts | Refuse if any reservation fails. Delete text with final result. One sync copy per part until original expiry at most. Resume pending only, discard finished or uncertain copies without retry. |
| store | 1,000 result slots including reservations and 50,000 client keys | Reject overflow. Keep content-free results until ack or explicit retirement. Keep key mapping through completion plus 24 h. |
| core | Default 30 part attempts per rolling minute including retries. One group part counts once. Keep attempt times for 60 s | Wait fairly. Retry delay 1 s to 5 min subject to server holds. Expire after 24 h or shorter positive request lifetime. Stop at expiry. Challenges require operator action and explicit reload confirmation for one eligible attempt. |
| store | Last trusted time, server waits, fixed counters, last exit and 100 newest starts plus last evicted time | Keep until superseded or wait expires. Read the last watchdog exit reason from its private marker. Report unknown if a start in the last 24 h is missing. Pause time-sensitive work on clock rollback or server skew over 60 s. |
| daemon | Fixed operational events, five 2 MB logs separate from data | Rotate oldest at 10 MB. No message content or identifiers. |

Sleep counts toward age and expiry. A phone should open Signal at least every 30 days.
The mailbox may retain messages for up to 45 days and device inactivity of 45 days
can unlink the daemon. Neither guarantees recovery. Warn when the pinned library
release exceeds 30 days and review upstream monthly.

[Upgrade](../specs/022-upgrade-safely/plan.md) holds traffic while checking readiness
for up to 60 s. Restore the previous programs and data on failure before the durable
`traffic allowed` decision. Recover forward only after it. Uninstall requires explicit
confirmation to destroy data. Otherwise restrict retained state to root.

[Release measurements](requirements.md#7-non-functional-requirements) require idle
memory in physical RAM (RSS) at most 30 MB (target 15 MB), CPU below 0.5%
of one core and a 99th percentile (p99) below 50 ms from request to encrypted
write for 1,000 or more eligible 1 KiB direct sends. A miss blocks release.

## Decision records

- [0001 Commit related changes in one SQLite database](decisions/0001-storage.md)
- [0002 Serialize state changes on one thread](decisions/0002-concurrency.md)
- [0003 Contain an envelope panic at its transaction boundary](decisions/0003-faults.md)
- [0004 Reserve a separate control socket for root](decisions/0004-control.md)
- [0005 Answer status on a separate read-only socket](decisions/0005-status.md)
- [0006 Generate official message types at the Signal boundary](decisions/0006-message-formats.md)
- [0007 Write only fixed operational events](decisions/0007-logging.md)
- [0008 Submit separately to each approved group member](decisions/0008-group-sending.md)

The [feasibility findings](../specs/002-design-architecture/research.md#r10-finding-long-texts)
also affect what operators see.

* **R10** Official clients can attach text beyond 2,048 bytes. Discard and count
  the entire message to avoid passing a misleading fragment. The larger inbound
  body limit still applies to standalone text.
* **R11** A valid international phone number cannot establish a new identity.
  Direct the operator to the authenticated ACI in `pending` after first contact.
* **R12** Construct linking and group requests from official definitions over
  libsignal connections. If the pinned component cannot enforce a boundary,
  keep the feature disabled and escalate the conflict to the owner.
