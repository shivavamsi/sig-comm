# App protocol, version 1

JSON-RPC 2.0 over the [app socket](../../014-connect-local-apps/contracts/local-sockets.md). Every message is
one UTF-8 JSON object on one line that ends with LF. A line has at most 1,048,576 bytes without the LF.

## Rules

- `jsonrpc` is `"2.0"`. `id` is text of 1 to 64 bytes or a whole number from 0 to 9007199254740991.
- `params` is an object with named fields, `{}` when there are none. Batches, missing IDs and `null` IDs are
  refused.
- Objects and lists stand at most 4 deep, counting the line's own object. Deeper is `invalid_json`.
- Unknown and repeated fields are refused.
- Times are whole milliseconds since 1970 in UTC.
- `hello` comes first and only once.

## Requests

| Method | Fields | Result |
| --- | --- | --- |
| `hello` | `app` text, `version` number `1`, `chat` alias (optional) | `version`, `health`, `scope_id` |
| `send` | `scope_id`, `client_id`, `chat`, `text`, `format` (`plain` or `markdown`, optional), `quote_id` (optional), `ttl_ms` (optional) | `send_id` |
| `ack` | `event_id` | Empty object |
| `health` | None | `health` |

| Field | Limit |
| --- | --- |
| `scope_id` | Opaque string of 1 to 64 visible ASCII characters returned by `hello` |
| `client_id` | 1 to 128 visible ASCII characters |
| `chat` | One alias of 1 to 32 characters |
| `text` | 1 to 10,240 bytes after formatting, in at most five parts |
| `ttl_ms` | 1 to 86,400,000. Default 86,400,000 |

## Notifications

| Method | Fields | Needs `ack` |
| --- | --- | --- |
| `message` | `event_id`, `chat_kind` (`direct` or `group`), `chat_id`, `chat`, `sender_id`, `sender_alias` or `null`, `text`, `sent_at_ms` or `null`, `received_at_ms`, `delayed`, `is_own` | Yes |
| `delivery` | `event_id`, `send_id`, `client_id`, `outcome` (`sent`, `failed` or `unknown`), `reason` or `null`, `confirmed_parts`, `total_parts` | Yes |
| `health` | `health` | No |
| `replay_end` | None | No |

`delivery` also has `accepted_members` and `total_members` for group sends. Both are `null` for direct sends.
For groups, `total_members` counts distinct intended recipients at dispatch, excluding our account.
Before any dispatch, use the intended audience at acceptance and zero accepted members.
`accepted_members` counts those with every part confirmed. Retries never increase the denominator.

`is_own` is `true` for a text the account's owner wrote on another linked device. `chat` then names the
destination, `sender_id` is the owner's and `sender_alias` is `null`
([030](../../030-show-own-messages/contracts/own-messages.md)).

## Health object

| Field | Type | Meaning |
| --- | --- | --- |
| `ready` | true or false | Messages can be exchanged |
| `connection` | text | `connected`, `connecting`, `waiting` or `blocked` |
| `daemon_version`, `libsignal_version` | text | Versions |
| `waiting_events`, `waiting_bytes`, `unfinished_parts` | whole number | This app's own use |
| `oldest_age_ms` | whole number or `null` | Age of this app's oldest waiting event. `null` if none waits |
| `blocked_chats` | object | Alias of each blocked chat of this app with one reason |
| `discarded` | object | Discard reason with a whole number, for this app's chats. Zero counts are left out |
| `recovery_failures` | whole number | Failed session repairs in this app's chats |
| `warnings` | list of text | Names from the [status format](../../019-report-health/contracts/status-format.md) |

- Every field is always present. Objects and lists may be empty.
- Reasons in `blocked_chats`: `suspended`, `timer_active`, `timer_unknown`, `membership_unconfirmed`,
  `audience_changed`, `left_group`.
- Reasons in `discarded`: `rate_limited`, `text_too_large`, `long_text`, `disappearing`, `unsupported`,
  `unreadable`, `withdrawn`, `internal_fault`,
  `unassigned`, `no_listener` (no connected recipient, counted globally), `group_not_approved`,
  `not_a_member`, `membership_unconfirmed` and `not_a_contact`.

```json
{"jsonrpc":"2.0","id":4,"result":{"health":{"ready":true,"connection":"connected","daemon_version":"0.1.0","libsignal_version":"0.108.8","waiting_events":2,"waiting_bytes":310,"unfinished_parts":0,"oldest_age_ms":4200,"blocked_chats":{"sam":"timer_unknown"},"discarded":{"long_text":1},"recovery_failures":0,"warnings":["disk_encryption_unknown"]}}}
```

## Errors

| Code | Reason in `data.reason` | Connection |
| --- | --- | --- |
| -32700 | `invalid_json` | Closes |
| -32600 | `invalid_request` | Stays open after `hello` |
| -32601 | `unknown_method` | Stays open after `hello` |
| -32602 | `invalid_params` | Stays open after `hello` |
| -32603 | `internal` | Stays open |
| -32000 | `denied_chat`, `invalid_quote`, `unknown_event`, `conflict`, `stale_scope`, `unavailable`, `capacity`, `text_empty`, `text_too_long`, `timer_active`, `timer_unknown` | Stays open |
| -32001 | `wrong_app`, `already_connected`, `unsupported_version`, `line_too_long` | Closes |

- Any error before a successful `hello` closes the connection.
- A chat with an active or unknown disappearing-message timer refuses `send` at once with `timer_active` or
  `timer_unknown`. The same words appear in `delivery` only if the timer changes after acceptance.
- `denied_chat` is the same for unknown, unassigned and other apps' chats.
- Errors never repeat text, aliases or IDs from the request.

## Reasons in `delivery`

`expired`, `access_removed`, `identity_changed`, `timer_active`, `timer_unknown`, `account_not_found`,
`not_authorized`, `audience_changed`, `partly_accepted`, `relinked`, `uncertain`.

## Example

```json
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}
{"jsonrpc":"2.0","method":"message","params":{"event_id":"e-7f3a","chat_kind":"direct","chat_id":"5b0c9a52-0000-4000-8000-000000000001","chat":"alex","sender_id":"5b0c9a52-0000-4000-8000-000000000001","sender_alias":"alex","text":"Is the build done?","sent_at_ms":1798000000000,"received_at_ms":1798000000450,"delayed":false,"is_own":false}}
{"jsonrpc":"2.0","id":2,"method":"ack","params":{"event_id":"e-7f3a"}}
{"jsonrpc":"2.0","id":3,"method":"send","params":{"scope_id":"scope-7","client_id":"reply-1","chat":"alex","text":"Yes, all checks passed."}}
```

## Duties of an app

- Save an event before acknowledging it, and recognize repeated event IDs before acting.
- Send a quote before acknowledging the quoted message.
- Never reuse a `client_id`. Repeat a request after a lost answer only within 24 hours.
- At state queue capacity, refuse new work immediately with `capacity` and leave it uncommitted.
- Keep the original `scope_id` with the request. If a new `hello` returns a different value, stop.
  Never replace it on a retry. Missing scope gives `invalid_params`, mismatched scope gives
  `stale_scope`. Neither creates work or reveals a prior result.
- Do not treat `delayed: false` as proof that a message is fresh.
- An app that replies must not answer a message with `is_own: true`, and still acknowledges it.
