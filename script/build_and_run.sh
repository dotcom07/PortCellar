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
binary="$bundle/Contents/MacOS/PortCellar"

checkout_pids() {
    while read -r pid; do
        if [[ "$(ps -p "$pid" -o comm=)" == "$binary" ]]; then
            echo "$pid"
        fi
    done < <(pgrep -x PortCellar || true)
}

if [[ "$profile" == "release" ]]; then
    cargo build --locked --release -p portcellar-cli
    swift build -c release --package-path apps/PortCellar
    swift_bin="$(swift build -c release --package-path apps/PortCellar --show-bin-path)"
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
cp -R "$PWD/modules" "$bundle/Contents/Resources/modules"
cp -R "$PWD/databases" "$bundle/Contents/Resources/databases"
cp "$PWD/LICENSE" "$bundle/Contents/Resources/LICENSE"
cp "$PWD/THIRD_PARTY_NOTICES.md" "$bundle/Contents/Resources/THIRD_PARTY_NOTICES.md"

# Only close a previous development build from this checkout.
while read -r pid; do kill "$pid"; done < <(checkout_pids)
install -m 755 "$swift_bin/PortCellar" "$binary"
install -m 755 "$rust_bin" "$bundle/Contents/Helpers/portcellar"

# Mirror CrossOver.app/Contents/SharedSupport/CrossOver: embed any staged open-source
# Wine runtime bundle and graphics layers (DXVK/DXMT) inside Contents/SharedSupport/Runtime/.
runtime_dest="$bundle/Contents/SharedSupport/Runtime"
if [[ "$embed_runtime" != "no" ]]; then
    if [[ -n "${PORTCELLAR_BUNDLE_RUNTIME:-}" && -d "${PORTCELLAR_BUNDLE_RUNTIME}" ]]; then
        mkdir -p "$(dirname "$runtime_dest")"
        cp -a "${PORTCELLAR_BUNDLE_RUNTIME}" "$runtime_dest"
    else
        cellar_rt="${PORTCELLAR_CELLAR_ROOT:-$PWD/.portcellar}/runtimes"
        if [[ -d "$cellar_rt" ]]; then
            for entry in "$cellar_rt"/*; do
                [[ -d "$entry" ]] || continue
                name="$(basename "$entry")"
                [[ "$name" == .* ]] && continue
                # Copy validated open-source graphics layers or full Wine runtime bundles.
                if [[ "$name" == "dxvk" || "$name" == "dxmt" || ( -f "$entry/bin/wineserver" && ( -f "$entry/bin/wine" || -f "$entry/bin/wine64" ) ) ]]; then
                    if [[ -e "$entry/lib64/apple_gptk" || -e "$entry/lib/wine/x86_64-unix/cxcompatdb.so" ]]; then
                        echo "error: refusing to bundle proprietary D3DMetal or cxcompatdb from $entry" >&2
                        exit 1
                    fi
                    mkdir -p "$runtime_dest"
                    cp -a "$entry" "$runtime_dest/$name"
                fi
            done
        fi
    fi
    if [[ -d "$runtime_dest" ]]; then
        python3 "$PWD/script/prune_runtime.py" "$runtime_dest"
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
  <key>CFBundleShortVersionString</key><string>0.1.0-alpha.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

if [[ "$profile" == "release" ]]; then
    codesign --force --sign - "$bundle/Contents/Helpers/portcellar"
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
