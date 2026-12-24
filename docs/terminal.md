# Terminal messaging

`sig-comm` can send and read Signal messages from the terminal. It does so as an app named `terminal`, with
only the chats the settings give it.

## Set it up

1. In the [settings file](../specs/006-setup-privileges/contracts/settings-file.md), add `[apps.terminal]`
   with your `user_id` (`id -u` prints it) and the `chats` it may use. Your own login works, also when it may
   administer the Mac. Other apps may use it too.
2. Run `sudo sig-comm reload`.

Then run the commands yourself, for example `sig-comm chat alex`.

Know what sharing your login means:

- Any program running as you can read and send in these chats, under the name of any app set up for your
  login. It does not need `terminal` to be running.
- It cannot read the Signal keys or change trusted contacts without `sudo`. If you may administer the Mac,
  `sudo` remembers your password for 5 minutes in the window you typed it in, and a program started there can
  use it. `sudo -k` makes it forget at once.
- To keep an app apart, give it an account of its own and run it as that: `sudo -u <account> <command>`.

## Commands

| Command | What it does | It ends |
| --- | --- | --- |
| `sig-comm send <chat> [text]` | Queues one text and prints `queued <send-id>`. Without `text` it reads standard input | After acceptance |
| `sig-comm inbox` | Shows the waiting messages and results | When all are shown, also when none wait |
| `sig-comm listen` | Shows what waits, then what arrives | On Ctrl-C |
| `sig-comm chat <chat>` | Shows one chat and sends each line you type to it | On `/quit`, end of input or Ctrl-C |

```text
[alex] 2026-12-21 09:14:02 alex: Is the build done?
[alex] 2026-12-21 08:01:10 alex (delayed): Good morning
sent s-91c2 (1 of 1 parts)
unknown s-91c3 (0 of 2 parts, uncertain). It may have been sent. It was not repeated.
```

- Times are in the computer's time zone and are what the sender's device states. Nothing proves them.
- `queued` means sig-comm has saved the text. `sent` comes later, when Signal has taken it.
- A message's later lines are indented. Control and direction-changing characters show as codes such as
  `\u{1b}`. Nothing you receive is run or read as a command, also not a text that says `/quit`.
- One text or line holds at most 10,240 bytes.
- Only one of these commands can run at a time. A second one is refused.

## What is kept

sig-comm writes no transcript. Other things may keep your messages:

- Your shell keeps the commands you type, so a text given to `send` lands in its history. Pipe the text in, or
  use `chat`.
- The terminal keeps what was shown in its scrollback until you clear it.
- What you redirect or pipe elsewhere is kept there.

A message or result is taken over only after it was written out. If the command stops in between, you see it
again. What a pipe or file has accepted counts as written.

## Scripts that only send

`send` leaves results waiting. Run `sig-comm inbox` regularly to clear them. After too many, `send` is refused.

## When it fails

| Exit status | Meaning |
| --- | --- |
| 0 | Completed |
| 1 | Refused or failed. The reason is on standard error |
| 2 | The command was written wrongly |
| 3 | The daemon cannot be reached or verified |

`chat` goes on after a line that was refused and ends with status 1. A command ends with a failure when the
administrator takes its chat away or the daemon stops. When `send`
says the outcome is unknown, the text may have been sent: check with the recipient before you send it again.
