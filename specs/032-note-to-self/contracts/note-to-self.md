# Contract: Explicitly Approved Note to Self

An authenticated own-device note first appears in `sudo sig-comm pending`. Its row shows the full own ACI
and `your own account (Note to Self)`. Before approval the text is dropped, not counted as discarded and never replayed.
This entry never shows the number line from [029](../../029-show-sender-number/contracts/pending-numbers.md).

Approve and assign it as an ordinary contact:

```sh
sudo sig-comm trust contact <own-account-id> --as notes
```

Confirmation explicitly says this is the linked account's own chat. No safety-number comparison is asked.
The daemon uses its persisted local public identity and rechecks the active link at confirmation. Rename,
untrust and app-assignment use the usual syntax. `list-contacts` marks the entry as Note to Self; it is
not a group.

Extend administrator pending, inspection, approval and contact-list details with `is_this_account`, derived
by the daemon. For self inspection/approval, `safety_number` is `null` and CLI explains why. Non-self
responses keep their real safety number. The flag must never be accepted as an authorization input.
Refuse stale confirmation after a link or identity change. Phone-number trust input keeps directing the
operator to the pending ACI rather than resolving the number.

Assign `notes` through the existing administrator settings, using the actual login UID:

```toml
[apps.terminal]
user_id = 501
chats = ["notes"]
receive_own_messages = true
```

After reload, phone/other-device notes reach all enabled, assigned online listeners under
[030's contract](../../030-show-own-messages/contracts/own-messages.md). The event uses `chat_kind:direct`,
own ACI as both `chat_id` and `sender_id`, alias `notes`, `sender_alias:null` and `is_own:true`.
Disabled listeners receive no own notes. No listener means discard/count, not future delivery.

After approval, turn off disappearing messages on the phone and write a fresh note. Until the new
note establishes the timer, sending returns `timer_unknown`. An active timer blocks sends and delivery.

An app or terminal send targets `notes` and shares the global limit in OUT-7. Uncertain acceptance
returns `unknown` and requires a new decision from the app. The phone sees one Note to Self text; the daemon's own send creates no incoming event.

Relink does not preserve self approval. `untrust notes` removes only the note route, approval and waiting work.
It cannot block your account or change other chats. Diagnostics contain neither the note text nor account ID. Other devices of the account are trusted input sources only within this approval
and assignment boundary.
