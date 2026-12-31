# Group commands

They extend the [trust commands](../../009-setup-trust/contracts/trust-commands.md).

| Command | Effect | Refused when |
| --- | --- | --- |
| `trust group <group-id> --as <alias>` | Shows title, group ID and every member, then approves after confirmation | Membership is not confirmed, the account is not a member, more than 100 members, or membership changed during the question |
| `untrust <alias>` | Removes permission for the group. Does not leave it on Signal | The alias is unknown |
| `verify <account-id>` | Shows the safety number of a suspended member and ends the suspension after confirmation | The person is not suspended, is a contact (use the alias) or changed again |
| `pending` | Also lists groups and invitations by ID | Never |
| `list-groups` | Lists groups, member count, and suspended members who are not contacts, by account ID ([033](../../033-clarify-status-and-lists/contracts/operator-commands.md)) | Never |

- Members are shown by account ID, with the alias of known contacts.
- Titles are shown as cleaned, untrusted text and grant nothing.
- `verify` never creates a contact, a direct chat or an audience approval.
- Approval covers receiving. Sending also requires the approved audience from
  [`confirm-group`](../../025-send-to-groups/contracts/confirm-group.md). The first approval includes the
  audience shown.
