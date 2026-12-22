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
| `data/`, `logs/` | `_sigcomm`, `_sigcomm` | 0700 |
| `run/` | `_sigcomm`, `_sigcomm` | 0700, plus search permission for configured users and administrators |

## `sudo sig-comm install`

1. Refuse macOS before 27.0, Intel processors, unsafe parent folders, links and an unrelated `_sigcomm`
   account. Nothing has changed until this point.
2. Create the service account and folders.
3. Copy both programs and an empty settings file. An existing settings file is kept.
4. Install the start settings and start the service.
5. Wait up to 30 seconds for `status` and show the next step.

Running it again continues an interrupted installation. An installed version is changed only by `upgrade`.

## `sudo sig-comm uninstall`

1. Show the number of waiting events and sends.
2. Ask whether to delete or keep keys and data. Deletion requires typing `delete`.
3. Stop the service and remove the start settings and programs.
4. Delete the data, or give it to root with mode 0700 and 0600.
5. Remove the service account.
6. Explain how to remove the linked device on the phone.

App accounts are never changed.

## Start settings

| Key | Value |
| --- | --- |
| `Label` | `com.sig-comm.daemon` |
| `UserName`, `GroupName` | `_sigcomm` |
| `RunAtLoad`, `KeepAlive` | true |
| `ThrottleInterval` | 10 |
| `ExitTimeOut` | 10 |
