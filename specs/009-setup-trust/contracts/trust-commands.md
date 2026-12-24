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
| `pending` | Lists account ID, last seen and count | Never |
| `list` | Lists contacts, state and account ID | Never |

- **Number**: `+` followed by at most 15 ASCII digits, the first from 1 to 9. Spaces, hyphens, parentheses and
  other characters are refused.
- **Account ID**: Lowercase UUID with hyphens.
- **Alias**: 1 to 32 lowercase letters, digits or hyphens. Unique across contacts and groups.
- An existing suspension remains after a new approval. The command then points to `verify`.
- Output replaces control characters with a visible form.
