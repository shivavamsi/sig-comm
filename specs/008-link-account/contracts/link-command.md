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
- Ctrl-C cancels. If registration may already have succeeded, the command says to check the linked devices on
  the phone and remove an unfinished one.
- The answer follows the [administrator control path](../../006-setup-privileges/contracts/admin-control.md).
