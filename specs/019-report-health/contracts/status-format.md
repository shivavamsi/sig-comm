# Status format

`sig-comm status` prints one fact on each line and then the warnings with their next steps.

| Fact | Configured user | Root |
| --- | --- | --- |
| Ready or blocked, reasons and next steps | Yes | Yes |
| Connection state and since when | Yes | Yes |
| Versions, libsignal release date | Yes | Yes |
| Start time, previous exit reason, restarts in 24 hours | Yes | Yes |
| Waiting events, bytes, unfinished parts and oldest age | Own apps | All apps |
| Discards by reason and repair failures | Own apps | All apps |
| Storage use, limit and reserve | Pressure warning only | Yes |
| Blocked chat count | Own apps | All apps |
| Pending sender count | No | Yes |
| Queue use of each app by app name | No | Yes |
| Texts, account IDs, group IDs, numbers and aliases | No | No |

A fact that cannot be read is shown as `unknown`. Root uses `sudo sig-comm list-contacts` and
`sudo sig-comm list-groups` for identities.
An account with apps gets the facts of each of them, the same through either socket. Only root sees
totals. Administrators with no app see service facts only. If settings cannot be verified, only root may
inspect the fault.
During an unfinished upgrade root sees `upgrade_held` and `sudo sig-comm upgrade --recover`.
If the last evicted start falls within the last 24 hours, show the restart count as `unknown`.

## Warnings

| Name | Appears when | Next step shown |
| --- | --- | --- |
| `not_linked` | No active account | Run `sudo sig-comm link` |
| `unlinked_by_phone` | Signal refused this device | Relink |
| `settings_invalid` | The settings file is refused | Correct the named entry and reload |
| `data_unavailable` | Data cannot be opened | See the recovery guide. Nothing was erased |
| `disconnected_5_minutes` | Five awake minutes without a connection | Check the network |
| `app_expired` | Signal refuses this version | Upgrade |
| `libsignal_over_30_days` | The pinned release is older than 30 days | Review a newer release |
| `disk_encryption_off`, `disk_encryption_unknown` | Protection is off or cannot be checked | Turn on FileVault or check it |
| `storage_nearly_full`, `incoming_paused` | 80% used, or messages wait for space | Read waiting events or raise the budget |
| `challenge_required` | Signal asks for operator action | Follow Signal’s instructions, then confirm one attempt with `sudo sig-comm reload` |
| `maintenance_overdue` | Keys were not renewed in time | Check the connection |
| `clock_uncertain` | The clock cannot be trusted | Correct the system time |
| `shared_interruption` | Receiving is paused for all apps | Free space or wait |
