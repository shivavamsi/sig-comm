# Messaging commands

Run them under the account assigned to the app named `terminal`, for example
`sudo -u signal-terminal sig-comm chat alex`.

| Command | Output | Ends |
| --- | --- | --- |
| `sig-comm send <alias> [text]` | `queued <send-id>`. Reads standard input without `text` | After acceptance |
| `sig-comm inbox` | Waiting messages and results | At the end of replay, even if empty |
| `sig-comm listen` | Waiting events, then new ones | On interrupt |
| `sig-comm chat <alias>` | Events of one chat. Each nonempty line is sent | On `/quit`, end of input or interrupt |

## Display

```text
[alex] 2026-12-21 09:14:02 alex: Is the build done?
[alex] 2026-12-21 08:01:10 alex (delayed): Good morning
sent s-91c2 (1 of 1 parts)
unknown s-91c3 (0 of 2 parts, uncertain). It may have been sent. It was not repeated.
```

- Times use the local time zone. A missing sent time is shown as `time unknown`.
- A sender without an alias is shown by account ID.
- Later lines of a message are indented, so they cannot look like a new message.
- Control and direction-changing characters are shown as codes such as `\u{1b}`.

## Scripts that only send

`send` leaves results waiting. Run `sig-comm inbox` regularly to clear them. After too many, `send` is refused
with `capacity`.

## Exit status

The values are the same as for the
[administrator commands](../../006-setup-privileges/contracts/admin-control.md). A failed output and a busy
connection return 1.
