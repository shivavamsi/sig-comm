# Install and remove the service

The service runs the daemon under its own hidden account, `_sigcomm`, from the moment the Mac starts.
It needs Apple Silicon, macOS 27.0 or newer and an administrator.

## Install

1. Build both programs: `cargo build --release --locked`.
2. Run the installer from the folder that holds them:

```sh
cd target/release
sudo ./sig-comm install
```

Anything running under your login can change files in that folder. Build and install without a pause
in between, from a copy of the source you trust.

The installer refuses, with nothing changed, if the Mac is not supported, if `_sigcomm` already belongs
to something else, or if a folder it writes to is a link or can be changed by another user. It then
creates:

| Item | Who can change it |
| --- | --- |
| Hidden account `_sigcomm`, with no password, shell or home folder | An administrator |
| `/usr/local/bin/sig-comm` | An administrator |
| `/Library/LaunchDaemons/com.sig-comm.daemon.plist` | An administrator |
| `/Library/Application Support/sig-comm/` with the daemon and `settings.toml` | An administrator |
| `data/`, `logs/` and `run/` in that folder | `_sigcomm` |

It waits up to 30 seconds for the daemon and prints its status. If it stops halfway, run it again. It
carries on where it stopped and keeps your settings.

## Then

1. `sudo sig-comm link`, and scan the code with the phone. The installed service starts unlinked: a link
   made by a test daemon is not carried over.
2. Edit `/Library/Application Support/sig-comm/settings.toml` with `sudo` to set up apps
   ([format](../specs/006-setup-privileges/contracts/settings-file.md)), then `sudo sig-comm reload`.
3. Approve contacts as in [contacts.md](contacts.md). For the terminal, see [terminal.md](terminal.md).

To move to a newer version later, see [upgrade.md](upgrade.md).

## After a restart

With FileVault on, nothing starts until the disk has been unlocked. Until then messages wait at Signal,
which does not keep them forever. After the unlock the service starts by itself, and keeps running through
logout and user switching.

## If it stops or freezes

macOS starts the daemon again after it ends, at most once in 10 seconds. A daemon that makes no progress
for 60 seconds while the Mac is awake ends itself and is started again. A process the system itself has
suspended is beyond this. Its log is in `/Library/Application Support/sig-comm/logs/`.

## Remove

```sh
sudo sig-comm uninstall
```

It shows what still waits, then asks whether to delete or keep the keys and data:

- `delete` removes everything sig-comm created, with its keys, messages and settings. This cannot be
  undone.
- `keep` removes the programs, logs and account, and leaves keys, messages and settings readable by root
  alone. Installing again takes them over.

Anything else typed changes nothing. App accounts are never touched. To finish, open Signal on the phone,
go to Settings > Linked devices and remove this computer.
