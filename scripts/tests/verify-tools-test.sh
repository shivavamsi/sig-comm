#!/usr/bin/env bash
# Tests scripts/verify-tools.sh with fake tools. Run: bash scripts/tests/verify-tools-test.sh
set -u

project=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/verify-tools-test.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
case_dir=$work/case
rules=$project/scripts/tool-versions.txt
guide=$project/docs/setup.md
required_tools="rustc cargo rustfmt clippy cargo-deny cargo-audit clang libclang cmake make protoc"
failures=0

fail() {
    echo "FAIL: $*"
    failures=$((failures + 1))
}

# --- The rule file and the guide agree ---------------------------------------

rule_problems() {
    local rule_file=$1 guide_file=$2 names step
    names=$(awk '!/^#/ && NF {print $1}' "$rule_file" 2>/dev/null)
    for name in $required_tools; do
        printf '%s\n' "$names" | grep -qx -- "$name" || echo "no rule for $name"
    done
    printf '%s\n' "$names" | sort | uniq -d | sed 's/^/duplicate rule for /'
    for step in $(awk '!/^#/ && NF {print $4}' "$rule_file" 2>/dev/null | sort -u); do
        grep -q "^## Step $step:" "$guide_file" 2>/dev/null || echo "guide has no step $step"
    done
}

problems=$(rule_problems "$rules" "$guide")
[ -z "$problems" ] || fail "rule file: $problems"

grep -v '^cmake ' "$rules" >"$work/missing-rule" 2>/dev/null
[ -n "$(rule_problems "$work/missing-rule" "$guide")" ] || fail "a missing rule passed"
{ cat "$rules" && grep '^cmake ' "$rules"; } >"$work/duplicate-rule" 2>/dev/null
rule_problems "$work/duplicate-rule" "$guide" | grep "duplicate rule for cmake" >/dev/null || fail "a duplicate rule passed"
sed 's/^\(cmake .* \)[0-9]*$/\199/' "$rules" >"$work/absent-step" 2>/dev/null
rule_problems "$work/absent-step" "$guide" | grep "guide has no step 99" >/dev/null || fail "an absent guide step passed"

# --- Fake computer -----------------------------------------------------------

fake() {
    printf '#!/bin/bash\n%s\n' "$2" >"$case_dir/bin/$1"
    chmod +x "$case_dir/bin/$1"
}

fake_version() {
    fake "$1" "echo '$2'"
}

fake_rust() {
    fake "$1" "[ \"\$RUSTUP_AUTO_INSTALL\" = 0 ] || exit 9
[ \"\$RUSTUP_DIST_SERVER\" = http://127.0.0.1:9 ] || exit 9
echo '$2'"
}

fake_clang() {
    fake clang "if [ \"\$1\" = -print-resource-dir ]; then
    echo '$case_dir/llvm/lib/clang/$1'
else
    echo 'Apple clang version $1.0.0 (clang-9999)'
fi"
}

ready_computer() {
    rm -rf "$case_dir"
    mkdir -p "$case_dir"/project/scripts "$case_dir"/bin "$case_dir"/home "$case_dir"/tmp "$case_dir"/llvm/lib
    cp "$project/scripts/verify-tools.sh" "$rules" "$case_dir/project/scripts/" 2>/dev/null
    cp "$project/rust-toolchain.toml" "$case_dir/project/" 2>/dev/null
    : >"$case_dir/llvm/lib/libclang.so"
    ln -s "$(command -v sleep)" "$case_dir/bin/sleep"
    fake uname 'echo Linux'
    fake_rust rustc 'rustc 1.100.1 (20ddd0171 2026-11-25)'
    fake_rust cargo 'cargo 1.100.1 (3acc79c0c 2026-11-05)'
    fake_rust rustfmt 'rustfmt 1.11.0-stable (20ddd01716 2026-11-25)'
    fake_rust cargo-clippy 'clippy 0.1.100 (20ddd01716 2026-11-25)'
    fake_version cargo-deny 'cargo-deny 0.22.3'
    fake_version cargo-audit 'cargo-audit-audit 0.23.0'
    fake_clang 21
    fake_version cmake 'cmake version 4.3.3'
    fake_version make 'GNU Make 3.81'
    fake_version protoc 'libprotoc 35.0'
}

run_verify() {
    local started=$SECONDS
    output=$(env -i PATH="$case_dir/bin" HOME="$case_dir/home" TMPDIR="$case_dir/tmp" \
        /bin/bash "$case_dir/project/scripts/verify-tools.sh" 2>&1)
    status=$?
    elapsed=$((SECONDS - started))
}

expect_line() {
    printf '%s\n' "$output" | grep -Eq -- "$1" || fail "$2: no line matching '$1' in:
$output"
}

expect_outcome() {
    expect_line "^$2 +$1 " "$3"
}

expect_status() {
    [ "$status" -eq "$1" ] || fail "$2: exit status $status, expected $1"
}

snapshot() {
    (cd "$case_dir" && find project home tmp -exec ls -ld {} + && find project home -type f -exec cksum {} +)
}

# --- Outcomes ----------------------------------------------------------------

ready_computer
before=$(snapshot)
run_verify
expect_status 0 "all ready"
for name in $required_tools; do expect_outcome "$name" ready "all ready"; done
[ "$before" = "$(snapshot)" ] || fail "all ready: files changed"

ready_computer
rm "$case_dir/bin/protoc"
run_verify
expect_status 1 "missing tool"
expect_line '^missing +protoc .*required 3-35 .*docs/setup.md step 5' "missing tool"

ready_computer
mkdir "$case_dir/hidden"
mv "$case_dir/bin/protoc" "$case_dir/hidden/"
run_verify
expect_status 1 "tool outside the search path"
expect_outcome protoc missing "tool outside the search path"

ready_computer
fake rustc "echo \"error: toolchain '1.100.1' is not installed\" >&2; exit 1"
run_verify
expect_status 1 "absent toolchain"
expect_line '^missing +rustc .*required 1.100.1 .*step 3' "absent toolchain"
case $output in *"is not installed"*) fail "absent toolchain: tool output was echoed" ;; esac

ready_computer
fake_rust rustc 'rustc 1.101.0 (newer 2027-01-01)'
fake_rust cargo 'cargo 1.100.0 (older 2026-10-01)'
fake_version cargo-deny 'cargo-deny 0.23.0'
fake_version cargo-audit 'cargo-audit 0.22.2'
fake_version cmake 'cmake version unknown'
run_verify
expect_status 1 "wrong versions"
expect_line '^wrong version +rustc +found 1.101.0 +required 1.100.1 .*step 3' "newer pin"
expect_line '^wrong version +cargo +found 1.100.0 +required 1.100.1' "older pin"
expect_line '^wrong version +cargo-deny +found 0.23.0 +required =0.22.3' "exact rule"
expect_line '^wrong version +cargo-audit +found 0.22.2 +required =0.23.0' "exact rule"
expect_line '^wrong version +cmake +found - ' "unreadable version"

range_case() {
    local name=$1 major=$2 outcome=$3
    ready_computer
    case $name in
        clang) fake_clang "$major" ;;
        cmake) fake_version cmake "cmake version $major.0.0" ;;
        make) fake_version make "GNU Make $major.0" ;;
        protoc) fake_version protoc "libprotoc $major.0" ;;
    esac
    run_verify
    expect_outcome "$name" "$outcome" "$name $major"
}

while read -r name lowest highest; do
    range_case "$name" $((lowest - 1)) "wrong version"
    range_case "$name" "$lowest" ready
    range_case "$name" "$highest" ready
    range_case "$name" $((highest + 1)) "wrong version"
done <<'RANGES'
clang 14 22
cmake 3 4
make 3 4
protoc 3 35
RANGES

ready_computer
rm "$case_dir/llvm/lib/libclang.so"
run_verify
expect_status 1 "no libclang"
expect_outcome clang ready "no libclang"
expect_outcome libclang missing "no libclang"

# --- Apple's developer tools are not installed --------------------------------

ready_computer
fake uname 'echo Darwin'
fake xcode-select 'exit 2'
fake clang ": >'$case_dir/clang-ran'"
fake make ": >'$case_dir/make-ran'"
run_verify
expect_status 1 "no developer tools"
for name in clang libclang make; do expect_outcome "$name" missing "no developer tools"; done
[ ! -e "$case_dir/clang-ran" ] && [ ! -e "$case_dir/make-ran" ] ||
    fail "no developer tools: a tool that opens the Apple installer was run"

ready_computer
fake uname 'echo Darwin'
fake xcode-select 'exit 0'
run_verify
expect_status 0 "developer tools present"

# --- Time limits and leftover processes ---------------------------------------

stopped() {
    [ -s "$1" ] && ! kill -0 "$(cat "$1")" 2>/dev/null
}

ready_computer
fake protoc "sleep 300 & echo \$! >'$case_dir/child'; wait"
fake cmake "sleep 300 & echo \$! >'$case_dir/stray'; echo 'cmake version 4.0.0'"
before=$(snapshot)
run_verify
expect_status 1 "hung tool"
expect_outcome protoc "not checked" "hung tool"
expect_outcome cmake ready "tool leaving a process behind"
[ "$elapsed" -ge 4 ] && [ "$elapsed" -le 8 ] || fail "hung tool: took ${elapsed}s, expected about 5"
stopped "$case_dir/child" || fail "hung tool: its child is still running"
stopped "$case_dir/stray" || fail "leftover process is still running"
[ "$before" = "$(snapshot)" ] || fail "hung tool: files changed"

ready_computer
for tool in rustc cargo rustfmt cargo-clippy cargo-deny cargo-audit clang cmake make protoc; do
    fake "$tool" 'sleep 300'
done
run_verify
expect_status 1 "every tool hung"
[ "$elapsed" -le 60 ] || fail "every tool hung: took ${elapsed}s, over 60"
for name in $required_tools; do expect_outcome "$name" "not checked" "every tool hung"; done

# --- Unusable configuration never reports success ------------------------------

ready_computer
echo '# no rules' >"$case_dir/project/scripts/tool-versions.txt"
run_verify
expect_status 2 "empty rule file"

ready_computer
rm "$case_dir/project/rust-toolchain.toml"
run_verify
expect_status 2 "no toolchain file"

ready_computer
echo 'cmake cmake ~3 5' >"$case_dir/project/scripts/tool-versions.txt"
run_verify
expect_status 2 "unknown version rule"

if [ "$failures" -ne 0 ]; then
    echo "$failures check(s) failed"
    exit 1
fi
echo "all checks passed"
