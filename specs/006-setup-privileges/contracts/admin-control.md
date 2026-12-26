# Administrator control path

- **Socket**: `/Library/Application Support/sig-comm/run/control.sock`, mode 0600.
- **Caller**: Effective user ID 0, reported by the operating system. Everyone else is disconnected before any
  data is read.
- **Format**: One JSON object on one line, at most 65,536 bytes. Unknown and repeated fields are refused.
- **Limits**: 4 connections and 5 seconds to send a request. A confirmation may take 5 minutes.
- **Overload**: Return `refused` with reason `busy` immediately when the state queue is full. No changes apply.

## Exchange

1. The client checks that the socket belongs to the service account.
2. It sends `{"command": "<name>", ...}`.
3. The daemon answers with `ok`, `refused` or `confirm`.
4. For `confirm`, the client shows the details and returns the received `token` with `accepted: true` or
   `false`. The token works once and only if the shown facts are still current.
5. A command with several steps (`link`, from 008) may send `show` and several `confirm` answers before it
   ends with `ok` or `refused`. The client sends only confirmations. Anything else, or closing the
   connection, ends the command, except where 008 says a confirmed step runs to its end. The command keeps
   its connection slot until then.

| Answer | Fields |
| --- | --- |
| `ok` | `result` |
| `refused` | `reason`, `next_step` |
| `confirm` | `token`, `details` |
| `show` | `details`. Nothing is sent in return |

Each answer names itself in `answer`, and answers are one line of at most 65,536 bytes:

```json
{"answer":"ok","result":null}
{"answer":"refused","reason":"The daemon is busy.","next_step":"Try again in a moment."}
{"answer":"confirm","token":"0123456789abcdef0123456789abcdef","details":{}}
{"token":"0123456789abcdef0123456789abcdef","accepted":true}
{"answer":"show","details":{"stage":"registering"}}
```

The `status` result has `ready`, `blocked` (each with `reason` and `next_step`), `warnings` and, from 019,
`facts`. Which facts a caller gets is in the
[status format](../../019-report-health/contracts/status-format.md). `sig-comm status` asks `status.sock`, so
a configured account can run it without `sudo`. A caller that takes too long is disconnected without an
answer.

The `reload` and `untrust` results are `null` when the change took nothing back. Otherwise they are (018):

```json
{"discarded_messages":2,"stopped_sends":1,"uncertain_sends":["s-4f0a"]}
```

- `discarded_messages`: messages no app had taken over, now deleted.
- `stopped_sends`: sends that ended without reaching their recipient in full.
- `uncertain_sends`: of those, the ones Signal may have taken. They are not sent again.

When Signal has been given a part and has not answered, the answer to the administrator waits one second
for it.

From 016, a reload during a challenge may offer a separate confirmation to resume one eligible
send. A normal reload, refusal or missing terminal leaves the hold in place.

## Commands

| Command | Added by | Changes state |
| --- | --- | --- |
| `status` | 006 | No |
| `reload` | 006 | Yes |
| `link` | 008 | Yes |
| `trust_contact`, `untrust`, `verify`, `pending`, `list` | 009 | All except `pending` and `list` |
| `enable_traffic` | 022 | Yes |
| `rename` | 026 | Yes |
| `inspect_pending` | 027 | No, but refused during an upgrade, because it asks Signal |
| `trust_group` | 024 | Yes |
| `confirm_group` | 025 | Yes |

## Exit status of `sig-comm`

| Status | Meaning |
| --- | --- |
| 0 | Completed |
| 1 | Refused or failed. The reason is on standard error |
| 2 | Wrong command or option |
| 3 | The daemon cannot be reached or verified |
