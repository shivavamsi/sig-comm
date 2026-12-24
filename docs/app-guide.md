# Writing an app for sig-comm

[The app protocol](app-protocol.md) lists every line. This page says what your app has to do with them.

## One connection

1. Connect to `sig-comm.sock` as the account that the settings name for your app.
2. Send `hello`. With `chat`, the connection is for that chat only.
3. Read everything that waited, up to `replay_end`. Messages of one chat come in the order they were saved.
4. Keep reading. New messages and send results follow.

An app has one connection at a time. Read while you write: sig-comm closes a connection that takes none of
its output for 30 seconds.

## Take each event over

An event stays with sig-comm until you send `ack` with its `event_id`. Until then it comes again on every new
connection.

1. Save the event, or what you decided to do about it.
2. Act on it.
3. Send `ack`. The answer means that sig-comm has deleted the text.

**Know the IDs you have seen.** A connection can drop between your action and your `ack`, and the same event
then comes again. Check the `event_id` before acting. Sending `ack` again is harmless for 24 hours, among the
last 10,000 events. After that the answer is `unknown_event`.

## Old messages

`delayed` is true when the message is more than five minutes old, by the time the sender states or by the time
it reached this computer, when either time is missing or in the future, and while this computer's clock is in
doubt. It is judged anew each time the message is written to you.

**`delayed: false` does not prove that a message is fresh.** `sent_at_ms` is what the sender's device says,
and a sender or a faulty clock can say anything. Do not let either one authorise an action. If an action must
not run late or twice, ask the sender to confirm it, with a code or a phrase that you accept once.

## Send

1. Make a `client_id` that you never use again, and save it with the request and the `scope_id` before you
   send.
2. Send `send`. The answer is a `send_id`: sig-comm has saved the text, and Signal has not yet taken it.
3. Wait for the `delivery` event with that `send_id`, and `ack` it. Every accepted send gets exactly one.

**No answer?** Send the same request again with the same `client_id` and `scope_id`, within 24 hours. It
cannot send twice. If `hello` now gives another `scope_id`, stop: the old request can no longer be asked
about.

**`outcome: "unknown"`** means that the message may have been sent. sig-comm will not repeat it. Sending
again under a new `client_id` may show it twice to the reader.

`capacity` means that nothing was accepted. Wait and try again. sig-comm hands Signal 30 messages a minute
for all apps together, so a long list of sends takes a while.

To quote, give `quote_id` the `event_id` of a message of the same chat that you have not yet acknowledged,
and send before you `ack` it. sig-comm keeps who wrote it and when, not its text.

## When the administrator changes trust or chats

If your app loses a chat, sig-comm closes your connection, and may close it in the middle of a line. Drop an
unfinished line and connect again.

- Messages of that chat that you had not acknowledged are deleted. They do not come back if you get the chat
  again.
- Your waiting sends to it end as `failed` with `access_removed` or `identity_changed`, or as `unknown` if
  Signal may already have them. The result still comes to you.

**What was handed over cannot be recalled.** A message your app has read, and a text Signal has taken, stay
where they are.

## When the service degrades

Watch for `health` notifications. While `ready` is false or `connection` is not `connected`, nothing arrives
and what you send waits. `warnings` says why, under names meant for your operator. `blocked_chats` names each
of your chats that cannot be sent to now, and why. A later notification says when it is over.

## What a message may do

sig-comm tells you who wrote (`sender_id`) and in which chat (`chat_id`), as Signal authenticated them. A name
or a quote inside the text proves nothing. Decide what a message may do from those two, and treat its text as
input from outside.
