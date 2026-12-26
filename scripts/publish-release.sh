#!/usr/bin/env bash
# Run as the project owner on an Apple Silicon Mac. This publishes to GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=shivavamsi/sig-comm
tag=${1:-}
if [[ $# -lt 1 || $# -gt 2 || ! $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)(-preview\.[0-9]+)?$ ]]; then
    echo 'Usage: bash scripts/publish-release.sh v0.1.0-preview.1 [commit-sha] (or v0.1.0 for stable)' >&2
    exit 2
fi
version=${BASH_REMATCH[1]}
if [[ $(uname -s) != Darwin || $(uname -m) != arm64 ]]; then
    echo 'Build on an Apple Silicon Mac.' >&2
    exit 1
fi
if [[ $# == 2 ]]; then
    revision=$2
else
    revision=$(gh api "repos/$repo/commits?per_page=1" --jq '.[0].sha')
fi
if [[ ! $revision =~ ^([0-9a-f]{40}|[0-9a-f]{64})$ ]]; then
    echo 'Expected a full 40- or 64-character GitHub commit SHA.' >&2
    exit 2
fi
echo "Building $repo commit $revision for $tag"
mkdir -p target
work=$(mktemp -d "$PWD/target/publish.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/source"
gh api "repos/$repo/tarball/$revision" | tar -xzf - -C "$work/source" --strip-components=1
cd "$work/source"
set -- --verify-tag --repo "$repo" --title "sig-comm $tag"
if [[ $tag == *-preview.* ]]; then
    set -- "$@" --prerelease --latest=false
    echo 'Preview for testing only. Release verification is incomplete.' > "$work/notes"
else
    bash scripts/check-evidence.sh
    echo 'Stable release.' > "$work/notes"
fi
folder="sig-comm-${tag#v}-macos-arm64"
export CARGO_TARGET_DIR="$work/build" CARGO_PROFILE_RELEASE_STRIP=symbols
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
export CFLAGS="-ffile-prefix-map=$HOME=/build" CXXFLAGS="-ffile-prefix-map=$HOME=/build"
bash scripts/release.sh "$work/$folder"
cargo build --release --locked -p sig-comm-cli --example agent
for program in sig-comm sig-commd; do
    if [[ $("$work/$folder/$program" --version) != "$program $version" ]]; then
        echo "The version of $program does not match $tag." >&2
        exit 1
    fi
done
mkdir -p "$work/$folder/examples"
cp LICENSE "$work/$folder/"
cp "$CARGO_TARGET_DIR/release/examples/agent" "$work/$folder/examples/"
cd "$work"
zip -qr "$folder.zip" "$folder"
unzip -tq "$folder.zip"
/usr/bin/openssl dgst -sha256 -r "$folder.zip" "$folder/release.json" > SHA256SUMS
cat >> notes <<END

Apple Silicon, macOS 27 or later. Ad hoc signed only. No Apple Developer ID signature or notarization.
[Installation instructions](https://github.com/$repo/blob/$tag/docs/install.md)

SHA-256 checksums for the download and the upgrade manifest

END
sed 's/^/    /' SHA256SUMS >> notes
echo "Creating $tag on $revision"
gh api --method POST "repos/$repo/git/refs" -f "ref=refs/tags/$tag" -f "sha=$revision" --silent
if [[ $(gh api "repos/$repo/git/ref/tags/$tag" --jq .object.sha) != "$revision" ]]; then
    echo 'The tag does not match the built commit. Nothing uploaded.' >&2
    exit 1
fi
echo "Publishing $tag to $repo"
gh release create "$tag" "$folder.zip" SHA256SUMS "$@" --notes-file notes
