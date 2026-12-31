# Data Model: Note to Self

Represent the self chat with ordinary link-scoped records.

| Value | Representation |
| --- | --- |
| Self account | Active link's authenticated ACI, never a phone-number match. |
| Pending note | Existing `PendingSender` keyed by that ACI; no text retained. |
| Approval | Existing `Contact` with own ACI, unique alias, local public identity and approval ID. |
| Assignment | Existing per-app route to the self contact's ChatId. |
| Timer | Learn the direct-chat timer from a new note after approval. Unknown or active blocks sends. |
| Input | Existing own-message event from 030, governed by each app's setting. |
| Output | Existing durable send/part/result records; one sent-sync payload is the primary submission. |

Derive self labels and `is_this_account` from the active link. Do not store a special alias, global self
trust or a second contact kind. Every self record remains bound to the link; relinking requires approval
again even if the new account uses the same phone number or alias.

Before approval, decrypt only the already-authenticated own-device sync. In one `LinkChange`, record the
bounded pending entry, protocol changes and remembered delivery. Delete its body and leave the discard counts unchanged.
Approval grants no replay. Reuse pending eviction and format handling from 029 when both are installed.

Approval confirmation binds the own ACI, active link and local public identity. For self only, safety
number is absent and the response explicitly identifies the own account. Non-self comparisons remain.
On removal, match the active ACI and withdraw by the Note to Self chat ID only. Keep the account's
sessions, group permissions and other chats' queued events. A sender-wide withdrawal would also
delete your messages to other people.

Self send attempts use the ordinary primary-send commit and outcome states. The payload goes to other
own devices and excludes the daemon's device. After acceptance do not enqueue a second sent copy. Handle lookup failures, uncertain acceptance and failed commits through the existing send states.
