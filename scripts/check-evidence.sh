#!/usr/bin/env bash
# Refuses a release whose evidence index or group record has a missing, missed, simulated, unrun or
# excluded case, or holds what evidence must not hold. Ends with 0 only when the release may be
# approved.
# usage: scripts/check-evidence.sh [report [group-record]]
set -eu
report=${1:-}
groups=${2:-}
case $report in /* | "") ;; *) report=$PWD/$report ;; esac
case $groups in /* | "") ;; *) groups=$PWD/$groups ;; esac
cd "$(dirname "$0")/.."
report=${report:-docs/evidence/m3.md}
groups=${groups:-docs/evidence/m4.md}

requirements="PF-2 RS-1 RS-2 RS-3 RS-4 RS-5 RS-6 RS-7 RS-8 RS-9 NF-1 NF-2 NF-3 NF-4 NF-5 NF-6 NF-7 \
NF-8 SL-1 SL-2"
# One entry for each failure case of the baseline and each row of the quickstart.
cases=$(awk '/^### Cases that must survive failure/ { on = 1; next } /^## / { on = 0 }
    on && /^\|/ { rows++ } END { print rows - 2 }' docs/requirements.md)
steps=$(awk '/^## Report/ { on = 1 } on && /^\|/ { rows++ } END { print rows - 2 }' \
    specs/023-verify-service-release/quickstart.md)
for number in $(seq 1 "$cases"); do requirements+=" C-$number"; done
for number in $(seq 1 "$steps"); do requirements+=" Q-$number"; done
# What only a real group can prove, kept in the group record.
requirements+=" G-1 G-2 G-3 G-4 G-5"

awk -F '|' -v requirements="$requirements" '
function trimmed(text) { gsub(/^[ \t]+|[ \t]+$/, "", text); return text }
function problem(message) { print message; problems++ }
BEGIN {
    count = split(requirements, required, " ")
    digit = "[0-9]"
    date = "^" digit digit digit digit "-" digit digit "-" digit digit "$"
    hex = "[0-9a-fA-F]"
    four = hex hex hex hex
    account = four four "-" four "-" four "-" four "-" four four four
}
/^\|/ && trimmed($2) ~ /^(PF|RS|NF|SL|C|Q|G)-[0-9]+$/ {
    id = trimmed($2)
    if (seen[id]++) { problem(id " has more than one entry"); next }
    result = trimmed($4)
    if (result != "Passed") {
        problem(id (result == "Excluded" ? " may not be excluded" : " is " tolower(result)))
        next
    }
    if (trimmed($5) !~ date) problem(id " has no date")
    if (trimmed($6) == "" || trimmed($6) == "-") problem(id " has no owner")
    if (trimmed($7) == "" || trimmed($7) == "-") problem(id " has no evidence")
}
/^Owner review: accepted by .+ on [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { reviewed = 1 }
/\+[0-9][0-9][0-9][0-9][0-9][0-9][0-9]/ { problem("a phone number is on line " FNR " of " FILENAME) }
$0 ~ account { problem("an account ID is on line " FNR " of " FILENAME) }
{
    rest = $0
    while (match(rest, /[A-Za-z0-9+\/=]+/)) {
        word = substr(rest, RSTART, RLENGTH)
        rest = substr(rest, RSTART + RLENGTH)
        if (RLENGTH >= 40 && word ~ /[A-Z]/ && word ~ /[a-z]/ && word ~ /[0-9]/)
            problem("what may be a key is on line " FNR " of " FILENAME)
    }
}
END {
    for (at = 1; at <= count; at++)
        if (!(required[at] in seen)) problem(required[at] " has no entry")
    if (!reviewed) problem("there is no owner review")
    print "release: " (problems ? "not approved (" problems " problems)" : "approved")
    exit problems > 0
}' "$report" "$groups"
