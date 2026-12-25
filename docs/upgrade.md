# Upgrade the service

Use the installed `sig-comm` command to replace an existing installation. For a first install,
follow [Install the service](install.md#install). sig-comm never checks for releases, downloads
them or upgrades by itself.

## Upgrade from a download

1. Check `sig-comm --version`. Choose a higher base version from
   [GitHub Releases](https://github.com/shivavamsi/sig-comm/releases).
2. Follow [the download and verification steps](install.md#2-download-and-check-the-mac-package).
   Extract the ZIP, enter the extracted folder and check both versions. Skip `install`.
3. Find the checksum for **`release.json`** in the release notes. The ZIP has a different
   checksum. Replace `CHECKSUM` and run the installed command from the extracted folder.

   ```sh
   sudo sig-comm upgrade "$PWD" --sha256 CHECKSUM
   ```

4. [Check the outcome](#check-the-outcome) before reconnecting clients.

## Build the release

Work from a copy of the source you trust, on an Apple Silicon Mac.

1. Run `sig-comm --version` and `sudo sig-comm status`. Check that the version under
   `[workspace.package]` in the new source's `Cargo.toml` is higher.
2. In Terminal, open the new project's folder. Choose a folder name that doesn't yet exist.
   The following command builds both programs and writes them alongside `release.json`.

   ```sh
   bash scripts/release.sh target/new-release
   ```

3. Copy the final 64-character checksum. It identifies the exact contents of `release.json`.

Keep the checksum apart from the folder. It lets the installer check that the files match
what you built. Anyone who can change both the folder and the checksum you type can
substitute their own programs.

## Upgrade from a source build

Stay in the same project folder. Replace `CHECKSUM` below with the value you saved.
Use the installed command to start the upgrade.

```sh
sudo sig-comm upgrade "$PWD/target/new-release" --sha256 CHECKSUM
```

## Check the outcome

The command reports the old and new versions and one outcome.

| Outcome | Meaning |
| --- | --- |
| `upgraded` | The new version runs |
| `refused` | The service never stopped, and nothing was changed |
| `returned` | The previous version runs again, with its data as it was |
| `unfinished` | It could neither finish nor return. Run `sudo sig-comm upgrade --recover` |

After `upgraded`, run `sig-comm --version` and `sudo sig-comm status`. Confirm the new
version, connection and expected apps. Reconnect clients that were running during the upgrade.

Messages may wait at Signal while the service is stopped. When the service reconnects,
it discards and counts texts for which no app is listening. If the new service fails its initial
60-second readiness check before permission to handle traffic, sig-comm attempts to restore
the previous version and its data.

The installer checks that the release is newer, can read the stored data and matches the
checksum. It also checks for room on disk to copy the data and programs. Only the installed
version of `sig-comm` can perform the upgrade.

## If it is interrupted

Run `sudo sig-comm status`. If it shows an interrupted upgrade or the service is down
after an upgrade, run `sudo sig-comm upgrade --recover`. Restarting the Mac also triggers
recovery. Check status again before reconnecting apps.

Once the new version has been allowed to take messages there is no way back, even if it fails later. Putting
old keys back would break encryption with your contacts. If the new version then does not answer, the outcome
is `unfinished`. Once the cause is gone, run `sudo sig-comm upgrade --recover`, which only goes forward.

## What it keeps while it works

`/Library/Application Support/sig-comm/upgrade/` holds both versions of the programs and a copy of the keys,
messages and settings, for root alone. The copy is deleted when the new version is allowed to take messages,
or after a return.

A return uses the copy only if it is complete and unchanged. If recovery says that the copy is missing or
damaged, it has left the data as it is and the service stopped, and it cannot finish by itself. Keep
`upgrade/` and the data for examination. sig-comm has no command that settles this case.

## Limit

An upgrade does not change the service's start settings (`com.sig-comm.daemon.plist`). A release that needs
other ones says so: remove with `keep`, then [install](install.md).
