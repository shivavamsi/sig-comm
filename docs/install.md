# Install and remove the service

Start here to run sig-comm on a Mac. You only need to install it once. If it's already
installed, check `sig-comm status` and [continue setup](#then) or [upgrade](upgrade.md).

## Install

### 1. Check the Mac

Open Terminal and run these commands separately.

```sh
uname -m
sw_vers -productVersion
```

Look for `arm64` and macOS 27.0 or later. Use a Mac administrator login with internet
access. Have a [dedicated Signal account](account.md#before-you-link) and a consenting
contact ready. The first release targets Apple Silicon Macs. Linux compatibility is
planned for later releases. Windows is deferred.

### 2. Download and check the Mac package

Download in Terminal, not with your browser. Current builds have no Apple Developer ID
signature or notarization. A browser tags what it downloads, and macOS then blocks the
programs. `curl` adds no tag, so macOS does not check them with Apple. The checksum below
is your check. If that is not enough for you, [build from source](#build-from-source).

These commands download the newest stable release, or the newest preview while there is no
stable one. A preview is for testing only. The package holds ready-built programs, so you
need no Rust or developer tools to run them. Run the lines as they are, in one Terminal
window.

```sh
folder=~/Downloads/sig-comm-$(date +%Y%m%d-%H%M%S)
mkdir "$folder" && cd "$folder"
curl -fsSL https://api.github.com/repos/shivavamsi/sig-comm/releases |
  jq -r '(map(select(.prerelease | not))[0] // .[0]).assets[].browser_download_url' |
  xargs -n 1 curl -fLO
grep '\.zip' SHA256SUMS | shasum -a 256 -c -
```

The last line must end in `OK`. Stop if it does not. A matching checksum verifies the file
against the release page. It cannot identify the publisher. If there is no release yet,
`jq` reports an error. Build from source or wait for the first release.

### 3. Install both programs

In the same Terminal window, extract the ZIP. Keep the two programs together.

```sh
unzip -q sig-comm-*-macos-arm64.zip
cd sig-comm-*-macos-arm64
```

Install from this folder using the following command.

```sh
sudo ./sig-comm install
```

If macOS says it could not verify `sig-comm`, that copy came from a browser. Delete it and
download it as in step 2.

If asked, type your Mac login password and press Return. Terminal hides the characters.
The installer creates the service, starts it and waits up to 30 seconds for status. You do
not need to start `sig-commd` in a second window.

### 4. Check the installation

```sh
sig-comm --version
sig-comm status
```

`status` needs no `sudo` on an administrator login or one set up for an app. With `sudo` it
also shows storage, waiting senders and every app's counts.

On a fresh install, expect the first lines to look like this.

```text
sig-comm is not ready to send or receive messages.
- This Mac is not linked to a Signal account.
  Next: Run `sudo sig-comm link`, then scan the code in Signal on your phone: Settings > Linked devices.
```

This means the service is running and waiting for a phone. A test daemon's link does not
carry over. If you previously kept the data during uninstall, check the existing link before
starting a new one.

| If you see… | What to do |
| --- | --- |
| `command not found` | Try `/usr/local/bin/sig-comm status`. If it works, use the full path or add `/usr/local/bin` to your shell's `PATH`. |
| Installation stopped halfway | Correct the reported problem. Run the same install command again from the same build. It keeps your settings. |
| Unsafe path or unrelated `_sigcomm` account | Stop and investigate who owns the item. The installer refuses unsupported Macs, conflicting accounts and unsafe destinations. |
| Another problem or warning | Follow the `Next` line and check the [status guide](../specs/019-report-health/contracts/status-format.md#warnings). |

## Then

1. [Link the phone](account.md#link). If the correct account is already linked, skip this step.
2. [Approve a contact](contacts.md#approve-a-contact) **before** adding their short name to settings.
3. Choose [terminal messaging](terminal.md#set-it-up) or [connect your own app](app-guide.md).
   Each guide shows what to put in the settings file and how to reload it.
4. Start listening in the app you chose. Ask the contact to send a new short text, then reply.
   This also lets sig-comm check the chat's disappearing-message timer.

## Build from source

This is an alternative to installing the prebuilt ZIP. Skip it if you already installed the preview.

Open the [project on GitHub](https://github.com/shivavamsi/sig-comm),
choose the revision you trust, select **Code → Download ZIP** and open the ZIP in Finder.

Open the project folder in Terminal. You can type `cd` followed by a space, drag the folder
from Finder into Terminal, then press Return. Run `ls Cargo.toml rust-toolchain.toml`.
Both filenames should appear. Stay in this folder for the build.

If you're missing tools, follow the macOS instructions in [developer setup](setup.md)
for [Apple's command line tools](setup.md#step-2-c-compiler-libclang-and-make),
[Rust](setup.md#step-3-rust) and [CMake and protoc](setup.md#step-5-cmake-and-protoc).
Return to the project folder if you opened a new window. You can skip the audit tools and
IDE setup to run the app.

Run the build as yourself. The first build downloads dependencies and can take several minutes.

```sh
cargo build --release --locked -p sig-comm-cli -p sig-comm-daemon
```

Wait for a successful build. Keep the two programs together. Install immediately from that
trusted build directory because other programs under your login could replace the files.

```sh
sudo ./target/release/sig-comm install
```

Continue with [the installation check](#4-check-the-installation).

## What the installer creates

| Item | Who can change it |
| --- | --- |
| Hidden account `_sigcomm`, with no password, shell or home folder | An administrator |
| `/usr/local/bin/sig-comm` | An administrator |
| `/Library/LaunchDaemons/com.sig-comm.daemon.plist` | An administrator |
| `/Library/Application Support/sig-comm/` with the daemon and `settings.toml` | An administrator |
| `data/`, `logs/` and `run/` in that folder | `_sigcomm` |

## After a restart

The service starts automatically and keeps running through logout and user switching. With
FileVault on, unlock the disk first. Signal [limits how long messages wait](account.md#keep-the-account-usable).
After the service reconnects, it discards and counts texts for which no app is listening.
This includes texts sent while the Mac or service was stopped.

## If it stops or freezes

macOS restarts the service after it exits, at most once every 10 seconds. If the daemon makes
no progress for 60 seconds while the Mac is awake, it exits so macOS can restart it. A process
suspended by the system cannot do this. Check `sig-comm status` and the logs under
`/Library/Application Support/sig-comm/logs/`.

## Remove

**Before uninstalling**, move anything you added to `/Library/Application Support/sig-comm/bin/`
that you want to keep. Both choices delete that entire directory. Check `sudo sig-comm status`
and let each app finish its waiting work.

```sh
sudo sig-comm uninstall
```

Review the waiting counts. Type one of these words and press Return.

- **`keep`** removes the programs, logs and service account. Only root can read the remaining
  keys, messages and settings. Reinstalling gives them back to the service.
- **`delete`** also permanently deletes the keys, messages and settings.

Anything else cancels. App logins are untouched. To disconnect this Mac from Signal, go to
**Settings → Linked devices** on the phone and remove the device. If you remove it there,
reinstalling with retained data still requires [linking again](account.md#link-again).

## Publish a release

**For the project owner only.** Installing sig-comm never requires this step.
The [publisher](../scripts/publish-release.sh) builds one commit from GitHub, creates
the version tag on that commit and publishes the Apple Silicon ZIP and `SHA256SUMS`
as GitHub Release assets.

1. On an Apple Silicon Mac, complete [developer setup](setup.md). Install the GitHub CLI
   and use `gh auth status` to check your login. Your account needs permission to create
   tags and releases in `shivavamsi/sig-comm`.
2. Review the commit on GitHub and check its version in `Cargo.toml`. By default the
   script uses the latest commit on the repository's default branch when you start it.
   To select a specific commit, append its full 40- or 64-character SHA after the version.
   The build uses only that commit, excluding local edits.
3. From the project folder, run the following command **only when ready to publish**.

   ```sh
   bash scripts/publish-release.sh v0.1.0-preview.1
   ```

   A preview is marked **Pre-release**. For a stable release pass `v0.1.0` instead.
   The script checks the selected commit's release evidence for stable builds.
   It creates the tag only after the required checks pass and verifies the tag before
   uploading. Preview and stable builds with the same base version
   cannot upgrade one another. Increase the base version for an in-place upgrade.
4. Open the returned URL and confirm both assets are present. Then run
   [step 2](#2-download-and-check-the-mac-package) of this guide. It takes the new release,
   unless that is a preview and a stable release exists. If publication fails, check GitHub
   for the tag and any draft or completed release. A failed upload can leave the tag in
   place. The script stops on an existing tag. To finish an interrupted upload, inspect the
   tag and draft on GitHub before completing the release or choosing a new version.

To test locally without publishing, run `bash scripts/tests/publish-release-test.sh`.
It uses a simulated publisher and temporary files under `target/`.
