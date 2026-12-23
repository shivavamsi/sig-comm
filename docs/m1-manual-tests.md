# M1: the tests only you can run

These need Linux, root, a second account, a phone or an official Signal app. Nothing here has been
run yet. Note times and anything that differs, so it can go into [evidence/m1.md](evidence/m1.md).

| Section | Needs | Closes tasks |
| --- | --- | --- |
| Linux | A pull request | The `check.sh` task of 005 to 012 |
| Steps 1 to 6 | `sudo`, one more ordinary account | 005 T013 and T021, 006 T008 and T021 |
| Steps 7 to 18 | The test phone, a contact's phone | 008 T022, 009 T025, 011 T002, 012 T021 |

## Linux

Commit, push the branch and open a pull request. The `checks` workflow runs
`scripts/check.sh --all` on `macos-26` and `ubuntu-26.04`, and `check-suites` runs the script suites
there too. M1 has never been built on Linux, so expect to find something. The jobs stop after 30 and
60 minutes. Neither has run on GitHub in this form, and a first build has no cache.

## FileVault

The check against this Mac's own FileVault status is left out of the test runs, since a Mac may not
report it. Where it does, this should pass:

```sh
cargo test --locked -p sig-comm-platform --test disk_encryption -- --ignored
```

## Set up

Use two Terminal windows: **A** runs the daemon, **B** runs the commands. Have ready your `sudo`
password, a second account of the Standard kind (System Settings, Users & Groups), the test phone,
and another phone with Signal (the contact). `other` below is the second account's name, the one its
home folder has.

**1. Window A.** The programs are copied because building a test replaces those in `target/release`
with ones that hold the simulated Signal.

```sh
cd /Users/vamsi/Dev/workspace/sig-comm
cargo build --release --locked -p sig-comm-daemon -p sig-comm-cli
mkdir -p target/m1
cp target/release/sig-commd target/release/sig-comm target/m1/
base=/private/var/sig-comm-try
other=NAME_OF_THE_SECOND_ACCOUNT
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
cd /Users/vamsi/Dev/workspace/sig-comm
base=/private/var/sig-comm-try
other=NAME_OF_THE_SECOND_ACCOUNT
admin() { sudo target/m1/sig-comm --base-folder "$base" "$@"; }
```

## Root and a second account (window B)

**3. Refusals.**

```sh
admin status
target/m1/sig-comm --base-folder "$base" reload
cp target/m1/sig-comm /tmp/sig-comm-try
sudo -u "$other" /tmp/sig-comm-try --base-folder "$base" reload
sudo -u "$other" ls "$base/data" "$base/logs"
target/m1/sig-commd --base-folder "$base"
sudo -v && SIG_COMM_OTHER_ACCOUNT="$other" cargo test -p sig-comm-platform --test private_files -- --ignored
```

Expected, in order (`cp` prints nothing):

- blocked, not linked
- told to use `sudo`
- an error for the other account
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

Note the time from `pending` to approved (limit 1 minute). Then **write once more** from the
contact's phone: sig-comm sends nothing to a chat until a message has shown that its timer is off.

**11. Exchange a message.** Stop the daemon, then:

```sh
SIG_COMM_BASE_FOLDER="$base" SIG_COMM_CONTACT=alex cargo test --release --locked -p sig-comm-daemon --test live_exchange -- --ignored --nocapture
```

When it says to answer, reply from the contact within 2 minutes. Expected: the contact got
`sig-comm live test …` once, the test phone shows it in that chat, and your reply is under
`Received now`.

**12. Unsupported kinds.** Run the step 11 command again. From the contact send a photo, a sticker,
a reaction, a voice note, a view-once photo, a text of more than 2,000 characters, a message in a
group that holds both accounts, an edit of an earlier text and a "delete for everyone", then the
text `done`. Expected: `Received now` holds only ordinary texts, `Discarded so far` has grown, and
nothing is sent back besides the test message. Run it again if the time runs out.

**13. A delivery that is not confirmed.** Start, then press Ctrl-Z in A. Write `while frozen` from
the contact, wait a minute, and run `kill -9 %1` in A. Run the step 11 command and note how many
times `while frozen` appears (expected: once).

**14. Wake from sleep.** Start. Run `date +%s`, close the lid for 10 minutes and write twice from
the contact meanwhile. Open the lid and run:

```sh
date +%s
grep connected "$base/logs/sig-comm.log" | tail -3
```

The first `connected` after you opened the lid gives the time to reconnect. Stop, run the step 11
command and reply once: both texts should be under `Waiting for an app`.

**15. Network loss.** Start. Turn Wi-Fi off for a minute; `admin status` should still answer within
a second. Turn it on; the `grep` line of step 14 should show a new `connected`.

**16. Memory and processor time.** Leave the daemon alone for 10 minutes, then:

```sh
ps -o rss=,time=,etime= -p "$(pgrep -x sig-commd)"
```

The first number is memory in KB: the limit is 30720, the target 15360. Processor time should be
under 3 seconds for each 10 minutes running.

**17. Removal and linking again.** Remove the linked device on the test phone; `admin status` should
say the phone removed it. Run `admin link` again with the same account: it should show what will be
discarded before asking. Answer `yes` to both questions. `admin list` should be empty.

**18. Clean up.** Remove the linked device on the test phone, stop the daemon, then:

```sh
sudo rm -r "$base"
rm /tmp/sig-comm-try
```
