# Data Model: Pending Sender Numbers

Extend the existing pending sender, not its authorization identity.

| Entity | Field | Rule |
| --- | --- | --- |
| `FromDevice` | `phone_number: Option<PhoneNumber>` | Populate only after certificate validation; unsealed, absent or invalid means `None`. |
| `PendingSender` | `phone_number: Option<PhoneNumber>` | The last checked message replaces or clears it. Skipped checks leave the entry unchanged. |
| Administrator pending/inspection result | `phone_number: string or null` | Display hint only; never an app field. |

`PhoneNumber` accepts `+` and 1–15 ASCII digits with a nonzero first digit. Its existing Debug redacts the
value. Update its stale comment that says a number is never kept. The pending sender's ACI remains its key.

Write pending-sender record version 2 as version, recency, last-seen time, count, then a bounded optional
number. Define the presence/length encoding explicitly in the storage test. Version 1 decodes to `None`.
Reject unknown versions, truncated records and malformed stored numbers without reinitializing data.
Do not change the contact-record version constant or the database layout.

The current shared 100-entry pending eviction applies. Approval, eviction and unlink delete the number
with its record. Never transfer it to an approved contact record. A duplicate envelope does not restore an
older number. The entry and its number are saved together. Full storage behaves as today (spec, Failure and
restart). Inspection reads the current pending entry again after identity lookup and changes no state.

Use the existing upgrade snapshot and held-traffic rules. An older binary may refuse version 2; rollback
after new traffic must never restore old protocol state.
