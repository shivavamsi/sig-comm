# Installation

Application folder: `/Library/Application Support/sig-comm/`

| Item | Owner and group | Mode |
| --- | --- | --- |
| `/usr/local/bin/sig-comm` | root, wheel | 0755 |
| `/Library/LaunchDaemons/com.sig-comm.daemon.plist` | root, wheel | 0644 |
| Application folder | root, wheel | 0755 |
| `bin/sig-commd` | root, wheel | 0755 |
| `settings.toml` | root, `_sigcomm` | 0640 |
| `installation.json` | root, wheel | 0600 |
| `lifecycle.lock` | root | 0600 |
| `data/`, `logs/` | `_sigcomm`, `_sigcomm` | 0700 |
| `run/` | `_sigcomm`, `_sigcomm` | 0700, plus search permission for configured users and administrators |

## `sudo sig-comm install`

1. Refuse macOS before 27.0, Intel processors, unsafe parent folders, links and an unrelated `_sigcomm`
   account. Refuse `data/`, `logs/` or `run/` that others can change or that no installation record
   accounts for. Nothing has changed until this point.
2. Create the service account and folders.
3. Copy both programs and an empty settings file. An existing settings file is kept.
4. Install the start settings and start the service.
5. Wait up to 30 seconds for `status` and show the next step.

Running it again continues an interrupted installation. An installed version is changed only by `upgrade`.
If only the `_sigcomm` user or only the group is left, the other is made with the same ID. Where another user
or group has that ID by then, the run is refused with nothing changed, and `uninstall` with `keep` followed
by `install` moves the data to a free ID.

`install`, `uninstall` and `upgrade` hold `lifecycle.lock` while they work. A second one is refused.

## `sudo sig-comm uninstall`

1. Show the number of waiting events and sends.
2. Ask whether to delete or keep keys and data. Deletion requires typing `delete`.
3. Stop the service and remove the start settings and the daemon.
4. Delete the data, or give it to root with mode 0700 and 0600.
5. Remove the service account.
6. Remove the `sig-comm` command, last, so that a removal that stopped can be run again.
7. Explain how to remove the linked device on the phone.

App accounts are never changed.

## Start settings

| Key | Value |
| --- | --- |
| `Label` | `com.sig-comm.daemon` |
| `UserName`, `GroupName` | `_sigcomm` |
| `RunAtLoad`, `KeepAlive` | true |
| `ThrottleInterval` | 10 |
| `ExitTimeOut` | 10 |
