# Contract: Contact Lists, Group Lists and Status

The administrator CLI exposes:

```sh
sudo sig-comm list-contacts
sudo sig-comm list-groups
```

`list` is an unknown CLI command and has no alias. Root authorization and local control peer checks stay
unchanged. Both replacement commands work from stored state without contacting Signal, including while
the daemon is held for upgrade.

`list-contacts` shows only approved contacts, each with alias, full ACI and suspension. A suspended contact
keeps the hint `sudo sig-comm verify <alias>`. If empty, say `No contacts are trusted.`

`list-groups` shows approved groups, each with alias, full group ID, member count and state. A paused group
keeps `sudo sig-comm confirm-group <alias>`; a left group keeps `sudo sig-comm untrust <alias>`. Then show
suspended members who are not contacts, using the full ACI and `sudo sig-comm verify <account-id>`.
If there are no group rows, say `No groups are trusted.` and still show any group-only suspensions.

Keep the internal root-only control `List` request and existing response fields. Split the CLI projections
without offering a public command alias. This design does not expand control or app privileges.
All displayed values remain escaped, with no message text.

Status prints `Restarts in the last 24 hours` for the existing count. The status JSON field, calculation and
user scoping stay unchanged.

The daemon's hints for an unknown name and for an account that is not suspended can concern a contact or a group
member. Both say ``Check `sudo sig-comm list-contacts` and `sudo sig-comm list-groups`.``

Current CLI help, repair hints, README and supported usage/command documents use the replacement names.
Historical clarification questions may name the removed command. Do not globally replace unrelated uses
of the word `list` or internal JSON/Rust names.

The account guide states the 30-day and 45-day rules in spec FR-004 and links
[Signal's guidance](https://support.signal.org/hc/en-us/articles/360007320551-Linked-Devices).
It must not promise primary-account activity from sig-comm uptime or automatic unlinking at 30 days.
