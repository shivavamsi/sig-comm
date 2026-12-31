# Approve and use groups

[Link the dedicated phone](account.md#link) first. sig-comm reads and writes only the groups you approve,
under a short name you choose. It never creates, joins, leaves or changes a group.

> Group support has been tested against a simulated service. Real Signal testing is still open
> in the [validation record](validation.md#part-4-a-real-group). Use a test group first.

## Approve a group

1. Join the group on the linked account's phone. Leave disappearing messages off: while a timer is on,
   nothing from the group is delivered and nothing is sent to it.
2. Have a trusted contact write in the group, or write in it from the phone. sig-comm learns of a group only
   from such a message.
3. Find the group's ID.

   ```sh
   sudo sig-comm pending
   ```

   ```text
   group 3f9a1c5e7b2d4f608a1c3e5b7d9f0a2c4e6b8d0f1a3c5e7b9d1f3a5c7e9b0d2f  1 message, last 12 s ago
   ```

4. Approve it under a name that no contact or group has.

   ```sh
   sudo sig-comm trust group 3f9a1c5e7b2d4f608a1c3e5b7d9f0a2c4e6b8d0f1a3c5e7b9d1f3a5c7e9b0d2f --as crew
   ```

5. Read the title and every member, then type `yes`.
   **Everyone listed can reach the apps that have `crew`, and those apps can write to all of them.**
   People who join later can reach those apps too, without your approval. Sending pauses until you
   approve the new audience.
6. Add `crew` to the `chats` list of each app and run `sudo sig-comm reload`. See
   [Give a chat to an app](contacts.md#give-a-chat-to-an-app).
7. Start a listener, then ask a member for a new message. Earlier ones never reach an app.

## Read and reply

`sig-comm chat crew` works as it does for a contact. Each message names its sender by your name for them, or
by account ID when they are not a contact. A member who is not a contact gets no direct chat.

A reply goes to every member. The result reports how many members Signal accepted it for, such as
`sent s-91c2d3e4f5a64b7c8d9e0f1a2b3c4d5e (1 of 1 parts, 4 of 4 members)`. Do not send it again after
`partly_accepted` or `unknown`. Some members may already have it.

## When the group changes

| What happens | What sig-comm does | What you do |
| --- | --- | --- |
| Someone leaves | Nothing more from them reaches an app, and nothing more is sent to them | Nothing |
| Someone joins | Sending pauses and waiting sends are cancelled. Messages still arrive, the newcomer's included | Run `sudo sig-comm confirm-group crew`, read who joined and left, type `yes` |
| Something else changes, such as the title | The same pause, because sig-comm cannot rule out that someone left and joined again | The same |
| You remove a member from your contacts | What they write stops reaching apps, and sending pauses | The same. They stay in the group and read what is sent |
| A member's identity changes | What they write is dropped, and nothing is sent to any group they are in | Compare the safety number in person or in a call, then run `sudo sig-comm verify <name or account ID>` |
| Someone turns on disappearing messages | Nothing is delivered or sent | Turn them off in Signal |
| The account is removed from the group | `list-groups` shows `left` | Run `sudo sig-comm untrust crew` |

`sudo sig-comm list-groups` shows which groups are paused, and suspended members who are not contacts.
`sudo sig-comm list-contacts` shows suspended contacts. Cancelled sends are not sent again.

## Remove a group

`sudo sig-comm untrust crew` discards waiting messages and stops sends. The account stays in the group on your
phone. Remove `crew` from every `chats` list before the next reload. To give a group another name, remove it
and approve it again.

## When Signal cannot be asked

Nothing is sent to a group, and nothing from it reaches an app, while Signal does not say who is in it. After
a restart or an outage, `sig-comm inbox` and `sig-comm chat` can take up to 30 seconds longer to show what
waited, and leave the group's messages for a later run.

## Limits

- 20 approved groups with up to 100 members each. A larger group cannot be approved.
- 20 messages a minute from each member, counted together with their direct messages.
- Each part of a reply counts as one of the 30 sending attempts a minute, however many members there are.
