# Connect your app to sig-comm

Your app runs on the same Mac as sig-comm. It can read messages, send texts and receive
the outcome of each send. The service handles the Signal connection and holds the account
keys. Your app needs a Mac login, an assigned chat and a local connection.

- **Trying it for the first time?** Follow steps 1–3 with the [example client](#3-run-the-example).
- **Building a client?** Start with [step 4](#4-connect-your-own-code) and the
  [request and response examples](app-protocol.md).
- **Only want to send a text yourself?** Use [Terminal](terminal.md) without writing code.

## 1. Choose a chat and login

[Install sig-comm](install.md#install), [link the account](account.md#link) and
[approve a contact](contacts.md#approve-a-contact). This walkthrough uses the following names.

| Name | What it identifies | Where you use it |
| --- | --- | --- |
| `agent` | Your local app | The settings section `[apps.agent]` and the `app` field in `hello` |
| `sam` | The short name you gave the contact | The `chats` setting and the `chat` field in requests |
| `501` | An example Mac user ID (UID) | Replace this with the number for the login running the app |

You can use the same contact in Terminal and your app. Both receive a message if both
are listening for that chat. Replace `sam` with your approved alias throughout.

### How does my app get its UID?

macOS assigns a numeric user ID (UID) to each login. When you start an app, it normally
runs with the UID of the login that launched it. Opening two apps under your own login
gives them the same UID. Naming one `agent` in sig-comm does not create a new Mac user.

1. **Find the login that runs the app.** For the example client, use the Terminal window
   where you'll run it. For an app that starts automatically, open Activity Monitor,
   select **View → All Processes** and check the **User** column for that process.
2. **Look up its UID.** For your current login, run these without `sudo`.

   ```sh
   id -un
   id -u
   ```

   The first command prints the login name. The second prints its UID. For a different
   login, run `id -u builduser`, replacing `builduser` with the name you found.
3. **Put the number in the settings file.** If the command prints `502`, set `user_id = 502`
   under `[apps.agent]`. Never copy a process ID (PID) from Activity Monitor.

For troubleshooting, code running inside the app can read its effective UID with
`geteuid`, for example `os.geteuid()` in Python. It should match `user_id`.

**You set the app UID once** in the service's `settings.toml`. A normal app restart or
Mac reboot requires no edits. When the client connects, macOS tells sig-comm which login
opened the socket. The client sends its app name in `hello` and leaves the UID out.
The client checks the daemon's separate login, `_sigcomm`, to make sure it reached
the right service. Never use that account for `user_id`.

If you move the app to a different login, check that login's UID, update `user_id` and
run `sudo sig-comm reload`. If a login was deleted and recreated, review and reload even
if the numeric UID is unchanged. sig-comm also checks the account's unique identity.
[Finish waiting work](contacts.md#move-a-chat-between-apps) before changing accounts.
Read any discard prompt before confirming.

**Choose who may read the chat.** Any program running under the same UID can claim any
app assigned to that UID. For isolation, give each app its own standard Mac login and
run it under that login. Root, `_sigcomm` and other service accounts cannot be app logins.

## 2. Register the app

1. Check `sudo sig-comm list-contacts` for `sam`. Resolve any [suspension](contacts.md#when-an-identity-changes).
2. Open the settings file as an administrator.

   ```sh
   sudo nano "/Library/Application Support/sig-comm/settings.toml"
   ```

3. Add this section at the end of the file. Replace `501` with the UID from step 1.
   If the section already exists, edit it in place. Keep any existing terminal section
   for any chats you want to read there, including Sam. List each alias once per app.

   ```toml
   [apps.agent]
   user_id = 501
   chats = ["sam"]
   ```

4. Save with Ctrl-O, Return, then Ctrl-X. Apply the settings and check the service.

   ```sh
   sudo sig-comm reload
   sudo sig-comm status
   ```

   Look for `Settings reloaded.` and the app name in the status report. If reload fails,
   correct the [named setting](../specs/006-setup-privileges/contracts/settings-file.md).
   The old settings stay active until a reload succeeds.
5. Start a listener **before** asking Sam to send anything. A disconnected app misses
   new messages. If nobody listens, sig-comm counts a `no_listener` discard.

### Texts you write yourself

Your app also gets the texts you write in its chats on your phone or another linked device. They have
`is_own: true`, `sender_alias: null` and your account in `sender_id`, while `chat` still names the chat you
wrote in. Only texts that arrive while the app is connected are kept for it, and there is no history.

**An app that replies must not answer these**, or it answers you. Save the event if your app needs the
context, send nothing, and acknowledge it:

```text
if message.is_own:
    save(message)        # optional
    acknowledge(message)
    stop                 # no reply
```

Signal's Note to Self reaches an app the same way once it is
[approved and assigned](contacts.md#note-to-self). There every message is yours, so an app that replies to
notes must be sure not to answer what it wrote itself on another device.

To keep your texts from an app altogether, add this to its section and run `sudo sig-comm reload`. It is on
for every app that does not say otherwise, `terminal` included.

```toml
[apps.agent]
user_id = 501
chats = ["sam"]
receive_own_messages = false
```

## 3. Run the example

Use the configured login, without `sudo`. The [Mac package](install.md#install) holds the
example as a ready-built program, `examples/agent`. In Terminal, open the folder you extracted.
You need no Rust or other tools to run it.

If you built sig-comm from source, build the example once in the project folder. Then type
`./target/release/examples/agent` wherever the commands below say `./examples/agent`.

```sh
cargo build --release --locked -p sig-comm-cli --example agent
```

**Use a test chat.** The example acknowledges messages and results as soon as it prints
them. This removes them from the app's queue. Stop any other instance of `agent` before
running the example. Do not use it to inspect a production app's waiting messages.

### Listen for Sam

```sh
./examples/agent --listen sam
```

Wait for `Listening for sam`. To test both listeners, assign Sam to Terminal too and
run `sig-comm listen` in another window. Ask Sam to send `Is the build done?` with
disappearing messages off. Both windows should show the text. The example's window looks like this.

```text
Listening for sam. Press Ctrl-C to stop.
[sam] 2026-12-25 09:14:02 sam: Is the build done?
```

If nothing arrives, `sig-comm status` shows whether sig-comm is connected.

Press Ctrl-C to stop the example before sending from another instance of `agent`.
Leave the Terminal listener running if you still want to receive replies there.

### Read outstanding items once

```sh
./examples/agent sam
```

This prints any unacknowledged messages or send results and exits with `Inbox complete.`
It cannot recover messages from when the app was disconnected.

### Send one reply

This command sends a real text. Use a harmless test phrase because your shell can keep it
in history. Every invocation with text creates a new send.

```sh
./examples/agent sam "Yes, the build passed."
```

Look for `queued s-…`. Copy the send ID. After a moment, run the read command again.

```sh
./examples/agent sam
```

Look for `sent` with the same ID, then check with Sam. If no result is waiting, run only
the read command again later. If the send command lost its connection, the service may
have accepted it. Check for a result and ask Sam before sending another copy.

The [example](../crates/cli/examples/agent.rs) is a manual test client. It keeps no database and never
automatically retries a send. A background application needs the recovery steps below.

## 4. Connect your own code

The service listens on a Unix domain stream socket. This is a local connection on your
Mac. Pass this entire path, including the space, to your socket library.

```text
/Library/Application Support/sig-comm/run/sig-comm.sock
```

### Open the connection

1. Finish loading your app and prepare the first JSON line **before connecting**.
2. In your code, resolve the service login `_sigcomm` by name. Check that the path is a
   socket owned by that account. Reject symbolic links. This lookup is automatic and
   separate from the app UID you configured in step 2.
3. Connect. Ask macOS for the other end's UID with `getpeereid` or its equivalent.
   If it differs from the service UID or either check fails, close without writing.
   [`connect_to_daemon`](../crates/contract/src/client.rs) does both checks in Rust.
4. Immediately write and flush one `hello` line. The five-second deadline starts when
   the daemon accepts the socket. It applies only to the first request. It does not
   include app startup, waiting for a message or waiting for Signal. On timeout, close
   the socket and reconnect after a short delay. Never wait for a user to type JSON.

Use UTF-8. Each JSON object below is one line. Append a newline (LF, byte `0x0A`) **after**
each object, including the last. Send only the lines marked **App → sig-comm**. The
other lines show examples of what you read. IDs and timestamps will differ.

### Introduce the app

**App → sig-comm** for Sam's chat only.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1,"chat":"sam"}}
```

**Alternative first line** for every chat assigned to `agent`. Send one of these two
requests per connection. Omitting `chat` still limits delivery to this app’s assignments.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}
```

**sig-comm → app** returns a reply with the same `id`. Save `result.scope_id` for sends.
This example has an empty inbox, so `replay_end` follows immediately. Keep reading.

```jsonl
{"jsonrpc":"2.0","id":1,"result":{"version":1,"health":{"ready":true,"connection":"connected","daemon_version":"0.1.0","libsignal_version":"0.108.8","waiting_events":0,"waiting_bytes":0,"unfinished_parts":0,"oldest_age_ms":null,"blocked_chats":{},"discarded":{},"recovery_failures":0,"warnings":[]},"scope_id":"0f3c9a52b1d84e0f9a6c2d7e8b1a4c5d"}}
{"jsonrpc":"2.0","method":"replay_end","params":{}}
```

### Receive a message and acknowledge it

**sig-comm → app** when Sam writes. A waiting message can also arrive before `replay_end`.

```jsonl
{"jsonrpc":"2.0","method":"message","params":{"event_id":"e-7f3a2b1c9d8e4f5a6b7c8d9e0f1a2b3c","chat_kind":"direct","chat_id":"5b0c9a52-0000-4000-8000-000000000001","chat":"sam","sender_id":"5b0c9a52-0000-4000-8000-000000000001","sender_alias":"sam","text":"Is the build done?","sent_at_ms":1798000000000,"received_at_ms":1798000000450,"delayed":false,"is_own":false}}
```

**App → sig-comm** after saving the event or decision. Copy `params.event_id` from the
message. If you want to [quote it](#6-send-and-track-a-message), send that reply first.

```jsonl
{"jsonrpc":"2.0","id":2,"method":"ack","params":{"event_id":"e-7f3a2b1c9d8e4f5a6b7c8d9e0f1a2b3c"}}
```

**sig-comm → app** confirms the acknowledgement.

```jsonl
{"jsonrpc":"2.0","id":2,"result":{}}
```

### Send a reply and collect its outcome

**App → sig-comm** using the scope from `hello` and a fresh `client_id` saved by your app.

```jsonl
{"jsonrpc":"2.0","id":3,"method":"send","params":{"scope_id":"0f3c9a52b1d84e0f9a6c2d7e8b1a4c5d","client_id":"reply-1","chat":"sam","text":"Yes, the build passed."}}
```

**sig-comm → app** first confirms that it saved the send. Later it reports the outcome.
Match the two by `send_id`. Other messages or health updates can arrive between these lines.

```jsonl
{"jsonrpc":"2.0","id":3,"result":{"send_id":"s-91c2d3e4f5a64b7c8d9e0f1a2b3c4d5e"}}
{"jsonrpc":"2.0","method":"delivery","params":{"event_id":"e-1d2c3b4a5f6e4d8c9b0a1f2e3d4c5b6a","send_id":"s-91c2d3e4f5a64b7c8d9e0f1a2b3c4d5e","client_id":"reply-1","outcome":"sent","reason":null,"confirmed_parts":1,"total_parts":1,"accepted_members":null,"total_members":null}}
```

**App → sig-comm** after saving the outcome. Use the delivery's own `event_id`.

```jsonl
{"jsonrpc":"2.0","id":4,"method":"ack","params":{"event_id":"e-1d2c3b4a5f6e4d8c9b0a1f2e3d4c5b6a"}}
```

**sig-comm → app** confirms it can remove the delivery event.

```jsonl
{"jsonrpc":"2.0","id":4,"result":{}}
```

Continue reading on the same connection. Match replies by `id` and handle notifications
by `method`. If output waits unread for 30 seconds, the daemon closes the connection.
See [local connection limits](../specs/014-connect-local-apps/contracts/local-sockets.md#limits)
and [what each ID means](app-protocol.md#which-id-do-i-use).

## 5. Process events safely

| Notification | Your app's next step |
| --- | --- |
| `message` | Check `sender_id` and `chat_id`, save the event or decision, then acknowledge it |
| `delivery` | Match the send, save its final outcome, then acknowledge the event |
| `health` | Update connection, warnings and blocked chats. No acknowledgement required |
| `replay_end` | Switch from waiting events to live events. No acknowledgement required |

For each message or delivery, use `event_id` to detect repeats. Save enough information
to resume after a crash before sending [`ack`](app-protocol.md#requests). An acknowledgement
finishes only your app’s event. Other listeners have their own event IDs. If the connection breaks first, the same event
can appear again. Acknowledge a saved duplicate without performing the action twice.
Make downstream operations safe to repeat, for example by passing the event ID as a unique key.

Your app decides what a message is allowed to do. In a group many people share one `chat_id`,
so decide by `sender_id`. Treat text, quotes and names inside the message as untrusted input. Never execute them as shell commands. The sender controls the
stated time. Even `delayed: false` cannot prove freshness. For an action that must happen
only once or within a deadline, require a fresh confirmation that you accept once.

## 6. Send and track a message

1. Generate a new `client_id` for one logical send. Save it with the full request, original
   `scope_id` and first attempt time **before** writing to the socket.
2. Send [`send`](app-protocol.md#requests) with one chat alias and text. To quote a waiting
   message, use its `event_id` as `quote_id` in the same chat **before** acknowledging it.
3. Match the reply by JSON `id`. Save the returned `send_id`. It records local acceptance.
4. Match the later `delivery` by `send_id` and `client_id`. Record the outcome, reason and
   confirmed part count. Acknowledge it using its own `event_id`.

| What happened | Safe response |
| --- | --- |
| The reply to `send` was lost | Reconnect. Retry the identical request only with the same scope and client ID, less than 24 hours from the first attempt. If you cannot confirm these conditions, stop and investigate. |
| `sent` | Signal accepted all parts. This does not confirm that Sam read them. |
| `failed` | Inspect the reason and confirmed part count. Some parts may already have arrived, and in a group some members may have them. |
| `unknown` | Stop. A new send could duplicate the message. Leave that decision to the operator. |

## When the administrator changes trust or chats

If the app loses a chat, the connection can close mid-line. Discard the incomplete line
and reconnect. Unacknowledged texts from that chat are discarded. The new owner gets no
backlog. Sends that lose permission can end with `access_removed`, `identity_changed` or
an uncertain outcome. Process final results even for chats the app no longer owns.
An administrator cannot recall content already read or submitted.

## When the service degrades

Start with `sig-comm status`. As an administrator, add `sudo` to see every app's counts.
Inspect [health](app-protocol.md#health) at connection time and on changes. Ask for `health`
again for current counts. While offline, accepted sends can wait until their lifetime ends.

| Error or symptom | Check |
| --- | --- |
| Missing socket or unexpected owner | Check installation and service status. Leave the peer check in place. |
| `wrong_app` or permission denied | Compare the process UID with the configured `user_id`. Match `hello.app` to the section name and reload. |
| `already_connected` | Stop the other client using this app name. |
| `denied_chat` | Check approval, suspension, spelling, assignment and any restriction in `hello`. |
| `timer_unknown` or `timer_active` | Disable disappearing messages and ask the contact for a new text. |
| `capacity` | The request was refused. Drain and acknowledge pending events, check storage and wait for room. |
| `unavailable` | Check warnings, especially `clock_uncertain`. Correct system time and wait for Signal to confirm it. |
| `stale_scope` | Stop retrying the old request. Check whether the account was relinked or the app replaced. |

For full field definitions, message size limits, formatting, rate limits and error codes,
see the [version 1 protocol](app-protocol.md).
