# What sig-comm protects

Protect the account keys, private conversations and each app's authority to use its
own chats. Preserve accepted work and report uncertainty honestly. The
[architecture](architecture.md) shows where each check runs. The proof column
links to **planned tests**. A valid link is evidence of coverage in the plan.
Only the owning spec can demonstrate that the control works.

## Who can reach what

* **Signal servers** carry encrypted traffic, credentials, identifiers and timing.
  Validate transport, sizes and protocol data. A server can delay or withhold traffic.
  Signal's group service says who is in a group.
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
| Signal's group service | Signal servers | T03, T07 |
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
| T01 | Stranger or forged sender triggers an app | Reject forged or unapproved identities. No replies or recovery messages to strangers. Bound classification. Note to Self is denied until approved, and the note that lists it is not kept ([032 T006](../specs/032-note-to-self/tasks.md)). A waiting sender's number comes only from a validated certificate ([029 T004](../specs/029-show-sender-number/tasks.md)). | [009 T005](../specs/009-setup-trust/tasks.md) | Intake still costs CPU and bandwidth. |
| T02 | Mistaken first approval or compromised device exposes messages | Pin on approval. Suspend on change through re-add, restart and relink. Reject stale verification. The owner's own texts are judged by the chat they went to ([030 T007](../specs/030-show-own-messages/tasks.md)). Another device of the account is an input source in Note to Self only after that approval ([032 T007](../specs/032-note-to-self/tasks.md)). That number identifies, and never approves or routes ([029 T010](../specs/029-show-sender-number/tasks.md)). | [009 T015](../specs/009-setup-trust/tasks.md) | A wrong initial approval or stolen unchanged identity can go undetected. |
| T03 | Group information disclosure to a new reader | Refresh membership, require the approved revision and stop on an unconfirmed change. | [025 T005](../specs/025-send-to-groups/tasks.md) | All current readers can see replies, including revoked triggers. Changes after dispatch can race. |
| T04 | Compromised local app impersonates another app | Refuse apps of another account, mismatched claims and duplicate connections. Bind work to the verified account and scope. An app can be kept from the owner's texts, and loses those waiting at once ([030 T009](../specs/030-show-own-messages/tasks.md)). Note to Self reaches only the apps assigned to it ([032 T012](../specs/032-note-to-self/tasks.md)). | [014 T005](../specs/014-connect-local-apps/tasks.md) | A process under an app's account can act as every app set up for it. Under an administrator's login it can also use `sudo` while a password is remembered. |
| T05 | Stale, malicious or repeated requests cause duplicate actions | Preserve event IDs and flag delayed replays. Require the app checks below. | [015 T015](../specs/015-deliver-to-apps/tasks.md) | Duplicate history expires. A careless app can still act twice. |
| T06 | Lost Mac or leaked diagnostics reveal keys or text | Deny ordinary file reads. Warn when FileVault is off or unknown. Restrict diagnostics as in T10. | [005 T010](../specs/005-setup-storage/tasks.md) | Operation continues. Disk recovery, app copies, shell history and terminal scrollback can expose data. |
| T07 | Protocol drift, crashes and outages cause false success or duplicate sends | Save attempts before dispatch. Interrupt submissions and require one result. Stop on ambiguity. Block incompatible versions. What the daemon's own device sent is dropped before decryption ([030 T007](../specs/030-show-own-messages/tasks.md)). A note that cannot be written to the other devices waits, and is never sent twice ([032 T013](../specs/032-note-to-self/tasks.md)). | [012 T012](../specs/012-send-direct-messages/tasks.md) | Upstream expiry can lose messages. An uncertain send may already have reached Signal. |
| T08 | Compromised dependency runs with build or daemon privileges | Enforce approved sources, exact pins, licenses and crate boundaries. Refuse mismatched versions, unofficial components, known advisories and releases under seven days old without a dated exception. | [004 T006](../specs/004-setup-dependencies/tasks.md) | Reviewed code can still contain malicious behavior. A reviewer can accept a bad exception, and the age check reads recorded releases only. Build scripts run with the builder's rights, and `boring-sys` also runs git. |
| T09 | Hostile input causes a crash loop | Inject an envelope panic. Roll back, commit its discard before ack and process the next envelope. | [011 T005](../specs/011-receive-direct-messages/tasks.md) | Fatal aborts can recur. A failed discard commit prevents ack. |
| T10 | Library logs leak identifiers or secrets | Inject private markers and library records. Check rotated files for leaks. Drop library records and free text. The owner's texts and their chats stay out of `Debug` output ([030 T011](../specs/030-show-own-messages/tasks.md)). It stays out of logs, `Debug` output, status and app events ([029 T003](../specs/029-show-sender-number/tasks.md)). | [005 T009](../specs/005-setup-storage/tasks.md) | OS crash reports and output outside the logger can escape filtering. |
| T11 | An app reaches admin commands or changes settings, or a fake daemon takes its content | Reject non-root or unknown control peers before parsing. Refuse weakly protected settings. Refuse a false service peer before sending content. | [006 T004](../specs/006-setup-privileges/tasks.md) | A compromised administrator can replace the daemon. |
| T12 | A recycled UID or stalled reader steals or blocks events | Reject reads and acks from a recreated app. Disconnect stalled readers and preserve pending events. A reload that keeps the owner's texts from an app cuts off a half-written line ([030 T009](../specs/030-show-own-messages/tasks.md)). | [015 T005](../specs/015-deliver-to-apps/tasks.md) | Exhaustion can stall the shared upstream stream. |
| T13 | A caller reads status it has no right to, or crowds out other callers | Check the user ID before answering. Users see their own queues, only root sees totals, nobody sees identities or text. Limit connections and answer time. | [019 T004](../specs/019-report-health/tasks.md) | A configured user can fill the status connections and delay others. |
| T14 | An unintended link hands the daemon to another account | Allow one attempt of at most 5 minutes, with a new code every 45 seconds, drawn only on a terminal. Show the account's number and ID and activate only after root types `yes`. Refuse anyone but root, a second attempt and a late confirmation. | [008 T006](../specs/008-link-account/tasks.md) | Root can confirm an account without comparing it. A photographed code can be answered with another account while it is on offer. |
| T15 | Installing or removing the service takes over an unrelated account or path, or leaves keys readable | Refuse an unrelated account, links and unsafe folders before any change. Remove only our own items, ask before deleting data and restrict kept data to root. | [021 T004](../specs/021-install-macos-service/tasks.md) | The programs being installed are trusted as supplied. Access control lists on the folders are not examined; only an administrator can add one. |
| T16 | A tampered or failed upgrade runs unverified code, loses data or restores old session state | Verify checksums on a root-owned copy, hold traffic until ready and restore the old version only before traffic is allowed. | [022 T005](../specs/022-upgrade-safely/tasks.md) | Checksums are not signatures, so their source must be trusted. No return once traffic is allowed. |
| T17 | Text or a name from a sender controls the operator's terminal | Escape control and direction characters in untrusted fields. Never run received text as a command. `chat` gets a typed line only after Return and never reads one that is unfinished ([031 T004](../specs/031-improve-terminal-chat/tasks.md)). | [020 T006](../specs/020-terminal-messaging/tasks.md) | Ordinary look-alike characters can still mislead a reader. |
| T18 | A proposed change runs its code in the automated checks and gains access to the project | Give the checks read access, no secrets, no saved credentials, pinned actions and a 30-minute limit. Refuse a workflow that asks for more. | [003 T016](../specs/003-build-empty-project/tasks.md) | Someone who can already push can edit the workflow. The hosting service's settings decide what a change from a fork receives. |

Further tests cover planted links, a second daemon, damaged data and a full disk
([005 T004](../specs/005-setup-storage/tasks.md)).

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

A false server is part of T01 and T07: the connection is verified against Signal's own certificate and no
setting changes that ([007 T010](../specs/007-connect-to-signal/tasks.md)). A flood that fills memory is
held to 64 envelopes and 4 MB, including what the network library has read
([007 T005](../specs/007-connect-to-signal/tasks.md)). A wrong or manipulated clock is doubted after sleep,
a change or disagreement with Signal ([007 T011](../specs/007-connect-to-signal/tasks.md)). A clock set
forward looks like sleep, so it can end a wait that Signal asked for early. Signal then asks again.

Linking opens two further connections to Signal: one for the code and one for the request that adds the
device. Both check Signal's certificate as the message connection does, and may read 128 KiB without a whole
message ([008 T006](../specs/008-link-account/tasks.md)). The phone's answer is refused unless it decrypts
with that code's key and is complete. The backup key, master key and account entropy it carries are not
kept. The new account keys and password are saved in one change, only after Signal accepted them. A lost
reply can leave an unused device on the account, which the command tells root to remove. When Signal stops
accepting the device, the daemon stops connecting until root links again
([008 T012](../specs/008-link-account/tasks.md)). Relinking retires the old link's data before anything
is served ([008 T016](../specs/008-link-account/tasks.md)).

Permission goes to an authenticated account ID and nothing else, so a copied name or a reassigned number
grants nothing ([009 T005](../specs/009-setup-trust/tasks.md)). A changed identity suspends the contact
through removal, approval, restart and relink. Only a confirmed `verify` of the current identity ends it. If a
suspension cannot be saved, no message is handled until it can
([009 T015](../specs/009-setup-trust/tasks.md)). Strangers are looked at 60 times a minute and listed 100 at
a time, so a flood of new accounts can push a real request off the list, and past either limit a request is
dropped unlisted. Signal's server tells the sender of a message that did not hide its sender that it was
delivered, once sig-comm acknowledges it. A phone number given to `trust contact` stays in the shell history
and shows in the process list while the command runs. The owner has not yet accepted the exposures named in
this paragraph.

A message is read only from an approved contact, another device of the account or a current member of an
approved group, once the sender certificate or the session shows who wrote it. The session change, the event or the counted discard and the
record of the delivery are saved in one change, and only then is Signal told
([011 T005](../specs/011-receive-direct-messages/tasks.md)). Only a standalone text becomes an event. A panic
while one message is taken in is caught, counted and acknowledged. Any other panic ends the process.
What cannot be saved stays with Signal. Up to 63 such messages wait in memory, after which nothing more is
taken in for anyone and status says so ([011 T011](../specs/011-receive-direct-messages/tasks.md)). Each
contact or group member may add 20 texts a minute, or what root set, counted over direct and group chats. A text of a chat that no app has is counted and
discarded. So is a text without a listener. Saved texts wait unencrypted until all listeners
acknowledge them or lose access. A queue of 500 events, or a full
data budget, pauses receiving until an app acknowledges events, a chat loses its app or its contact is
removed. The daemon recognises repeated deliveries for 45 days and 50,000 deliveries. After that, it refuses a repeat
only while the session still remembers it. A message that cannot be decrypted is counted and dropped. The
owner has not yet accepted the exposures named in this paragraph.

Only a trusted, unsuspended contact, or a confirmed group member who was not removed or suspended, is asked
to send such a message again: at most once an hour for each of
their devices and five times a day in all, remembered across restarts, and never a stranger or the account's
own devices ([010 T012](../specs/010-maintain-sessions/tasks.md)). The request itself is not encrypted to the
contact, as in Signal's apps, and travels over the authenticated connection. A contact's own request is
honoured only when it names our device and the session still in use. All changes to sessions and keys are
made by one thread, and a private key is saved before its public half is uploaded. A contact can make a
session grow by leaving gaps in what they send, so one over 160 KiB is dropped and started anew, which loses
the keys for messages still on their way ([010 T006](../specs/010-maintain-sessions/tasks.md)). The owner has
not yet accepted the exposures named in this paragraph.

A text to one person goes only to an approved contact who is not suspended and whose chat's
disappearing-message timer is known to be off, never to a stranger or the account itself. Trust, timer and expiry are checked in
the same change that saves the attempt, and only then is anything sent. A contact removed after that change
may still receive that one part. An attempt whose answer is lost, or that Signal answers with anything that
does not prove it took nothing, ends the send as `unknown`
([012 T012](../specs/012-send-direct-messages/tasks.md)). The contact's keys are taken only when they hold
the approved identity. Another identity suspends the contact. Sends go over the authenticated connection, so
Signal's servers see which account writes to which, when, and about how long the message is: its length is
padded to steps of 80 bytes. Each accepted message is copied, encrypted, to the account's other devices, so
whoever holds one of them can read what was sent. A copy is tried once and never changes the result. A
contact who writes to the phone number's identity is sent the signature that ties it to the account's, as
Signal's apps do. The owner has not yet accepted the exposures named in this paragraph.

A group is trusted by its permanent ID after root has seen every member, and only if a second look after
`yes` shows the same list. Its key arrives in a message from a contact or from the account's own phone and is
stored with the group. The daemon asks Signal's group service with a credential that does not name the
account, over a connection checked against Signal's certificate. It takes an answer only if it is about the
group whose key it holds and its members and timer can all be read
([024 T012](../specs/024-approve-groups/tasks.md)). A group message is read only while its sender and the
account are in a list at most 60 seconds old and at least as new as the message. It waits up to 30 seconds
for such a list and is then counted and dropped. Membership gives no direct chat, and a person who was
removed or suspended is not read in any group ([024 T017](../specs/024-approve-groups/tasks.md)). People who
join later are read without a new approval. A question Signal does not answer ends that reliance at once. An
approval is refused when Signal has named newer members than those root was shown.

A text goes to a group only for its approved members who are still in it
([025 T005](../specs/025-send-to-groups/tasks.md)). Signal is asked who is in the group before each part and
each retry, and the answer is relied on for 60 seconds while the part goes member by member, so someone who
leaves in between can still receive it. A join, a rejoin or a change that departures do not explain ends what
waits and pauses the group until root runs `confirm-group`
([025 T010](../specs/025-send-to-groups/tasks.md)). A suspended member stops sends to every group they are
in. Removing a contact pauses their groups. After `confirm-group` they still read the replies there, as every
member does. A lost answer ends the send as `unknown`, and nothing more of it goes out
([025 T015](../specs/025-send-to-groups/tasks.md)).

A member who is no contact is taken on the identity first seen, which nobody compares. The daemon does not
check Signal's signed group changes, so a service that lied could hide a departure or add a member. It would
read what an added account writes, and send it nothing without a new approval. The group request has not been
tried against Signal's service. The owner has not yet accepted the exposures named in the three paragraphs on
groups.

The T11 checks judge a file or folder by its owner, group and permissions. They do not read extended
access lists, which only its owner or an administrator can change. sig-comm sets one itself, on the run
folder.

Everything an app writes is hostile. A line of more than 1,048,576 bytes is refused while it is still being
read, and only a whole line is parsed. A request is one object with the fields of its method, each once, and
nothing else. An error repeats nothing of it but the ID the app gave it
([013 T009](../specs/013-define-message-contract/tasks.md)).

Apps connect to `sig-comm.sock` and status callers to `status.sock`. The access list on the run folder lets
the accounts of the configured apps and members of `admin` look up a socket there, with no other access. The
daemon sets this list at each start and reload. The operating system says who each caller is, and anyone else is hung
up on before anything is read ([014 T004](../specs/014-connect-local-apps/tasks.md)). An app is bound to its
user ID and macOS account ID. The account's name and ID are checked before each request and each line written
to the app, so a connection of an account removed and made anew under the same name and user ID is closed
([014 T010](../specs/014-connect-local-apps/tasks.md)). Eight connections may wait to introduce themselves,
for 5 seconds. A started line, and output that is not read, get 30 seconds. Each app has an equal part of half
the room for waiting messages and competes for the rest. Past that its messages wait at Signal, and once 63
wait there, nothing more is taken in for anyone ([014 T015](../specs/014-connect-local-apps/tasks.md)).
Refusals are counted and logged without saying who asked. Real app accounts have not been tried. The owner has
not yet accepted the exposures named in this paragraph.

Apps may share an account and run under a person's login, an administrator's included
([014 T022](../specs/014-connect-local-apps/tasks.md)). Nothing keeps apart programs under one account: each
can claim any app set up for it and read and send in its chats. The owner accepted that on 2026-12-23. An
administrator's login adds that `sudo` remembers a password for 5 minutes in the terminal it was typed in
(the macOS default), so a program started there can reach the keys, the trust list and the settings. With
passwordless `sudo` it can at any time. The owner has not yet accepted this.

Before each line that is written to an app, the account, the chat's assignment and the contact's trust are
checked again, also against a suspension that could not be saved yet
([015 T005](../specs/015-deliver-to-apps/tasks.md)). A result carries no text and goes to the app that sent,
also after it has lost the chat. An app can acknowledge only its own events, and a connection for one chat
only that chat's. For a shared chat each authorized online listener has its own event ID.
An acknowledgement or removal affects only that app. The last one releases the text.
If nobody listens, only a discard is counted. Each app can act independently, so two apps
can repeat an action. The event ID, the app's scope, the chat and the time are kept
for 24 hours, at most 10,000 of them. A reload that would discard what waits for a removed app asks first,
showing the app's name and a count, and a start discards nothing: until then the app keeps its chats. What
would end for a removed app afterwards is not kept. Text that was written to an app is beyond recall: trust
removed afterwards does not reach the app's copy. `delayed` rests partly on the time the sender states, so a
late message can be passed off as fresh. The owner has not yet accepted the exposures named in this paragraph.

An app can send only to its own chats. The scope it repeats is checked before anything is looked up, and
another app's chat is refused like a name that nobody has. A request is answered with a send ID only once its
text, its client ID and its result's place are saved, so a repeat after a lost answer makes nothing new
([016 T011](../specs/016-accept-app-sends/tasks.md)). That memory lasts 24 hours past the result: a repeat
after it is sent again. While the time is in doubt nothing is forgotten. The text is kept until the result,
also when the app is removed meanwhile. A quote saves the author and time of a waiting message and none of its
text. All apps together get 30 part attempts in any minute, counted across restarts, and take turns. While
Signal asks for a verification nothing is sent until the administrator allows one attempt on `reload`, and any
wait Signal named with it has passed ([016 T015](../specs/016-accept-app-sends/tasks.md)). Copies for our own
devices are not counted in the rate. The daemon does not judge what an app sends, so a compromised app can say
anything in its own chats. The owner has not yet accepted the exposures named in this paragraph.

The daemon reads at most 65,536 bytes of an app's text once to parse five kinds of formatting marks.
It never follows a link, opens a file or runs a command from that text. A send is saved with all its
parts or with none. Once one part is uncertain, no later part is sent ([017 T005](../specs/017-format-messages/tasks.md)). The time to format grows
with the size of the text.

A change of trust or chats takes effect before the command returns. What no app took over is deleted and
waiting sends end, both tied to permanent IDs, so a name given to someone else moves nothing. A connection that
loses a chat is closed before anything more is written to it, also in the middle of a line. A chat given back
later starts empty ([018 T005](../specs/018-handle-trust-changes/tasks.md)). What an app has read, and a part
that Signal took within the one second the change waits, cannot be recalled.

Status and health hold counts, versions, times and fixed names of reasons and warnings, and no text,
account ID, number or contact name, except that an app's health names its own blocked chats. Only root gets
totals and other apps' names and counts. A configured account gets its own, and the service account and other
administrators get the service facts alone. An app is told of changes at most once every five seconds
([019 T017](../specs/019-report-health/tasks.md)). The restart count and previous exit are what the daemon
wrote itself, and prove nothing against someone who can write its data. The owner has not yet accepted the
exposures named in this paragraph.

The terminal is an app like any other, usually under the person's own login, and has no further right. Received text and names are shown with
control and direction-changing characters as codes, later lines are indented, and nothing received is run or
read as a command ([020 T007](../specs/020-terminal-messaging/tasks.md)). Look-alike and other invisible
characters are shown as they are, and a long line that the window wraps can look like a new one. An event is
acknowledged only after it was written and flushed, so failed output loses nothing and a stop in between shows
it twice. The program writes no file. Shell history, scrollback and programs that read its output are outside its
control. For local time it runs `/bin/date` with a number and nothing received. A lost answer to a send is
asked for once more under the same client ID and scope, and otherwise reported as unknown. The owner has not
yet accepted the exposures named in this paragraph.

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
