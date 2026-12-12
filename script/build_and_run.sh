#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mode="${1:-run}"
id=org.portcellar.PortCellar
bundle="$PWD/dist/PortCellar.app"
binary="$bundle/Contents/MacOS/PortCellar"
case "$mode" in
  run|--bundle-only|--verify|--logs|--telemetry|--debug) ;;
  *) echo "usage: $0 [--bundle-only|--verify|--logs|--telemetry|--debug]" >&2; exit 2 ;;
esac

checkout_pids() {
    while read -r pid; do
        if [[ "$(ps -p "$pid" -o comm=)" == "$binary" ]]; then
            echo "$pid"
        fi
    done < <(pgrep -x PortCellar || true)
}

cargo build --locked -p portcellar-cli
swift build --package-path apps/PortCellar
swift_bin="$(swift build --package-path apps/PortCellar --show-bin-path)"
mkdir -p "$bundle/Contents/"{MacOS,Helpers,Resources}
iconset="$PWD/apps/PortCellar/.build/PortCellar.iconset"
mkdir -p "$iconset"
swift apps/PortCellar/AppIcon.swift "$iconset"
iconutil -c icns "$iconset" -o "$bundle/Contents/Resources/PortCellar.icns"
# Only close a previous development build from this checkout.
while read -r pid; do kill "$pid"; done < <(checkout_pids)
install -m 755 "$swift_bin/PortCellar" "$binary"
install -m 755 "${CARGO_TARGET_DIR:-target}/debug/portcellar" "$bundle/Contents/Helpers/portcellar"

# Mirror CrossOver.app/Contents/SharedSupport/CrossOver: embed any staged open-source
# runtime bundle or graphics layers (DXVK/DXMT) inside Contents/SharedSupport/Runtime/.
runtime_dest="$bundle/Contents/SharedSupport/Runtime"
if [[ -n "${PORTCELLAR_BUNDLE_RUNTIME:-}" && -d "${PORTCELLAR_BUNDLE_RUNTIME}" ]]; then
    rm -rf "$runtime_dest"
    mkdir -p "$(dirname "$runtime_dest")"
    cp -R "${PORTCELLAR_BUNDLE_RUNTIME}" "$runtime_dest"
else
    cellar_rt="${PORTCELLAR_CELLAR_ROOT:-$PWD/.portcellar}/runtimes"
    if [[ -d "$cellar_rt" ]]; then
        for layer in dxvk dxmt; do
            if [[ -d "$cellar_rt/$layer" ]]; then
                mkdir -p "$runtime_dest"
                rm -rf "$runtime_dest/$layer"
                cp -R "$cellar_rt/$layer" "$runtime_dest/$layer"
            fi
        done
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
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
if [[ "$mode" == --bundle-only ]]; then exit 0; fi
if [[ "$mode" == --debug ]]; then exec lldb -- "$binary"; fi
/usr/bin/open -n "$bundle"
case "$mode" in
  --verify) sleep 2; checkout_pids | grep -E '^[0-9]+$' ;;
  --logs) /usr/bin/log stream --info --style compact --predicate 'process == "PortCellar"' ;;
  --telemetry) /usr/bin/log stream --info --style compact --predicate "subsystem == \"$id\"" ;;
esac
