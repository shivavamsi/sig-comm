#!/usr/bin/env bash
# The seven-day run: numbered messages to a consenting contact, and what became of each.
#
#   long-run.sh run <folder> <chat>        send and collect until seven days are recorded. Run it
#                                          again after a restart of the Mac.
#   long-run.sh note <folder> <text>       write down an interruption you caused
#   long-run.sh reconcile <folder> <file> [--sent N]
#                                          compare with what the contact's phone shows
#
# <file> lists the numbers the contact received, such as "1-40 42 43-99". `--sent N` says that the
# contact sent "test 1" to "test N" to this Mac. No text, name or account is written down.
# A run with no accepted work, or a day without an accepted send or anything shown, is discarded.
# One without a memory sample on the first and on the last day is incomplete.
# sig-comm keeps a text only for an app that is listening, so `run` holds one `sig-comm chat` open
# for both ways. No other messaging command runs meanwhile, and what the contact sends while the
# script is not running is discarded.
set -eu

program=${SIG_COMM:-sig-comm}
length=${LONG_RUN_SECONDS:-604800}
every=${LONG_RUN_EVERY:-900}
day=86400

usage() {
    echo "usage: scripts/long-run.sh run <folder> <chat> | note <folder> <text> |" \
        "reconcile <folder> <file> [--sent N]" >&2
    exit 2
}

write() {
    echo "$(date +%s) $*" >> "$folder/log"
}

sample() {
    local pid kib
    pid=$(pgrep -x sig-commd | head -n 1)
    [ -n "$pid" ] || return 0
    kib=$(ps -o rss= -p "$pid") || return 0
    write rss - "${kib//[[:space:]]/}"
}

# The number typed last.
last_typed() {
    awk '$2 == "typed" { n = $3 } END { print n + 0 }' "$folder/log"
}

# Waits. The empty lines, which the chat ignores, end the typing soon after the chat has ended.
rest() {
    local until=$(($(date +%s) + $1))
    while (($(date +%s) < until)); do
        sleep 1
        echo
    done
}

type_numbers() {
    local number
    number=$(last_typed)
    rest 1 # A chat that could not be opened has ended by now, and takes no number.
    while (($(date +%s) - started < length)); do
        number=$((number + 1))
        write typed "$number" -
        echo "test $number"
        sample
        rest "$every"
    done
}

# Writes down what the chat shows: numbers and send IDs, never a text. The chat answers each line
# in turn, so its answers are counted on from `answered`, the last number typed before it began.
keep() {
    local line of
    local queued='^queued ([^ ]+)$'
    local result='^(sent|failed|unknown) ([^ ]+) \('
    # The contact's lines alone: what was typed here comes back as `me`.
    local author=$chat
    [ "$chat" != me ] || author='me \(contact\)'
    local when='([0-9-]+ [0-9:]+( UTC)?|time unknown)'
    local arrived="^\[$chat\] $when $author( \(delayed\))?: test ([0-9]+)\$"
    while IFS= read -r line; do
        if [[ $line =~ $queued ]]; then
            answered=$((answered + 1))
            write queued "$answered" "${BASH_REMATCH[1]}"
        elif [[ $line == "Not sent: "* ]]; then
            answered=$((answered + 1))
            write refused "$answered" -
        elif [[ $line =~ $result ]]; then
            write collected -
            of=$(awk -v id="${BASH_REMATCH[2]}" '$2 == "queued" && $4 == id { print $3 }' \
                "$folder/log")
            [ -z "$of" ] || write result "$of" "${BASH_REMATCH[1]}"
        elif [[ $line =~ $arrived ]]; then
            write collected -
            write received "${BASH_REMATCH[4]}"
        elif [[ $line == "sig-comm: "* ]]; then
            echo "long-run: $line" >&2
        fi
    done
}

run() {
    local started last answered
    mkdir -p "$folder"
    chmod 700 "$folder"
    [ -f "$folder/log" ] || write start -
    started=$(head -n 1 "$folder/log" | cut -d' ' -f1)
    last=$(tail -n 1 "$folder/log" | cut -d' ' -f1)
    if (($(date +%s) - last > day)); then
        echo "long-run: more than a day without an entry. Start a new run in a new folder." >&2
        exit 3
    fi
    while (($(date +%s) - started < length)); do
        answered=$(last_typed)
        type_numbers | "$program" chat "$chat" 2>&1 | keep
        (($(date +%s) - started < length)) || break
        # The chat ended early, as when the service restarts. Open it again at once.
        write unreachable -
        sleep 1
    done
    write completed -
    echo "long-run: the run is complete. Compare it with 'reconcile'."
}

reconcile() {
    local contact=$1 sent=0
    [ "${2-}" != "--sent" ] || sent=${3:?usage: --sent <number>}
    if grep -q '[^0-9 ,	-]' "$contact"; then
        echo "long-run: $contact holds something other than numbers and ranges" >&2
        exit 2
    fi
    sort -n "$folder/log" | awk -v day=$day -v required=604800 -v sent="$sent" -v contact="$contact" '
    function discard(why) { print "discarded: " why; exit 3 }
    # The numbers from 1 to `highest` for which `wanted` holds, as a count and a list.
    function told_of(name, wanted, highest,    number, count, list) {
        for (number = 1; number <= highest; number++)
            if (number in wanted) list = list (count++ ? ", " : "") number
        print name ": " count + 0 (count ? " (" list ")" : "")
        return count + 0
    }
    BEGIN {
        # Empty ones must be arrays too, for the awk of every system.
        split("", lost)
        split("", twice)
        split("", missed)
        split("", again)
        split("", denied)
        split("", contradicted)
        while ((getline line < contact) > 0) {
            pieces = split(line, piece, /[ ,\t]+/)
            for (at = 1; at <= pieces; at++) {
                if (piece[at] == "") continue
                if (split(piece[at], range, "-") != 2) range[2] = range[1] = piece[at]
                for (number = range[1] + 0; number <= range[2] + 0; number++) {
                    arrived[number]++
                    if (number > highest) highest = number
                }
            }
        }
    }
    NR == 1 { first = sent_at = read_at = $1 }
    NR > 1 && $1 - last > day { gap = 1 }
    { last = $1 }
    # A note is written by hand, whenever. It says nothing about how long the run went on.
    $2 != "note" { end = $1 }
    $2 == "collected" { if ($1 - read_at > day) idle = 1; read_at = $1 }
    $2 == "queued" { if ($1 - sent_at > day) idle = 1; sent_at = $1 }
    $2 == "queued" { queued[$3] = 1; accepted++; if ($3 > highest) highest = $3 }
    $2 == "result" && ($4 == "failed" || $4 == "unknown") { said[$3] = 1 }
    # What was reported as not sent, for certain.
    $2 == "refused" || ($2 == "result" && $4 == "failed") { denied[$3] = 1 }
    $2 == "received" { inbound[$3]++; if ($3 > highest_in) highest_in = $3 }
    $2 == "rss" && $4 > 0 { kib[++samples] = $4; taken[samples] = $1 }
    END {
        if (gap) discard("more than a day without an entry. Start the run again.")
        if (end - first < required) discard("the run covers less than seven days")
        # No loss and no duplicate mean something only where there was work all along.
        if (!accepted) discard("nothing was accepted for sending")
        if (idle || end - sent_at > day || end - read_at > day)
            discard("more than a day without an accepted send or a successful collection")
        for (number in queued) {
            if (number in arrived) seen++
            else if (number in said) told++
            else lost[number] = 1
        }
        for (number in arrived) if (arrived[number] > 1) twice[number] = 1
        for (number in denied) if (number in arrived) contradicted[number] = 1
        for (number = 1; number <= sent; number++) if (!(number in inbound)) missed[number] = 1
        for (number in inbound) if (inbound[number] > 1) again[number] = 1
        if (sent > highest_in) highest_in = sent
        for (at = 1; at <= samples; at++) {
            if (taken[at] - first < day && kib[at] + 0 > early) early = kib[at] + 0
            if (end - taken[at] < day && kib[at] + 0 > late) late = kib[at] + 0
        }
        print "accepted: " accepted + 0
        print "arrived: " seen + 0
        failures = told_of("lost", lost, highest)
        print "told: " told + 0
        failures += told_of("contradicted", contradicted, highest)
        failures += told_of("duplicates", twice, highest)
        failures += told_of("inbound_lost", missed, highest_in)
        failures += told_of("inbound_duplicates", again, highest_in)
        print "memory_first_day_peak_kib: " (early ? early : "unavailable")
        print "memory_last_day_peak_kib: " (late ? late : "unavailable")
        if (failures) { print "result: failed"; exit 1 }
        if (!early || !late) {
            print "result: incomplete, no memory sample on the first or the last day"
            exit 3
        }
        print "result: passed"
    }'
}

[ $# -ge 3 ] || usage
folder=$2
case $1 in
    run)
        chat=$3
        run
        ;;
    note)
        [ -f "$folder/log" ] || usage
        write note - "$3"
        ;;
    reconcile) reconcile "${@:3}" ;;
    *) usage ;;
esac
