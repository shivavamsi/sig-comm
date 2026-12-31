# Data Model: Own Messages

Keep the existing saved message fields. Separate author, destination and transport origin while reading.

| Value | Meaning |
| --- | --- |
| Authenticated source ACI/device | Who encrypted the sync copy; compare with the persisted linked account/device. |
| Own sent context in `Reading` | Direct destination ACI when applicable and original sent timestamp; group context remains separate. |
| Ordinary content meaning | Reuse text/discard/control and timer rules for the nested message. |
| `IncomingEvent.sender` | Actual author ACI, including the account owner. |
| `IncomingEvent.chat` | Direct destination ACI or approved group's ChatId. |
| App setting `receive_own_messages` | Boolean default `true`, separately for each configured app. |
| Published `is_own` | Derived boolean, `sender == active linked account`; never supplied by an app. |

Replace the timer-only `Meaning::SentByUs` handling with an ordinary content meaning and own sent context.
The reader must distinguish a missing/invalid direct destination from a valid group message. Reject
recipient-update copies and inconsistent required timestamps. Keep the original message timestamp for
the event; do not overwrite it with the sync envelope's transport time.

Record version 3 already stores the chat independently of the author. The index does too. Preserve their
bytes and old readers. Rename comments/constants that incorrectly equate separate chat IDs with groups.
Resolve chat kind and approval through the existing contact/group records, not through sender equality.
No stored origin flag, echo ledger, schema migration or new collection is needed.

Intake checks destination approval and suspension before saving own direct text. Replay and withdrawal
repeat those checks against the destination, including an unsaved denial. Group hearing and membership
rules remain unchanged. Suspension discards affected pending text; verification never replays it.

Select online, assigned recipients with the setting enabled. Each receives its existing independent event
ID referencing the shared body. Disabling the setting retires only that app's outstanding own copies with
existing `withdrawn` accounting; retain other copies, incoming text and send results. A failed reload keeps
the previous valid setting. Enabling creates no history and does not rotate scope or assignment IDs.

Publish the effective flag with each admitted app in the daemon directory. Check it again at the socket
for an own event selected before reload. Cancel the write on disable and close the stream if any bytes
were written. Commit retirement and counts before reporting success. Prevent an old selection from
surviving a rapid disable and re-enable. Keep other events available on reconnect.
