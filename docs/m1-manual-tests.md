# M1: the tests only you can run

These need root, a second account, Linux, a phone or an official Signal app. Run them on the Mac
from the project folder. Nothing here has been run yet. Note what you see at each step, including
anything that differs, so it can go into [evidence/m1.md](evidence/m1.md).

| Part | Needs | Closes tasks |
| --- | --- | --- |
| [1. Linux](#1-linux) | A pull request | The `check.sh` task of 005 to 012 |
| [2. Root and a second account](#2-root-and-a-second-account) | `sudo`, one more ordinary account | 005 T013 and T021, 006 T008 and T021 |
| [3. A real account](#3-a-real-account) | The test phone, a contact's phone | 008 T022, 009 T025, 011 T002, 012 T021 |

## 1. Linux

Commit, push the branch and open a pull request. The `checks` workflow runs
`scripts/check.sh --all` on `macos-26` and `ubuntu-26.04`, and `check-suites` runs the script suites
there too. M1 has never been built on Linux, so expect to find something. The jobs stop after 30 and
60 minutes. Neither has run on GitHub in this form, and a first build has no cache.

## 2. Root and a second account

Add a second account of the Standard kind in System Settings, Users & Groups. `other` below is its
account name, the one its home folder has. Then build, make a folder for the daemon and name the
other account. The programs are copied because building a test replaces those in `target/release`
with ones that hold the simulated Signal:

```sh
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

The daemon stays in that terminal. In a second one, set `base` and `other` again, then:

| Run | Expected |
| --- | --- |
| `sudo target/m1/sig-comm --base-folder "$base" status` | Blocked: not linked, with the step to take. Answers within a second |
| `target/m1/sig-comm --base-folder "$base" reload` | Refused: needs `sudo` |
| `cp target/m1/sig-comm /tmp/sig-comm-try && sudo -u "$other" /tmp/sig-comm-try --base-folder "$base" reload` | Refused |
| `sudo -u "$other" ls "$base/data" "$base/logs"` | Permission denied for both |
| `target/m1/sig-commd --base-folder "$base"` | Exits: another daemon is using the folder |
| `sudo -v && SIG_COMM_OTHER_ACCOUNT="$other" cargo test -p sig-comm-platform --test private_files -- --ignored` | Passes |

An unknown setting. `reload` should name `not_a_setting` and keep the old settings:

```sh
printf 'data_budget_mb = 50\nnot_a_setting = 1\n' | sudo tee "$base/settings.toml" > /dev/null
sudo target/m1/sig-comm --base-folder "$base" reload
printf 'data_budget_mb = 50\n' | sudo tee "$base/settings.toml" > /dev/null
```

A settings file that others can write. Run the first line, stop the daemon with Ctrl-C, start it
again and run `status`, which should say the file is not protected:

```sh
sudo chmod 666 "$base/settings.toml"
sudo target/m1/sig-comm --base-folder "$base" status
```

Then put it right:

```sh
sudo chmod 640 "$base/settings.toml"
sudo target/m1/sig-comm --base-folder "$base" reload
```

Stop the daemon, then stop it 100 times in the middle of a reload:

```sh
sudo -v
for round in $(seq 100); do
  printf 'data_budget_mb = %s\n' $((50 + round % 2 * 10)) | sudo tee "$base/settings.toml" > /dev/null
  target/m1/sig-commd --base-folder "$base" & daemon=$!
  sleep 1
  sudo target/m1/sig-comm --base-folder "$base" reload > /dev/null 2>&1 &
  sleep "0.0$((RANDOM % 5))"
  kill -9 "$daemon"
  wait
done
```

Start the daemon once more. `status` should answer as it did before the loop.

## 3. A real account

Keep the folder from part 2 and start the daemon. The terminal for `link` needs to be at least
55 columns by 30 lines.

### Link

1. `sudo target/m1/sig-comm --base-folder "$base" link`, scan with the test phone (Signal,
   Settings, Linked devices), and answer `no` to the question. `status` should still say not linked.
2. Link again and answer `yes`. Note how long it took, from the command to `ready`. The limit is
   three minutes.
3. `sudo grep -a -r "sgnl://" "$base/logs" "$base/data"` should print nothing.

### Approve a contact

On the contact's phone, turn disappearing messages off in the chat, then write to the test account.

```sh
sudo target/m1/sig-comm --base-folder "$base" pending
sudo target/m1/sig-comm --base-folder "$base" trust contact ACCOUNT_ID --as alex
```

Note the time from `pending` to approved (the limit is a minute). Then **write once more** from the
contact's phone: sig-comm sends nothing to a chat until a message has shown that its timer is off.

### Exchange a message

Stop the daemon with Ctrl-C. This sends one real message and listens for two minutes:

```sh
SIG_COMM_BASE_FOLDER="$base" SIG_COMM_CONTACT=alex \
  cargo test --release --locked -p sig-comm-daemon --test live_exchange -- --ignored --nocapture
```

Expected:

- The contact gets `sig-comm live test …` once.
- The test account's phone shows the same message in that chat.
- Your reply appears under `Received now`.

### Kinds that are not supported

Run the same command again. While it listens, send from the contact: a photo, a sticker, a reaction,
a voice note, a view-once photo, a text of more than 2,000 characters, a message in a group that
holds both accounts, an edit of an earlier text and a "delete for everyone". Finish with an ordinary
text, `done`. If the two minutes run out first, run the command again.

Expected: `Received now` holds only ordinary texts, `Discarded so far` has grown, and the contact
gets no reply.

### A delivery that is not confirmed

Start the daemon, press Ctrl-Z to freeze it, write `while frozen` from the contact, wait a minute,
then `kill -9 %1`. Run the exchange command again. Note whether `while frozen` appears, and how many
times.

### Wake from sleep

Start the daemon. Note `date +%s`, close the lid for ten minutes and write twice from the contact
meanwhile. Open the lid, note `date +%s` again, then:

```sh
grep connected "$base/logs/sig-comm.log" | tail -3
```

The first line after you opened the lid gives the time to reconnect. Stop the daemon and run the
exchange command: both texts should be listed under `Waiting for an app`.

### Network loss

Turn Wi-Fi off for a minute. `status` should still answer within a second. Turn it on and check that
the log shows `connected` again, using the command above.

### Idle memory and processor time

With the daemon linked, running and left alone for ten minutes:

```sh
ps -o rss=,time=,etime= -p "$(pgrep -x sig-commd)"
```

`rss` is in KB; the limit is 30 MB with a target of 15 MB. Processor time should be below 0.5% of
the elapsed time.

### Removal and linking again

1. On the test phone, remove the linked device. `status` should say the phone removed it.
2. Run `link` again with the same account. It should show what will be discarded before asking.
3. `list` should be empty, and `status` ready.

### Clean up

Remove the linked device on the test phone, stop the daemon, then `sudo rm -r "$base"` and
`rm /tmp/sig-comm-try`.
