#!/usr/bin/env bash
# Run the quality and security gates for a Rust project and summarise them.
#
# Usage: gates.sh [PROJECT_DIR] [-- CARGO_FEATURE_ARGS...]
#        default feature args: --all-features
#
# This BUILDS AND RUNS code from the project and its dependencies.
# Only use it on code you trust, or inside a sandbox.
#
# Exit: 0 nothing failed (check the skipped list), 1 a gate failed, 2 bad usage.

set -u

dir="."
if [ "$#" -gt 0 ] && [ "$1" != "--" ]; then
    dir="$1"
    shift
fi
if [ "$#" -gt 0 ] && [ "$1" = "--" ]; then
    shift
fi
if [ "$#" -eq 0 ]; then
    set -- --all-features
fi

cd "$dir" 2>/dev/null || { echo "gates: no such directory: $dir" >&2; exit 2; }
[ -f Cargo.toml ] || { echo "gates: no Cargo.toml in $(pwd)" >&2; exit 2; }
command -v cargo >/dev/null 2>&1 || { echo "gates: cargo not found; nothing was checked" >&2; exit 2; }

log="$(mktemp)" || exit 2
trap 'rm -f "$log"' EXIT

passed=""
failed=""
skipped=""

# gate NAME COMMAND...
gate() {
    name="$1"
    shift
    echo "--> $name: $*"
    if "$@" >"$log" 2>&1; then
        passed="$passed $name"
    else
        failed="$failed $name"
        tail -n 60 "$log"
    fi
}

skip() {
    echo "--> $1: SKIPPED ($2)"
    skipped="$skipped $1"
}

have() {
    cargo "$1" --version >/dev/null 2>&1
}

has_deny_policy() {
    search_dir="$(pwd)"
    while :; do
        for policy in deny.toml .deny.toml .cargo/deny.toml .config/deny.toml; do
            [ -f "$search_dir/$policy" ] && return 0
        done
        [ "$search_dir" = "/" ] && return 1
        search_dir="$(dirname "$search_dir")"
    done
}

# Use the actual workspace root, not an unrelated ancestor's lockfile.
manifest="$(cargo locate-project --workspace --message-format plain)" || {
    echo "gates: unable to locate Cargo workspace" >&2
    exit 2
}
cd "$(dirname "$manifest")" || exit 2

# With a workspace lockfile present, fail rather than silently change it.
locked=""
if [ -f Cargo.lock ]; then
    locked="--locked"
fi

if have fmt; then
    gate fmt cargo fmt --all --check
else
    skip fmt "rustfmt not installed"
fi

if have clippy; then
    # shellcheck disable=SC2086
    gate clippy cargo clippy --workspace --all-targets $locked "$@" -- -D warnings
else
    skip clippy "clippy not installed"
fi

# shellcheck disable=SC2086
gate test cargo test --workspace $locked "$@"

# shellcheck disable=SC2086
gate doc env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps $locked "$@"

if have deny; then
    if has_deny_policy; then
        # shellcheck disable=SC2086
        gate deny cargo deny $locked check
    else
        # Without a policy file only the advisory check is meaningful.
        # shellcheck disable=SC2086
        gate advisories cargo deny $locked check advisories
        skip deny-policy "no cargo-deny policy: licences, bans and sources unchecked"
    fi
elif have audit; then
    gate audit cargo audit
else
    skip advisories "neither cargo-deny nor cargo-audit installed"
fi

if grep -rqE --include='*.rs' --exclude-dir=target --exclude-dir=vendor \
    'unsafe[[:space:]]*(\{|fn|impl)' . ; then
    skip miri "unsafe code present; run: cargo +nightly miri test"
fi

echo
echo "passed: ${passed:- none}"
echo "failed: ${failed:- none}"
echo "skipped:${skipped:- none}"
[ -z "$failed" ]
