#!/usr/bin/env bash
set -eu
source "$(dirname "$0")/lib.sh"

# Comments are removed, so that a setting they merely mention does not count.
settings_of() {
    local file="$root/.github/workflows/$1.yml"
    [[ -f $file ]] || fail "there is no $file"
    sed 's/ *#.*//' "$file"
}

expect_lines() {
    local line
    for line in "$@"; do
        grep -Fq -- "$line" <<< "$workflow" || fail "$name lacks '$line'"
    done
}

test_workflows_check_both_platforms_with_read_access_only() {
    local name workflow
    for name in checks check-suites; do
        workflow=$(settings_of "$name")
        expect_lines 'pull_request:' 'os: [macos-26, ubuntu-26.04]' 'runs-on: ${{ matrix.os }}' \
            'fail-fast: false' 'persist-credentials: false' 'cargo install --locked cargo-deny@' \
            'run: brew install cmake protobuf' \
            'sudo apt-get install --yes cmake libclang-dev protobuf-compiler libprotobuf-dev'
        grep -Eq "^ +- cron: '[0-9]+ [0-9]+ \* \* [0-6]'$" <<< "$workflow" || fail "$name has no weekly run"
        [[ $(sed -n '/^permissions:$/,/^$/p' <<< "$workflow") == $'permissions:\n  contents: read' ]] ||
            fail "$name may do more than read"
        [[ $(grep -c 'permissions:' <<< "$workflow") == 1 ]] || fail "a job of $name sets its own permissions"
        if grep -En 'write|secrets|pull_request_target|continue-on-error|\|\|' <<< "$workflow"; then
            fail "$name could receive credentials or hide a failure"
        fi
        if grep -E 'uses:' <<< "$workflow" | grep -Ev '@[0-9a-f]{40}$'; then
            fail "an action of $name is not pinned to a commit"
        fi
    done
}

test_every_change_gets_the_whole_check() {
    local name=checks workflow
    workflow=$(settings_of "$name")
    expect_lines 'timeout-minutes: 30' 'run: bash scripts/check-traceability.sh'
    grep -Eq 'run: bash scripts/check\.sh --all$' <<< "$workflow" || fail "$name does not run the full check"
    if grep -Fq 'paths' <<< "$workflow"; then
        fail "$name leaves some changes unchecked"
    fi
}

test_the_suites_run_when_what_they_test_changes() {
    local name=check-suites workflow path
    workflow=$(settings_of "$name")
    expect_lines 'timeout-minutes: 60'
    for path in '.github/workflows/**' 'scripts/**' '**/Cargo.toml' Cargo.lock deny.toml clippy.toml \
        rustfmt.toml rust-toolchain.toml '.cargo/**' 'crates/signal/protos/**' docs/dependencies.md \
        docs/setup.md; do
        [[ $(grep -Fxc -- "      - '$path'" <<< "$workflow") == 2 ]] ||
            fail "$name does not run for both pull requests and main when $path changes"
    done
    # The suites work offline, so what they need is downloaded first.
    sed -n '/run: bash scripts\/check\.sh deny audit$/,$p' <<< "$workflow" |
        grep -Fq 'run: for suite in scripts/tests/*-test.sh; do bash "$suite"; done' ||
        fail "$name does not run every test suite after downloading"
}

# A stand-in for Cargo records what it was asked to run. Each test left out must still exist.
test_the_longest_tests_run_only_with_all() {
    local tools="$temp/recording" calls="$temp/calls" name names
    cd "$root"
    mkdir -p "$tools"
    printf '#!/bin/sh\necho "$@" >> "%s"\n' "$calls" > "$tools/cargo"
    chmod +x "$tools/cargo"
    names=$(sed -n 's/^ *--skip \([a-z0-9_]*\)$/\1/p' scripts/check.sh)
    [[ -n $names ]] || fail "no test is left out"

    PATH="$tools:$PATH" run_check test || fail "the test check did not pass: $output"
    for name in $names; do
        grep -Fq -- "--skip $name" "$calls" || fail "$name was not left out"
        grep -rqE "^(async )?fn $name\(\)" crates/*/tests || fail "no test is called $name"
    done
    grep -Fq -- '--all runs them' <<< "$output" || fail "nothing says that tests were left out: $output"

    : > "$calls"
    PATH="$tools:$PATH" run_check --all test || fail "--all did not pass: $output"
    grep -q '^test ' "$calls" || fail "--all ran no test"
    if grep -Fq -- --skip "$calls" || grep -Fq -- '--all runs them' <<< "$output"; then
        fail "--all left a test out: $output"
    fi
}

test_named_checks_run_alone() {
    fresh_copy
    run_check definitions format || fail "two named checks did not pass: $output"
    [[ $(grep -cE '^(passed|failed|skipped) ' <<< "$output") == 2 ]] || fail "other checks ran too: $output"
    expect_result passed definitions
    expect_result passed format
    if run_check format nonsense; then
        fail "an unknown check name was accepted: $output"
    fi
}

test_programs_name_the_product_and_its_release() {
    local printed
    printed=$(cd "$root" && cargo run --quiet --locked -p sig-comm-cli -- --version)
    [[ $printed == "sig-comm $(workspace_version)" ]] || fail "the program printed '$printed'"
}

test_overflow_panics_in_every_profile() {
    fresh_copy
    cat > crates/core/tests/overflow_probe.rs <<'PROBE'
#[test]
#[should_panic(expected = "overflow")]
fn arithmetic_overflow_panics() {
    let _ = std::hint::black_box(u8::MAX) + 1;
}
PROBE
    local profile
    for profile in dev release; do
        cargo test --quiet --locked --profile "$profile" -p sig-comm-core --test overflow_probe ||
            fail "arithmetic overflow went unnoticed in the $profile profile"
    done
}

test_unsafe_code_is_refused_at_every_crate_root() {
    local source package
    for source in core/src/lib.rs daemon/src/lib.rs daemon/src/main.rs cli/src/lib.rs cli/src/main.rs \
        signal/src/lib.rs store/src/lib.rs platform/src/lib.rs contract/src/lib.rs; do
        package=sig-comm-${source%%/*}
        fresh_copy
        printf '\n#[allow(unsafe_code)]\npub fn unsafe_probe() {\n    unsafe {}\n}\n' >> "crates/$source"
        expect_refusal E0453 cargo build --quiet --locked -p "$package"
        sed -i.bak '/^unsafe_code = "forbid"$/d' Cargo.toml
        expect_refusal E0453 cargo build --quiet --locked -p "$package"
    done
}

# The first check must fail. The others must pass.
expect_check_failure() {
    local check=$1 other
    if run_check "$@"; then
        fail "the check passed with a $check fault: $output"
    fi
    expect_result failed "$check"
    shift
    for other in "$@"; do
        expect_result passed "$other"
    done
}

append_to_core() {
    printf '\n%s\n' "$1" >> crates/core/src/lib.rs
}

# Clippy scores the function itself as one, then one for each branch.
complexity_probe() {
    local score=$1 branch
    printf 'pub fn complexity_probe(value: u32, total: &mut u32) {\n'
    for ((branch = 1; branch < score; branch++)); do
        printf '    if value == %d {\n        *total += 1;\n    }\n' "$branch"
    done
    printf '}\n'
}

test_clean_copy_passes_every_check() {
    fresh_copy
    run_check || fail "a clean copy did not pass: $output"
    local check
    for check in format lint test age definitions features docs deny audit refusals; do
        expect_result passed "$check"
    done
}

test_each_fault_fails_its_check() {
    fresh_copy
    append_to_core 'pub fn  badly_spaced( ) {}'
    expect_check_failure format

    fresh_copy
    append_to_core $'#[must_use]\npub fn lint_probe(flag: bool) -> bool {\n    if flag { true } else { false }\n}'
    expect_check_failure lint format

    fresh_copy
    append_to_core $'pub fn warning_probe() {\n    let unused = 1;\n}'
    expect_check_failure lint

    fresh_copy
    printf '#[test]\nfn fails() {\n    assert_eq!(sig_comm_core::PRODUCT, "another product");\n}\n' \
        > crates/core/tests/failing_probe.rs
    expect_check_failure test

    fresh_copy
    append_to_core $'/// Points at [`Nowhere`].\npub fn docs_probe() {}'
    expect_check_failure docs lint

    local edge
    for edge in cli:daemon daemon:cli; do
        fresh_copy
        awk -v line="sig-comm-${edge#*:} = { path = \"../${edge#*:}\" }" \
            '{ print } /^\[dependencies\]$/ { print line }' "crates/${edge%:*}/Cargo.toml" > "$temp/manifest"
        cp "$temp/manifest" "crates/${edge%:*}/Cargo.toml"
        update_lockfile
        expect_check_failure deny
    done
}

test_a_weakened_dependency_rule_fails_the_check() {
    fresh_copy
    sed -i.bak '/{ crate = "presage" },/d' deny.toml
    expect_check_failure refusals deny
}

test_complexity_limit_is_fifteen() {
    fresh_copy
    append_to_core "$(complexity_probe 15)"
    run_check lint || fail "a function of complexity 15 was refused: $output"

    fresh_copy
    append_to_core "$(complexity_probe 16)"
    expect_check_failure lint
    grep -Fq cognitive_complexity <<< "$output" || fail "complexity 16 failed for another reason: $output"
}

test_documentation_comments_are_not_required() {
    fresh_copy
    append_to_core $'pub fn errors_probe(value: u32) -> Result<u32, String> {\n    value.checked_add(1).ok_or_else(String::new)\n}'
    append_to_core $'pub fn panics_probe(value: Option<u32>, total: &mut u32) {\n    *total = value.expect("a value");\n}'
    run_check lint docs || fail "a function without documentation was refused: $output"
}

# Lints that docs/sonar-rules.md relies on and that are easy to lose: off by default, or renamed
# since Sonar mapped them.
test_sonar_lints_beyond_the_defaults_are_on() {
    fresh_copy
    cat >> crates/core/src/lib.rs <<'PROBE'

pub fn else_probe(flag: u32, total: &mut u32) {
    if flag == 1 {
        *total += 1;
    } else if flag == 2 {
        *total += 2;
    }
}

pub fn float_probe() {
    let mut step = 0.0_f32;
    while step < 1.0 {
        step += 0.5;
    }
}

pub fn branch_probe(flag: bool, total: &mut u32) {
    if flag {
        *total += 1;
        *total *= 2;
    } else {
        *total += 1;
        *total *= 3;
    }
}

pub fn output_probe() {
    println!("probe");
}

pub fn clone_probe(name: &mut String) {
    let copy: String = name.to_string();
    name.push_str(&copy);
}

pub struct Probe {
    first: u32,
    second: u32,
}

impl Probe {
    pub fn first(&self) -> &u32 {
        &self.second
    }

    pub fn second(&mut self) -> &u32 {
        &self.first
    }
}
PROBE
    cargo fmt --all
    expect_check_failure lint
    local lint
    for lint in else_if_without_else while_float branches_sharing_code print_stdout implicit_clone \
        misnamed_getters; do
        grep -Eq "#$lint($|[^a-z_])|clippy::${lint//_/-}" <<< "$output" || fail "$lint is off: $output"
    done
}

test_workflows_check_both_platforms_with_read_access_only
test_every_change_gets_the_whole_check
test_the_suites_run_when_what_they_test_changes
test_the_longest_tests_run_only_with_all
test_named_checks_run_alone
test_programs_name_the_product_and_its_release
test_overflow_panics_in_every_profile
test_unsafe_code_is_refused_at_every_crate_root
test_clean_copy_passes_every_check
test_each_fault_fails_its_check
test_a_weakened_dependency_rule_fails_the_check
test_complexity_limit_is_fifteen
test_documentation_comments_are_not_required
test_sonar_lints_beyond_the_defaults_are_on
echo "check tests passed"
