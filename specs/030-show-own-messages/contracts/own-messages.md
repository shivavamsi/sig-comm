# Contract: Own Messages and Per-App Filtering

Protocol version remains 1. Every `message` event adds an always-present boolean `is_own`. No new hello
parameter or client opt-in is required. All other message, ack, health and send-result rules remain.

An own direct-message event uses the destination's chat identity and the owner's sender identity:

```json
{"jsonrpc":"2.0","method":"message","params":{"event_id":"e-00000000000000000000000000000001","chat_kind":"direct","chat_id":"5b0c9a52-0000-4000-8000-000000000001","chat":"alex","sender_id":"5b0c9a52-0000-4000-8000-000000000002","sender_alias":null,"text":"I will check this evening.","sent_at_ms":1798678800000,"received_at_ms":1798678800100,"delayed":false,"is_own":true}}
```

`sender_alias` is `null` for an own message; never borrow the destination contact's alias as its author.
Group events retain the group's chat ID and own ACI as sender. Other people's events use `is_own:false`.
The terminal renders own authors as `me`. The manual agent prints and acknowledges both authors. An app that replies must skip replies to own events.
This flag identifies authorship, not whether content is safe to execute.

The administrator can configure each app independently:

```toml
[apps.agent]
user_id = 501
chats = ["alex"]
receive_own_messages = false

[apps.terminal]
user_id = 501
chats = ["alex"]
receive_own_messages = true
```

Use the actual login UID from `id -u`. Omission means `true`. Only TOML booleans are accepted; strings,
numbers and unknown keys refuse the complete reload. Apply through `sudo sig-comm reload`.

Disabled apps receive no own-message events on intake or replay. Their other messages and send results
continue, and other apps are unaffected. Retire existing own copies with discard counts before a successful
disable returns. Data already written to an app cannot be recalled. Enabling does not replay discarded or
missed texts. Check the setting at startup and before each delivery.
If a disable interrupts a partially written own event, close that connection before completing the reload.
The app must discard the incomplete JSON line and reconnect. A line already written may have been read.
A failed reload retains the prior policy and outstanding copies.

Own messages bypass only the configured per-sender minute limit. Approval, assignment age, timers, online
listener selection, queue/disk bounds, order and bounded duplicate retention still apply. When only
disabled apps are connected, save no body and count the no-listener outcome once.

Your texts to a chat that is not approved are ignored: not delivered, saved or counted. A group that is not
approved still appears in `pending`, as today.

An app never sees what another app sends through sig-comm, in the terminal either. Showing it would need a new
kind of event, and two apps that answer messages could then answer each other.

Daemon-origin syncs, own ordinary data, recipient updates and history create no message event, including
after restart. An independently authored text from another linked device is a new own message.
Note to Self follows [032](../../032-note-to-self/contracts/note-to-self.md) once explicitly approved.
