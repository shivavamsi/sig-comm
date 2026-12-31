# Validate Pending Sender Numbers

Keep test files inside this repo: use a newly created repository-local `TMPDIR` and remove only that
directory after validation. Do not place fixtures or scratch files elsewhere.

Run this after implementation from the repository root, on the pinned Rust toolchain. Use the existing
fake transport for automated tests. No live Signal account is needed for those tests.

```sh
cargo test --locked --offline -p sig-comm-signal --features simulation --test envelope
cargo test --locked --offline -p sig-comm-store
cargo test --locked --offline -p sig-comm-daemon --all-features --test contact_trust
cargo test --locked --offline -p sig-comm-cli --test trust_commands
```

The new assertions must first fail before the implementation. Check certificate-present, absent,
unsealed, invalid, forged and expired cases. Confirm the stranger's inner message is never decrypted.
With a controlled clock, use the 60th check to record a number. Send a 61st message without one.
Both views must still identify the number as coming from the last checked message. Advance past the
window, send another message without a number and check that both views show the fallback.
Test 15-digit and over-limit numbers, 100/101 shared pending entries, replacement/clearing, restart,
version-1 reads and approval/eviction deletion. With full storage, check that the stranger is not listed, their
message is acknowledged and a contact's identity change is still noticed. Test numbers must be absent from app
events, status, health, errors and logs.

For official-app validation, use a linked test account and two unapproved official-app senders. Have one
permit number sharing and the other hide it. Send a short text from each, then run:

```sh
sudo sig-comm pending
sudo sig-comm pending <full-account-id>
```

Match any shown number against the sender's official app. Missing authenticated metadata must use the
fallback in [the contract](contracts/pending-numbers.md), even when sharing is enabled. Confirm inspection
does not approve the sender or expose text. Change sharing, send again and check replacement/clearing when
the new certificate metadata is observed. Do not infer that changing settings recalls old certificates.

Run `bash scripts/check.sh --offline --all` after targeted tests pass. Record official-app results and
versions in `docs/validation.md`. A fake certificate test alone is not interoperability evidence.
