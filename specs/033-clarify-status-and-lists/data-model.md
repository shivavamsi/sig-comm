# Data Model: Separate List Views

No persistent data or status fields change. Project the existing root-only `ContactList` snapshot into
two CLI views.

| View | Existing fields |
| --- | --- |
| Contacts | Alias, full account ID and suspension, with verification instructions. |
| Groups | Alias, group ID, member count, paused/left state and corresponding repair instruction. |
| Group-only suspensions | Existing suspended-member ACI list, shown in the group view with `verify <account-id>`. |
| Status | Existing `restarts_in_last_day` value; only the displayed label changes. |

Both views use the existing `Request::List` control snapshot. No new request type, collection, network
lookup, approval or route is introduced. The internal request is not a public CLI compatibility alias.
When 032 is installed, its derived self label appears only in the contact view.

Empty contact and group views have separate messages. Group-only suspended members must still appear when
the group rows are empty. Do not drop repair information when filtering the combined snapshot.
