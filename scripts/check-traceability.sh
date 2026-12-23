#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
contract=specs/002-design-architecture/contracts/component-boundaries.md

awk -F ' *[|] *' '
function fail(message) { print message; failed=1 }
function check_dependencies(crate, uses,    banned, names, i, n) {
    if (crate == "core") banned="`contract` `store` `signal` `platform` `daemon` `cli`"
    if (crate == "store") banned="`signal`"
    if (crate == "signal") banned="`store`"
    if (crate == "cli") banned="`store` `signal`"
    if (crate != "signal") banned=banned " libsignal"
    if (crate != "store") banned=banned " `rusqlite`"
    if (crate != "platform") banned=banned " `nix`"
    n=split(banned, names, " ")
    for (i=1; i<=n; i++) if (index(uses, names[i])) fail("Forbidden dependency " crate " " names[i])
}
FILENAME == ARGV[1] {
    if (/^- \*\*[A-Z]+-[0-9]+/) {
        split($0, fields, /\*\*/)
        sub(/ .*/, "", fields[2])
        if (++required[fields[2]] != 1) fail("Duplicate baseline " fields[2])
        count++
    }
    next
}
/^\| Crate / { parts=1; next }
/^\| Owner \| Requirement IDs / { owners=1; next }
/^$/ { parts=owners=0 }
parts && /^\| `/ {
    name=$2
    gsub(/`/, "", name)
    if (FILENAME == ARGV[2]) { allowed[name]=$0; check_dependencies(name, $4) }
    else if ($0 != allowed[name] || ++seen[name] != 1) fail("Invalid crate row " name)
}
owners && /^\| / && $2 != "---" {
    if (NF != 4) fail("Invalid owner row " $3)
    if (!($2 in allowed)) fail("Unknown owner " $2)
    n=split($3, ids, / +/)
    for (i=1; i<=n; i++) {
        id=ids[i]
        if (!(id in required) || ++assigned[id] != 1) fail("Invalid assignment " id)
    }
}
END {
    for (name in allowed) if (!seen[name]) fail("Missing crate " name)
    for (id in required) if (!assigned[id]) fail("Missing owner " id)
    if (count != 59 || length(allowed) != 7) fail("Expected 59 requirements and 7 crates")
    if (failed) exit 1
    print count " requirements with one owner"
}' docs/requirements.md "$contract" docs/architecture.md

awk -F ' *[|] *' '
function fail(message) { print message; failed=1 }
FILENAME != "docs/threat-model.md" {
    if (/^- \[[ xX]\] T[0-9]+ /) {
        match($0, /T[0-9]+/)
        task=substr($0, RSTART, RLENGTH)
        spec=substr(FILENAME, 7, 3)
        if (/tests\//) proof["[" spec " " task "](../" FILENAME ")"]=1
        known[spec]=1
    }
    next
}
/^\| ID / { threats=1; next }
/^$/ { threats=0 }
threats && /^\| / && $2 != "---" {
    id=$2
    if (id !~ /^T[0-9][0-9]$/ || ++seen[id] != 1) fail("Invalid threat ID " id)
    accepted=substr($5,1,3) in known && $5 ~ /^[0-9]+ accepted by project owner because .+/
    if (NF != 7 || !$3 || !$6 || (!accepted && (!$4 || !($5 in proof)))) fail("Incomplete " id)
    count++
}
END {
    for (i=1; i<=18; i++) {
        id=sprintf("T%02d", i)
        if (!seen[id]) fail("Missing " id)
    }
    if (failed) exit 1
    print count " threats with evidence"
}' specs/[0-9]*-*/tasks.md docs/threat-model.md

for record in 0001-storage 0002-concurrency 0003-faults 0004-control 0005-status \
              0006-message-formats 0007-logging 0008-group-sending; do
    path="decisions/$record.md"
    if ! grep -Fq "]($path)" docs/architecture.md || [[ ! -s docs/$path ]]; then
        echo "Missing decision or link: $record" >&2
        exit 1
    fi
    awk '
    /^## / { section=substr($0,4); next }
    /[^[:space:]]/ { content[section]=1 }
    END {
        split("Context Decision Alternatives Consequences", required, " ")
        for (i in required) if (!content[required[i]]) {
            print FILENAME " missing " required[i]
            exit 1
        }
    }' "docs/$path"
done
echo "8 indexed decisions"
