#!/usr/bin/env bash
# Runs every check and lists each as passed, failed or skipped. A skipped check is not a pass.
# --offline uses only what earlier runs downloaded, including the advisory databases.
set -u
cd "$(dirname "$0")/.."

offline=""
audit_offline=""
case ${1-} in
    "") ;;
    --offline)
        offline="--offline"
        audit_offline="--no-fetch --stale"
        ;;
    *)
        echo "usage: scripts/check.sh [--offline]" >&2
        exit 2
        ;;
esac

report=""
status=0

check() {
    local name=$1 tool=$2 result=0
    shift 2
    if ! command -v "$tool" > /dev/null 2>&1; then
        report+="skipped  $name  ($tool is not installed, see docs/setup.md)"$'\n'
        status=1
        return
    fi
    echo "--> $name"
    "$@" || result=$?
    if ((result == 0)); then
        report+="passed   $name"$'\n'
    else
        report+="failed   $name  (exit $result)"$'\n'
        status=1
    fi
}

check_definitions() {
    (cd crates/signal/protos && shasum -a 256 --check SHA256SUMS)
}

check format cargo-fmt cargo fmt --all --check
check lint cargo-clippy cargo clippy --quiet --workspace --all-targets --all-features --locked $offline \
    -- -D warnings
check test cargo cargo test --quiet --workspace --all-features --locked $offline
check age cargo cargo test --quiet --locked $offline -p sig-comm-signal --test release_age
check definitions shasum check_definitions
check docs cargo env RUSTDOCFLAGS="-D warnings" \
    cargo doc --quiet --workspace --no-deps --all-features --locked $offline
check deny cargo-deny cargo-deny --all-features --locked $offline check
check audit cargo-audit cargo-audit audit $audit_offline
# The rules above must still refuse what they are there for. Runs after them, so their data is at hand.
check refusals cargo-deny bash scripts/tests/dependencies-test.sh --rules-only

printf '\n%s' "$report"
if ((status == 0)); then
    echo "check: passed"
else
    echo "check: failed"
fi
exit "$status"
