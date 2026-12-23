#!/usr/bin/env bash
set -eu
source "$(dirname "$0")/lib.sh"

sandbox='(version 1)(allow default)
(deny network* (with send-signal SIGKILL))
(deny file-write* (with send-signal SIGKILL))
(allow file-write* (subpath "/dev"))'

run_isolated() {
    if [[ $(uname) == Darwin ]]; then
        sandbox-exec -p "$sandbox" "$@"
    else
        "$@"
    fi
}

expect_killed() {
    local status=0
    (run_isolated "$@") > /dev/null 2>&1 || status=$?
    [[ $status == 137 ]] || fail "the sandbox let $* finish with status $status"
}

expect_run() {
    local expected_status=$1 expected_output=$2 program=$3 status=0 output
    shift 3
    output=$(cd "$temp/home" && HOME="$temp/home" run_isolated "$CARGO_TARGET_DIR/debug/$program" "$@" 2> "$temp/errors") ||
        status=$?
    [[ $status == "$expected_status" ]] || fail "$program $* exited with $status, not $expected_status"
    [[ $output == "$expected_output" ]] || fail "$program $* printed '$output'"
}

test_programs_report_their_version_and_refuse_the_rest() {
    local version program
    version=$(workspace_version)
    cargo build --quiet --locked --workspace
    mkdir "$temp/home"
    expect_run 0 "sig-commd $version" sig-commd --version
    expect_run 0 "sig-comm $version" sig-comm --version
    # Without arguments the daemon would start in its installed folder, so that is not tried here.
    expect_run 2 "" sig-commd --help
    expect_run 2 "" sig-commd --base-folder relative
    expect_run 2 "" sig-commd --version extra
    grep -Fqx "usage: sig-commd [--base-folder <absolute path>] | --version" "$temp/errors" ||
        fail "sig-commd gave no usage line"
    expect_run 2 "" sig-comm
    expect_run 2 "" sig-comm status extra
    grep -Fq "Usage: sig-comm" "$temp/errors" || fail "sig-comm gave no usage line"
    [[ -z $(ls -A "$temp/home") ]] || fail "a program created a file"
}

test_locked_build_refuses_dependency_drift() {
    fresh_copy
    sed -i.bak '/^\[workspace\.package\]/,/^$/s/^version = ".*"$/version = "9.9.9"/' Cargo.toml
    expect_refusal --locked cargo build --quiet --locked --offline
}

test_missing_tool_is_skipped_and_fails() {
    fresh_copy
    local tools="$temp/tools" tool
    mkdir -p "$tools"
    for tool in "$HOME"/.cargo/bin/*; do
        [[ ${tool##*/} == cargo-deny ]] || ln -sf "$tool" "$tools/"
    done
    local search_path="$tools:${PATH//$HOME\/.cargo\/bin/$tools}"
    ! PATH=$search_path command -v cargo-deny > /dev/null || fail "cargo-deny is still on the search path"
    if PATH=$search_path run_check deny test; then
        fail "the check passed without cargo-deny: $output"
    fi
    expect_result skipped deny
    grep -Fq "cargo-deny is not installed" <<< "$output" || fail "no cause given: $output"
    expect_result passed test
}

test_crashed_tool_fails() {
    fresh_copy
    local tools="$temp/crashing"
    mkdir -p "$tools"
    printf '#!/bin/sh\nkill -SEGV $$\n' > "$tools/cargo-deny"
    chmod +x "$tools/cargo-deny"
    if PATH="$tools:$PATH" run_check deny; then
        fail "the check passed with a crashing tool: $output"
    fi
    expect_result failed deny
    grep -Fq "exit 139" <<< "$output" || fail "no cause given: $output"
}

test_failure_on_one_platform_fails_the_check() {
    fresh_copy
    local system=linux
    [[ $(uname) == Darwin ]] && system=macos
    printf '#[cfg(target_os = "%s")]\n#[test]\nfn fails_on_this_platform_only() {\n    assert_eq!(std::env::consts::OS, "another");\n}\n' \
        "$system" > crates/core/tests/platform_probe.rs
    if run_check test lint; then
        fail "the check passed despite a failure on this platform: $output"
    fi
    expect_result failed test
    expect_result passed lint
}

test_lockfile_mismatch_fails_the_check() {
    fresh_copy
    sed -i.bak '/^\[workspace\.package\]/,/^$/s/^version = ".*"$/version = "9.9.9"/' Cargo.toml
    if run_check test; then
        fail "the check passed with a stale lockfile: $output"
    fi
    expect_result failed test
    grep -Fq -- --locked <<< "$output" || fail "the check failed for another reason: $output"
}

[[ $(id -u) != 0 ]] || fail "run these tests without root privileges"
if [[ $(uname) == Darwin ]]; then
    run_isolated /usr/bin/true || fail "the sandbox stops a harmless program"
    expect_killed /usr/bin/touch "$temp/probe"
    expect_killed /usr/bin/nc -z -w 1 127.0.0.1 9
else
    echo "skipped: the file and network isolation check needs macOS sandbox-exec"
fi
test_programs_report_their_version_and_refuse_the_rest
test_locked_build_refuses_dependency_drift
test_missing_tool_is_skipped_and_fails
test_crashed_tool_fails
test_failure_on_one_platform_fails_the_check
test_lockfile_mismatch_fails_the_check
echo "workspace tests passed"
