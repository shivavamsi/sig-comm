#!/usr/bin/env bash
# Known values for the release measurements, and the reports that must not pass.
set -eu
cd "$(dirname "$0")/../.."
# Named after TMPDIR because plain `mktemp -d` ignores it on macOS.
temp=$(mktemp -d "${TMPDIR:-/tmp}/sig-comm.XXXXXX")
trap 'rm -rf "$temp"' EXIT

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

# Runs a command and expects its exit status and each of the lines it has to print.
expect() {
    local status=$1 lines=$2 output got=0
    shift 2
    output=$("$@" 2>&1) || got=$?
    [ "$got" = "$status" ] || fail "$* ended with $got, not $status: $output"
    while IFS= read -r line; do
        grep -Fq -- "$line" <<< "$output" || fail "$* did not print '$line': $output"
    done <<< "$lines"
}

# --- Idle memory and processor use ---

# Seconds, resident KiB and processor time as `ps` writes it, one line each second. The first 60
# are warm-up, with a use of memory that must not count.
samples() {
    awk -v count="$1" -v peak="$2" -v cpu="$3" -v skip="${4:--1}" 'BEGIN {
        for (second = 0; second < count; second++) {
            if (second == skip) continue
            kib = second < 60 ? 90000 : (second == 300 ? peak : 10000)
            # The processor time grows evenly after warm-up, to `cpu` seconds at the last sample.
            used = second < 60 ? 1 : 1 + cpu * (second - 60) / (count - 61)
            printf "%d %d %d:%05.2f\n", 1000 + second, kib, int(used / 60), used % 60
        }
    }'
}

idle() {
    bash scripts/measure-idle.sh --report "$temp/samples"
}

samples 661 20000 1.20 > "$temp/samples"
expect 0 "samples: 601
seconds: 600
peak_memory_mb: 20.480
mean_cpu_percent: 0.200
memory: passed
memory_target: not met
cpu: passed
result: passed" idle

# 30 MB is 30,000,000 bytes, not 30 MiB.
samples 661 29296 1.20 > "$temp/samples"
expect 0 "memory: passed" idle
samples 661 29297 1.20 > "$temp/samples"
expect 1 "memory: missed
result: missed" idle
samples 661 14648 1.20 > "$temp/samples"
expect 0 "memory_target: met" idle

# Below 0.5% of one core: 3.00 seconds in 600 is not below it.
samples 661 10000 2.99 > "$temp/samples"
expect 0 "cpu: passed" idle
samples 661 10000 3.00 > "$temp/samples"
expect 1 "mean_cpu_percent: 0.500
cpu: missed" idle

# A measurement that was interrupted says nothing.
samples 600 10000 1 > "$temp/samples"
expect 3 "discarded: fewer than ten minutes after warm-up" idle
samples 800 10000 1 > "$temp/samples"
sed -i.bak '/^140[012] /d' "$temp/samples"
expect 3 "discarded: a gap between samples" idle
# A sample every other second is not one of each second. A sampler a little slower than the
# clock loses a second now and then, and that is still a measurement.
samples 661 10000 1 | awk 'NR % 2' > "$temp/samples"
expect 3 "discarded: fewer than 95 samples in 100 seconds" idle
samples 661 10000 1 | awk 'NR % 10' > "$temp/samples"
expect 3 "discarded: fewer than 95 samples in 100 seconds" idle
samples 661 10000 1 | awk 'NR % 40' > "$temp/samples"
expect 0 "samples: 586" idle
{
    samples 661 10000 1
    echo "1661 10000 0:00.10"
} > "$temp/samples"
expect 3 "discarded: the process was started again" idle

# --- Seven days ---

day=86400
# A week of one message an hour, each queued, confirmed and seen by the contact.
week() {
    mkdir -p "$temp/run"
    awk -v day=$day 'BEGIN {
        print 0, "start", "-"
        for (hour = 0; hour <= 7 * 24; hour++) {
            at = hour * 3600
            number = hour + 1
            print at, "queued", number, "s-" number
            print at, "result", number, "sent"
            print at, "collected", "-"
            print at, "rss", "-", (hour < 24 ? 12000 : 12500)
        }
    }' > "$temp/run/log"
    echo "1-169" > "$temp/contact"
}

reconcile() {
    bash scripts/long-run.sh reconcile "$temp/run" "$temp/contact" "$@"
}

week
expect 0 "accepted: 169
arrived: 169
lost: 0
duplicates: 0
memory_first_day_peak_kib: 12000
memory_last_day_peak_kib: 12500
result: passed" reconcile

week
echo "1-41 43-169" > "$temp/contact"
expect 1 "lost: 1 (42)
result: failed" reconcile
# What sig-comm reported as not sent, or as unknown, is told and is no silent loss.
sed -i.bak 's/ result 42 sent$/ result 42 unknown/' "$temp/run/log"
expect 0 "lost: 0
told: 1
result: passed" reconcile

week
echo "1-169 7" > "$temp/contact"
expect 1 "duplicates: 1 (7)
result: failed" reconcile

# What was reported as not sent and arrived all the same contradicts the report.
week
sed -i.bak 's/ result 42 sent$/ result 42 failed/' "$temp/run/log"
expect 1 "contradicted: 1 (42)
result: failed" reconcile
# One that did not arrive is told, as it was reported.
echo "1-41 43-169" > "$temp/contact"
expect 0 "lost: 0
told: 1
contradicted: 0
result: passed" reconcile
week
sed -i.bak 's/ queued 42 s-42$/ refused 42 -/; / result 42 sent$/d' "$temp/run/log"
expect 1 "contradicted: 1 (42)
result: failed" reconcile

# Without a sample on the first and on the last day nothing can be said about growth.
week
sed -i.bak '/ rss /d' "$temp/run/log"
expect 3 "memory_first_day_peak_kib: unavailable
memory_last_day_peak_kib: unavailable
result: incomplete, no memory sample on the first or the last day" reconcile
week
awk -v day=$day '!($2 == "rss" && $1 >= 6 * day)' "$temp/run/log" > "$temp/part"
mv "$temp/part" "$temp/run/log"
expect 3 "memory_first_day_peak_kib: 12000
memory_last_day_peak_kib: unavailable" reconcile
week
awk -v day=$day '!($2 == "rss" && $1 < day)' "$temp/run/log" > "$temp/part"
mv "$temp/part" "$temp/run/log"
expect 3 "memory_first_day_peak_kib: unavailable
memory_last_day_peak_kib: 12500" reconcile
# A sample without a size is none. A failure is still reported as one.
week
sed -i.bak 's/ rss - .*/ rss - 0/' "$temp/run/log"
expect 3 "memory_first_day_peak_kib: unavailable" reconcile
echo "1-169 7" > "$temp/contact"
expect 1 "duplicates: 1 (7)
result: failed" reconcile

# What the contact sent is compared too.
week
printf '%s received 1\n%s received 2\n%s received 2\n' 10 20 30 >> "$temp/run/log"
expect 1 "inbound_lost: 1 (3)
inbound_duplicates: 1 (2)" reconcile --sent 3

# A restart of the Mac is part of the week. A day without any entry is an interrupted run.
week
echo "300000 note - restarted the Mac" >> "$temp/run/log"
expect 0 "result: passed" reconcile
week
awk -v day=$day '$1 <= 2 * day || $1 > 4 * day' "$temp/run/log" > "$temp/gap"
mv "$temp/gap" "$temp/run/log"
expect 3 "discarded: more than a day without an entry. Start the run again." reconcile
week
awk -v day=$day '$1 <= 6 * day' "$temp/run/log" > "$temp/short"
mv "$temp/short" "$temp/run/log"
expect 3 "discarded: the run covers less than seven days" reconcile
# A note written later does not make the run any longer.
echo "$((7 * day)) note - stopped it yesterday" >> "$temp/run/log"
expect 3 "discarded: the run covers less than seven days" reconcile

# A week without accepted work, or with a day in which nothing was accepted or read, says nothing.
awk -v day=$day 'BEGIN {
    print 0, "start", "-"
    for (passed = 1; passed <= 7; passed++) print passed * day, "unreachable", "-"
}' > "$temp/run/log"
: > "$temp/contact"
expect 3 "discarded: nothing was accepted for sending" reconcile
for stopped in queued collected; do
    week
    awk -v day=$day -v stopped=$stopped '!($2 == stopped && $1 > 5 * day)' "$temp/run/log" \
        > "$temp/part"
    mv "$temp/part" "$temp/run/log"
    expect 3 "discarded: more than a day without an accepted send or a successful collection" reconcile
done

# The run itself, against a stand-in for the command. As with sig-comm, a text reaches only what is
# connected when it arrives, so `inbox` never has one.
cat > "$temp/sig-comm" <<'STUB'
#!/usr/bin/env bash
case $1 in
    chat)
        if [[ -n ${LONG_RUN_STUB_DOWN-} ]]; then
            echo "sig-comm: sig-comm cannot be reached" >&2
            exit 3
        fi
        while IFS= read -r line; do
            [[ -n $line ]] || continue
            number=${line#test }
            sleep "${LONG_RUN_STUB_SLOW:-0}"
            if [[ -n ${LONG_RUN_STUB_ANSWER-} && $number == 2 ]]; then
                echo "$LONG_RUN_STUB_ANSWER" >&2
                [[ $LONG_RUN_STUB_ANSWER == "Not sent: "* ]] && continue
                exit 1
            fi
            echo "queued s-$number"
            [[ -z ${LONG_RUN_STUB_EMPTY-} ]] || continue
            echo "sent s-$number (1 of 1 parts)"
            # What was typed comes back as the owner's own line, which the contact did not send.
            echo "[alex] 2027-01-01 10:00:00 me: test $number"
            [[ -z ${LONG_RUN_STUB_ECHO_ONLY-} ]] || continue
            echo "[alex] 2027-01-01 10:00:00 alex${LONG_RUN_STUB_LATE-}: test $number"
            echo "[alex] 2027-01-01 10:00:00 alex: private words"
        done
        ;;
esac
STUB
chmod 755 "$temp/sig-comm"
# A run of the script against it, for so many seconds, into the folder of that name.
ran() {
    SIG_COMM=$temp/sig-comm LONG_RUN_SECONDS=$2 LONG_RUN_EVERY=1 \
        bash scripts/long-run.sh run "$temp/$1" alex > /dev/null 2> "$temp/$1.said"
}
logged() {
    grep -q " $2\$" "$temp/$1/log" || fail "no '$2' in: $(cat "$temp/$1/log")"
}
rm -rf "$temp/run"
ran run 5
for entry in "queued 1 s-1" "result 1 sent" "received 1" "queued 2 s-2"; do
    logged run "$entry"
done
! grep -q "private\|alex" "$temp/run/log" || fail "the log keeps what it must not"
[ "$(grep -c " received 1$" "$temp/run/log")" = 1 ] || fail "one reply is counted as one"
# The owner's own line says nothing about what the contact sent.
LONG_RUN_STUB_ECHO_ONLY=1 ran echoed 5
! grep -q " received " "$temp/echoed/log" || fail "an own line counts: $(cat "$temp/echoed/log")"
# A reply that comes after the next number was typed still counts for its own, marked late or not.
LONG_RUN_STUB_SLOW=1.5 LONG_RUN_STUB_LATE=" (delayed)" ran slow 8
for entry in "queued 1 s-1" "result 1 sent" "received 1" "queued 2 s-2" "result 2 sent"; do
    logged slow "$entry"
done
LONG_RUN_STUB_SLOW=1.5 LONG_RUN_STUB_ANSWER="Not sent: unknown_method" ran slowly 8
logged slowly "refused 2 -"
logged slowly "queued 3 s-3"
# The end of a run is on record even when nothing was ever shown.
LONG_RUN_STUB_EMPTY=1 ran quiet 5
[ "$(tail -n 1 "$temp/quiet/log" | cut -d' ' -f2-)" = "completed -" ] ||
    fail "the end is not on record: $(cat "$temp/quiet/log")"
awk 'NR == 1 { first = $1 } END { exit !($1 - first >= 5) }' "$temp/quiet/log" ||
    fail "the log ends early: $(cat "$temp/quiet/log")"
# A refused text is on record, and the chat goes on.
LONG_RUN_STUB_ANSWER="Not sent: unknown_method" ran refused 6
logged refused "refused 2 -"
logged refused "queued 3 s-3"
# After a lost answer the chat is opened again. The number that may have been sent is not reused.
LONG_RUN_STUB_ANSWER="sig-comm: the answer was lost, so the outcome is unknown." ran lost 9
logged lost "typed 2 -"
logged lost "unreachable -"
logged lost "queued 3 s-3"
! grep -q " \(queued\|refused\) 2 " "$temp/lost/log" || fail "a lost answer counts as an answer"
grep -q "outcome is unknown" "$temp/lost.said" || fail "why the chat ended is not said"
# A chat that cannot be opened takes no number.
LONG_RUN_STUB_DOWN=1 ran down 4
! grep -q " typed " "$temp/down/log" || fail "a number went to no chat: $(cat "$temp/down/log")"
bash scripts/long-run.sh note "$temp/run" "lid closed for an hour"
grep -q " note - lid closed for an hour$" "$temp/run/log" || fail "the note is not there"

# --- The evidence index ---

requirements="PF-2 RS-1 RS-2 RS-3 RS-4 RS-5 RS-6 RS-7 RS-8 RS-9 NF-1 NF-2 NF-3 NF-4 NF-5 NF-6 NF-7 \
NF-8 SL-1 SL-2"
cases=$(awk '/^### Cases that must survive failure/ { on = 1; next } /^## / { on = 0 }
    on && /^\|/ { rows++ } END { print rows - 2 }' docs/requirements.md)
steps=$(awk '/^## Report/ { on = 1 } on && /^\|/ { rows++ } END { print rows - 2 }' \
    specs/023-verify-service-release/quickstart.md)
[ "$cases" -gt 15 ] && [ "$steps" -gt 5 ] || fail "the required cases were not found: $cases $steps"

complete_report() {
    echo "| Case | What | Result | Date | Owner | Evidence |"
    echo "| --- | --- | --- | --- | --- | --- |"
    for id in $requirements $(seq -f 'C-%g' 1 "$cases") $(seq -f 'Q-%g' 1 "$steps") \
        G-1 G-2 G-3 G-4 G-5 F-1 F-2 F-3 F-4; do
        echo "| $id | something | Passed | 2027-01-05 | the owner | [run](m3.md) |"
    done
    echo
    echo "Owner review: accepted by the owner on 2027-01-06"
}

report() {
    bash scripts/check-evidence.sh "$temp/report.md"
}

# Changes the complete report with a `sed` script and expects the release refused.
refuses() {
    complete_report | sed "$1" > "$temp/report.md"
    expect 1 "$2
release: not approved" report
}

complete_report > "$temp/report.md"
expect 0 "release: approved" report
# Each proof with a real group is needed as much as any other row.
refuses '/^| G-5 /d' "G-5 has no entry"
refuses 's/^\(| G-5 | something | \)Passed/\1Not run/' "G-5 is not run"
refuses 's/^\(| G-2 | something | \)Passed/\1Excluded/' "G-2 may not be excluded"
# And each trial with the official apps and a real terminal.
for id in F-1 F-2 F-3 F-4; do
    refuses "/^| $id /d" "$id has no entry"
    refuses "s/^\(| $id | something | \)Passed/\1Not run/" "$id is not run"
done
# Nothing can be left out, the group case included.
refuses 's/| Passed |/| Excluded |/' "NF-1 may not be excluded"
for id in PF-2 RS-8 NF-3 SL-2 C-3 C-9 C-11 Q-7; do
    refuses "s/^\(| $id | something | \)Passed/\1Excluded/" "$id may not be excluded"
done

refuses '/^| RS-8 /d' "RS-8 has no entry"
refuses '/^| C-4 /d' "C-4 has no entry"
refuses '/^| Q-3 /d' "Q-3 has no entry"
refuses 's/^\(| NF-3 | something | \)Passed/\1Missed/' "NF-3 is missed"
refuses 's/^\(| RS-1 | something | \)Passed/\1Simulated only/' "RS-1 is simulated only"
refuses 's/^\(| NF-1 | something | \)Passed/\1Not run/' "NF-1 is not run"
refuses 's/^\(| NF-2 .*\)2027-01-05/\1-/' "NF-2 has no date"
refuses 's/^\(| NF-2 .*\)the owner/\1-/' "NF-2 has no owner"
refuses 's/^\(| NF-2 .*\)\[run\](m3.md)/\1-/' "NF-2 has no evidence"
refuses '/^Owner review:/d' "no owner review"
refuses '/^| RS-2 /p' "RS-2 has more than one entry"
refuses '$a\
Sent to +14155550123.' "a phone number"
refuses '$a\
Contact 5b0c9a52-0000-4000-8000-000000000001.' "an account ID"
refuses '$a\
Key BQdc3Z9qVxk1h2mT8yR4uJw6sN0aLpE7fGiHjKlMnOpQ=' "what may be a key"

echo "measure-test: passed"
