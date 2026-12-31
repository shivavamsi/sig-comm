root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
# Named after TMPDIR because plain `mktemp -d` ignores it on macOS.
temp=$(mktemp -d "${TMPDIR:-/tmp}/sig-comm.XXXXXX")
trap 'rm -rf "$temp"' EXIT
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/fault-copies}"
# The copies differ from run to run, so incremental data takes gigabytes and saves little.
export CARGO_INCREMENTAL=0
cd "$root"

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

# The copies share one build folder, and Cargo decides what to rebuild by file times. -m gives each
# copy new times, so that a restored file is never taken for one already built.
fresh_copy() {
    cd "$root"
    rm -rf "$temp/copy"
    mkdir "$temp/copy"
    tar -cf - --exclude=./target --exclude=./.git --exclude=./.claude --exclude=./.agents \
        --exclude=./.idea --exclude=./scratchbook . | tar -xmf - -C "$temp/copy"
    cd "$temp/copy"
}

expect_refusal() {
    local expected=$1 output
    shift
    if output=$("$@" 2>&1); then
        fail "$* succeeded, expected a refusal with $expected"
    fi
    grep -Fq -- "$expected" <<< "$output" || fail "$* failed without $expected: $output"
}

# Adds what a changed manifest needs to Cargo.lock and leaves the pinned versions alone.
update_lockfile() {
    cargo metadata --offline --format-version 1 > /dev/null
}

workspace_version() {
    sed -n '/^\[workspace\.package\]/,/^$/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml"
}

# Runs the named checks, or all of them.
run_check() {
    local status=0
    output=$(bash scripts/check.sh --offline "$@" 2>&1) || status=$?
    return "$status"
}

expect_result() {
    local result=$1 check=$2
    grep -Eq "^$result +$check( |\$)" <<< "$output" || fail "expected '$result $check' in: $output"
}
