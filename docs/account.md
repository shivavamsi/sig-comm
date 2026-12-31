# The Signal account

sig-comm works as a linked device of one Signal account that you keep for it. The account stays registered
on its phone, and the phone decides which devices are linked.

## Before you link

- Register Signal on a phone with the account that sig-comm will use. Do not use your personal account:
  whoever controls the daemon's computer can read what that account receives.
- Update Signal on the phone.
- [Install the service](install.md#install) and run `sig-comm status`. Continue if it
  says `This Mac is not linked to a Signal account.` If the Mac is already linked, [read what relinking changes](#link-again)
  before you run `link` again.

## Link

On the Mac, open a private Terminal window. Stop screen sharing before you display the code.

```bash
sudo sig-comm link
```

1. A QR code appears in the terminal. It is replaced every 45 seconds, and the attempt ends after
   5 minutes. The command refuses to write it to a file or a pipe. Use a window at least 55 columns wide and
   30 lines tall, or make the text smaller.
2. On the phone with the dedicated account, open Signal → Settings → Linked devices.
   Choose the option to link a new device, scan the current code on the Mac and confirm on the phone.
3. Compare the phone number and account ID on the terminal with the account you meant. Type `yes`.
4. Wait for `Linked to` and the phone number. Run `sig-comm status`. Look for
   `Connection: connected` before asking your contact to write.

Anyone who can see the code while it is on offer can answer it with their own account. The comparison in
step 3 is what stops that.

Press Ctrl-C to cancel before you type `yes`. After that, the daemon finishes the link even if the command
ends.

sig-comm sends Signal no device name. Next, [approve your first contact](contacts.md#approve-a-contact).
Linking alone gives no contact access to an app.

## If linking stops after `yes`

Signal can add the device although sig-comm never saves the link. This happens when the reply is lost, or
the daemon stops at that moment. The command says so when it can.

1. Run `sig-comm status`.
2. If the link failed, check Linked devices on the phone. Remove only the unused device
   you can identify as belonging to this attempt.
3. Link again if the status asks for it.

## Keep the account usable

- Open Signal on the phone at least once every 30 days. If you don't, linked devices show a warning, and
  continued inactivity can lead to the account being deleted. sig-comm being connected does not replace
  opening Signal on the phone.
- Linked devices are also unlinked "after 45 days of inactivity". Signal does not say whose inactivity counts.
  Both rules are on [Signal's page](https://support.signal.org/hc/en-us/articles/360007320551-Linked-Devices),
  checked on 2026-12-30.
- Keep the daemon's computer on and online. Signal keeps undelivered messages for a limited time, up to
  45 days, and in limited amounts.
- Messages sent during a long absence may never arrive. Neither limit above guarantees redelivery.

Every device linked to the account can write as you. What they write reaches your apps in the chats you
assigned to them, including [Note to Self](contacts.md#note-to-self) once you approve it.

## What linking changes on the account

Signal turns on some account features only when every linked device supports them. sig-comm claims no such
feature, so the account may not offer them while sig-comm is linked. In Signal's server they are named
`optionalPhoneNumber`, `replyPrivately`, `contactDelete` and `adminRemoveAndDelete`. Removing sig-comm from
Linked devices ends this.

## If the phone removes sig-comm

Sending and receiving stop, also after a restart. `sig-comm status` asks you to link again.

## Link again

Check `sig-comm status` first. If you intend to replace the link, run `sudo sig-comm link`.
Before it shows a code, it lists what the current link holds.

- approved contacts and groups
- messages still waiting for an app
- sends without a final result

The following changes take effect only when the new link is complete.

- Old messages and sends are not delivered or sent again. A send without a result ends as `failed`, or as
  `unknown` when it may already have reached Signal.
- Contacts and groups need your approval again.
- A contact whose identity changed and was never verified stays blocked when you link the same account
  again. This does not carry over to a different account.

After relinking, approve contacts again, check the aliases in `settings.toml`, then run
`sudo sig-comm reload`. Reconnect your apps so they get the new link's [scope ID](app-protocol.md#start).
