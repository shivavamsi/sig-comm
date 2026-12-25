# Terminal messaging

You can read and send Signal texts entirely in Terminal. No other app needs to be running
on your Mac besides the installed service. This walkthrough uses `alex` as the name you
gave a contact. Substitute your own approved name throughout.

Already running another app? You can leave it connected. `inbox`, `listen` and `chat` read
only the conversations you assign to `terminal`. [See who gets each message](../README.md#who-gets-each-message).

**Start listening before anyone sends a text.** If nobody is listening for that chat,
sig-comm discards the text, even when Terminal is the only app assigned to it. To check
the count across all chats, run `sudo sig-comm status` and look for `Discarded (no_listener)`.
Opening `inbox` later cannot recover discarded texts.

## Set it up

### 1. Check the phone and contact

If you're starting from scratch, [install the service](install.md#install),
[link the phone](account.md#link) and [approve Alex](contacts.md#approve-a-contact) first.

```sh
sudo sig-comm status
sudo sig-comm list
id -u
```

Look for `Connection: connected` and a line for `alex` without `suspended`. The last command
prints your Mac login's numeric user ID (UID). Run it without `sudo` and write down the number.
Terminal commands run as that login. You only need this number during setup.
See [how an app gets its UID](app-guide.md#how-does-my-app-get-its-uid) for other logins.

### 2. Assign Alex to the terminal

```sh
sudo nano "/Library/Application Support/sig-comm/settings.toml"
```

An empty file is normal on a fresh install. Paste the following settings into the file,
**not** into the shell. Replace `501` with the number from `id -u`.

```toml
[apps.terminal]
user_id = 501
chats = ["alex"]
```

If `[apps.terminal]` already exists, edit that section. To keep another approved contact,
list both names, for example `chats = ["alex", "jules"]`. Leave other sections intact.
Alex can also appear in another app's list. Both apps receive new texts when both listen.
Save in nano with Ctrl-O, press Return to confirm the filename, then Ctrl-X.

**Who can use this chat?** Any program running under your login can connect as `terminal`
or another app assigned to that login. Use separate Mac logins for apps that need isolation.
The service keeps Signal keys under its own account. Administrative changes require root.
Run `sudo -k` when you're done administering the service to clear cached sudo authorization.

### 3. Apply the change

```sh
sudo sig-comm reload
```

Look for `Settings reloaded.` If the file is refused, the previous settings remain active.
Correct the named setting and reload again. Check the [settings reference](../specs/006-setup-privileges/contracts/settings-file.md)
if needed.

## Exchange your first message

**Run the following commands without `sudo`.** The Mac login identifies the terminal app.
Only one `terminal` messaging command can run at a time, even across Terminal windows.

1. Start listening for Alex and keep the command running.

   ```sh
   sig-comm chat alex
   ```

2. Ask Alex to send a new short text with disappearing messages off. You should see
   something like the following.

   ```text
   [alex] 2026-12-21 09:14:02 alex: Is the build done?
   ```

3. Type `Yes, the build passed.` and press Return. This sends a real reply. Look for
   `queued` and a send ID, then a result with that ID. Type `/quit` to exit.
4. For a one-off send outside chat, run these commands separately.

   ```sh
   sig-comm send alex "Thanks for testing."
   sig-comm inbox
   ```

   The result may take a moment. Check `inbox` again without resending.
   It shows outstanding send results and messages that Terminal received but didn't
   acknowledge. It cannot recover texts sent while Terminal was closed.
   Use `sig-comm listen` to keep receiving all assigned chats.

| Result | Meaning | What to do |
| --- | --- | --- |
| `sent` | Signal accepted all parts. This is not a read receipt. | No action needed. |
| `failed` | The complete message could not be sent. | Check the reason and how many parts were accepted before trying again. |
| `unknown` | Signal may have accepted a part. sig-comm stopped sending. | Check with Alex before deciding whether to send a new message. |

## Commands

### Have a conversation

```sh
sig-comm chat alex
```

Type one line and press Return to send it. Each nonempty line is a separate message, so
take care when pasting. Type `/quit` on its own line to leave. Ctrl-D or Ctrl-C also ends
the session. A received message saying `/quit` is just text. New texts for other chats skip this session.

### Watch all terminal chats

```sh
sig-comm listen
```

This prints waiting items and stays open for new ones. Press Ctrl-C before running
`send`, `chat` or `inbox`. Use `chat` if you want to type replies while reading.

### Send several lines as one text

Omit the text argument to read standard input. This example sends one message.

```sh
printf '%s\n' 'Build passed.' 'Tests passed too.' | sig-comm send alex
```

A text or chat line can contain up to 10,240 UTF-8 bytes. Long texts may need several
[Signal messages](app-protocol.md#text). To keep the message out of shell history, run `sig-comm send alex`,
type the text, press Return and then Ctrl-D on an empty line. Ctrl-C cancels before submission.

## What is kept

The terminal app keeps no transcript. Once it prints and flushes a message or result,
it acknowledges that item. If interrupted before acknowledgement, it can show the item again.
A pipe or file counts as output too. Don't redirect `inbox` to a discard destination.

Your shell can save command arguments in history, including text in a `printf` command.
Terminal scrollback, files and downstream programs may retain what they receive.

Times are in the Mac's time zone and come from the sender's device. The `delayed` label
warns about old or uncertain timestamps. Later lines are indented. Control and direction
characters appear as codes such as `\u{1b}`. sig-comm never runs incoming text.

## Scripts that only send

`send` leaves results waiting. Run `sig-comm inbox` regularly or the queue can fill.
For a program that needs to process results reliably, [use the app protocol](app-guide.md)
instead of parsing human-readable terminal output.

## When it fails

| Symptom | Next step |
| --- | --- |
| Empty inbox | Check `sig-comm status`. Confirm the chat is assigned to `terminal`, run `sig-comm listen`, then ask for a fresh text. Already displayed items do not form a history. |
| Wrong account or access refused | Run `id -u` without `sudo`. Compare it with `apps.terminal.user_id`, then reload any edits. |
| Another command is running | Exit `chat` with `/quit` or stop `listen` with Ctrl-C in the other window. |
| Chat refused | Check the alias in `sudo sig-comm list` and in `chats`. [Verify a suspended contact](contacts.md#when-an-identity-changes). |
| Timer unknown or active | Turn off disappearing messages in Signal and ask Alex for a fresh text. The service needs to learn the timer before it can send. |
| Too much waiting | Read `sig-comm inbox` and check storage and connection warnings in `sudo sig-comm status`. |
| `unavailable` | Check status. If the clock is uncertain, correct the Mac's time and wait for Signal to confirm it. |
| Connection closed | Check for a service restart or a changed assignment. Reopen the command. If a send's outcome is unknown, check with the contact first. |

Exit status `0` means the command completed, `1` means refusal or failure, `2` means invalid
command syntax, and `3` means the service could not be reached or verified. Errors go to
standard error. After a refused line, `chat` continues and eventually exits with status `1`.
