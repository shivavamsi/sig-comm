# App protocol, version 1

Use this reference when implementing a local client. The [integration walkthrough](app-guide.md)
shows how to register an app, run a working example and verify the service account.

Connect to `/Library/Application Support/sig-comm/run/sig-comm.sock` on the Mac. Verify the
[socket and peer](app-guide.md#4-connect-your-own-code) before sending anything. Send
`hello` first. Read replies and notifications on the same connection.
Stay connected to receive new texts. Each authorized listener gets its own event ID.
Only events already saved for your app and outstanding results replay on reconnect.

The JSON lines below come from the [tested contract examples](../crates/contract/examples/).
They show both directions. Send only request lines with an `id` and a `method`. The daemon
supplies replies with `result` or `error` and notifications with a `method` but no `id`.
The examples use `alex` for the app's contact. Substitute your assigned alias, such as
`sam` in the walkthrough, and use the actual IDs from your session.

## Which ID do I use?

| Field | Who creates it | Purpose |
| --- | --- | --- |
| `id` | App | Match one request to its response, even when notifications arrive in between |
| `scope_id` | Daemon at `hello` | Bind a send to this app and account link |
| `client_id` | App | Identify one logical send across attempts |
| `send_id` | Daemon on acceptance | Match the accepted send to its final delivery result |
| `event_id` | Daemon for each message or delivery | Recognize a replay and acknowledge that event with `ack` |
| `chat_id`, `sender_id` | Signal identities reported by the daemon | Identify the conversation and sender for authorization |

## Lines

The protocol is [JSON-RPC 2.0](https://www.jsonrpc.org/specification). Each message is one UTF-8 JSON
object on one line that ends with LF. A line has at most 1,048,576 bytes without the LF, and its objects
and lists stand at most 4 deep, counting the line's own object.

- `jsonrpc` is `"2.0"`.
- `id` is text of 1 to 64 bytes or a whole number from 0 to 9007199254740991. Every request has one.
- `params` is an object with named fields. A request without fields sends `{}`.
- Batches, unknown fields, repeated fields and `null` for an optional field are refused.
- Times are whole milliseconds since 1970 in UTC.

## Start

`hello` comes first and only once. `app` is the app's name in the settings. `version` is `1`.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}
{"jsonrpc":"2.0","id":1,"result":{"version":1,"health":{"ready":true,"connection":"connected","daemon_version":"0.1.0","libsignal_version":"0.108.8","waiting_events":2,"waiting_bytes":310,"unfinished_parts":0,"oldest_age_ms":4200,"blocked_chats":{"sam":"timer_unknown"},"discarded":{"long_text":1},"recovery_failures":0,"warnings":["disk_encryption_unknown"]},"scope_id":"0f3c9a52b1d84e0f9a6c2d7e8b1a4c5d"}}
```

`chat` in `hello` is optional. It restricts the connection to that chat for as long as it lasts, even if
the alias is given to someone else.

Keep `scope_id`. Every `send` carries it. It changes on relink, replacement of the Mac
account or removal and re-addition of the app.

## Requests

| Method | Fields | Result |
| --- | --- | --- |
| `hello` | `app`, `version`, `chat` (optional) | `version`, `health`, `scope_id` |
| `send` | `scope_id`, `client_id`, `chat`, `text`, `format` (optional), `quote_id` (optional), `ttl_ms` (optional) | `send_id` |
| `ack` | `event_id` | Empty object |
| `health` | None | `health` |

| Field | Limit |
| --- | --- |
| `scope_id` | 1 to 64 visible ASCII characters, as `hello` returned it |
| `client_id` | 1 to 128 visible ASCII characters, without spaces |
| `chat` | One alias of 1 to 32 lowercase letters, digits, hyphens or underscores |
| `text` | 1 to 10,240 bytes after formatting, in at most five parts |
| `format` | `plain` (default) or `markdown` |
| `quote_id` | The `event_id` of a message of the same chat that is not yet acknowledged |
| `ttl_ms` | 1 to 86,400,000. Default 86,400,000 |

```jsonl
{"jsonrpc":"2.0","id":2,"method":"send","params":{"scope_id":"0f3c9a52b1d84e0f9a6c2d7e8b1a4c5d","client_id":"reply-1","chat":"alex","text":"Yes, all checks passed."}}
{"jsonrpc":"2.0","id":2,"result":{"send_id":"s-91c2d3e4f5a64b7c8d9e0f1a2b3c4d5e"}}
{"jsonrpc":"2.0","id":6,"method":"ack","params":{"event_id":"e-7f3a2b1c9d8e4f5a6b7c8d9e0f1a2b3c"}}
{"jsonrpc":"2.0","id":6,"result":{}}
```

An event stays until its app sends `ack` for it, and comes again on every new connection until then. The same
`ack` is accepted again for 24 hours, among the last 10,000 events. An `ack` for an event that is not the
connection's own is `unknown_event`.

`send_id` means that sig-comm has saved the request. It does not mean that Signal accepted it. That comes
later as a `delivery` notification. The result goes to the app that sent, even if the chat has been taken
away from it since.

The same request under the same `client_id` returns the same `send_id` and sends nothing again. Leaving out
`format` or `ttl_ms` is the same as naming its default. While the send has no result, a different request
under that `client_id` is `conflict`. For 24 hours after the result only the ID is kept, and any request
under it returns the old `send_id`. While this computer's clock is in doubt, no ID is forgotten.

While the clock is in doubt, a new `send` is also refused with `unavailable`: its lifetime could not be
counted. `health` then warns `clock_uncertain`, and Signal ends the doubt when it confirms the time. The clock
is in doubt after the computer slept or its time was changed. A repeat of an accepted request is answered as
usual.

All apps together get 30 attempts in any minute and take turns. What is accepted past that waits.

Signal names a quoted message by its author and `sent_at_ms`. So one without `sent_at_ms`, or with the same
one as another waiting message of that sender in the chat, is `invalid_quote`.

## Text

`format` is `plain` or `markdown`. Plain text goes out as you wrote it. Markdown turns these into Signal's
styles, and nothing else:

| You write | The reader sees |
| --- | --- |
| `**bold**` | Bold |
| `_italic_` | Italic |
| `~~struck~~` | Struck through |
| `` `code` `` | Monospace, with nothing styled inside |
| `\|\|hidden\|\|` | A spoiler |

Styles may be nested. A mark without its partner, a pair that crosses another and a pair with nothing in it
stay as written. Outside code, a backslash before one of these marks or before another backslash is removed,
and what follows stays as written. **Underscores inside a word count as marks:** write `snake_case_name` in
backticks, or as `snake\_case\_name`.

A long text goes in up to five messages of at most 2,048 bytes, in order. Each is cut after a line break or
space in its last quarter when there is one, and otherwise between visible characters. A style carries on
into the next message. A text of more than 65,536 bytes is `text_too_long` however little of it would be
left.

## Notifications

| Method | Fields | Needs `ack` |
| --- | --- | --- |
| `message` | `event_id`, `chat_kind`, `chat_id`, `chat`, `sender_id`, `sender_alias`, `text`, `sent_at_ms`, `received_at_ms`, `delayed`, `is_own` | Yes |
| `delivery` | `event_id`, `send_id`, `client_id`, `outcome`, `reason`, `confirmed_parts`, `total_parts`, `accepted_members`, `total_members` | Yes |
| `health` | `health` | No |
| `replay_end` | None | No |

Every field is always there. `sender_alias`, `sent_at_ms`, `reason`, `accepted_members` and
`total_members` may be `null`.

```jsonl
{"jsonrpc":"2.0","method":"message","params":{"event_id":"e-7f3a2b1c9d8e4f5a6b7c8d9e0f1a2b3c","chat_kind":"direct","chat_id":"5b0c9a52-0000-4000-8000-000000000001","chat":"alex","sender_id":"5b0c9a52-0000-4000-8000-000000000001","sender_alias":"alex","text":"Is the build done?","sent_at_ms":1798000000000,"received_at_ms":1798000000450,"delayed":false,"is_own":false}}
{"jsonrpc":"2.0","method":"message","params":{"event_id":"e-00000000000000000000000000000001","chat_kind":"direct","chat_id":"5b0c9a52-0000-4000-8000-000000000001","chat":"alex","sender_id":"5b0c9a52-0000-4000-8000-000000000002","sender_alias":null,"text":"I will check this evening.","sent_at_ms":1798678800000,"received_at_ms":1798678800100,"delayed":false,"is_own":true}}
{"jsonrpc":"2.0","method":"delivery","params":{"event_id":"e-1d2c3b4a5f6e4d8c9b0a1f2e3d4c5b6a","send_id":"s-91c2d3e4f5a64b7c8d9e0f1a2b3c4d5e","client_id":"reply-1","outcome":"sent","reason":null,"confirmed_parts":1,"total_parts":1,"accepted_members":null,"total_members":null}}
{"jsonrpc":"2.0","method":"replay_end","params":{}}
```

- `chat_kind` is `direct` or `group`. The permanent `chat_id` is the contact's account ID, or for a group
  its ID, 64 lowercase hexadecimal digits.
- `sender_id` is the account that Signal authenticated. A name quoted in the text is not the sender. In a
  group, `sender_alias` is `null` for a member who is not a trusted contact. Being heard in a group gives
  that member no direct chat.
- `is_own` is `true` for a text you wrote on your phone or another linked device. `chat` and `chat_id` then
  name the chat you wrote in, `sender_id` is your own account and `sender_alias` is `null`. It says who
  wrote the text, not that the text is safe to act on. An app that replies must skip these.
- What an app sends through sig-comm never comes back as a message, to that app or to any other.
- `receive_own_messages = false` in an app's settings keeps your texts from that app. A reload that sets it
  discards and counts those still waiting for the app. If one is half written, sig-comm closes the
  connection: drop the incomplete line and reconnect. A line already written cannot be taken back. Turning
  the setting on again brings nothing back.
- The daemon recalculates `delayed` on each delivery. It is true if the sender time is missing,
  either timestamp is in the future or more than five minutes old, or the Mac's clock is
  uncertain. The sender controls `sent_at_ms`. A false flag cannot prove freshness.
- `outcome` is `sent`, `failed` or `unknown`. `unknown` means that it may have been sent and was not
  repeated.
- `reason` is `null` or one of `expired`, `access_removed`, `identity_changed`, `timer_active`,
  `timer_unknown`, `account_not_found`, `not_authorized`, `audience_changed`, `partly_accepted`,
  `relinked`, `uncertain`.
- The member counts are for group sends and `null` for direct ones. `total_members` counts the intended
  recipients at dispatch without our account, or at acceptance if nothing was dispatched.
  `accepted_members` counts those with every part confirmed.

After `hello`, sig-comm writes what waited, then `replay_end` once, then what is new. Answers to requests and
health notices can stand between them. A waiting group message is written only once Signal has said who is in
the group, so `replay_end` waits for it, for up to 30 seconds. After that `replay_end` comes without it, and the
message follows when Signal answers. [The app guide](app-guide.md) says what an app has to do with all this.

## Health

| Field | Type | Meaning |
| --- | --- | --- |
| `ready` | true or false | Messages can be exchanged |
| `connection` | text | `connected`, `connecting`, `waiting` or `blocked` |
| `daemon_version`, `libsignal_version` | text | Versions |
| `waiting_events` | whole number | Messages and results you have not acknowledged |
| `waiting_bytes`, `unfinished_parts` | whole number | Text of those messages, and parts of your sends still to go |
| `oldest_age_ms` | whole number or `null` | Age of your oldest waiting message |
| `blocked_chats` | object | Alias of each blocked chat of this app with one reason |
| `discarded` | object | Discard reason with a count, for this app's chats. Zero counts are left out |
| `recovery_failures` | whole number | Failed session repairs in this app's chats |
| `warnings` | list of text | Names from the [status format](../specs/019-report-health/contracts/status-format.md) |

`hello` answers with the health. After that sig-comm sends a `health` notification when `ready`, the
connection, `blocked_chats` or the warnings change, at most once every five seconds. It compares with what it last told you,
so changes in between are combined and one that is undone in between is not told. Changed counts alone send
nothing. Request `health` when you need them.

Reasons in `blocked_chats` are `suspended`, `timer_active`, `timer_unknown`, `membership_unconfirmed`,
`audience_changed` and `left_group`. Reasons in `discarded` are `rate_limited`, `text_too_large`,
`long_text`, `disappearing`, `unsupported`, `unreadable`, `withdrawn`, `internal_fault`,
`unassigned`, `no_listener`, `group_not_approved`, `not_a_member`, `membership_unconfirmed` and
`not_a_contact`. `no_listener` counts a mapped chat with no matching session in administrator status.

```jsonl
{"jsonrpc":"2.0","id":"check-1","method":"health","params":{}}
{"jsonrpc":"2.0","id":"check-1","result":{"health":{"ready":false,"connection":"blocked","daemon_version":"0.1.0","libsignal_version":"0.108.8","waiting_events":0,"waiting_bytes":0,"unfinished_parts":0,"oldest_age_ms":null,"blocked_chats":{},"discarded":{},"recovery_failures":0,"warnings":[]}}}
```

## Errors

```jsonl
{"jsonrpc":"2.0","id":2,"method":"list_chats","params":{}}
{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"Method not found","data":{"reason":"unknown_method"}}}
```

An error repeats nothing of the request but its `id`. The `id` is `null` when the line is not a request
that can be read. Decide by `data.reason`.

| Code | `data.reason` | Connection |
| --- | --- | --- |
| -32700 | `invalid_json`: not UTF-8, not JSON or too deep | Closes |
| -32600 | `invalid_request` | Stays open after `hello` |
| -32601 | `unknown_method` | Stays open after `hello` |
| -32602 | `invalid_params` | Stays open after `hello` |
| -32603 | `internal` | Stays open |
| -32000 | `denied_chat`, `invalid_quote`, `unknown_event`, `conflict`, `stale_scope`, `unavailable`, `capacity`, `text_empty`, `text_too_long`, `timer_active`, `timer_unknown` | Stays open |
| -32001 | `wrong_app`, `already_connected`, `unsupported_version`, `line_too_long` | Closes |

Any error before a successful `hello` closes the connection. `denied_chat` is the same whether the alias is
unknown, has no app or belongs to another app, and also for a chat of the app's own that is suspended until
the administrator checks its identity again. A chat with an active or unknown disappearing-message timer
refuses `send` at once.

## Groups

`send` to a group is the same request, with the group's alias in `chat`. sig-comm sends the text to each
member the administrator approved who is still in the group, one after the other. A part counts as one
of the 30 attempts however many members there are.

- When someone joins, or the group changes in a way sig-comm cannot account for, sending pauses until the
  administrator confirms the members. What waited ends as `failed` with `audience_changed`, a new `send` is
  `unavailable` and `blocked_chats` shows `audience_changed`. Messages from the group still arrive.
- `partly_accepted` means that some members have some or all of the text and Signal refused the rest. Do not
  send it again: those who have it would get it twice. So too with `unknown`, after which no other member
  is tried.
- `membership_unconfirmed` in `blocked_chats` means that Signal has not said who is in the group. Nothing
  from it is delivered or sent until it has. `left_group` means that the account is no longer in it.

```jsonl
{"jsonrpc":"2.0","id":4,"method":"send","params":{"scope_id":"0f3c9a52b1d84e0f9a6c2d7e8b1a4c5d","client_id":"reply-3","chat":"alex","text":"Yes, all checks passed."}}
{"jsonrpc":"2.0","id":4,"error":{"code":-32000,"message":"Request refused","data":{"reason":"denied_chat"}}}
```

## Duties of an app

- Never answer a message with `is_own: true` on its own. Acknowledge it like any other.
- Save an event before acknowledging it. Events can come again, so know an `event_id` you have seen before
  acting on it.
- Send a quoting reply before acknowledging the message it quotes.
- Give each new send a unique `client_id`. After a lost reply, retry only the identical request
  with the original ID and scope, less than 24 hours from the first attempt.
- Keep the `scope_id` with the request. If a new `hello` returns another one, stop. Do not put it in place
  of the old one on a retry.
- `capacity` means that nothing was accepted. Try again later.
