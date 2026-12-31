# Validate Lists and Status Wording

Keep test files inside this repo: use a newly created repository-local `TMPDIR` and remove only that
directory after validation. Do not place fixtures or scratch files elsewhere.

After implementation, use the pinned toolchain and existing fake-control fixtures:

```sh
cargo test --locked --offline -p sig-comm-cli --test commands
cargo test --locked --offline -p sig-comm-cli --test trust_commands
cargo test --locked --offline -p sig-comm-cli --test group_commands
cargo test --locked --offline -p sig-comm-daemon --all-features --test admin_control
cargo test --locked --offline -p sig-comm-daemon --all-features --test status_format
```

Start with failing tests for the new commands, removed command and restart label. Fixtures should contain
a normal contact, a suspended contact, normal/paused/left groups and a suspended member who is not a
contact. Assert every ID and repair hint survives in the right view. Repeat with both views empty and with
only group-only suspensions. Test hostile aliases, no message bodies, non-root refusal and upgrade-held
read behavior. The unchanged status JSON must still pass its existing tests.

On an installed test service, run:

```sh
sig-comm --help
sudo sig-comm list-contacts
sudo sig-comm list-groups
sig-comm status
sig-comm list
```

Help must offer the new commands. The last command must fail as unknown. Status must show the exact new
label. Compare list output with [the contract](contracts/operator-commands.md). No command creates approval
or sends a message.

Scan current supported examples:

```sh
grep -rnE 'sig-comm list|`list`|Restarts in 24|30 days|45 days' README.md docs specs crates
```

Check each match before replacing it. `list-contacts`, `list-groups`, internal request names and historical records
are valid. Follow the account guide's Signal link and check that the page supports each stated rule.

Run `bash scripts/check.sh --offline --all` after targeted tests pass. This wording-only feature needs no
new live-message interoperability claim.
