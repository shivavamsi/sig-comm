# Trust commands

All commands need `sudo` and use the
[administrator control path](../../006-setup-privileges/contracts/admin-control.md).

| Command | Effect | Refused when |
| --- | --- | --- |
| `trust contact <account-id> --as <alias>` | Shows the account ID and safety number, asks for confirmation, then approves | The ID is not pending, the alias is used or the identity changed meanwhile |
| `trust contact <+number> --as <alias>` | Checks the number and explains that the contact must write first | Always leaves trust unchanged |
| `untrust <alias>` | Removes permission in both directions | The alias is unknown |
| `rename <alias> <new-alias>` | Changes the name only | See [026](../../026-rename-contact/spec.md) |
| `verify <alias>` | Shows the current safety number and ends the suspension after confirmation | The identity changed again before confirmation |
| `pending` | Lists account ID, last seen, count and the [number](../../029-show-sender-number/contracts/pending-numbers.md) when shared | Never |
| `list-contacts` | Lists contacts, state and account ID ([033](../../033-clarify-status-and-lists/contracts/operator-commands.md)) | Never |

- **Own account**: its chat, Signal's Note to Self, is listed by `pending` as your own account and approved
  by the same commands, with no safety number. `untrust` removes that chat only and `verify` is refused
  ([032](../../032-note-to-self/contracts/note-to-self.md)).
- **Number**: `+` followed by at most 15 ASCII digits, the first from 1 to 9. Spaces, hyphens, parentheses and
  other characters are refused.
- **Account ID**: Lowercase UUID with hyphens.
- **Alias**: 1 to 32 lowercase letters, digits, hyphens or underscores. Unique across contacts and groups.
- An existing suspension remains after a new approval. The command then points to `verify`.
- Output replaces control characters with a visible form.
