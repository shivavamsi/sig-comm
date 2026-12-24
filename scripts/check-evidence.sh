#!/usr/bin/env bash
# Refuses a release whose evidence index has a missing, missed, simulated, unrun or wrongly excluded
# case, or holds what evidence must not hold. Ends with 0 only when the release may be approved.
# usage: scripts/check-evidence.sh [report]
set -eu
report=${1:-}
case $report in /* | "") ;; *) report=$PWD/$report ;; esac
cd "$(dirname "$0")/.."
report=${report:-docs/evidence/m3.md}

requirements="PF-2 RS-1 RS-2 RS-3 RS-4 RS-5 RS-6 RS-7 RS-8 RS-9 NF-1 NF-2 NF-3 NF-4 NF-5 NF-6 NF-7 \
NF-8 SL-1 SL-2"
# The only cases that may be marked Excluded, each with its reason: groups come with M4.
excludable="C-9"
# One entry for each failure case of the baseline and each row of the quickstart.
cases=$(awk '/^### Cases that must survive failure/ { on = 1; next } /^## / { on = 0 }
    on && /^\|/ { rows++ } END { print rows - 2 }' docs/requirements.md)
steps=$(awk '/^## Report/ { on = 1 } on && /^\|/ { rows++ } END { print rows - 2 }' \
    specs/023-verify-service-release/quickstart.md)
for number in $(seq 1 "$cases"); do requirements+=" C-$number"; done
for number in $(seq 1 "$steps"); do requirements+=" Q-$number"; done

awk -F '|' -v requirements="$requirements" -v excludable="$excludable" '
function trimmed(text) { gsub(/^[ \t]+|[ \t]+$/, "", text); return text }
function problem(message) { print message; problems++ }
BEGIN {
    count = split(requirements, required, " ")
    split(excludable, listed, " ")
    for (at in listed) may_exclude[listed[at]] = 1
    digit = "[0-9]"
    date = "^" digit digit digit digit "-" digit digit "-" digit digit "$"
    hex = "[0-9a-fA-F]"
    four = hex hex hex hex
    account = four four "-" four "-" four "-" four "-" four four four
}
/^\|/ && trimmed($2) ~ /^(PF|RS|NF|SL|C|Q)-[0-9]+$/ {
    id = trimmed($2)
    if (seen[id]++) { problem(id " has more than one entry"); next }
    result = trimmed($4)
    if (result != "Passed" && result != "Excluded") {
        problem(id " is " tolower(result))
        next
    }
    if (result == "Excluded" && !(id in may_exclude)) { problem(id " may not be excluded"); next }
    if (trimmed($5) !~ date) problem(id " has no date")
    if (trimmed($6) == "" || trimmed($6) == "-") problem(id " has no owner")
    if (trimmed($7) == "" || trimmed($7) == "-") problem(id " has no evidence")
}
/^Owner review: accepted by .+ on [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { reviewed = 1 }
/\+[0-9][0-9][0-9][0-9][0-9][0-9][0-9]/ { problem("a phone number is on line " NR) }
$0 ~ account { problem("an account ID is on line " NR) }
{
    rest = $0
    while (match(rest, /[A-Za-z0-9+\/=]+/)) {
        word = substr(rest, RSTART, RLENGTH)
        rest = substr(rest, RSTART + RLENGTH)
        if (RLENGTH >= 40 && word ~ /[A-Z]/ && word ~ /[a-z]/ && word ~ /[0-9]/)
            problem("what may be a key is on line " NR)
    }
}
END {
    for (at = 1; at <= count; at++)
        if (!(required[at] in seen)) problem(required[at] " has no entry")
    if (!reviewed) problem("there is no owner review")
    print "release: " (problems ? "not approved (" problems " problems)" : "approved")
    exit problems > 0
}' "$report"
