#!/usr/bin/env bash
# Runs every check and lists each as passed, failed or skipped. A skipped check is not a pass.
# The tests that take longest run only with --all, which the automated checks use.
# --offline uses only what earlier runs downloaded, including the advisory databases.
# Names run only those checks, for example: scripts/check.sh --offline lint test
set -u
cd "$(dirname "$0")/.."

offline=""
audit_offline=""
# Without --all these are left out. They take most of the time the tests need.
left_out=(
    --skip loses_nothing_confirmed_in_one_thousand_forced_stops
    --skip loses_no_acknowledged_message_and_repeats_none_in_one_thousand_forced_stops
    --skip sends_nothing_twice_in_one_thousand_forced_stops
    --skip keeps_every_session_usable_through_600_mixed_operations
    --skip never_runs_out_of_keys_in_90_days_of_heavy_use
)
while [[ ${1-} == -* ]]; do
    case $1 in
        --offline)
            offline="--offline"
            audit_offline="--no-fetch --stale"
            ;;
        --all) left_out=() ;;
        *)
            echo "usage: scripts/check.sh [--offline] [--all] [CHECK...]" >&2
            exit 2
            ;;
    esac
    shift
done

wanted=" $* "
report=""
status=0
ran=0

check() {
    local name=$1 tool=$2 result=0
    [[ $wanted == "  " || $wanted == *" $name "* ]] || return 0
    ran=$((ran + 1))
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

# The simulated Signal is for tests. A daemon built for use must not contain it.
check_features() {
    local tree
    tree=$(cargo tree --locked $offline -p sig-comm-daemon --edges normal,build,features \
        --invert sig-comm-signal) || return
    if grep -Fq 'sig-comm-signal feature "simulation"' <<< "$tree"; then
        echo "sig-commd would be built with the simulated Signal" >&2
        return 1
    fi
}

check format cargo-fmt cargo fmt --all --check
check lint cargo-clippy cargo clippy --quiet --workspace --all-targets --all-features --locked $offline \
    -- -D warnings
check test cargo cargo test --quiet --workspace --all-features --locked $offline \
    -- ${left_out[@]+"${left_out[@]}"}
check age cargo cargo test --quiet --locked $offline -p sig-comm-signal --test release_age
check definitions shasum check_definitions
check features cargo check_features
check docs cargo env RUSTDOCFLAGS="-D warnings" \
    cargo doc --quiet --workspace --no-deps --all-features --locked $offline
check deny cargo-deny cargo-deny --all-features --locked $offline check
check audit cargo-audit cargo-audit audit $audit_offline
# The rules above must still refuse what they are there for. Runs after them, so their data is at hand.
check refusals cargo-deny bash scripts/tests/dependencies-test.sh --rules-only

if (($# > 0 && ran != $#)); then
    report+="failed   only $ran of the $# named checks exist: $*"$'\n'
    status=1
fi
printf '\n%s' "$report"
if ((${#left_out[@]} > 0)) && grep -Eq '^(passed|failed) +test' <<< "$report"; then
    echo "note: the test check left out the $((${#left_out[@]} / 2)) longest tests. --all runs them."
fi
if ((status == 0)); then
    echo "check: passed"
else
    echo "check: failed"
fi
exit "$status"
