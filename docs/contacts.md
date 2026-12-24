# Contacts

Nobody can talk with your apps until you approve them. sig-comm knows a contact only by their Signal
account ID. A profile name or a phone number gives nobody access.

Every command here needs `sudo`, and a [linked](account.md) daemon.

## Approve a contact

1. Ask the contact to send a message to the sig-comm account. Tell them it will not reach anything: sig-comm
   keeps no text from people you have not approved.
2. Run `sudo sig-comm pending`. It lists who wrote: account ID, how many messages and how long ago.
3. Run `sudo sig-comm trust contact <account ID> --as <name>`. A name is 1 to 32 lowercase letters, digits or
   hyphens.
4. The command shows the account's safety number. Compare it with the one on your contact's phone if you can.
5. Type `yes`.

Trust starts at once. What the contact wrote earlier is not delivered later.

Comparing the number is optional here. It is also the only check that the account ID belongs to the person you
mean: if you approve the wrong account, sig-comm cannot tell.

### A phone number

`sudo sig-comm trust contact +14155550123 --as alex` trusts nobody. Signal's software cannot find an account
by its number, so the command tells you to follow the steps above. It accepts a number only as `+`, the
country code and the remaining digits. The number stays in your shell history.

## Review and remove

- `sudo sig-comm list` shows each contact, their account ID and whether they are suspended.
- `sudo sig-comm untrust <name>` removes a contact at once. If they write again, they appear in `pending`.
  Removing a contact does not end a suspension.

## Rename a contact

`sudo sig-comm rename <name> <new name>` keeps the approval, the safety number, a suspension, the sessions,
waiting messages and queued sends. Apps and scripts that send by name must use the new one.

If the [settings file](../specs/006-setup-privileges/contracts/settings-file.md) gives an app the contact:

1. Write both names in that app's list, such as `chats = ["alex", "alexa"]`. Do not reload yet.
2. Run `sudo sig-comm rename alex alexa`.
3. Remove the old name from the list and run `sudo sig-comm reload`.

Both names have to be there because a restart reads the file again. A restart that finds no contact with a
listed name takes the chat from its app and discards what waits for it. The command refuses a rename that
could run into this.

## Give a chat to an app

A contact's texts are kept only while one app has their chat. An app runs under the account you name. Your
own login works, and several apps may share it. [Terminal messaging](terminal.md#set-it-up) says what that
means for safety.

1. Approve the contact, as above.
2. In the [settings file](../specs/006-setup-privileges/contracts/settings-file.md), add the app with its
   account's user ID (`id -u <account>` prints it) and the contact's name:

   ```toml
   [apps.agent]
   user_id = 501
   chats = ["alex"]
   ```

3. Run `sudo sig-comm reload`.

A chat belongs to one app. Removing a contact takes the chat from its app, and approving the contact again
does not give it back until you reload. At a start, sig-comm leaves out a chat whose contact is not trusted
and an app whose account has changed. A reload refuses the file instead, and nothing changes.

Removing an app, or giving it another account, discards what it has not taken over. `sudo sig-comm reload`
shows how many events that is and asks you to type `yes`. A restart discards nothing: until you agree, a
removed app keeps its chats, also when the file names them for another app.

`reload` and `untrust` take effect before they return. They say how many waiting messages they discarded, how
many sends they stopped, and which sends Signal may already have taken. What an app has read and what Signal
has taken cannot be recalled. Removing a contact does not remove them from a Signal group.

## What arrives from a contact

sig-comm keeps plain text messages for your apps: up to 64 KiB each, and 20 a minute from each contact.
Quotes, mentions and link previews are dropped from such a message and the text stays. Everything else is
dropped and counted, without its sender or content: files, reactions, edits, deletions, group messages,
disappearing messages and long texts. Signal's apps send a text over 2 KiB as a file, so sig-comm drops it.

The limit of 20 a minute is `sender_messages_per_minute` in the settings file.

A text for a chat that no app has is counted and discarded. A text for an app waits in the data folder until
the app takes it over. Each app has a share of the room. When its share is full, its messages wait at Signal;
when too many wait there, or storage is full, sig-comm stops receiving for everyone. `sudo sig-comm status`
says so. Removing a contact drops what waits from them.

## When an identity changes

Each Signal account has an identity key, and the safety number is made from it. The key changes when the
person reinstalls Signal or moves to a new phone. It also changes when someone else takes over their account.

sig-comm then suspends the contact and drops what they write. `list` shows the suspension. To resume:

1. Run `sudo sig-comm verify <name>`.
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
- 100 people waiting in `pending`. The one who wrote longest ago makes room.
- 60 messages from strangers are looked at in any minute. The rest are dropped without being listed.
- When storage is full, strangers are dropped without being listed and approvals are refused.

If a suspension cannot be saved, sig-comm handles no messages until it can. `sudo sig-comm status` says so.
