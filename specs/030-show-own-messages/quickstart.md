# Validate Messages From Other Devices

Keep test files inside this repo: use a newly created repository-local `TMPDIR` and remove only that
directory after validation. Do not place fixtures or scratch files elsewhere.

After implementation, use the repository's fake transport and pinned toolchain for these network-free checks:

```sh
cargo test --locked --offline -p sig-comm-signal --all-features --test content
cargo test --locked --offline -p sig-comm-store
cargo test --locked --offline -p sig-comm-daemon --all-features --test app_connections
cargo test --locked --offline -p sig-comm-daemon --all-features --test admin_control
cargo test --locked --offline -p sig-comm-daemon --all-features --test private_logs
cargo test --locked --offline -p sig-comm-daemon --all-features --test delivery
cargo test --locked --offline -p sig-comm-daemon --all-features --test group_receiving
cargo test --locked --offline -p sig-comm-daemon --all-features --test receiving_forced_stops
cargo test --locked --offline -p sig-comm-contract --test app_protocol
cargo test --locked --offline -p sig-comm-cli --test agent_example
```

First add regressions that fail for the current ignored own text and sender/target assumptions. Verify
direct and group destinations, recipient updates, unsupported content, timer denial, daemon source-device
suppression, original timestamps, duplicates and restart. Test wrong own ACI/device/target and malformed
destinations. A text to an unapproved chat must change no discard count. Old incoming records must still decode.

Use two connected assigned apps with different settings, plus an independently configured terminal. Verify
the enabled listeners receive one own event each, disabled listeners receive none, and other senders and
send results continue. Disable with outstanding own copies and test discard accounting, failed reload,
restart and re-enable without historical replay. Pause a socket before and during an own write, then
reload. Check that no stale line finishes after disable, including after immediate re-enable. Verify no listener,
queue pressure, full disk, suspension,
revocation, relink and both sides of the durable commit. Exceed the sender-rate limit with own texts and
confirm they do not consume another sender's allowance.

For official-app validation, approve a direct chat and a group and assign them to `terminal` and a test app.
In the existing settings file, set `chats = ["alex", "crew"]` for both `agent` and `terminal`, using the
actual approved aliases. Set `receive_own_messages = true` for both. Use the configured login for each app.
Run the reader and terminal in separate shells from the repository root after the reload.

```sh
sudo sig-comm reload
cargo run --locked --offline -p sig-comm-cli --example agent -- --listen alex
```

```sh
sig-comm chat alex
```

Send short direct texts from the primary phone and then from a second official linked device.
Check `me` in both windows. To inspect the wire fields, stop the example first and use a test client
under the same app name. Follow [the app guide](../../docs/app-guide.md#open-the-connection) and
send `hello` without a chat filter. Compare the next direct and group events with the
[contract](contracts/own-messages.md) and acknowledge each ID. Check `is_own`, destination and author. Send through sig-comm
and confirm no incoming echo. For the group, restart both readers with `crew` in place of `alex` and repeat the trial. Repeat after restart. Set only the agent's flag to `false`, reload and reconnect if needed. Verify
that only the terminal shows your new text and that both still receive eligible messages from others.
Enable the agent again and check that missed events stay discarded. Test a suspended direct contact too.

Run `bash scripts/check.sh --offline --all`. Record official versions and results in `docs/validation.md`.
Do not mark interoperability passed from simulated tests alone.
