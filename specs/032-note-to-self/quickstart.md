# Validate Note to Self

Keep test files inside this repo: use a newly created repository-local `TMPDIR` and remove only that
directory after validation. Do not place fixtures or scratch files elsewhere.

Implement and validate 030 first. Use the pinned toolchain and fake transport for automated checks:

```sh
cargo test --locked --offline -p sig-comm-store
cargo test --locked --offline -p sig-comm-daemon --all-features --test contact_trust
cargo test --locked --offline -p sig-comm-daemon --all-features --test send_requests
cargo test --locked --offline -p sig-comm-daemon --all-features --test sending_interruptions
cargo test --locked --offline -p sig-comm-daemon --all-features --test terminal_program
cargo test --locked --offline -p sig-comm-cli --test trust_commands
```

Start with failing pre-approval and self-send tests. Prove the pending body is never saved or replayed,
protocol/pending changes commit together, failed commits prevent Signal ack, and self approval requires the
current link. Test the pending 100/101 bound, ordinary contact behavior, rename/untrust, stale confirmation
and relink. Test app settings independently, no listener, duplicate/restart and active/unknown timers.

Inspect simulated outgoing payloads: one primary sent-sync to the other own devices, no current daemon
device and no redundant secondary copy. Mix ordinary sends, a multipart note and retries. Verify the 31st part attempt waits until a slot
opens in the rolling minute. Check queue/disk pressure, temporary lookup failure, missing sessions,
accepted/failed/unknown results and crashes on both sides of each send commit. A daemon-authored payload
must create no input event after replay or restart.

For official-app validation, link a test account and write a short Note to Self on its primary phone:

```sh
sudo sig-comm pending
sudo sig-comm trust contact <own-account-id> --as notes
sudo sig-comm list-contacts
```

Confirm explicit self labeling with no safety-number comparison. Assign `notes` to the terminal as in
[the contract](contracts/note-to-self.md), then run:

```sh
sudo sig-comm reload
sig-comm chat notes
```

Before writing another note on the phone, try to send from the terminal. Expect `timer_unknown` and
no queued send. Turn off disappearing messages on the phone and write a fresh note. Verify one own
event in the terminal. Send from the terminal and confirm
one text in the phone's Note to Self, with a send result and no incoming echo. Repeat from a second official
linked device, after restart and with one app disabled. Run `sudo sig-comm untrust notes` and verify the route closes.
Check that a queued message you wrote to another contact still arrives, group sends work and other
devices still receive sync copies. Write a fresh note and verify it appears in `pending` for reapproval.

Run `bash scripts/check.sh --offline --all`. Record official app versions and results in
`docs/validation.md`. Missing, duplicate or misclassified official-phone notes block release.
