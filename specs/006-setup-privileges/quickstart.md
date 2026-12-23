# Quickstart: Administrator Control and Safe Startup

**Purpose**: Prove that the feature works end to end. **Spec**: [spec.md](spec.md)

## Before you start

Complete 005 and run `cargo build --locked --workspace`. The settings file and the folder holding it must
belong to root, so `sudo` sets the folder up. The daemon runs as you in the folders inside it, and every
command to it needs `sudo`.

```sh
base=/private/var/sig-comm-try
sudo mkdir -m 755 "$base"
sudo mkdir -m 700 "$base/run" "$base/data" "$base/logs"
sudo chown "$(id -u)" "$base/run" "$base/data" "$base/logs"
printf 'data_budget_mb = 50\n' | sudo tee "$base/settings.toml" > /dev/null
sudo chown "root:$(id -g)" "$base/settings.toml"
sudo chmod 640 "$base/settings.toml"
target/debug/sig-commd --base-folder "$base"
```

In a second terminal: `sudo target/debug/sig-comm --base-folder "$base" status`. Stop the daemon with
Ctrl-C and remove the folder with `sudo rm -r "$base"` afterwards.

## Validate

| Step | Do this | Expected result |
| --- | --- | --- |
| 1 | Run `sig-comm status` with `sudo` against a daemon without an account | It shows blocked, the reason and the step to take |
| 2 | Run `reload` as an ordinary user and as an administrator without `sudo` | Both are refused and nothing changes |
| 3 | Add an unknown setting and run `sudo sig-comm reload` | It names the setting. The previous settings remain active |
| 4 | Make the settings file writable for everyone and start the daemon | It stays blocked and explains how to correct the file |
| 5 | Stop the daemon during 100 reloads | Each restart shows completely old or completely new settings |

## Report

List what passed, failed and was skipped, with the cause. A skipped step is not a pass.
