# Cellar runtime corresponding source

The Wine implementation in `cellar-wine-11.0-cx26` is compiled from the LGPL
`sources/wine` subtree of CodeWeavers' public CrossOver 26.3.0 source archive,
with PortCellar's version-specific WineCX patch queue applied cleanly on top.
No proprietary CrossOver files (`cxcompatdb.so`, CrossTie databases, or
CrossOver GUI binaries) and no Apple D3DMetal files are included.

## Rebuilding from source

1. Check out the corresponding PortCellar release tag or unpack the release
   source companion archive (`cellar-wine-11.0-cx26-source-companion.tar.xz`).
   The companion archive includes the pristine `sources/wine` tree, the complete
   patch queues under `runtimes/wine/patches/`, the manifest, build/audit/verify
   scripts, recipes, tests, and license notices.
2. On an Apple Silicon Mac, run:
   ```sh
   ./script/build_runtime.sh --verify-manifest
   ./script/build_runtime.sh --build-winecx
   ```
3. Audit, probe, and package with `./script/package_winecx.sh`.

## Pinned upstream corresponding sources

| Component | Version | License | Upstream source |
| --- | --- | --- | --- |
| CodeWeavers LGPL Wine (`sources/wine`) | 26.3.0 (Wine 11.0) | LGPL-2.1-or-later | <https://media.codeweavers.com/pub/crossover/source/crossover-sources-26.3.0.tar.gz> (SHA-256 `ac99c8ca4b3848f3e81784135f023df266b61c2345726ea55a50b3e030dd6872`) |
| CodeWeavers LGPL vkd3d (`sources/vkd3d`) | 1.18 (from 26.3.0 archive) | LGPL-2.1-or-later | <https://media.codeweavers.com/pub/crossover/source/crossover-sources-26.3.0.tar.gz> (SHA-256 `ac99c8ca4b3848f3e81784135f023df266b61c2345726ea55a50b3e030dd6872`) |
| Liberation Fonts | 2.1.5 | OFL-1.1 | <https://github.com/liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz> (SHA-256 `7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0`) |
| DXMT | v0.81 | LGPL-2.1-or-later (with embedded Zlib/MIT/LLVM Apache-2.0-with-LLVM-exception notices) | <https://github.com/3Shain/dxmt/tree/v0.81> |
| DXVK-macOS | v1.10.3-20230507-repack | Zlib | <https://github.com/Gcenx/DXVK-macOS/releases/tag/v1.10.3-20230507-repack> |
| Wine Mono | 10.4.1 | Mixed (MIT / GPL / LGPL; see `licenses/WineMono.txt`) | <https://github.com/wine-mono/wine-mono/releases/tag/wine-mono-10.4.1> |
| Wine Gecko | 2.47.4 | MPL-2.0 / LGPL-2.1-or-later (see `licenses/MPL-2.0.txt`, `licenses/WineGecko.txt`) | <https://dl.winehq.org/wine/wine-gecko/2.47.4/> |
| GStreamer & media plugins (`lib/gst/`) | 1.28.1 (27 LGPL plugins + LGPL FFmpeg/libav & deps) | LGPL-2.1-or-later / BSD / MIT / Zlib | <https://gstreamer.freedesktop.org/pkg/src/1.28.1/cerbero-1.28.1.tar.gz> (SHA-256 `1825a64c035ca8b769d072160862736cc9650259e01a9137d79bc53fcbc58073`) |
| Selected native support libraries (`lib/`) | From `Gcenx/macOS_Wine_builds` 11.0_1 | LGPL-2.1-or-later, LGPL-3.0-or-later, Apache-2.0, FTL, Libpng, Zlib, MIT, BSD | <https://github.com/Gcenx/macOS_Wine_builds> and individual upstream repositories listed in `licenses/SupportLibraries.md` |

Only selected native support libraries and Wine Gecko come from the Gcenx
Stable support archive, and only GStreamer 1.28.1 libraries and the 27 reviewed
LGPL plugins come from the Gcenx Staging media archive. No Staging or Stable
Wine loader, server, or Windows libraries are installed.

The installed `licenses/` directory contains Wine's `AUTHORS`, `LICENSE`, and
`COPYING.LIB`, `LGPL-3.0.txt`, `GPL-3.0.txt`, `MPL-2.0.txt`, `FreeType.txt`,
`Libpng.txt`, `MoltenVK.txt`, `LLVM-Apache-2.0-Exception.txt`, `DXMT.txt`,
`DXVK.txt`, `vkd3d.txt`, `LiberationFonts.txt`, `GStreamer.txt`, `SDL2.txt`,
`WineMono.txt`, `WineGecko.txt`, `SupportLibraries.md`, and the exact per-file
SHA-256 inventory in `licenses/libraries.tsv`.
