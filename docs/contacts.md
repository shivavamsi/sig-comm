# Approve and manage contacts

[Link the dedicated phone](account.md#link) first. Approval lets you assign a Signal conversation
to an app. Assignment chooses which apps may listen. Both steps are required.

## Approve a contact

1. Ask the contact to send a short direct text such as `hello` to the dedicated account.
   Leave disappearing messages off. sig-comm records the sender's account ID and discards the text.
2. On the Mac, list senders waiting for approval.

   ```sh
   sudo sig-comm pending
   ```

   The first value is the sender's Signal account ID. If several people are listed,
   [check which ID belongs to your contact](#how-do-i-know-which-id-is-sams) before approving anyone.

   ```text
   5b0c9a52-0000-4000-8000-000000000001  1 message, last 12 s ago
   ```

   If nobody appears, check `sig-comm status` for a connected account, confirm the
   recipient on the phone and ask for a fresh text. Already approved contacts appear in
   `sudo sig-comm list-contacts` instead.

3. Replace the example ID below with the one from **your** pending list. Choose a short
   local name, also called an alias. Use `alex` for the terminal walkthrough or `sam` for
   the app walkthrough. A name uses 1–32 lowercase letters, digits, hyphens or underscores.

   ```sh
   sudo sig-comm trust contact 5b0c9a52-0000-4000-8000-000000000001 --as alex
   ```

4. The command shows the account ID, the alias **you chose** and a safety number before it
   asks for confirmation. Compare the safety number with your contact over a separate
   trusted channel. The software allows first approval without this check. If you are unsure,
   cancel with Ctrl-C. Type `yes` only for the intended account.
5. Look for `alex is trusted.` and confirm the alias with `sudo sig-comm list-contacts`. If it says
   `suspended`, [verify the new identity](#when-an-identity-changes) before continuing.

Approval is immediate. [Assign the chat to an app](#give-a-chat-to-an-app) and open a listener before asking for
the next message. Earlier texts will never appear in the app.

### How do I know which ID is Sam's?

`pending` shows the account ID, message count, time since the last message and, when the sender shares
it, their phone number. It shows no message text or name. The key to a sender's profile is inside their message, which sig-comm
does not open before approval. You can look for the message request in Signal on the linked account's
**phone**. Anyone can choose that display name. Check the safety number to confirm the sender.

1. Contact Sam in person or call a number you already know. Run `sudo sig-comm pending`,
   ask Sam to send one short text now, then run it again. Look for a new ID or an increased
   count. Timing alone cannot establish who sent it.
2. Show the safety number for that ID. This approves nobody.

   ```sh
   sudo sig-comm pending 5b0c9a52-0000-4000-8000-000000000001
   ```

3. Ask Sam to open the chat with your dedicated account, tap the chat header and select
   [View Safety Number](https://support.signal.org/hc/en-us/articles/360007060632-What-is-a-safety-number-and-why-do-I-see-that-it-changed).
   Signal may require an accepted message request first. Compare all the digits over
   the separate call or in person.
4. If every digit matches, approve that ID with the `trust contact` command in step 3 above.
   If a digit differs or you cannot check, approve nobody. Approving the request on the phone
   and granting access to a sig-comm app are separate decisions.

A number is marked `(last checked message)`. It comes from the certificate Signal's server signs for the
sender, never from message text. `number not shared or unavailable` means the last message looked at
carried none: Signal hides numbers by default, and you cannot tell from this which setting the sender
chose. Usernames cannot be shown. A number helps you recognize someone; compare the safety number before
you trust them.

### Can I use a phone number?

Use the account ID from `pending`. sig-comm cannot approve someone by phone number.
If you supply a number in international format (`+`, country code and digits), the command
explains how to use `pending`. Your shell may keep the number in its history.
Signal lets people [hide their phone number](https://support.signal.org/hc/en-us/articles/6712070553754-Phone-Number-Privacy-and-Usernames).

## Note to Self

Signal's Note to Self is your account's chat with itself. Approve it to use your own notes from an app or
the terminal.

1. Write any note on your phone or another linked device.
2. `sudo sig-comm pending` lists it as `your own account (Note to Self)`. The text of that note is dropped.
3. `sudo sig-comm trust contact <account ID> --as notes`, with the ID shown. There is no safety number,
   because both ends are your account.
4. [Give `notes` to an app](#give-a-chat-to-an-app), such as `terminal`, and reload.
5. Turn disappearing messages off in Note to Self and write a new note. Until that note arrives, sending
   to `notes` is refused with `timer_unknown`.

Apps with `notes` then get what you write there, unless their `receive_own_messages` is `false`. What they
send appears in Note to Self and never comes back to them. Anyone who can write on your account, from the
phone or any linked device, can give text to those apps.

`sudo sig-comm untrust notes` removes this chat only. Your other chats and groups are not touched.
Linking again needs a new approval.

## Review and remove

- `sudo sig-comm list-contacts` shows each contact, their account ID and whether they are suspended.
- To revoke Alex's access, run `sudo sig-comm untrust alex`. This immediately discards waiting
  messages and stops pending sends for Alex. Remove `alex` from every `chats` list before
  the next reload. A new message from Alex will appear in `pending`. Revoking access does
  not clear a suspension.

## Rename a contact

`sudo sig-comm rename <name> <new name>` keeps the approval, the safety number, a suspension, the sessions,
waiting messages and queued sends. Apps and scripts that send by name must use the new one.

If the [settings file](../specs/006-setup-privileges/contracts/settings-file.md) gives an app the contact:

1. Write both names in every assigned app's list, such as `chats = ["alex", "alexa"]`. Do not reload yet.
2. Run `sudo sig-comm rename alex alexa`.
3. Remove the old name from every list and run `sudo sig-comm reload`.

Both names have to be there because a restart reads the file again. A restart that finds no contact with a
listed name takes the chat from its app and discards what waits for it. The command refuses a rename that
could run into this.

## Give a chat to an app

Several apps can share a chat. An app runs under the account you name. Your
own login works, and several apps may share it. [Terminal messaging](terminal.md#set-it-up) says what that
means for safety.

To share a chat, list the same alias in each app’s settings and reload. Start the
listeners before asking for a fresh text. [See an example](../README.md#who-gets-each-message).

- [Set up Terminal](terminal.md#set-it-up) to read and reply yourself.
- [Connect an application](app-guide.md) to receive messages in your own software.

### Move a chat between apps

1. Stop new activity and let the old app finish its work. For the terminal, close any
   open chat or listener, then run `sig-comm inbox`.
2. Run `sudo nano "/Library/Application Support/sig-comm/settings.toml"`. Remove the alias
   from the old app's `chats` list and add it to the new app's list in the same edit.
   Use `chats = []` if the old app has no other chats. Save with Ctrl-O, Return, then Ctrl-X.
3. Run `sudo sig-comm reload`. Read any discard warning before confirming. Check
   `sudo sig-comm status` and connect the new app before testing with a fresh message.

**Moving a chat can discard waiting texts and stop queued sends.** The new app receives only
messages sent after assignment. sig-comm discards older messages still waiting at Signal.

Removing a contact takes the chat from every assigned app, and approving the contact again
does not give it back until you reload. At a start, sig-comm leaves out a chat whose contact is not trusted
and an app whose account has changed. A reload refuses the file instead, and nothing changes.

Removing an app, or giving it another account, discards what it has not taken over. `sudo sig-comm reload`
shows how many events that is and asks you to type `yes`. A restart discards nothing: until you agree, a
removed app keeps its chats, also when the file names them for another app.

`reload` and `untrust` take effect before they return. They say how many waiting messages they discarded, how
many sends they stopped, and which sends Signal may already have taken. What an app has read and what Signal
has taken cannot be recalled. Removing a contact does not remove them from a Signal group. What they write
there stops reaching apps, and sending to that [group](groups.md) pauses until you confirm its members.

## What arrives from a contact

sig-comm keeps plain text messages for your apps: up to 64 KiB each, and 20 a minute from each contact.
Quotes, mentions and link previews are dropped from such a message and the text stays. Everything else is
dropped and counted, without its sender or content: files, reactions, edits, deletions, disappearing
messages and long texts. Messages in a [group](groups.md) you have not approved are dropped too. Signal's apps send a text over 2 KiB as a file, so sig-comm drops it.

The limit of 20 a minute is `sender_messages_per_minute` in the settings file.

For every eligible text, sig-comm checks [who is listening](../README.md#who-gets-each-message).
It counts `unassigned` when no app has the chat and `no_listener` when no assigned app
is listening. Neither case saves the text. Each listener has a share of the queue for
events it still needs to acknowledge. When one connected app's share fills up, messages
for that shared chat wait at Signal for all its listeners. Check `sudo sig-comm status`
for counters and storage warnings.

## When an identity changes

Each Signal account has an identity key, and the safety number is made from it. The key changes when the
person reinstalls Signal or moves to a new phone. It also changes when someone else takes over their account.

sig-comm then suspends the contact and drops what they write. `list-contacts` shows the suspension. A group member who
is not a contact is suspended the same way and is verified by account ID, as `list-groups` shows it. To resume:

1. Run `sudo sig-comm verify alex`, replacing `alex` with the suspended contact's alias.
2. Compare the safety number with the one on your contact's phone, in person or in a call. Do not compare it
   over Signal: whoever holds the new key controls that chat.
3. Type `yes` only if the numbers are the same.

The command refuses if the identity changed again while you were comparing. You can also run `verify` at any
time: it shows the current safety number and suspends the contact if the identity is no longer the approved
one.

Nothing else ends a suspension: not removing and approving the contact again, a restart or linking again.

## What happens to everyone else

sig-comm records who wrote and when, then tells Signal's server it has the message. It sends no reply, receipt
or typing indicator. Signal's server itself marks a message as delivered when its sender did not hide who they
are.

## Limits

- 500 contacts.
- 100 people and groups waiting in `pending`. The one written by longest ago makes room.
- 60 messages from strangers are looked at in any minute. The rest are dropped without being listed.
- When storage is full, strangers are dropped without being listed and approvals are refused.

If a suspension cannot be saved, sig-comm handles no messages until it can. `sig-comm status` says so.
