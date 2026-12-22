# Confirm a changed group

`sudo sig-comm confirm-group <alias>`

1. The daemon requests the current membership from Signal.
2. Show the full current audience, blocked members and known changes. Flag any unexplained revision.
3. The administrator types `yes`.
4. The daemon requests membership again. It approves only if it is identical to what was shown.

| Refused when | Next step shown |
| --- | --- |
| Membership cannot be confirmed | Try again when connected |
| Membership changed during the question | Run the command again |
| A member has an unresolved identity change | `sudo sig-comm verify <alias or account-id>` |
| The command has no terminal | Run it interactively |

A revoked contact in the group is marked clearly. Typing `yes` accepts that this person can read replies. The
person still cannot trigger the app.

Approval never restarts cancelled sends.
