# Wine source patch candidates

Group changes by the Wine behavior they affect. Keep the originating game,
reproduction steps and observations in its module. A patch file is an opt-in
source change. No catalog, installation or launch command applies these files.

| Area | Candidate | Scope and limits |
| --- | --- | --- |
| WineCX Graphics (`core`) | [WineCX graphics builtins](winecx/graphics-builtins.patch) | Selects bundled DXMT or DXVK builtin directories ahead of Wine's default DLL directory via `PORTCELLAR_WINE_GRAPHICS`. Targets `winecx-26.3.0`. |
| WineCX MSHTML (`core`) | [WineCX MSHTML detached guard](winecx/mshtml-detached.patch) | Guards against null-document dereference during MSHTML navigation error handling. Targets `winecx-26.3.0`. |
| WineCX Syscall ABI (`core`) | [WineCX BOOLEAN syscall ABI](winecx/syscall-boolean-abi.patch) | Forces byte-width `testb` checks on `BOOLEAN` parameters in `NtQueryDirectoryObject` and `NtQueryDirectoryFile` on macOS x86_64 Clang. Targets `winecx-26.3.0`. |
| Network (`core`) | [macOS loopback bind](network/macos-loopback-bind.patch) | Gated by `PORTCELLAR_WINE_FIX_LOOPBACK_BIND=1`. Rewrites IPv4 `127.x.y.z` `bind()` calls to `127.0.0.1` on macOS (`lo0`). Targets Wine 11.13 (`6eb2e4c3`). |
| Windowing (`core`) | [Default window station](windowing/default-winstation.patch) | Gated by `PORTCELLAR_WINE_FIX_DEFAULT_WINSTATION=1`. Routes non-default `lpDesktop` launches to `WinSta0\Default` (Epic Games Launcher). Targets Wine 11.13 (`6eb2e4c3`). |
| Process (`core`) | [ProgramData ACL fallback](process/programdata-acl-fallback.patch) | Gated by `PORTCELLAR_WINE_FIX_LAUNCHER_ACL=1`. Prevents `SetNamedSecurityInfoW` `ProgramData` ACL errors from blocking Battle.net Agent / Epic updaters. Targets Wine 11.13 (`6eb2e4c3`). |
| Windowing (`core`) | [macOS launcher activation](windowing/macos-launcher-activation.patch) | Gated by `PORTCELLAR_WINE_FIX_MAC_ACTIVATION=1`. Brings initial non-`noForeground` windows to the foreground on macOS. Targets Wine 11.13 (`6eb2e4c3`). |
| WineCX input, display, media and process (`core`) | `winecx/alloy-*.patch` | Adapted from Alloy (LGPL-2.1-or-later): Game Mode app bundles, ProMotion refresh rate, cursor confinement and game-style wheel (`PORTCELLAR_SCROLL_SPEED_PERCENT`), GStreamer video and AAC fixes, 32-bit OpenGL buffer mapping, msync wait cleanup, startup-disk-only drive letters (`WINE_MOUNTED_VOLUMES`), SDL background controller input, socket TOS/TTL. The runtime builds and passes `verify_winecx.sh`; game behavior is not yet verified here. |
| WineCX Process (`core`) | [winetemp ntdll link refresh](winecx/winetemp-ntdll-link-refresh.patch) | Repoints the per-loader `winetemp` `ntdll.so` link after the runtime moves; the Game Mode bundles use it for every program. |
| WineCX Audio (`core`) | [capture authorization timeout](winecx/coreaudio-capture-authorization-timeout.patch) | Waits at most 5 seconds for a microphone permission answer; on macOS 27 the request from Wine never returns, which held Escape the Backrooms on its loading screen. |
| Graphics (`opt-in`) | [Apple OpenGL, Wine 11.10](graphics/apple-opengl-wine-11.10.patch) or [Wine 11.13](graphics/apple-opengl-wine-11.13.patch) | Alternative source bases. Changes WineD3D vendor detection and FBO probing plus raw monitor DPI in the Mac driver. May affect other OpenGL programs. |
| Windowing (`opt-in`) | [Steam immovable default](windowing/steam-immovable-default.patch) | Changes the Mac driver default for Steam and WebHelper. Explicit registry settings still take precedence. |
| Windowing (`opt-in`) | [Offscreen placement](windowing/offscreen-placement.patch) | Moves fully offscreen windows that fit the desktop near its origin. The code has no Steam process filter. |
| Process creation (`opt-in`) | [Steam CEF flags](process/steam-cef-flags-idempotent.patch) | Avoids repeated flags in a kernelbase tree with existing Steam argument injection. Requires a matching downstream source base. |

The imported notes record a source check on Wine 11.13. The 11.10 candidate
targets the pristine `wine-11.10` tag. These are alternative patches.
The [original graphics investigation](../../../modules/simcity-4/docs/reproduce.md)
also records a process-local WineD3D workaround with an unmodified engine.
For [Steam](../../../components/steam/README.md), check the existing launch
arguments and Mac driver registry settings before considering a rebuild.
Neither observation verifies any patched engine.

## Review a change

1. Prefer a scoped profile or prefix setting when it solves the problem.
2. Identify the exact source commit and downstream changes. The version in a
   filename identifies an intended base. The windowing and process candidates
   do not yet have pinned source revisions here.
3. Check a single candidate against a clean, disposable source tree. From the
   PortCellar root, for example, with a matching Wine 11.10 checkout:

   ```sh
   git -C "${WINE_SOURCE:?}" apply --check "$PWD/runtimes/wine/patches/graphics/apple-opengl-wine-11.10.patch"
   ```

4. Apply the reviewed file in that disposable checkout by omitting `--check`.
   Build and test the full matching engine separately. Keep baseline and
   patched builds distinct. Record source, ordered patch hashes, toolchain,
   artifact hashes, licenses, positive and negative scenarios, and a reason
   to retire the patch. Never mix DLLs from different engine builds.

Add one row per change or family of alternatives. Use a new area only when
the affected subsystem differs. Directory order never defines application
order. Register every reviewed patch with its exact SHA-256, `tier`
(`core` or `opt-in`), `target_base`, optional `PORTCELLAR_WINE_FIX_*`
environment gate, and `retire_when` condition in
[../../cellar-runtime/manifest.toml](../../cellar-runtime/manifest.toml).

Verify the patch manifest (read-only) and test patches against a disposable
Wine checkout with:

```sh
cargo run --locked -- runtime patches
./script/build_runtime.sh --verify-manifest
./script/build_runtime.sh --check-patches --wine-source "${WINE_SOURCE:?}" --tier opt-in
```
