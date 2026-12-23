#!/usr/bin/env bash
set -eu
source "$(dirname "$0")/lib.sh"

# --rules-only is what scripts/check.sh runs: the refusals that cargo-deny and cargo-audit decide on their
# own. It compiles nothing and calls those tools directly, not through check.sh.
rules_only=${1-}

change() {
    local file=$1 expression=$2
    cp "$file" "$temp/before"
    sed -i.bak "$expression" "$file"
    ! cmp -s "$file" "$temp/before" || fail "'$expression' changed nothing in $file"
}

add_line_to_dependencies() {
    local manifest=$1 line=$2
    awk -v line="$line" '{ print } /^\[dependencies\]$/ { print line }' "$manifest" > "$temp/manifest"
    cp "$temp/manifest" "$manifest"
}

# A package that exists only in the copy, so that no download is needed.
outside_package() {
    local package=$1 license=$2
    mkdir -p "outsiders/$package/src"
    printf '[package]\nname = "%s"\nversion = "1.0.0"\nedition = "2024"\nlicense = "%s"\npublish = false\n\n[dependencies]\n' \
        "$package" "$license" > "outsiders/$package/Cargo.toml"
    : > "outsiders/$package/src/lib.rs"
}

add_dependency() {
    local package=$1 license=${2-MIT}
    outside_package "$package" "$license"
    add_line_to_dependencies crates/signal/Cargo.toml "$package = { path = \"../../outsiders/$package\" }"
    update_lockfile
}

# cargo-deny reads the sources from a prepared description of the project, without any download.
expect_source_refused() {
    local replacement=$1
    cargo metadata --offline --locked --format-version 1 --all-features > "$temp/metadata.json"
    sed "$replacement" "$temp/metadata.json" > "$temp/changed.json"
    ! cmp -s "$temp/metadata.json" "$temp/changed.json" || fail "'$replacement' changed nothing"
    expect_refusal source-not-allowed \
        cargo-deny --offline --metadata-path "$temp/changed.json" check sources
}

add_exception() {
    local name=$1 release=$2 rule=$3 revisit=$4
    awk -v row="| $name | $release | $rule | security fix | owner | $revisit |" \
        '{ print } header { print row; header = 0 } /^\| Name \| Release \| Rule \|/ { header = 1 }' \
        docs/dependencies.md > "$temp/records"
    cp "$temp/records" docs/dependencies.md
    grep -Fq "| $name | $release | $rule |" docs/dependencies.md || fail "no exception was added"
}

expect_refused_by() {
    local check=$1 reason=$2
    case $rules_only$check in
        --rules-onlydeny)
            expect_refusal "$reason" cargo-deny --offline check
            return
            ;;
        --rules-onlyaudit)
            expect_refusal "$reason" cargo-audit audit --no-fetch --stale
            return
            ;;
    esac
    if run_check "$check"; then
        fail "the check passed although $reason was expected: $output"
    fi
    expect_result failed "$check"
    grep -Fq -- "$reason" <<< "$output" || fail "refused without naming '$reason': $output"
}

test_the_selected_pair_passes() {
    fresh_copy
    run_check || fail "the pinned pair did not pass: $output"
    local check
    for check in age definitions; do
        expect_result passed "$check"
    done
}

test_records_that_differ_from_the_pins_fail() {
    fresh_copy
    change docs/dependencies.md 's/b248c7c0fff7/c248c7c0fff7/'
    expect_refused_by test records_the_selected_pair

    fresh_copy
    change docs/dependencies.md 's/| 0\.108\.8 |/| 0.108.7 |/'
    expect_refused_by test records_the_selected_pair

    fresh_copy
    change crates/signal/src/release.rs 's/1_796_182_094/1_796_182_095/'
    expect_refused_by test records_the_selected_pair
}

test_unofficial_signal_components_fail() {
    fresh_copy
    add_dependency libsignal-client
    expect_refused_by test takes_signal_code_only_from_signal
}

test_edited_message_definitions_fail() {
    fresh_copy
    printf '\n// edited\n' >> crates/signal/protos/SignalService.proto
    expect_refused_by definitions SignalService.proto
}

test_unknown_sources_fail() {
    fresh_copy
    expect_source_refused 's#git+https://github.com/signalapp/#git+https://example.invalid/#g'
    expect_source_refused 's#registry+https://github.com/rust-lang/crates.io-index#registry+https://example.invalid/index#g'
}

test_third_party_signal_libraries_fail() {
    local library
    for library in libsignal-service presage; do
        fresh_copy
        add_dependency "$library"
        expect_refused_by deny "crate '$library = 1.0.0' is explicitly banned"
    done
}

test_inexact_versions_fail() {
    fresh_copy
    change Cargo.toml 's/^prost = "=0\.14\.4"$/prost="0.14.4"/'
    expect_refused_by test every_direct_dependency_is_pinned_exactly

    fresh_copy
    add_line_to_dependencies crates/signal/Cargo.toml 'itertools = "0.15"'
    update_lockfile
    expect_refused_by test every_direct_dependency_is_pinned_exactly
}

test_incompatible_licenses_fail() {
    fresh_copy
    add_dependency copyleft-two GPL-2.0-only
    expect_refused_by deny "license is not explicitly allowed"

    fresh_copy
    outside_package relicensed GPL-2.0-only
    outside_package middle MIT
    add_line_to_dependencies outsiders/middle/Cargo.toml 'relicensed = { path = "../relicensed" }'
    add_line_to_dependencies crates/signal/Cargo.toml 'middle = { path = "../../outsiders/middle" }'
    update_lockfile
    expect_refused_by deny "relicensed v1.0.0"
}

test_known_vulnerabilities_fail() {
    fresh_copy
    printf '\n[[package]]\nname = "time"\nversion = "0.1.45"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n' \
        >> Cargo.lock
    expect_refused_by audit RUSTSEC-2020-0071
}

test_missing_records_fail() {
    fresh_copy
    change docs/dependencies.md '/^| prost | Apache-2\.0 |/d'
    expect_refused_by test every_direct_dependency_has_a_complete_record

    fresh_copy
    change docs/dependencies.md '/^| rand | 0\.9\.4 |/d'
    expect_refused_by test every_direct_dependency_has_a_complete_record

    fresh_copy
    change docs/dependencies.md 's/^\(| prost | Apache-2\.0 |\)[^|]*|/\1 |/'
    expect_refused_by test every_direct_dependency_has_a_complete_record
}

test_a_daemon_with_the_simulated_signal_fails() {
    fresh_copy
    change crates/daemon/Cargo.toml \
        's/^sig-comm-signal\.workspace = true$/sig-comm-signal = { workspace = true, features = ["simulation"] }/'
    expect_refused_by features "sig-commd would be built with the simulated Signal"
}

test_boundary_violations_fail() {
    fresh_copy
    add_line_to_dependencies crates/cli/Cargo.toml 'sig-comm-signal = { path = "../signal" }'
    update_lockfile
    expect_refused_by deny "crate 'sig-comm-signal = 0.1.0' is explicitly banned"

    # Cargo refuses core any package that itself uses core, so its rule is tried with one that does not.
    fresh_copy
    printf '\n[dependencies]\nlibsignal-protocol.workspace = true\n' >> crates/core/Cargo.toml
    update_lockfile
    expect_refused_by deny "crate 'libsignal-protocol = 0.1.0' is explicitly banned"

    fresh_copy
    add_line_to_dependencies crates/cli/Cargo.toml 'sig-comm-store = { path = "../store" }'
    update_lockfile
    expect_refused_by deny "crate 'sig-comm-store = 0.1.0' is explicitly banned"

    fresh_copy
    add_line_to_dependencies crates/signal/Cargo.toml 'sig-comm-contract = { path = "../contract" }'
    update_lockfile
    expect_refused_by deny "crate 'sig-comm-contract = 0.1.0' is explicitly banned"

    local library
    for library in libsignal-protocol libsignal-net libsignal-net-chat libsignal-provisioning; do
        fresh_copy
        add_line_to_dependencies crates/daemon/Cargo.toml "$library.workspace = true"
        update_lockfile
        expect_refused_by deny "crate '$library = 0.1.0' is explicitly banned"
    done
}

test_young_releases_need_a_current_exception() {
    fresh_copy
    change docs/dependencies.md 's/^\(| prost | 0\.14\.4 | - | [^|]* | \)[^|]*|/\12026-06-14T10:13:39Z |/'
    expect_refused_by age TooNew

    add_exception prost 0.14.4 age 2099-01-01T00:00:00Z
    run_check test age || fail "a reviewed security fix did not pass: $output"

    fresh_copy
    add_exception prost 0.14.4 age 2026-01-01T00:00:00Z
    expect_refused_by age ExpiredException

    fresh_copy
    change docs/dependencies.md 's/^\(| prost | 0\.14\.4 | - | [^|]* | \)[^|]*|/\12026-06-14T10:13:39Z |/'
    add_exception prost 0.14.4 license 2099-01-01T00:00:00Z
    add_exception prost 0.14.3 age 2099-01-01T00:00:00Z
    expect_refused_by age TooNew
}

test_overlooked_findings_need_a_current_exception() {
    local advisory=RUSTSEC-2020-0071
    fresh_copy
    change deny.toml "s/^ignore = \\[\\]\$/ignore = [\"$advisory\"]/"
    expect_refused_by test every_overlooked_advisory_or_license_has_a_current_exception

    add_exception "$advisory" - advisory 2099-01-01T00:00:00Z
    run_check test deny || fail "a recorded advisory exception did not pass: $output"

    change docs/dependencies.md 's/| 2099-01-01T/| 2026-01-01T/'
    expect_refused_by test every_exception_is_complete_current_and_needed

    fresh_copy
    change deny.toml 's/^allow = \[$/exceptions = [{ allow = ["GPL-2.0-only"], crate = "prost" }]\
allow = [/'
    expect_refused_by test every_overlooked_advisory_or_license_has_a_current_exception

    fresh_copy
    printf "[advisories]\nignore=['%s']\n" "$advisory" > .cargo/audit.toml
    expect_refused_by test every_overlooked_advisory_or_license_has_a_current_exception
}

# The newest review comes first. Its pins must be the ones in use, so a refused release changes nothing.
test_the_latest_signal_review_is_complete() {
    local review="$root/docs/signal-review.md" entry label pinned
    [[ -f $review ]] || fail "there is no $review"
    entry=$(awk '/^### / { entries++ } entries == 1' "$review")
    for label in 'Release pair' 'Age' 'Compatibility' 'Licenses' 'Decision' 'Pins after this review'; do
        grep -Eq "^- \*\*$label\*\*: .+" <<< "$entry" || fail "the latest review has no '$label'"
    done
    grep -Eq '^- \*\*Next review\*\*: 20[0-9]{2}-[0-9]{2}-[0-9]{2}' <<< "$entry" || fail "no next review date"
    pinned=$(awk -F'"' '/component:/ { component = $2 } /version:/ && component != "" \
        { printf "%s%s %s", separator, component, $2; separator = ", "; component = "" }' \
        "$root/crates/signal/src/release.rs")
    grep -Fqx -- "- **Pins after this review**: $pinned" <<< "$entry" ||
        fail "the latest review does not name the pins in use: $pinned"
}

if [[ $rules_only != --rules-only ]]; then
    test_the_selected_pair_passes
    test_records_that_differ_from_the_pins_fail
    test_unofficial_signal_components_fail
    test_edited_message_definitions_fail
    test_inexact_versions_fail
    test_missing_records_fail
    test_young_releases_need_a_current_exception
    test_overlooked_findings_need_a_current_exception
    test_the_latest_signal_review_is_complete
    test_a_daemon_with_the_simulated_signal_fails
fi
test_unknown_sources_fail
test_third_party_signal_libraries_fail
test_incompatible_licenses_fail
test_known_vulnerabilities_fail
test_boundary_violations_fail
echo "dependency tests passed"
