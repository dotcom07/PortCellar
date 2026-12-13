#!/bin/bash
# Run from the checkout on a Mac with a GUI session, Metal, Rosetta and audio.
set -euo pipefail
rt="$(cd "$1" && pwd)"
testsrc="$(cd "$(dirname "$0")/../runtimes/cellar-runtime/tests" && pwd)"
opt="$(brew --prefix)/opt"
work="$(mktemp -d "${TMPDIR:-/tmp}/cellar-probe.XXXXXXXX")"
cd "$work"
export WINEPREFIX="$work/prefix" HOME="$work/home" WINEMSYNC=1 WINEDEBUG=-all
export WINEDLLOVERRIDES='winemenubuilder.exe=;winedbg.exe=' MVK_CONFIG_LOG_LEVEL=1
export GST_REGISTRY="$work/registry" GST_PLUGIN_SYSTEM_PATH_1_0="$rt/lib/gst/gstreamer-1.0"
export GST_REGISTRY_FORK=no GST_PLUGIN_PATH_1_0=""
unset DYLD_LIBRARY_PATH DYLD_FALLBACK_LIBRARY_PATH WINEDLLPATH WINESERVER PORTCELLAR_WINE_GRAPHICS
mkdir -p "$HOME"
trap '"$rt/bin/wineserver" -k >/dev/null 2>&1 || true' EXIT
echo "Isolated probe $work"
"$rt/bin/wine" --version | grep -Fx wine-11.0
for arch in i686 x86_64; do
  "$arch-w64-mingw32-gcc" -O2 "$testsrc/probe.c" -o "$arch.exe" -ld3d11 -ldxguid -lwinmm -lws2_32
done
x86_64-w64-mingw32-gcc -O2 "$testsrc/gecko.c" -o gecko.exe -lole32 -loleaut32 -luuid
x86_64-w64-mingw32-gcc -O2 -I"$opt/vulkan-headers/include" "$testsrc/vulkan.c" -o vulkan.exe
x86_64-w64-mingw32-gcc -O2 "$testsrc/d3d12.c" -o d3d12.exe -ldxguid -luuid
clang -arch x86_64 -I"$opt/gstreamer/include/gstreamer-1.0" -I"$opt/glib/include/glib-2.0" -I"$opt/glib/lib/glib-2.0/include" "$testsrc/media.c" "$rt/lib/gst/libgstapp-1.0.0.dylib" "$rt/lib/gst/libgstreamer-1.0.0.dylib" "$rt/lib/gst/libglib-2.0.0.dylib" "$rt/lib/gst/libgobject-2.0.0.dylib" -Wl,-rpath,"$rt/lib/gst" -o media-probe
DYLD_FALLBACK_LIBRARY_PATH="$rt/lib" ./media-probe "$rt/lib/gst/gstreamer-1.0/"*.dylib > media.log 2>&1
cat media.log
if grep -E 'CRITICAL|WARNING|ERROR' media.log; then exit 1; fi
"$rt/bin/wine" wineboot -u >boot.log 2>&1
grep -F 'msync: up and running.' boot.log
for arch in i686 x86_64; do
  bits=32
  if [[ "$arch" == x86_64 ]]; then bits=64; fi
  WINEDEBUG=+msync "$rt/bin/wine" "$PWD/$arch.exe" >"$arch.log" 2>&1
  grep "bits=$bits event_pairs=100000" "$arch.log"
done
echo 'class Test { static void Main() { System.Console.WriteLine("Managed code passed"); } }' > managed.cs
"$rt/bin/wine" "$rt/share/wine/mono/wine-mono-10.4.1/lib/mono/4.5/mcs.exe" managed.cs
"$rt/bin/wine" "$PWD/managed.exe" | grep 'Managed code passed'
WINEDEBUG=+loaddll "$rt/bin/wine" "$PWD/gecko.exe" >gecko.log 2>&1
grep -i 'wine-gecko.*xul.dll' gecko.log >/dev/null
grep 'MSHTML document title passed' gecko.log
for test in sound network; do "$rt/bin/wine" "$PWD/x86_64.exe" "$test"; done
"$rt/bin/wine" "$PWD/vulkan.exe"
"$rt/bin/wineserver" -w
WINEDEBUG=+loaddll WINEDLLOVERRIDES="$WINEDLLOVERRIDES;d3d12=b" \
  "$rt/bin/wine" "$PWD/d3d12.exe" > d3d12.log 2>&1
grep -i 'Loaded .*libvkd3d-1.dll' d3d12.log
grep 'D3D12 vkd3d device created' d3d12.log
test -f "$rt/share/wine/fonts/LiberationSans-Regular.ttf"
"$rt/bin/wineserver" -w
for layer in dxmt dxvk; do
  PORTCELLAR_WINE_GRAPHICS="$layer" WINEDEBUG=+loaddll \
    WINEDLLOVERRIDES="$WINEDLLOVERRIDES;d3d10core,d3d11,dxgi,winemetal=b" \
    "$rt/bin/wine" "$PWD/x86_64.exe" graphics > "$layer.log" 2>&1
  if [[ "$layer" == dxmt ]]; then
    grep -i 'Loaded .*winemetal.dll.*builtin' "$layer.log"
  else
    grep 'DXVK: v' "$layer.log"
  fi
  grep 'adapter=.*vendor=106b' "$layer.log"
  grep 'frame=0 pixel=ff00ff00' "$layer.log"
  grep 'frame=1 pixel=ff0000ff' "$layer.log"
  "$rt/bin/wineserver" -w
done
echo 'WineCX runtime probes passed'
