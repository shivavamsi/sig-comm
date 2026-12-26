#!/usr/bin/env bash
# Exercise the owner command without contacting GitHub, building Rust or publishing anything.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p target
fixture=$(mktemp -d "$PWD/target/publish-test.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
export fixture PATH="$fixture/bin:$PATH"
mkdir -p "$fixture/bin" "$fixture/source/scripts"
cp LICENSE "$fixture/source"
cat > "$fixture/bin/gh" <<'FAKE'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
    "api repos/shivavamsi/sig-comm/commits?per_page=1")
        [[ $failure != missing ]] || exit 1
        echo "$default_sha" ;;
    "api repos/shivavamsi/sig-comm/tarball/$expected_sha")
        [[ $failure != source ]] || exit 1
        echo "$expected_sha" > "$fixture/built"
        tar -czf - -C "$fixture" source ;;
    "api --method")
        [[ $3 == POST && $4 == repos/shivavamsi/sig-comm/git/refs ]]
        [[ $5 == -f && $6 == "ref=refs/tags/$expected_tag" ]]
        [[ $7 == -f && $8 == "sha=$expected_sha" ]]
        [[ $(cat "$fixture/built") == "$expected_sha" && -s SHA256SUMS ]]
        echo "$*" >> "$fixture/tags"
        [[ $failure != exists && $failure != denied ]] || exit 1
        echo "$expected_sha" > "$fixture/tagged" ;;
    "api repos/shivavamsi/sig-comm/git/ref/tags/$expected_tag")
        [[ $failure != moved ]] || { echo 'different commit'; exit 0; }
        cat "$fixture/tagged" ;;
    "release create")
        [[ $3 == "$expected_tag" && $(cat "$fixture/tagged") == "$expected_sha" ]]
        echo "$*" >> "$fixture/calls"
        [[ $failure != upload ]] || exit 1
        cp "$4" "$5" "$fixture" ;;
    *) echo "unexpected gh command $*" >&2; exit 1 ;;
esac
FAKE
cat > "$fixture/bin/zip" <<'FAKE'
#!/bin/bash
[[ $failure != archive ]] || { echo 'not a zip' > "$2"; exit 0; }
exec /usr/bin/zip "$@"
FAKE
cat > "$fixture/bin/uname" <<'FAKE'
#!/bin/bash
if [[ $failure == platform ]]; then echo Linux
elif [[ $1 == -s ]]; then echo Darwin
else echo arm64; fi
FAKE
chmod +x "$fixture/bin/"*
cat > "$fixture/bin/cargo" <<'FAKE'
#!/bin/bash
[[ $* == 'build --release --locked -p sig-comm-cli --example agent' ]] || exit 1
[[ $failure != example ]] || exit 1
mkdir -p "$CARGO_TARGET_DIR/release/examples"
printf '#!/bin/bash\n' > "$CARGO_TARGET_DIR/release/examples/agent"
chmod +x "$CARGO_TARGET_DIR/release/examples/agent"
FAKE
chmod +x "$fixture/bin/cargo"
cat > "$fixture/source/scripts/release.sh" <<'FAKE'
set -eu
[[ $failure != build ]] || exit 1
mkdir "$1"
for program in sig-comm sig-commd; do
    printf '#!/bin/bash\necho "%s 0.1.0"\n' "$program" > "$1/$program"
    chmod +x "$1/$program"
done
echo '{}' > "$1/release.json"
FAKE
echo '[[ $failure != evidence ]]' > "$fixture/source/scripts/check-evidence.sh"
export failure=none default_sha=1111111111111111111111111111111111111111111111111111111111111111
publish() {
    export expected_tag=$1 expected_sha=${2:-$default_sha}
    : > "$fixture/tags"
    : > "$fixture/calls"
    rm -f "$fixture/tagged" "$fixture/built"
    bash scripts/publish-release.sh "$@"
}
publish v0.1.0-preview.1
test "$(wc -l < "$fixture/tags")" -eq 1
test "$(wc -l < "$fixture/calls")" -eq 1
grep -q -- '--prerelease' "$fixture/calls"
grep -q -- '--verify-tag' "$fixture/calls"
grep -q -- '--latest=false' "$fixture/calls"
(
    cd "$fixture"
    unzip -q ./*.zip
    /usr/bin/openssl dgst -sha256 -r *.zip */release.json | cmp - SHA256SUMS
    test -x */sig-commd
    test -x sig-comm-*/examples/agent
)
publish v0.1.0 2222222222222222222222222222222222222222
test "$(wc -l < "$fixture/tags")" -eq 1
! grep -q -- '--prerelease' "$fixture/calls" || exit 1
grep -q 'release create v0.1.0 ' "$fixture/calls"
for failure in platform missing source moved build example archive evidence upload exists denied; do
    if publish v0.1.0; then echo "accepted $failure" >&2; exit 1; fi
    [[ $failure == upload || ! -s "$fixture/calls" ]]
    case "$failure" in
        platform|missing|source|build|example|archive|evidence) test ! -s "$fixture/tags" ;;
        *) test "$(wc -l < "$fixture/tags")" -eq 1 ;;
    esac
done
failure=none
for tag in v0.2.0 v0.1.0-typo '../oops'; do
    if publish "$tag"; then exit 1; fi
    [[ ! -s "$fixture/tags" && ! -s "$fixture/calls" ]]
done
if publish v0.1.0 main; then exit 1; fi
[[ ! -s "$fixture/tags" && ! -s "$fixture/calls" ]]
echo 'Release tests passed'
