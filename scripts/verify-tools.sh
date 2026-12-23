#!/usr/bin/env bash
# Reports whether each tool in tool-versions.txt is ready. It installs and changes nothing.
# Exit status: 0 every tool is ready, 1 at least one is not, 2 the rules cannot be read.
# Works with Bash 3.2. Avoids here-documents and here-strings, which create temporary files.
set -u

# A version check must never download a toolchain. rustup before 1.28.1 ignores the first setting,
# so the second points any download at a closed local port.
export RUSTUP_AUTO_INSTALL=0
export RUSTUP_DIST_SERVER=http://127.0.0.1:9

check_limit_seconds=5
killed_at_limit=137
version_pattern='([0-9]+(\.[0-9]+)+)'

script_dir=${BASH_SOURCE%/*}
[ "$script_dir" != "$BASH_SOURCE" ] || script_dir=.
cd "$script_dir/.." || exit 2 # rustup reads rust-toolchain.toml from here

stop_unable_to_check() {
    echo "cannot check: $1" >&2
    exit 2
}

[ -r rust-toolchain.toml ] || stop_unable_to_check "rust-toolchain.toml is not readable"
[ -r scripts/tool-versions.txt ] || stop_unable_to_check "scripts/tool-versions.txt is not readable"

pinned_rust=
channel_line='^channel *= *"([0-9.]+)"'
while IFS= read -r line; do
    [[ $line =~ $channel_line ]] && pinned_rust=${BASH_REMATCH[1]}
done <rust-toolchain.toml
[ -n "$pinned_rust" ] || stop_unable_to_check "rust-toolchain.toml names no version"

# Runs a command in its own process group, so that it and anything it starts can be stopped.
run_limited() {
    {
        set -m
        "$@" </dev/null 2>&1 &
        local job=$!
        (sleep "$check_limit_seconds" && kill -KILL -- "-$job") >/dev/null 2>&1 &
        local watchdog=$!
        wait "$job"
        local status=$?
        kill -KILL -- "-$job" "-$watchdog"
        wait "$watchdog"
        return "$status"
    } 2>/dev/null
}

# On macOS, running clang or make without Apple's developer tools opens an installer window.
developer_tools_absent() {
    [ "$(uname -s)" = Darwin ] && ! xcode-select -p >/dev/null 2>&1
}

# Sets outcome to "missing" or "not checked", or to "answered" with the command's output in answer.
ask() {
    answer=
    outcome=missing
    case $1 in
        clang | make) developer_tools_absent && return ;;
    esac
    command -v "$1" >/dev/null || return
    answer=$(run_limited "$@")
    case $? in
        0) outcome=answered ;;
        "$killed_at_limit") outcome="not checked" ;;
    esac
}

version_satisfies() {
    local version=$1 rule=$2 major=${1%%.*}
    case $rule in
        any) return 0 ;;
        toolchain) [ "$version" = "$pinned_rust" ] ;;
        =*) [ "$version" = "${rule#=}" ] ;;
        *) [ "$major" -ge "${rule%-*}" ] && [ "$major" -le "${rule#*-}" ] ;;
    esac
}

judge() {
    outcome="wrong version"
    if [ "$found" != - ] && version_satisfies "$found" "$1"; then
        outcome=ready
    fi
}

check_command() {
    ask "$1" --version
    [ "$outcome" = answered ] || return
    [[ $answer =~ $version_pattern ]] && found=${BASH_REMATCH[1]}
    judge "$2"
}

# libclang ships beside clang: <lib>/clang/<version> is the resource folder and <lib> holds it.
check_libclang() {
    if [ "$clang_outcome" = "not checked" ]; then
        outcome="not checked"
        return
    fi
    ask clang -print-resource-dir
    [ "$outcome" = answered ] || return
    local library_dir=${answer%/clang/*}
    outcome=missing
    if [ -e "$library_dir/libclang.dylib" ] || [ -e "$library_dir/libclang.so" ]; then
        found=$clang_version
        judge "$1"
    fi
}

valid_rule='^(any|toolchain|=[0-9]+(\.[0-9]+)+|[0-9]+-[0-9]+)$'
clang_outcome=
clang_version=-
rule_count=0
exit_status=0

while read -r name command rule step; do
    case $name in '' | '#'*) continue ;; esac
    [[ $rule =~ $valid_rule ]] || stop_unable_to_check "unknown version rule for $name"
    rule_count=$((rule_count + 1))
    found=-

    if [ "$name" = libclang ]; then
        check_libclang "$rule"
    else
        check_command "$command" "$rule"
    fi
    if [ "$name" = clang ]; then
        clang_outcome=$outcome
        clang_version=$found
    fi

    required=$rule
    [ "$rule" != toolchain ] || required=$pinned_rust
    guide=
    if [ "$outcome" != ready ]; then
        guide="see docs/setup.md step $step"
        exit_status=1
    fi
    printf '%-13s %-11s found %-8s required %-8s %s\n' "$outcome" "$name" "$found" "$required" "$guide"
done <scripts/tool-versions.txt

[ "$rule_count" -gt 0 ] || stop_unable_to_check "scripts/tool-versions.txt has no rules"
exit "$exit_status"
