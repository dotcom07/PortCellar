#!/bin/bash
# Both apps consume the same bytes from a successful package_winecx.sh run.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(cd "$1" && pwd)"
id=cellar-wine-11.0-cx26
tag=v0.1.0-alpha.11
(cd "$out" && shasum -a 256 -c runtime.sha256)
export PORTCELLAR_RUNTIME_ARCHIVE="$out/$id.tar.xz"
export PORTCELLAR_RUNTIME_SHA256="$(awk -v f="$id.tar.xz" '$2 == f {print $1}' "$out/runtime.sha256")"
[[ "$PORTCELLAR_RUNTIME_SHA256" =~ ^[0-9a-f]{64}$ ]]
work="$(mktemp -d "$PWD/.portcellar/install-test.XXXXXXXX")"
export PORTCELLAR_TEST_ROOT="$work/lite-data"
cargo test --locked -p portcellar-core --lib runtime::bundle::tests::installs_verified_winecx_archive -- --ignored --exact
test -x "$PORTCELLAR_TEST_ROOT/runtimes/$id/bin/wine"

for variant in lite all-in-one; do
    args=(--release --bundle-only)
    if [[ "$variant" == lite ]]; then args+=(--no-runtime); fi
    ./script/build_and_run.sh "${args[@]}"
    # The bundled Wine runtime keeps its own build paths; check only PortCellar's parts.
    app=dist/alpha.11/PortCellar.app/Contents
    if grep -r -a -l -F -e "$HOME/" -e "$PWD" "$app"/{MacOS,Helpers,Resources} ||
        grep -r -a -l -E 'Hack [0-9]{4}|Bugs? [0-9]{5}' "$app"/{MacOS,Helpers,Resources}; then
        echo "error: $variant app contains local paths or third-party rule citations" >&2
        exit 1
    fi
    ditto -c -k --sequesterRsrc --keepParent dist/alpha.11/PortCellar.app "$out/PortCellar-$tag-macos-$variant.zip"
done
(cd "$out" && shasum -a 256 PortCellar-"$tag"-macos-{lite,all-in-one}.zip "$id.tar.xz" > SHA256SUMS.txt)

# Replace just the pre-publication transport. Exercise the actual installer,
# including its checksum, fresh extraction, identity, signature and copy checks.
curl() {
    local dest=""
    while [[ $# -gt 1 ]]; do
        if [[ "$1" == --output ]]; then shift; dest="$1"; fi
        shift
    done
    [[ "$1" == "https://github.com/dotcom07/PortCellar/releases/download/$tag/"* ]]
    cp "$out/${1##*/}" "$dest"
}
for variant in lite all-in-one; do
    export PORTCELLAR_VERSION="$tag" PORTCELLAR_INSTALL_DIR="$work/$variant" PORTCELLAR_VARIANT="$variant"
    (source script/install.sh)
    app="$PORTCELLAR_INSTALL_DIR/PortCellar.app"
    codesign --verify --deep --strict "$app"
    cmp apps/PortCellar/.build/PortCellar.icns "$app/Contents/Resources/PortCellar.icns"
    [[ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" == "${tag#v}" ]]
    cli="$app/Contents/Helpers/portcellar"
    "$cli" --version | grep -Fx "portcellar ${tag#v}"
    PORTCELLAR_CELLAR_ROOT="$work/empty" "$cli" runtime setup --dry-run --json | grep -F "$PORTCELLAR_RUNTIME_SHA256"
    rt="$app/Contents/SharedSupport/Runtime/$id"
    if [[ "$variant" == lite ]]; then
        [[ ! -e "$rt" ]]
        rt="$PORTCELLAR_TEST_ROOT/runtimes/$id"
    else
        python3 script/compare_runtime_trees.py "$PORTCELLAR_TEST_ROOT/runtimes/$id" "$rt" \
            --allow-left-only component.toml
    fi
    "$rt/bin/wine" --version | grep -Fx wine-11.0
done
echo "Verified installations at $work"
