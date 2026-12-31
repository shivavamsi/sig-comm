# Validation: M1 to M4

Run these steps in order and record the results in the [Results](#results) table. A stable release
requires every row to pass. Run this command to list the checks still open.

```sh
bash scripts/check-evidence.sh
```

When a step passes, set Result to `Passed` in each row it names. Fill Date in `2027-01-31` form,
add your name under Owner, and describe the result briefly under Evidence. A row named in several
steps passes after the last one.
If a step fails, write `Missed`. The check rejects phone numbers, account IDs and keys in this file.

SL-2 has passed and still needs your name under Owner. NF-3 missed on 2026-12-30 and needs a new run, see
[Measured so far](#measured-so-far).

## What you need

| Item | Used in |
| --- | --- |
| This Mac: Apple Silicon, macOS 27.0 or newer, FileVault on, your login an administrator | All parts |
| This folder with the developer tools of [setup.md](setup.md) | Parts 1, 2 and 6 |
| **Test phone:** holds a Signal account kept only for sig-comm | Parts 3 to 6 |
| **Contact:** another person's phone with Signal. They agreed to receive test messages | Parts 3 to 6 |
| **Guest:** a second person who is not a sig-comm contact, and a test group they agreed to join | Part 4 |

In messages to the contact and the guest, keep disappearing messages off.

If you ran an earlier M1 test, remove its linked device on the test phone, then run
`sudo rm -r /private/var/sig-comm-try`.

### Paste this into every new Terminal window

Window **A** shows what arrives. Window **B** runs commands. Steps say which when it matters.

```sh
cd ~/Dev/workspace/sig-comm
app="/Library/Application Support/sig-comm"
settings="$app/settings.toml"
log="$app/logs/sig-comm.log"
build=~/sig-comm-build-1
use_chats() {
  printf '[apps.terminal]\nuser_id = %s\nchats = [%s]\n\n[apps.agent]\nuser_id = %s\nchats = [%s]\n' \
    "$(id -u)" "$1" "$(id -u)" "$2" | sudo tee "$settings" > /dev/null
}
agent_session() {
  (printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}'; cat) |
    nc -U "$app/run/sig-comm.sock"
}
```

`use_chats` writes the settings file: the first value lists the terminal's chats, the second the app
`agent`'s. `agent_session` connects as `agent`, shows every line the service sends, and forwards what you
paste. Ctrl-C ends it. It acknowledges nothing, so messages it shows stay waiting.

`sig-comm status` runs without `sudo`. A step adds it where it needs the lines only root sees, or
where broken settings leave root as the only one answered.

## Part 1. Checks on this computer

### Step 1. Automated tests

Rows: all rows in [step 44](#step-44-rows-where-tests-stand-in). Tasks: 023 T020.

```sh
bash scripts/check.sh --all && bash scripts/check-traceability.sh && bash scripts/tests/measure-test.sh
```

**Pass:** you see `check: passed`, and the command ends without an error. Note the date and the commit.

**Done 2026-12-30.** All ten checks of `check.sh` passed (1,218 tests, 0 failed, 14 ignored), as did the
traceability check and the measure test. Run offline, with advisory data from 2026-12-22, on uncommitted
changes on `feature/beta-testing`. The first run failed
`warns_of_the_pinned_release_only_once_it_is_more_than_30_days_old`, a 10-second wait for the daemon's keys,
while the Mac kept going to sleep. It passed three times alone and in the full rerun.

### Step 2. Two checks that need this Mac

Rows: C-16, C-21. Tasks: 005 T013, 006 T008.

```sh
sudo -v && SIG_COMM_OTHER_ACCOUNT=nobody cargo test --locked -p sig-comm-platform --test private_files -- --ignored
cargo test --locked -p sig-comm-platform --test disk_encryption -- --ignored
```

`nobody` is an account macOS already has. **Pass:** both end with `test result: ok`.

**Half done 2026-12-30.** `disk_encryption` ended `test result: ok`, with FileVault on. `private_files` needs
`sudo` and has not run.

### Step 3. Linux

Rows: PF-2.

On GitHub, open **Actions**, then **checks**, then the latest run on `main`.

**Pass:** both `macos-26` and `ubuntu-26.04` are green. Put the run's address in Evidence for PF-2. PF-2
also needs step 5.

**Not done 2026-12-30.** GitHub started neither job in the latest run on `main` (2026-12-28). Its note names
failed account payments or a spending limit.

## Part 2. The installed service, before linking

### Step 4. Build

```sh
bash scripts/release.sh "$build"
cargo build --release --locked -p sig-comm-cli --example agent
cp target/release/examples/agent "$build/"
```

**Pass:** all three finish without an error. Keep the checksum that the first command prints.

**Done 2026-12-30.** All three finished without an error. The folder is `target/validation-build-1` here, with the
checksum in its `release.json`. To use it, set `build="$PWD/target/validation-build-1"`.

### Step 5. Install

Rows: RS-1, PF-2, Q-2. Tasks: 021 T009, 021 T020.

```sh
time sudo "$build/sig-comm" install
sig-comm status
dscl . -read /Users/_sigcomm UniqueID
```

**Pass:**

- `sig-comm is installed.` appears within 10 minutes.
- Status starts `sig-comm is not ready to send or receive messages.` and says
  `This Mac is not linked to a Signal account.`
- The number for `_sigcomm` is between 450 and 499.
- Log out. No sig-comm account is on the login screen. Log in again.

**Partly done.** The install of the preview reported `sig-comm is installed.` (2026-12-29), and `_sigcomm` is
number 450. Not checked: the 10 minutes, the not-linked status (the service is linked now) and the login
screen.

### Step 6. Who can read what

Rows: NF-7, C-21, Q-5. Tasks: 021 T013.

```sh
sudo ls -ld "$app/data" "$app/logs" "$settings"
sudo ls -l "$app/data" "$app/logs"
sig-comm reload
sudo -u nobody /usr/local/bin/sig-comm reload
sudo -u nobody /usr/local/bin/sig-comm status
sudo -u nobody ls "$app/data"
```

**Pass:**

- `data` and `logs` show `drwx------` and `_sigcomm`. The settings file shows `-rw-r-----`, `root`, `_sigcomm`.
- Every file in `data` and `logs` shows `-rw-------`.
- `sig-comm reload` without `sudo` tells you to use it.
- All three `nobody` commands are refused. The last says `Permission denied`.

**Partly done 2026-12-30,** on the installed preview. `data` and `logs` show `drwx------` and `_sigcomm`, the
settings file shows `-rw-r-----`, `root`, `_sigcomm`, `sig-comm reload` without `sudo` says to use it, and
your own login cannot list `data`. The file modes inside and the `nobody` commands need `sudo`.

### Step 7. Damaged settings and unreadable data

Rows: RS-6, C-18, Q-4. Tasks: 019 T019.

**An unknown setting:**

```sh
printf 'not_a_setting = 1\n' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
sudo launchctl kickstart -k system/com.sig-comm.daemon
sleep 15
sudo sig-comm status
printf '' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
```

**Pass:** `reload` refuses and names `not_a_setting`. After the restart, status says
`The settings are refused` and gives the next step. The last `reload` succeeds.

**A settings file others can write:**

```sh
sudo chmod 666 "$settings"
sudo launchctl kickstart -k system/com.sig-comm.daemon
sleep 15
sudo sig-comm status
sudo chmod 640 "$settings"
sudo sig-comm reload
```

**Pass:** status says `The settings file is not protected from other users.`, then `reload` succeeds.

**Data the service cannot read:**

```sh
sudo chown root "$app/data"
sudo launchctl kickstart -k system/com.sig-comm.daemon
sleep 15
sig-comm status
sleep 60
sig-comm status
sudo chown _sigcomm "$app/data"
sudo launchctl kickstart -k system/com.sig-comm.daemon
sleep 15
sig-comm status
```

**Pass:** the first two status reports name the data folder and show the same `Started` time, so the
service is not restarting over and over. The last one says only that it is not linked.

### Step 8. Data budget

Rows: NF-8, C-17, Q-1.

```sh
printf 'data_budget_mb = 1\n' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
printf 'data_budget_mb = 60\n' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
sudo sig-comm status | grep Storage
printf '' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
```

**Pass:** the first `reload` is refused. The second succeeds and status shows
`Storage limit: 60000000 bytes`.

### Step 9. One service, restarts and stopping

Rows: RS-5, RS-7, NF-4, C-20, Q-3.

**A second copy:**

```sh
sudo -u _sigcomm "$app/bin/sig-commd"
sig-comm status
```

**Pass:** the first command prints `another daemon is using the folder` and ends. Status still answers.

**Two forced stops:**

```sh
sudo pkill -9 -x sig-commd
sleep 2
sudo pkill -9 -x sig-commd
sleep 15
sudo grep ' started' "$log" | tail -2
sig-comm status
```

**Pass:** the first numbers of the two log lines differ by 10 or more. Status shows `Previous run: unknown`
and counts the restarts.

**A normal stop:**

```sh
pid=$(pgrep -x sig-commd)
from=$(date +%s)
sudo kill -TERM "$pid"
while sudo kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
echo "$(($(date +%s) - from)) seconds"
sleep 15
sig-comm status
```

**Pass:** 5 seconds or less, and status shows `Previous run: stopped`.

### Step 10. 100 interrupted reloads

Tasks: 006 T021.

```sh
sudo -v
for round in $(seq 100); do
  printf 'data_budget_mb = %s\n' $((50 + round % 2 * 10)) | sudo tee "$settings" > /dev/null
  sudo sig-comm reload > /dev/null 2>&1 &
  sleep "0.0$((RANDOM % 5))"
  sudo launchctl kickstart -k system/com.sig-comm.daemon
  wait
  sleep 1
done
printf '' | sudo tee "$settings" > /dev/null
sudo sig-comm reload
sig-comm status
```

**Pass:** the last status says only that it is not linked.

### Step 11. Restarts, logout, user switching, offline start

Rows: RS-1, RS-2, Q-2. Tasks: 021 T020.

1. Restart the Mac, log in and run `sig-comm status`. **Pass:** `Started` is after the restart.
2. Note `sudo grep -c ' started' "$log"`. Restart 20 times: unlock the disk, wait a minute at the login
   window, choose **Restart** there. Then log in and run the count again. **Pass:** it grew by 20 or more.
3. Note the `Started` time. Log out, wait 5 minutes, log in. **Pass:** the time is the same.
4. Turn on **Fast User Switching** (System Settings, Control Center), then choose **Login Window** from its
   menu. Wait 5 minutes and log back in. **Pass:** the time is the same. No second account is needed.
5. Turn Wi-Fi off and unplug network cables. Restart, log in, run `sig-comm status`. **Pass:** it
   answers. Turn the network on again.

### Step 12. Restart for a macOS update

Rows: Q-2.

Do this whenever an update is waiting. Install it, log in and run `sig-comm status`.

**Pass:** it answers, and `Started` is after the update. Q-2 stays open until this is done.

## Part 3. With the Signal test account

### Step 13. Link

Rows: NF-6, NF-7. Tasks: 008 T022.

Make window B at least 55 columns by 30 lines.

1. Run `sudo sig-comm link`. Scan the code with the test phone (Signal, Settings, Linked devices). When
   asked, type `no`. **Pass:** `sig-comm status` still says not linked.
2. Note the time. Run `sudo sig-comm link` again, scan, check the number shown is the test account's, type
   `yes`. **Pass:** status says `sig-comm is ready.` and `Connection: connected` within 3 minutes.
3. Run:

   ```sh
   sudo grep -a -r "sgnl://" "$app/logs" "$app/data"
   sig-comm status
   ```

   **Pass:** `grep` prints nothing. Status has no disk encryption warning.

After 1 January 2027 status should also warn that Signal's library is more than 30 days old. If it does,
note that for NF-6.

### Step 14. Approve the contact

Tasks: 009 T025, 027 T004.

1. The contact sends `hello` to the test account.
2. Run these. Before typing `yes`, compare the safety number with the one on the contact's phone (open the
   chat, tap its header, View Safety Number).

   ```sh
   sudo sig-comm pending
   sudo sig-comm pending ACCOUNT_ID
   sudo sig-comm trust contact ACCOUNT_ID --as alex
   sudo sig-comm list-contacts
   ```

**Pass:** `pending` shows an ID, a count and the contact's number if they share it, with no text or name.
The safety numbers match. Approval takes under a
minute. The contact's phone shows no reply, receipt or typing from the test account.

### Step 15. Give the chat to two apps

Rows: C-10.

```sh
printf '[apps.terminal]\nuser_id = %s\nchats = ["alex"]\n' "$(id -u)" | sudo tee "$settings" > /dev/null
sudo sig-comm reload
"$build/agent" alex
use_chats '"alex"' '"alex"'
sudo sig-comm reload
"$build/agent" alex
```

**Pass:** the first `agent` run prints an error starting `agent:` and no message, because no app of that
name is configured yet. The second prints `Inbox complete.`

### Step 16. A conversation with all four commands

Tasks: 012 T021, 020 T019, 020 T020.

1. Run `sig-comm chat alex`. The contact sends `are you there`. **Pass:** it appears as
   `[alex] <date> alex: are you there`.
2. Type `here` and press Return. **Pass:** `queued`, then `sent` with `1 of 1 parts`. The contact gets it
   once. The test phone shows it in the same chat.
3. Type `/quit`. Run `sig-comm send alex "one off"`, wait 10 seconds, run `sig-comm inbox`.
   **Pass:** `inbox` shows that send as `sent`.
4. Run `sig-comm listen`. The contact sends another text. **Pass:** it appears. Press Ctrl-C.
5. Run `time sig-comm inbox`. **Pass:** under 0.2 seconds in total.

### Step 17. Nobody listening

Rows: C-1.

Stop every `listen`, `chat`, `agent` and `agent_session` first.

Run `sudo sig-comm status` and note the number on `Discarded (no_listener)` under `All apps`. No such line
means zero. Have the contact send `nobody hears`, wait 10 seconds, then run:

```sh
sig-comm inbox
sudo sig-comm status
```

**Pass:** `inbox` does not show the text, and that number grew by exactly one.

### Step 18. One command at a time, and hostile text

Rows: C-2, C-3.

1. A: `sig-comm listen`. B: `sig-comm inbox`. **Pass:** B says `Another messaging command is running.` The
   contact sends a text and A still shows it.
2. Stop A with Ctrl-C. B: `sig-comm chat alex`. The contact sends `/quit`. **Pass:** it shows as text and
   the chat stays open. Type `/quit` yourself to leave.

### Step 19. Shared chat, and apps kept apart

Rows: C-4.

1. A: `"$build/agent" --listen alex`. B: `sig-comm listen`. The contact sends `to both`. **Pass:** both
   windows show it. Stop both.
2. Run:

   ```sh
   use_chats '' '"alex"'
   sudo sig-comm reload
   sig-comm send alex "must not go"
   sig-comm inbox
   use_chats '"alex"' '"alex"'
   sudo sig-comm reload
   ```

   **Pass:** the send is refused with `that is not a chat of the terminal`. `inbox` shows nothing of the
   chat. The contact gets nothing.

### Step 20. Unicode, several lines and the size limit

Rows: C-13, C-14.

```sh
printf '%s\n' 'héllo 👩‍👩‍👧 line one' 'line two' | sig-comm send alex
head -c 10240 /dev/zero | tr '\0' a | sig-comm send alex
head -c 10241 /dev/zero | tr '\0' b | sig-comm send alex
sleep 20
sig-comm inbox
```

**Pass:** the contact gets the two lines exactly as written. The row of `a` arrives as five messages and
`inbox` shows `5 of 5 parts`. The row of `b` is refused with `the text is too long to send` and nothing of it
arrives.

### Step 21. Message styles, and repeating a request

Rows: C-6, C-14. Tasks: 013 T020, 016 T021, 017 T016.

1. Run `agent_session`. Copy the `scope_id` from the first answer.
2. Put it in place of `SCOPE_ID` and paste each line.

   ```text
   {"jsonrpc":"2.0","id":2,"method":"send","params":{"scope_id":"SCOPE_ID","client_id":"check-1","chat":"alex","format":"markdown","text":"**bold** _italic_ ~~struck~~ `code` ||hidden|| one * alone"}}
   {"jsonrpc":"2.0","id":3,"method":"send","params":{"scope_id":"SCOPE_ID","client_id":"check-2","chat":"alex","text":"**bold** _italic_"}}
   ```

   **Pass:** on the contact's phone the first message shows bold, italic, struck through, monospace and a
   spoiler, and the single `*` stays visible. The second shows its marks as typed.
3. Paste the second line again. **Pass:** the answer has the same `send_id`, and the contact gets nothing
   new. Press Ctrl-C.

### Step 22. Messages that are not plain text

Tasks: 011 T002.

A: `sig-comm listen`. From the contact send: a photo, a sticker, a reaction, a voice note, a view-once
photo, a text over 2,000 characters, an edit of an earlier text, "Delete for everyone" on an earlier text,
and last the text `done`.

**Pass:** only `done` appears. `sudo sig-comm status` lists `Discarded (unsupported)` and
`Discarded (long_text)`. The contact gets nothing back. Press Ctrl-C.

### Step 23. Nothing private left in logs or status

Rows: NF-7, C-21, Q-5. Tasks: 019 T019.

A: `sig-comm listen`. The contact sends `purple walrus seven`. When it appears, press Ctrl-C. Then, with the
contact's account ID from `sudo sig-comm list-contacts`:

```sh
sudo grep -a -r "purple walrus seven" "$app/logs"
sudo grep -c "ACCOUNT_ID" "$log"
sudo sig-comm status
```

**Pass:** the first command prints nothing, the second prints `0`, and status shows no text, account ID or
contact name.

### Step 24. The service is killed while a message is on its way

Rows: RS-4, C-5, C-20.

1. Freeze the service: `sudo pkill -STOP -x sig-commd`
2. The contact sends `while frozen`. Wait 1 minute.
3. Turn Wi-Fi off. Run:

   ```sh
   sudo pkill -9 -x sig-commd
   sleep 15
   sig-comm listen
   ```

4. Turn Wi-Fi on. Wait 1 minute. **Pass:** `while frozen` appears exactly once.
5. Press Ctrl-C and run `sig-comm inbox`. **Pass:** it does not appear again.

### Step 25. Sleep

Rows: SL-1, Q-3. Tasks: 021 T020.

1. A: `sig-comm listen`. B: note `sig-comm status | grep -E 'Started|Restarts'`.
2. Unplug external displays and close the lid. After 2 minutes the contact sends `asleep 1` and `asleep 2`.
3. After an hour open the lid, run `date +%s` in B at once, and wait 1 minute.
4. Run:

   ```sh
   sudo grep -E ' (connected|disconnected)' "$log" | tail -3
   sig-comm status | grep -E 'Started|Restarts'
   ```

**Pass:** A shows both texts once. The newest `connected` number is at most 30 above your `date`.
`Started` and `Restarts` did not change.

### Step 26. Network loss

Rows: RS-2, NF-4, NF-5, Q-3.

1. A: `agent_session`. Leave it open.
2. Turn Wi-Fi off and unplug network cables. In B run this. It waits 6 minutes and keeps the Mac awake.

   ```sh
   sig-comm send alex "queued offline"
   caffeinate -i -t 360
   sig-comm status
   ```

3. **Pass:** the send says `queued`. Status answers at once, does not say `Connection: connected` and warns
   that there has been no connection for five minutes. A shows a `health` line with
   `disconnected_5_minutes`.
4. Turn Wi-Fi on, run `date +%s`, wait 1 minute, then `sudo grep ' connected' "$log" | tail -1`.
   **Pass:** that number is at most 30 above your `date`. The contact gets `queued offline` once. A shows a
   newer `health` line without the warning. Press Ctrl-C in A.
5. Run:

   ```sh
   sudo launchctl kickstart -k system/com.sig-comm.daemon
   sleep 35
   sudo grep -E ' (started|connected)' "$log" | tail -2
   ```

   **Pass:** `connected` is at most 30 above `started`.

### Step 27. Wrong clock

Rows: RS-2, C-15, Q-3.

1. In System Settings, General, Date & Time, turn off automatic time and set the date one day ahead.
2. Run `sig-comm status`, then `sig-comm send alex "wrong clock"`. **Pass:** status warns that the
   clock may be wrong. The send is refused with `unavailable` and the contact gets nothing.
3. Turn automatic time on again and wait 1 minute. Run `sig-comm send alex "right clock"`.
   **Pass:** the warning is gone and the contact gets the text once.

### Step 28. Revoke while a send is waiting

Rows: C-12.

1. Turn Wi-Fi off. Run `sig-comm send alex "must never arrive"`, then `sudo sig-comm untrust alex`.
2. Turn Wi-Fi on, wait 1 minute, run `sig-comm inbox`. **Pass:** the send shows `failed`. The contact never
   gets it.
3. Restore the contact, then have them send `hello again`.

   ```sh
   sudo sig-comm trust contact ACCOUNT_ID --as alex
   sudo sig-comm reload
   ```

### Step 29. Rename a contact

Tasks: 026 T004.

1. A: `agent_session`. The contact sends `keep me`. When it appears, press Ctrl-C.
2. Run:

   ```sh
   use_chats '"alex", "alexa"' '"alex", "alexa"'
   sudo sig-comm rename alex alexa
   sudo launchctl kickstart -k system/com.sig-comm.daemon
   sleep 15
   use_chats '"alexa"' '"alexa"'
   sudo sig-comm reload
   ```

3. A: `agent_session`. **Pass:** `keep me` comes again, now with `"chat":"alexa"`. Press Ctrl-C.
4. Rename back:

   ```sh
   use_chats '"alex", "alexa"' '"alex", "alexa"'
   sudo sig-comm rename alexa alex
   use_chats '"alex"' '"alex"'
   sudo sig-comm reload
   ```

### Step 30. Changed identity

Rows: C-8. Only if the contact's phone is yours. Otherwise skip it and use step 44.

Reinstall Signal on the contact's phone with the same number, then send a text to the test account.

**Pass:** `sudo sig-comm list-contacts` shows the contact as suspended and the text reaches no app. Run
`sudo sig-comm verify alex`, compare the numbers, type `yes`. New texts arrive again.

### Step 31. Idle memory and processor time

Rows: NF-1, NF-2, Q-1. Tasks: 023 T008.

A: `sig-comm listen`. The contact sends nothing meanwhile. Run this three times, changing `1` to `2` and `3`.
Each run takes about 11 minutes.

```sh
caffeinate -i scripts/measure-idle.sh | tee ~/sig-comm-idle-1.txt
```

**Pass:** all three end `result: passed`. Copy the memory and processor lines into Evidence.

## Part 4. A real group

**Group support has only run against a simulated group service.** A refusal where it should work may be a
defect, so write down what you saw. You chose on 2026-12-25 to build it before this proof.

The group holds the test account, the contact and the guest. The test account must be a group admin.

### Step 32. Approve the group

Rows: G-1, G-2. Tasks: 024 T002, 024 T023.

1. The contact writes a text in the group.
2. Run:

   ```sh
   sudo sig-comm pending
   date +%s
   sudo sig-comm trust group GROUP_ID --as crew
   date +%s
   sudo sig-comm list-groups
   ```

**Pass:** the question shows the right title and every member (G-1). The two times are under 120 apart.
`list-groups` shows `crew` with its members.

### Step 33. Receive from the group

Rows: G-2, C-9.

```sh
use_chats '"alex", "crew"' '"alex"'
sudo sig-comm reload
sig-comm listen
```

1. The guest writes in the group. **Pass:** it appears as `[crew]` with their account ID (G-2).
2. The guest writes to the test account directly. **Pass:** it does not appear, and after Ctrl-C
   `sudo sig-comm pending` lists them.

### Step 34. Reply to the group once

Rows: G-5, C-11. Tasks: 025 T021.

```sh
sig-comm send crew "group reply one"
sig-comm send "alex,crew" "to a list"
sleep 10
sig-comm inbox
```

**Pass:** the contact and the guest each see `group reply one` exactly once, the test phone shows it, and
the result says `sent` with `2 of 2 members`. The second send is refused and nobody gets `to a list`.

### Step 35. Someone leaves and joins

Rows: G-3, C-9. Tasks: 024 T023.

1. On the test phone remove the guest from the group. The contact writes in the group. Run
   `sig-comm send crew "without the guest"`. **Pass:** the contact gets it, the guest does not, and
   `sig-comm inbox` shows `1 of 1 members`.
2. Add the guest back. The contact writes in the group. Run `sudo sig-comm list-groups` and
   `sig-comm send crew "before confirming"`. **Pass:** `crew` shows `paused` and the send is refused.
3. Run `sudo sig-comm confirm-group crew`. **Pass:** it shows the guest under
   `Joined since the last approval`. Type `yes`.
4. Run `sig-comm send crew "after confirming"`. **Pass:** both get it once.

### Step 36. The group service cannot be reached

Rows: G-4.

This blocks Signal's group service on this Mac only. Remove the line again in item 4.

1. Run:

   ```sh
   echo '127.0.0.1 storage.signal.org' | sudo tee -a /etc/hosts
   sudo launchctl kickstart -k system/com.sig-comm.daemon
   sleep 15
   sig-comm listen
   ```

2. The guest writes `blocked` in the group. Wait 1 minute, then press Ctrl-C.
3. Run `sig-comm send crew "must not go yet"`, then `sig-comm status`.
   **Pass:** `blocked` never appeared, no member has `must not go yet`, and status shows
   `membership_unconfirmed` or a blocked chat.
4. Run:

   ```sh
   sudo sed -i '' '/storage\.signal\.org/d' /etc/hosts
   sudo launchctl kickstart -k system/com.sig-comm.daemon
   ```

   A send that said `queued` may arrive now. That is expected.

### Step 37. Disappearing messages in the group

Tasks: 025 T021.

Turn on disappearing messages in the group. The guest writes. Run `sig-comm send crew "timer on"`.

**Pass:** the guest's text reaches no app and the send is refused. Turn the timer off.

## Part 5. Seven days

### Step 38. Seven days of traffic

Rows: Q-7. Tasks: 023 T013.

The script sends `test 1`, `test 2` and so on to the contact every 15 minutes, about 670 messages, and
records what comes back. It holds the terminal's connection, so `send`, `inbox`, `listen` and `chat` are
refused until it ends.

1. A: `scripts/long-run.sh run ~/sig-comm-seven-days alex`
2. The contact sends `test 1`, `test 2` and so on, a few each day. They must not send while the script is not
   running, such as during a restart: sig-comm discards those by design.
3. During the week, sleep the Mac overnight, turn the network off for an hour, and restart the Mac once.
   Note each in B, for example `scripts/long-run.sh note ~/sig-comm-seven-days "network off 1 hour"`.
   After the restart, run item 1 again.
4. When A says the run is complete, write the numbers the contact's phone shows into
   `~/sig-comm-seven-days/contact-got.txt`, for example `1-40 42 43-99`.
5. Run this, putting the highest number the contact sent in place of `N`.

   ```sh
   scripts/long-run.sh reconcile ~/sig-comm-seven-days ~/sig-comm-seven-days/contact-got.txt --sent N
   ```

**Pass:** `result: passed`.

## Part 6. Upgrade, relink and uninstall

Do this last. It ends with everything removed.

### Step 39. Upgrade

Rows: RS-8, Q-6. Tasks: 022 T022.

1. Build a second release with a higher version, in a copy so this folder stays unchanged.

   ```sh
   rsync -a --exclude target --exclude .git ~/Dev/workspace/sig-comm/ ~/sig-comm-next/
   cd ~/sig-comm-next
   sed -i '' 's/^version = "0.1.0"$/version = "0.1.1"/' Cargo.toml
   cargo update --workspace --offline
   CARGO_TARGET_DIR=~/Dev/workspace/sig-comm/target bash scripts/release.sh ~/sig-comm-build-2
   cd ~/Dev/workspace/sig-comm
   ```

2. A: `agent_session`. The contact sends `survives upgrade`. When it appears, press Ctrl-C.
3. Try a wrong checksum: `sudo sig-comm upgrade ~/sig-comm-build-2 --sha256 0000`
   **Pass:** `refused`, and `sig-comm status` shows the same `Started` time.
4. Upgrade, with the checksum printed by item 1 in place of `CHECKSUM`.

   ```sh
   time sudo sig-comm upgrade ~/sig-comm-build-2 --sha256 CHECKSUM
   sig-comm --version
   sig-comm status
   ```

   **Pass:** `upgraded: 0.1.0 -> 0.1.1` in under 2 minutes, then ready and connected.
5. A: `agent_session`. **Pass:** `survives upgrade` comes again. Press Ctrl-C.

### Step 40. The phone removes the device

Tasks: 008 T022.

1. On the test phone remove the linked device. **Pass:** within a minute `sig-comm status` says
   `The phone removed this device from the Signal account.`
2. Run `sudo sig-comm link`. **Pass:** it lists what linking again discards. Type `yes`, scan, type `yes`.
   `sudo sig-comm list-contacts` then shows no contacts.

### Step 41. Uninstall

Rows: RS-9, Q-6. Tasks: 021 T017.

1. Run `sudo sig-comm uninstall` and type `keep`. Then:

   ```sh
   dscl . -read /Users/_sigcomm
   sudo ls -l "$app"
   ```

   **Pass:** the account is not found, and what remains belongs to `root` with no access for others.
2. Install again: `sudo ~/sig-comm-build-2/sig-comm install`. **Pass:** `sig-comm status` shows it is
   still linked.
3. Run `sudo sig-comm uninstall` and type `delete`. Then:

   ```sh
   sudo ls "$app"
   ls /usr/local/bin/sig-comm /Library/LaunchDaemons/com.sig-comm.daemon.plist
   dscl . -read /Users/_sigcomm
   ```

   **Pass:** the first folder is gone or holds no `data`, `bin` or `settings.toml`. The two files are gone and
   the account is not found. Your own accounts are unchanged.
4. Remove the linked device on the test phone, then `rm -rf ~/sig-comm-build-1 ~/sig-comm-build-2 ~/sig-comm-next`.

### Step 42. Publish a preview (optional)

Tasks: 028 T004.

This creates a tag and a release on GitHub. Run `bash scripts/publish-release.sh v0.1.0-preview.1`, then
follow [install.md](install.md).

**Pass:** the checksum line ends in `OK`, and macOS does not block the programs.

**Done 2026-12-29** with `v0.1.0-preview.1`: the checksum line ended in `OK`, and the downloaded programs
installed without a macOS block.

## Part 7. Sign off

### Step 43. Failure cases

Rows: Q-8. Tasks: 023 T021.

Read "Cases that must survive failure" in [requirements.md](requirements.md) beside rows C-1 to C-21.

**Pass:** every case has a result you accept, after step 44.

### Step 44. Rows where tests stand in

Some cases cannot be forced on a real service, or only in part. Step 1 runs the tests named in the Results table.
Decide for each whether that is enough. If you accept, write `Passed` and add `accepted on tests` to
Evidence.

- **RS-3:** the watchdog. No step can stall a real service.
- **RS-4:** a power cut. Step 24 and the tests kill processes only.
- **RS-8:** rollback and an interrupted upgrade. Step 39 shows a refusal and a success.
- **NF-6:** the old-release warning, unless step 13 showed it.
- **NF-7:** FileVault off or unknown. Turning it off is not worth it.
- **NF-8:** log rotation and a full budget under load.
- **C-6, C-7, C-19:** lost answers, a stalled reader, full limits and a failed disk sync.
- **C-8:** a changed identity, unless you ran step 30.
- **C-13:** the 20 messages a minute and 65,536 byte limits.
- **C-14:** broken frames and styles split across parts.
- **C-15:** expiry during sleep and Signal's retry delays.
- **C-16:** the FileVault states.
- **C-20:** a frozen main loop.
- **Q-4:** a full disk and a failed sync.

### Step 45. Owner review

When every row is `Passed`, add this as a line of its own under the Results table, with your name and the
date in place of the capitals:

```text
Owner review: accepted by NAME on YYYY-MM-DD
```

```sh
bash scripts/check-evidence.sh
```

**Pass:** `release: approved`.

## Results

`Simulated only` means automated tests passed with a stand-in for Signal or the Mac. Test paths are under
`crates/`. The test files named below passed again on 2026-12-30 (step 1).

| Case | What | Result | Date | Owner | Evidence |
| --- | --- | --- | --- | --- | --- |
| PF-2 | Build and tests on macOS and Linux, service on macOS (steps 3, 5) | Not run | - | - | macOS tests passed (step 1), Linux not run |
| RS-1 | Starts at boot and stays (steps 5, 11) | Simulated only | 2026-12-24 | - | `cli/tests/installation.rs` |
| RS-2 | Stays up without a network or a valid clock (steps 11, 26, 27) | Simulated only | 2026-12-24 | - | `daemon/tests/send_admission.rs`, `core/tests/clock.rs` |
| RS-3 | Watchdog (step 44) | Simulated only | 2026-12-24 | - | `daemon/tests/watchdog.rs`, `core/tests/progress.rs` |
| RS-4 | Committed work survives a crash (step 24) | Simulated only | 2026-12-24 | - | `store/tests/forced_stops.rs` |
| RS-5 | One owner of the data (step 9) | Simulated only | 2026-12-24 | - | `daemon/tests/admin_control.rs`, `store/tests/storage.rs` |
| RS-6 | Blocked state (step 7) | Simulated only | 2026-12-24 | - | `daemon/tests/admin_control.rs` |
| RS-7 | Start time, last exit, restarts (step 9) | Simulated only | 2026-12-24 | - | `daemon/tests/health_reporting.rs` |
| RS-8 | Upgrade and rollback (step 39) | Simulated only | 2026-12-24 | - | `cli/tests/upgrade.rs`, `cli/tests/upgrade_recovery.rs` |
| RS-9 | Install and uninstall remove only their own (step 41) | Simulated only | 2026-12-24 | - | `cli/tests/installation.rs`, `cli/tests/install_steps.rs` |
| NF-1 | Idle memory (step 31) | Simulated only | 2026-12-24 | - | [Measured so far](#measured-so-far) |
| NF-2 | Idle processor time (step 31) | Simulated only | 2026-12-24 | - | [Measured so far](#measured-so-far) |
| NF-3 | Send latency, three trials of 1,000 | Missed | 2026-12-30 | - | [Measured so far](#measured-so-far) |
| NF-4 | Connect within 30 seconds, stop within 5 (steps 9, 26) | Simulated only | 2026-12-24 | - | `daemon/tests/stopping.rs`, `core/tests/reconnect.rs` |
| NF-5 | Health (step 26) | Simulated only | 2026-12-24 | - | `daemon/tests/status_format.rs` |
| NF-6 | Warning for an old pinned release (step 13) | Simulated only | 2026-12-24 | - | `daemon/tests/status_format.rs` |
| NF-7 | Privacy and FileVault warning (steps 6, 13, 23) | Simulated only | 2026-12-24 | - | `daemon/tests/private_logs.rs`, `daemon/tests/admin_control.rs` |
| NF-8 | Data budget (step 8) | Simulated only | 2026-12-24 | - | `store/tests/storage.rs` |
| SL-1 | Checks the connection after wake (step 25) | Simulated only | 2026-12-24 | - | `daemon/tests/latency.rs`, `core/tests/clock.rs` |
| SL-2 | Signal's storage limits are in the setup instructions | Passed | 2026-12-24 | - | [account.md](account.md#keep-the-account-usable) |
| C-1 | No listener: the text is discarded and counted (step 17) | Simulated only | 2026-12-24 | - | `daemon/tests/replay_order.rs`: `counts_one_discard_per_message_when_nobody_listens` |
| C-2 | Interrupted `listen`, second command (step 18) | Simulated only | 2026-12-24 | - | `daemon/tests/terminal_program.rs`, `cli/tests/terminal_session.rs` |
| C-3 | Hostile text in `chat` (step 18) | Simulated only | 2026-12-24 | - | `cli/tests/terminal_session.rs`, `cli/tests/messaging_commands.rs`, `daemon/tests/delivery.rs` |
| C-4 | Terminal cannot touch an app's chat (step 19) | Simulated only | 2026-12-24 | - | `daemon/tests/terminal_program.rs` |
| C-5 | Kill around each commit and acknowledgement (step 24) | Simulated only | 2026-12-24 | - | `daemon/tests/receiving_forced_stops.rs`, `daemon/tests/replay_order.rs` |
| C-6 | Lost acceptance answer (steps 21, 44) | Simulated only | 2026-12-24 | - | `daemon/tests/send_admission.rs` |
| C-7 | Lost answer midway through several parts (step 44) | Simulated only | 2026-12-24 | - | `daemon/tests/formatted_sends.rs`, `daemon/tests/sending_interruptions.rs` |
| C-8 | Changed identity (step 30) | Simulated only | 2026-12-24 | - | `daemon/tests/contact_trust.rs` |
| C-9 | Join and leave an approved group (steps 33, 35) | Simulated only | 2026-12-25 | - | `daemon/tests/group_receiving.rs`, `daemon/tests/group_sending.rs` |
| C-10 | Claiming another app (step 15) | Simulated only | 2026-12-24 | - | `daemon/tests/app_connections.rs` |
| C-11 | One contact or group is accepted, a list is refused (step 34) | Simulated only | 2026-12-25 | - | `contract/examples/invalid/chat-list.jsonl`, `daemon/tests/group_sending.rs` |
| C-12 | Revoke or remap, reuse a name (step 28) | Simulated only | 2026-12-24 | - | `daemon/tests/handover.rs` |
| C-13 | Limits at and one over (steps 20, 44) | Simulated only | 2026-12-24 | - | `core/tests/receiving.rs`, `daemon/tests/formatted_sends.rs` |
| C-14 | Unicode, bad frames, split styles (steps 20, 21) | Simulated only | 2026-12-24 | - | `contract/tests/malformed_input.rs`, `core/tests/formatting.rs` |
| C-15 | Sleep past expiry, clock change, server delay (step 27) | Simulated only | 2026-12-24 | - | `daemon/tests/send_admission.rs`, `core/tests/clock.rs`, `core/tests/reconnect.rs`, `daemon/tests/replay_order.rs` |
| C-16 | FileVault off, unknown, on (steps 2, 44) | Simulated only | 2026-12-24 | - | `platform/tests/disk_encryption.rs`, `daemon/tests/admin_control.rs` |
| C-17 | Raise and lower the data budget (step 8) | Simulated only | 2026-12-24 | - | `store/tests/storage.rs` |
| C-18 | Damaged settings or data (step 7) | Simulated only | 2026-12-24 | - | `daemon/tests/admin_control.rs`, `store/tests/storage.rs` |
| C-19 | Stalled reader, full limits, failed sync (step 44) | Simulated only | 2026-12-24 | - | `daemon/tests/app_connections.rs`, `store/tests/storage.rs` |
| C-20 | Repeated kills, stall, second instance (steps 9, 24) | Simulated only | 2026-12-24 | - | `daemon/tests/sending_interruptions.rs`, `daemon/tests/watchdog.rs` |
| C-21 | No private data in files and output (steps 2, 6, 23) | Simulated only | 2026-12-24 | - | `daemon/tests/private_logs.rs`, `daemon/tests/status_format.rs` |
| Q-1 | Performance, storage and per-app shares (steps 8, 31) | Not run | - | - | `daemon/tests/app_connections.rs` |
| Q-2 | Install, restart, update, offline start, logout, user switch (steps 5, 11, 12) | Not run | - | - | - |
| Q-3 | Sleep, network, clock, watchdog, second instance (steps 9, 25 to 27) | Simulated only | 2026-12-24 | - | Rows RS-2, RS-3, RS-5, SL-1 |
| Q-4 | Disk full, failed sync, damaged settings, denied access (step 7) | Simulated only | 2026-12-24 | - | Rows C-17 to C-19 |
| Q-5 | Ordinary user, FileVault, diagnostics, release age (steps 6, 23) | Simulated only | 2026-12-24 | - | Rows NF-5 to NF-7 |
| Q-6 | Failed upgrade, uninstall keeping and deleting (steps 39, 41) | Simulated only | 2026-12-24 | - | Rows RS-8, RS-9 |
| Q-7 | Seven days with outages (step 38) | Not run | - | - | - |
| Q-8 | Every failure case linked and reviewed by the owner (step 43) | Not run | - | - | - |
| G-1 | Read one real group (step 32) | Not run | - | - | - |
| G-2 | Approve a real group in under two minutes, receive from a non-contact (steps 32, 33) | Not run | - | - | - |
| G-3 | A real join and departure (step 35) | Not run | - | - | - |
| G-4 | Refusal when the group service is unreachable (step 36) | Not run | - | - | - |
| G-5 | One reply to a real group, seen once (step 34) | Not run | - | - | - |
| F-1 | Numbers shared and hidden, in `pending` ([trials](#first-use-feedback-specs-029-to-033)) | Not run | - | - | - |
| F-2 | Own texts from the phone and a linked device ([trials](#first-use-feedback-specs-029-to-033)) | Not run | - | - | - |
| F-3 | Note to Self with official apps ([trials](#first-use-feedback-specs-029-to-033)) | Not run | - | - | - |
| F-4 | Typed line kept in real terminal apps ([trials](#first-use-feedback-specs-029-to-033)) | Not run | - | - | - |

## Measured so far

On an Apple M1 Pro with 16 GB, against the simulated Signal. No real account was used. The send latency
trials and the idle figures were measured before group support was added.

| Measurement | Target | Result |
| --- | --- | --- |
| Send latency, 99th percentile, three trials of 1,000 sends of 1 KiB (NF-3, 2026-12-24) | Below 50 ms | 36.1, 29.5 and 28.9 ms. Passed |
| Idle memory, daemon code with no app connected | At most 30 MB, target 15 | 8.2 MB |
| Idle processor time, same run | Below 0.5% of a core | 0.023% |
| Idle memory and processor time, daemon code, ten minutes (2026-12-30) | 30 MB and 0.5% | 8.3 MB and 0.028%. Passed |
| Send latency, 99th percentile, one trial of 1,000 sends (NF-3, 2026-12-30) | Below 50 ms | 97.1 ms, median 19.6 ms. Missed |
| Arrival to a reading app, 99th percentile | 50 ms | 28.2 ms |
| One durable 2 KiB save, 99th percentile, three runs | Below 15 ms | 16.0, 15.0 and 15.2 ms. Missed twice |
| Accepting a send, 99th percentile, six runs | Below 15 ms | 15.1 to 20.6 ms. Missed |
| Receiving a message, 99th percentile | Plan: 30 ms | 27.3 and 35.6 ms |
| Reading the largest request line | Below 5 ms | 4.2 to 4.4 ms |

The trial of 2026-12-30 ran on battery with Low Power Mode on and a load average near 5.5, so it cannot be
compared with the earlier ones. The cause of the miss has not been established. Repeat it on mains power
with Low Power Mode off.

To repeat the latency trials, about 36 minutes each:
`cargo test --release -p sig-comm-daemon --all-features --test latency -- --ignored --nocapture`

## First-use feedback (specs 029 to 033)

On 2026-12-30, `bash scripts/check.sh --offline --all` passed all ten checks: 1291 tests, none failed, 14
left for a run by hand. That is against the simulated Signal. `tests/latency.rs` was corrected afterwards,
because its long trial stopped at a health notice it did not expect.

Stored data: a waiting sender's entry has a new record version that keeps the number. A build from before
this change cannot read such an entry. Old entries are still read. Specs 030 and 032 add the owner's own
texts and Note to Self to what is stored. Going back to an older build was not tried.

These trials need you, the official apps and a real terminal. Follow the linked guide, then fill the row in
[Results](#results). A stable release requires all four.

- F-1: [a number with sharing on, and the fallback with it off](../specs/029-show-sender-number/quickstart.md)
- F-2: [texts from the phone and a second linked device](../specs/030-show-own-messages/quickstart.md), direct
  and group, shown as `me` with no echo
- F-3: [Note to Self both ways](../specs/032-note-to-self/quickstart.md), after a restart and with one app
  turned off. A missing, repeated or wrongly attributed note from the official phone blocks a release.
- F-4: [a half-typed line stays whole](../specs/031-improve-terminal-chat/quickstart.md) when a message
  arrives, in each terminal app you use

Also not run, and not required by the check: `list-contacts`, `list-groups` and the status label on the
installed service ([033](../specs/033-clarify-status-and-lists/quickstart.md)), and these trials on Linux.

## Behaviour to confirm

These choices were made while building and you have not confirmed them. Say so if one is wrong.

- A received message is confirmed only after replaced session keys are erased. Confirming first would save
  about 8 ms and leave old keys on disk longer.
- Once 63 messages wait at Signal for one app's room, nothing more is taken in for any app.
- A reload that would discard a removed app's events asks first. A start discards nothing.
- A repeated `client_id` more than 24 hours after its result sends again.
- A suspended chat is refused as `denied_chat`.
- Copies to your own devices do not count toward the 30 sends a minute.
- A connection that loses any chat is closed, even if the app keeps others.
- `verify` discards what a half-saved suspension left, without reporting a count.
- Status shows times in UTC. A removed app's discard counts are forgotten. A watchdog exit shows as
  `unknown`.
- `chat` continues after a refused line and exits with status 1. A lost answer is reported as `unknown`
  without a repeat. The terminal shows no health notices.
