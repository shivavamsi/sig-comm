# Upgrade the service

One command replaces the installed version with a newer one. If the new one does not become ready within 60
seconds, the previous one runs again with its data as it was. sig-comm never checks for releases, downloads
them or upgrades by itself.

## Build the release

Work from a copy of the source you trust, on an Apple Silicon Mac.

1. Check that `version` in `Cargo.toml` is higher than what `sig-comm --version` shows.
2. Run `scripts/release.sh <new folder>`. It builds both programs, writes `release.json` and prints the
   checksum of that file.

Keep the checksum apart from the folder. It tells the upgrade that the folder holds what you built. It is not
a signature: whoever can change both the folder and the checksum you type can pass their own programs.

## Upgrade

```sh
sudo sig-comm upgrade <folder> --sha256 <checksum>
```

It prints one outcome with the old and new version:

| Outcome | Meaning |
| --- | --- |
| `upgraded` | The new version runs |
| `refused` | The service never stopped, and nothing was changed |
| `returned` | The previous version runs again, with its data as it was |
| `unfinished` | It could neither finish nor return. Run `sudo sig-comm upgrade --recover` |

Messages wait at Signal while the service is stopped.

It refuses a version that is not newer, one that cannot read the stored data, files that do not match the
checksum, and a disk without room for a copy of the data and programs. Run the installed command: the
upgrade refuses to run from any other version of `sig-comm`.

## If it is interrupted

Restarting the Mac is enough: macOS then finishes or undoes the upgrade. Without a restart, run
`sudo sig-comm upgrade --recover`. Until one of them has run, the daemon takes no message and no app.
`sudo sig-comm status` then says that an upgrade is in progress, or that the daemon is not running.

Once the new version has been allowed to take messages there is no way back, even if it fails later. Putting
old keys back would break encryption with your contacts.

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
