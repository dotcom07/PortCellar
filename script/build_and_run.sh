#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

mode="run"
profile="debug"
embed_runtime="auto"

for arg in "$@"; do
  case "$arg" in
    --release) profile="release" ;;
    --no-runtime) embed_runtime="no" ;;
    run|--bundle-only|--verify|--logs|--telemetry|--debug) mode="$arg" ;;
    *) echo "usage: $0 [--release] [--no-runtime] [--bundle-only|--verify|--logs|--telemetry|--debug]" >&2; exit 2 ;;
  esac
done

id=org.portcellar.PortCellar
bundle="$PWD/dist/PortCellar.app"
if [[ "$profile" == release ]]; then
    bundle="$PWD/dist/alpha.12/PortCellar.app"
    : "${PORTCELLAR_RUNTIME_ARCHIVE:?Use the verified archive from script/package_winecx.sh}"
    : "${PORTCELLAR_RUNTIME_SHA256:?Missing WineCX SHA-256}"
    [[ "$(shasum -a 256 "$PORTCELLAR_RUNTIME_ARCHIVE" | awk '{print $1}')" == "$PORTCELLAR_RUNTIME_SHA256" ]]
fi
binary="$bundle/Contents/MacOS/PortCellar"

checkout_pids() {
    while read -r pid; do
        if [[ "$(ps -p "$pid" -o comm=)" == "$binary" ]]; then
            echo "$pid"
        fi
    done < <(pgrep -x PortCellar || true)
}

if [[ "$profile" == "release" ]]; then
    # Keep the builder's home and checkout paths out of published binaries.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/portcellar --remap-path-prefix=$HOME=/home"
    swift_flags=(-c release -Xswiftc -file-prefix-map -Xswiftc "$PWD=/portcellar" -Xswiftc -file-prefix-map -Xswiftc "$HOME=/home" -Xlinker -S)
    cargo build --locked --release -p portcellar-cli
    swift build "${swift_flags[@]}" --package-path apps/PortCellar
    swift_bin="$(swift build "${swift_flags[@]}" --package-path apps/PortCellar --show-bin-path)"
    rust_bin="${CARGO_TARGET_DIR:-target}/release/portcellar"
else
    cargo build --locked -p portcellar-cli
    swift build --package-path apps/PortCellar
    swift_bin="$(swift build --package-path apps/PortCellar --show-bin-path)"
    rust_bin="${CARGO_TARGET_DIR:-target}/debug/portcellar"
fi

rm -rf "$bundle"
mkdir -p "$bundle/Contents/"{MacOS,Helpers,Resources}
iconset="$PWD/apps/PortCellar/.build/PortCellar.iconset"
mkdir -p "$iconset"
swift apps/PortCellar/AppIcon.swift "$iconset"
iconutil -c icns "$iconset" -o "$bundle/Contents/Resources/PortCellar.icns"

# Embed public game catalog, compatibility DB notices, and licenses so installed PortCellar.app is self-contained.
# Only tracked files: ignored local notes under these folders must not ship.
git ls-files -z -- modules databases | tar --null -T - -cf - | tar -xf - -C "$bundle/Contents/Resources"
cp "$PWD/LICENSE" "$bundle/Contents/Resources/LICENSE"
cp "$PWD/THIRD_PARTY_NOTICES.md" "$bundle/Contents/Resources/THIRD_PARTY_NOTICES.md"

# Only close a previous development build from this checkout.
if [[ "$mode" != --bundle-only ]]; then
    while read -r pid; do kill "$pid"; done < <(checkout_pids)
fi
install -m 755 "$swift_bin/PortCellar" "$binary"
install -m 755 "$rust_bin" "$bundle/Contents/Helpers/portcellar"
# Loaded into D3DMetal games (runtimes/metal-guard); Wine runs as x86_64 under Rosetta 2.
clang -arch x86_64 -arch arm64 -std=gnu2x -fblocks -O2 -Wall -Wextra -Werror -dynamiclib -mmacosx-version-min=14.0 \
    -install_name @rpath/libportcellar-metal-guard.dylib runtimes/metal-guard/metal_guard.c \
    -o "$bundle/Contents/Helpers/libportcellar-metal-guard.dylib"
# Store-client compatibility wrappers, so players do not need MinGW-w64.
rm -rf "$bundle/Contents/Resources/shims"
"$rust_bin" runtime prebuild-shims "$bundle/Contents/Resources/shims" >/dev/null

runtime_dest="$bundle/Contents/SharedSupport/Runtime"
runtime_id=cellar-wine-11.0-cx26
if [[ "$embed_runtime" != no ]]; then
    if [[ "$profile" == release ]]; then
        mkdir -p "$runtime_dest"
        tar -xJf "$PORTCELLAR_RUNTIME_ARCHIVE" -C "$runtime_dest"
        cmp runtimes/cellar-runtime/manifest.toml "$runtime_dest/$runtime_id/manifest.toml"
        python3 script/audit_winecx.py "$runtime_dest/$runtime_id"
    elif [[ -n "${PORTCELLAR_BUNDLE_RUNTIME:-}" ]]; then
        mkdir -p "$runtime_dest"
        cp -a "$PORTCELLAR_BUNDLE_RUNTIME" "$runtime_dest/"
        python3 script/prune_runtime.py "$runtime_dest"
    fi
fi

cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>PortCellar</string>
  <key>CFBundleIconFile</key><string>PortCellar.icns</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>PortCellar</string>
  <key>CFBundleDisplayName</key><string>Cellar</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0-alpha.12</string>
  <key>CFBundleVersion</key><string>11</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

if [[ "$profile" == "release" ]]; then
    codesign --force --sign - "$bundle/Contents/Helpers/portcellar"
    codesign --force --sign - "$bundle/Contents/Helpers/libportcellar-metal-guard.dylib"
    codesign --force --sign - "$binary"
    codesign --force --sign - "$bundle"
fi

if [[ "$mode" == --bundle-only ]]; then exit 0; fi
if [[ "$mode" == --debug ]]; then exec lldb -- "$binary"; fi
/usr/bin/open -n "$bundle"
case "$mode" in
  --verify) sleep 2; checkout_pids | grep -E '^[0-9]+$' ;;
  --logs) /usr/bin/log stream --info --style compact --predicate 'process == "PortCellar"' ;;
  --telemetry) /usr/bin/log stream --info --style compact --predicate "subsystem == \"$id\"" ;;
esac
