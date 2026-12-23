# Link command

`sudo sig-comm link`

| Stage | Shown | Possible next stage |
| --- | --- | --- |
| Existing link | Counts of approvals, waiting events and unfinished sends that will be retired | Confirmed or cancelled |
| Waiting for scan | QR code and remaining time. A new code replaces it every 45 seconds | Received, expired after 5 minutes or cancelled |
| Received | Phone number and account ID of the account | Confirmed or cancelled |
| Finished | Linked account and next step (`pending`) | None |

- Existing state is retired only in the same transaction that activates the new link.
- The code appears only on the terminal. Output to a file or pipe is refused.
- A confirmation is the word `yes`, typed in full.
- Ctrl-C cancels until the account is confirmed. After that the daemon finishes the link, so before asking,
  the command says to check `status` and the linked devices on the phone if it ends early.
- While a new device is being registered, the daemon drops the old link's connection, so nothing new arrives
  for it.
- The answer follows the [administrator control path](../../006-setup-privileges/contracts/admin-control.md).

## Messages

Each `show` and `confirm` carries `details` with a `stage`:

| `stage` | Sent as | Other fields |
| --- | --- | --- |
| `retirement` | `confirm` | `approvals`, `waiting_events`, `unfinished_sends` |
| `scan` | `show` | `code`, `seconds_left` until the attempt ends |
| `account` | `confirm` | `phone_number`, `account_id`, `retirement` (the counts, or `null`) |
| `registering` | `show` | None |

The `ok` result has `phone_number` and `account_id`.
