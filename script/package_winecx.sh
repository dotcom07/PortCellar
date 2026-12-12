#!/bin/bash
# Accept only the output of the clean WineCX build in the same checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
rt="$(cd "$1" && pwd)"
id=cellar-wine-11.0-cx26
[[ "${rt##*/}" == "$id" ]]
mkdir -p "$2"
out="$(cd "$2" && pwd)"
export COPYFILE_DISABLE=1
python3 script/audit_winecx.py "$rt"
cmp runtimes/cellar-runtime/manifest.toml "$rt/manifest.toml"
nm -gU "$rt/lib/wine/x86_64-unix/winemac.so" | grep ' _macdrv_functions$'
# Do not carry capability claims across failed retests.
sed -i '' '/^supports_/d' "$rt/runtime.toml"
./script/verify_winecx.sh "$rt"
printf 'supports_msync = true\nsupports_dxmt_macdrv = true\n' >> "$rt/runtime.toml"
tar -cf - -C "$(dirname "$rt")" "$id" | xz -T6 -2 > "$out/$id.tar.xz.partial"
cd "$out"
mv "$id.tar.xz.partial" "$id.tar.xz"
shasum -a 256 "$id.tar.xz" > runtime.sha256
cat runtime.sha256
