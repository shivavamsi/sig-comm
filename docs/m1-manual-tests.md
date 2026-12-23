# M1: the tests to run on your Mac

Only you can run these: they need `sudo` and two phones. None has been run yet.
Note times and anything that differs, so it can go into [evidence/m1.md](evidence/m1.md).

| Steps | Needs | Closes tasks |
| --- | --- | --- |
| 1 to 6 | `sudo` | 005 T013 and T021, 006 T008 and T021 |
| 7 to 18 | The test phone, a contact's phone | 008 T022, 009 T025, 011 T002, 012 T021 |

## Set up

Use two Terminal windows: **A** runs the daemon, **B** runs the commands. Have ready your `sudo`
password, the test phone and another phone with Signal (the contact).

**1. Window A.** The programs are copied because building a test replaces those in `target/release`
with ones that hold the simulated Signal.

```sh
cd ~/Dev/workspace/sig-comm
cargo build --release --locked -p sig-comm-daemon -p sig-comm-cli
mkdir -p target/m1
cp target/release/sig-commd target/release/sig-comm target/m1/
base=/private/var/sig-comm-try
sudo mkdir -m 755 "$base"
sudo mkdir -m 700 "$base/run" "$base/data" "$base/logs"
sudo chown "$(id -u)" "$base/run" "$base/data" "$base/logs"
printf 'data_budget_mb = 50\n' | sudo tee "$base/settings.toml" > /dev/null
sudo chown "root:$(id -g)" "$base/settings.toml"
sudo chmod 640 "$base/settings.toml"
target/m1/sig-commd --base-folder "$base"
```

The last line is the daemon. Below, **start** means run that line in A again, and **stop** means
Ctrl-C in A.

**2. Window B.**

```sh
cd ~/Dev/workspace/sig-comm
base=/private/var/sig-comm-try
admin() { sudo target/m1/sig-comm --base-folder "$base" "$@"; }
```

## Root and another account (window B)

**3. Refusals.** The other account is `nobody`, which macOS already has. It has no login and is not on
the login screen, so there is nothing to create.

```sh
admin status
target/m1/sig-comm --base-folder "$base" reload
cp target/m1/sig-comm /tmp/sig-comm-try
sudo -u nobody /tmp/sig-comm-try --base-folder "$base" reload
sudo -u nobody ls "$base/data" "$base/logs"
target/m1/sig-commd --base-folder "$base"
sudo -v && SIG_COMM_OTHER_ACCOUNT=nobody cargo test -p sig-comm-platform --test private_files -- --ignored
```

Expected, in order (`cp` prints nothing):

- blocked, not linked
- told to use `sudo`
- an error for `nobody`
- "Permission denied" twice
- "another daemon is using the folder"
- the tests pass

**4. An unknown setting.** `reload` should refuse and name `not_a_setting`.

```sh
printf 'data_budget_mb = 50\nnot_a_setting = 1\n' | sudo tee "$base/settings.toml" > /dev/null
admin reload
printf 'data_budget_mb = 50\n' | sudo tee "$base/settings.toml" > /dev/null
```

**5. Settings that others can write.** Run `sudo chmod 666 "$base/settings.toml"`, then stop and
start. `admin status` should say the file is not protected. Put it right:

```sh
sudo chmod 640 "$base/settings.toml"
admin reload
```

**6. 100 forced stops.** Stop the daemon first. Afterwards, start it; `admin status` should answer
as in step 3.

```sh
sudo -v
for round in $(seq 100); do
  printf 'data_budget_mb = %s\n' $((50 + round % 2 * 10)) | sudo tee "$base/settings.toml" > /dev/null
  target/m1/sig-commd --base-folder "$base" & daemon=$!
  sleep 1
  admin reload > /dev/null 2>&1 &
  sleep "0.0$((RANDOM % 5))"
  kill -9 "$daemon"
  wait
done
```

## A real account (daemon running)

**7. Decline a link.** Make window B at least 55 columns by 30 lines. Run `admin link`, scan with
the test phone (Signal, Settings, Linked devices) and answer `no`. `admin status` should still say
not linked.

**8. Link.** `admin link` again, answer `yes`. Note the time, from the command to `ready` (limit
3 minutes). `admin status` should say ready.

**9. No secret saved.** This should print nothing:

```sh
sudo grep -a -r "sgnl://" "$base/logs" "$base/data"
```

**10. Approve the contact.** On the contact's phone, turn disappearing messages off in the chat and
write to the test account. Then:

```sh
admin pending
admin trust contact ACCOUNT_ID --as alex
```

Note the time from `pending` to approved (limit 1 minute). Then, **with the daemon still running**,
write once more from the contact's phone and wait 10 seconds: sig-comm sends nothing to a chat until a
message has shown that its timer is off.

**11. Send one message and receive one.** The daemon must be stopped: press Ctrl-C in A. In B,
define this shortcut, then run it:

```sh
exchange() { SIG_COMM_BASE_FOLDER="$base" SIG_COMM_CONTACT=alex cargo test --release --locked -p sig-comm-daemon --test live_exchange -- --ignored --nocapture; }
exchange
```

`exchange` is a test program that stands in for the daemon. It connects, sends alex one text, listens
for 2 minutes and prints what it saw. The first run compiles before it prints anything.

When it prints `Answer from the contact's phone now`, reply from the contact's phone. After 2 minutes
you get lines like these:

```text
Result of the send: Some(SendResult { outcome: Sent, reason: None, confirmed_parts: 1, total_parts: 1 })
Received now: ["hi"]
Waiting for an app: ["hello again", "hi"]
Discarded so far: []
```

| Line | Meaning |
| --- | --- |
| `Result of the send` | What became of the text sig-comm sent |
| `Received now` | Texts from alex that arrived during this run |
| `Waiting for an app` | Every text from alex that is stored |
| `Discarded so far` | How many messages have been thrown away in all, by reason |

It passes when all of these hold:

- The contact's phone got `sig-comm live test …` once.
- The test phone shows that message in the chat with the contact.
- The result says `outcome: Sent`, `Received now` holds your reply, and the run ends with
  `test result: ok`.

If it says `stop the daemon first`, press Ctrl-C in A. If it says `TimerUnknown` and `Received now`
holds a message from the contact, run `exchange` again. If `Received now` is empty, write from the
contact's phone and then run `exchange` again.

**12. Messages that are not plain text.** The daemon stays stopped. Send all of these first, so that
there is no rush. From the contact's phone:

1. A photo.
2. A sticker.
3. A reaction to any message.
4. A voice note.
5. A view-once photo.
6. A text longer than 2,000 characters.
7. A message in a group that has both accounts.
8. An edit of your reply from step 11.
9. "Delete for everyone" on the text you sent in step 10.
10. The text `done`.

Then run `exchange` in B. No reply is needed. It passes when:

- `Received now` holds only `done`.
- `Discarded so far` lists `Unsupported` and `LongText`.
- The contact's phone got nothing from the test account except the new `sig-comm live test …`.

**13. A message that is never confirmed.** This checks that a message the daemon could not confirm is
kept once, not twice.

1. In A, start the daemon: `target/m1/sig-commd --base-folder "$base"`
2. In B, run `admin status` until it says `ready`.
3. In A, press Ctrl-Z. The daemon is now frozen.
4. From the contact, send `while frozen`. Wait 1 minute.
5. In A, run `kill -9 %1`, which kills the frozen daemon.
6. In B, run `exchange`. No reply is needed.

It passes when `while frozen` appears exactly once in `Waiting for an app`.

**14. Wake from sleep.** Unplug any external display, or the Mac may stay awake with the lid closed.

1. In A, start the daemon: `target/m1/sig-commd --base-folder "$base"`
2. Close the lid.
3. From the contact, send `asleep 1` and `asleep 2`. Leave the Mac closed for 10 minutes.
4. Open the lid and at once run `date +%s` in B. Note the number.
5. Wait 1 minute, then run `grep ' connected' "$base/logs/sig-comm.log" | tail -3`
6. In A, press Ctrl-C.
7. In B, run `exchange` and reply once when it asks.

It passes when:

- The first number on the newest `connected` line is at most 30 higher than your note. It may be a
  little lower, if the daemon was quicker than your typing.
- `Waiting for an app` holds `asleep 1` and `asleep 2`, each once.

**15. Network loss.**

1. In A, start the daemon: `target/m1/sig-commd --base-folder "$base"`
2. Turn Wi-Fi off, and unplug any network cable. Wait 1 minute.
3. In B, run `admin status`. It should answer within a second.
4. Turn Wi-Fi on and at once run `date +%s`. Note the number.
5. Wait 1 minute, then run `grep ' connected' "$base/logs/sig-comm.log" | tail -1`

It passes when that line's first number is at most 30 higher than your note.

**16. Memory and processor time.** Leave the daemon running and send nothing. In B, run this. It keeps
the Mac awake for 10 minutes and then measures:

```sh
caffeinate -i -t 600; ps -o rss=,time=,etime= -p "$(pgrep -x sig-commd)"
```

It prints three values, for example `14208 0:01.12 12:30`:

| Value | Meaning | Limit |
| --- | --- | --- |
| First | Memory in KB | At most 30720. The target is 15360 |
| Second | Processor time used since the start | At most 3 seconds for each 10 minutes of the third value |
| Third | How long the daemon has been running | None |

**17. Remove the device and link again.** The daemon stays running.

1. On the test phone, open Signal, Settings, Linked devices and remove the device you added in step 8.
2. In B, run `admin status`. It should say `The phone removed this device from the Signal account.`
   If it still says `ready`, wait a minute and try again.
3. Run `admin link`. It lists what linking again will discard and asks you to type `yes`.
4. Scan the code with the test phone, then type `yes` to the second question.
5. Run `admin list`. It should say `No contacts are trusted.`

**18. Clean up.**

1. On the test phone, remove the linked device again.
2. In A, press Ctrl-C.
3. In B, run:

   ```sh
   sudo rm -r "$base"
   rm /tmp/sig-comm-try
   ```

## FileVault (optional, any time)

The test runs leave out the check against this Mac's own FileVault status, since a Mac may not report
it. Where it does, this passes:

```sh
cargo test --locked -p sig-comm-platform --test disk_encryption -- --ignored
```
