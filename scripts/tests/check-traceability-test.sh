#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../.."
root=$PWD
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cp -R docs specs "$temp/"
mkdir "$temp/scripts"
cp scripts/check-traceability.sh "$temp/scripts/"
cd "$temp"

reject() {
    local file=$1 edit=$2 expected=$3 output
    sed "$edit" "$root/$file" > "$file"
    if output=$(bash scripts/check-traceability.sh 2>&1) || ! grep -Fq "$expected" <<< "$output"; then
        echo "Expected rejection for $edit ($expected), got $output" >&2
        exit 1
    fi
    cp "$root/$file" "$file"
}

accept() {
    local file=$1 edit=$2 output
    sed "$edit" "$root/$file" > "$file"
    if ! output=$(bash scripts/check-traceability.sh 2>&1); then
        echo "Expected acceptance for $edit, got $output" >&2
        exit 1
    fi
    cp "$root/$file" "$file"
}

bash scripts/check-traceability.sh
accept specs/009-setup-trust/tasks.md 's/^- \[[ xX]\] T005 /- [X] T005 /'
architecture=docs/architecture.md
reject "$architecture" '/^| platform | PF-1/s/PF-1 //' PF-1
reject "$architecture" '/^| platform | PF-1/p' PF-1
reject "$architecture" 's/^| platform | PF-1/| nowhere | PF-1/' nowhere
reject "$architecture" '/^| `core` /s/ |$/, `signal` |/' core
reject "$architecture" '/^| `store` /s/ |$/, `signal` |/' store
reject "$architecture" '/^| `cli` /s/ |$/, `nix` |/' cli

contract=specs/002-design-architecture/contracts/component-boundaries.md
reject_in_both_tables() {
    local crate=$1 dependency=$2 output
    local edit="/^| \`$crate\` /s/ |\$/, $dependency |/"
    sed "$edit" "$root/$contract" > "$contract"
    sed "$edit" "$root/$architecture" > "$architecture"
    if output=$(bash scripts/check-traceability.sh 2>&1) ||
        ! grep -Fq "Forbidden dependency $crate" <<< "$output"; then
        echo "Expected $crate to be refused $dependency, got $output" >&2
        exit 1
    fi
    cp "$root/$contract" "$contract"
    cp "$root/$architecture" "$architecture"
}
reject_in_both_tables core '`signal`'
reject_in_both_tables store '`signal`'
reject_in_both_tables signal '`store`'
reject_in_both_tables cli '`store`'
reject_in_both_tables cli '`nix`'
reject_in_both_tables store libsignal
reject_in_both_tables signal '`rusqlite`'

threats=docs/threat-model.md
reject "$threats" '/^| T01 /d' T01
reject "$threats" '/^| T17 /d' T17
reject "$threats" '/^| T18 /d' T18
reject "$threats" 's/^| T01 /| /' 'threat ID'
reject "$threats" '/^| T01 /p' T01
reject "$threats" '/^| T01 /s/009 T005/009 T999/' T01
reject "$threats" '/^| T01 /s/009 T005/009 014 T005/' T01
reject "$threats" '/^| T01 /s/\[009 T005\]([^)]*)/ /' T01
reject "$threats" '/^| T01 /s/\[009 T005\]([^)]*)/009 accepted/' T01

reject "$threats" '/^| T01 /s/Reject forged[^|]*|/|/' T01
reject "$threats" '/^| T01 /s/Intake still[^|]*|/|/' T01
reject "$threats" '/^| T01 /s/009 T005/009 T007/' T01
reject "$architecture" '/^| platform | PF-1/s/ |$/ | core |/' PF-1

record=docs/decisions/0001-storage.md
reject "$architecture" '/decisions\/0001-storage.md/d' 0001-storage
reject "$architecture" 's/0001-storage.md/0001-missing.md/' 0001-storage
reject "$record" '/^## Decision$/d' Decision
reject "$record" '/^## Alternatives$/d' Alternatives
reject "$record" '/^## Consequences$/d' Consequences
