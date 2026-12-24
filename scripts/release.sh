#!/usr/bin/env bash
# Builds a release folder for `sig-comm upgrade`, and prints the checksum that command asks for.
set -euo pipefail
out=${1:?usage: scripts/release.sh <new folder>}
case $out in /*) ;; *) out=$PWD/$out ;; esac
[ ! -e "$out" ] || {
    echo "release: $out is there already" >&2
    exit 1
}
cd "$(dirname "$0")/.."
cargo build --release --locked -p sig-comm-cli -p sig-comm-daemon
built=${CARGO_TARGET_DIR:-target}/release
mkdir -p "$out"
cp "$built/sig-comm" "$built/sig-commd" "$out/"
"$out/sig-comm" describe-release "$out"
