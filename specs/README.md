# Specification index

M1 through M4 and specs 026 to 028 are implemented. Specs 029 to 033 are drafts.
Use this index to find requirements, contracts and implementation decisions.
The [validation guide](../docs/validation.md) records the release checks and any outstanding evidence.
Task checklists retain their original results.

Requirement IDs refer to the [requirements baseline](../docs/requirements.md). Each ID has one
owning specification.

## Foundation

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [001-setup-dev-env](001-setup-dev-env/spec.md) | Give a contributor everything needed to build, check and test sig-comm on macOS or Linux. | none | Constitution, "After Every Code Change" and "Toolchain" |
| [002-design-architecture](002-design-architecture/spec.md) | Agree how sig-comm is divided, who may trust whom, and which threats each part must stop, before code exists. | none | PF-1, baseline sections 3 and 6 |
| [003-build-empty-project](003-build-empty-project/spec.md) | Create an empty but complete project that builds, tests and checks itself on macOS and Linux. | 001, 002 | PF-2 |
| [004-setup-dependencies](004-setup-dependencies/spec.md) | Add the official Signal components and the few other libraries sig-comm needs, pinned, vetted and checked automatically. | 003 | SP-5, baseline section 2 |

**Validation** The empty project passes every check on macOS and Linux with vetted dependencies.

## M1 Direct messages

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [005-setup-storage](005-setup-storage/spec.md) | Keep sig-comm's keys, queues and records safe through crashes and power loss, private to the daemon and within a fixed disk budget. | 004 | RS-4, RS-5, NF-7, NF-8 |
| [006-setup-privileges](006-setup-privileges/spec.md) | Let only an administrator control sig-comm, and keep the daemon running in a safe, explainable state when it cannot work. | 005 | RS-6, baseline section 3 |
| [007-connect-to-signal](007-connect-to-signal/spec.md) | Connect securely to Signal and recover by itself after sleep, network loss or a wrong clock. | 005 | RS-2, SL-1, NF-4 |
| [008-link-account](008-link-account/spec.md) | Let an administrator link, unlink and relink a dedicated Signal account by scanning a QR code. | 006, 007 | AC-1, AC-2, SL-2 |
| [009-setup-trust](009-setup-trust/spec.md) | Deny everyone by default and let an administrator approve individual contacts by account ID, with protection when a contact's identity changes. | 008 | TR-1, TR-2, TR-5, TR-7, TR-8 |
| [010-maintain-sessions](010-maintain-sessions/spec.md) | Keep the account's encryption keys and sessions healthy so messages keep working without operator attention. | 009 | SP-1, SP-3, SP-4 |
| [011-receive-direct-messages](011-receive-direct-messages/spec.md) | Save trusted text before acknowledging Signal and suppress duplicate events within the tested window. | 009, 010 | SP-2, IN-3, IN-4, IN-6 |
| [012-send-direct-messages](012-send-direct-messages/spec.md) | Send a text to one trusted contact and always report truthfully whether Signal accepted it. | 011 | OUT-5 |

**Validation** Direct messages work in both directions with official Signal apps, and the M1 evidence in baseline
section 10 is recorded.

## M2 Apps and terminal

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [013-define-message-contract](013-define-message-contract/spec.md) | Define exactly what apps send to sig-comm and what they receive, with examples that both sides can test against. | 012 | IN-1, IPC-3, IPC-4 |
| [014-connect-local-apps](014-connect-local-apps/spec.md) | Let configured local apps connect securely and share explicitly assigned chats. | 006, 009, 013 | IN-5, IPC-1, IPC-2, IPC-6 |
| [015-deliver-to-apps](015-deliver-to-apps/spec.md) | Deliver each message to all authorized online listeners. Replay only outstanding events. | 011, 014 | IN-2, IPC-5 |
| [016-accept-app-sends](016-accept-app-sends/spec.md) | Let apps queue replies and notifications to their own chats without duplicates, floods or lost results. | 012, 015 | OUT-1, OUT-2, OUT-3, OUT-4, OUT-7 |
| [017-format-messages](017-format-messages/spec.md) | Let apps style text with simple Markdown and send longer texts as a few ordered parts. | 016 | OUT-6 |
| [018-handle-trust-changes](018-handle-trust-changes/spec.md) | Make changes to trust and chat assignments take effect at once, without delivering or sending old work to the wrong place. | 009, 015, 016 | TR-6 |
| [019-report-health](019-report-health/spec.md) | Show operators and apps whether sig-comm is working, what is wrong and what to do, without exposing conversations. | 016, 018 | NF-5, NF-6, RS-7 |
| [020-terminal-messaging](020-terminal-messaging/spec.md) | Let the operator read and send Signal messages from the terminal without installing another app. | 017, 019 | CLI-1, CLI-2, CLI-3, CLI-4 |

**Validation** All four terminal commands work with a trusted contact, and every denied case is proven.

## M3 macOS service

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [021-install-macos-service](021-install-macos-service/spec.md) | Install sig-comm as a macOS service that starts by itself, recovers from freezes and can be removed cleanly. | 020 | RS-1, RS-3, RS-9 |
| [022-upgrade-safely](022-upgrade-safely/spec.md) | Upgrade sig-comm with one administrator operation that either works or returns to the previous version. | 021 | RS-8 |
| [023-verify-service-release](023-verify-service-release/spec.md) | Prove that the installed service meets its speed, memory and reliability promises before it is relied upon. | 022 | NF-1, NF-2, NF-3 |

**Validation** The seven-day run and every performance and recovery check pass.

## M4 Groups

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [024-approve-groups](024-approve-groups/spec.md) | Let an administrator approve a Signal group so that its current members can send messages to the assigned app. | 020 | TR-3 |
| [025-send-to-groups](025-send-to-groups/spec.md) | Send to an approved group only when its exact audience was approved, and pause when people join. | 024 | TR-4 |

**Validation** No newly added group member receives old queued text.

## Added later

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [026-rename-contact](026-rename-contact/spec.md) | Give an approved contact another name without a new approval. | 009, 018 | TR-9 |
| [027-identify-pending-senders](027-identify-pending-senders/spec.md) | Check which pending account belongs to a contact before approving it. | 009 | Extends the approval workflow in 009 |
| [028-publish-releases](028-publish-releases/spec.md) | Tag the verified commit and publish the Mac build and checksums as GitHub Release assets. | 021, 022, 023 | Extends distribution for 021 and 022 |

Specs 026 to 028 add contact renaming, pending-sender inspection and release publishing.

## From first-use feedback (drafts)

Listed in the order to build them.

| Spec | Outcome | Depends on | Covers |
| --- | --- | --- | --- |
| [033-clarify-status-and-lists](033-clarify-status-and-lists/spec.md) | List contacts and groups separately, and word the restart count and the phone advice clearly. | 009, 019 | Extends 009, 019 and the account guide |
| [031-improve-terminal-chat](031-improve-terminal-chat/spec.md) | Show typed text again after a message arrives, and show who wrote each line. | 020 | Extends 020 |
| [030-show-own-messages](030-show-own-messages/spec.md) | Show and deliver the texts you send from other devices. | 015, 020 | Changes IN-1, IN-4, IN-5 and IN-6 |
| [032-note-to-self](032-note-to-self/spec.md) | Let Note to Self be approved and assigned like a chat. | 009, 030 | Extends 009 and 030 |
| [029-show-sender-number](029-show-sender-number/spec.md) | Show a pending sender's number when they share it. | 009, 027 | Changes TR-7 |

## Design records

Each feature folder keeps its specification, plan, research, contracts and implementation checklist.
Use them when changing a feature. The shared design is in
[component boundaries](002-design-architecture/contracts/component-boundaries.md).

These design constraints still apply. The project owner confirmed the first three on 2026-12-22, along
with the limit of 20 groups and 100 members each. Real-group validation remains in the validation guide.

| Constraint | Behavior | Details |
| --- | --- | --- |
| Signal apps attach the rest of a text above 2,048 bytes as a file, and attachments are excluded | Such incoming texts are discarded and counted. Outgoing texts are limited to 10,240 bytes in five parts | [011](011-receive-direct-messages/research.md), [017](017-format-messages/research.md) |
| The official directory gives no account ID for a new phone number | `trust contact <+number>` checks the number, then asks for the contact to write first and be approved from `pending` | [009](009-setup-trust/research.md) |
| A linked device does not learn disappearing-message timers set earlier | Sending waits until one message in the chat shows the timer. A message from the account's phone is enough | [012](012-send-direct-messages/research.md) |
| libsignal has no ready client for group membership | 024 supplies the group-service client. Real-group verification is tracked in the validation guide | [024](024-approve-groups/research.md) |
