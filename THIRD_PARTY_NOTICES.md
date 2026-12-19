# Third-party notices

PortCellar itself is dual-licensed under MIT OR Apache-2.0 (`LICENSE`).
Third-party components, imported compatibility metadata, and optional open-source
runtime bundles keep their own licenses and copyright notices. PortCellar's
MIT/Apache-2.0 license does not replace upstream terms.

## Rust build-time crate dependencies

| Dependency | License source |
| --- | --- |
| `serde` | <https://github.com/serde-rs/serde/blob/master/LICENSE-APACHE> and <https://github.com/serde-rs/serde/blob/master/LICENSE-MIT> |
| `serde_json` | <https://github.com/serde-rs/json/blob/master/LICENSE-APACHE> and <https://github.com/serde-rs/json/blob/master/LICENSE-MIT> |
| `toml` | <https://github.com/toml-rs/toml/blob/main/LICENSE-APACHE> and <https://github.com/toml-rs/toml/blob/main/LICENSE-MIT> |
| `libc` | <https://github.com/rust-lang/libc/blob/main/LICENSE-APACHE> and <https://github.com/rust-lang/libc/blob/main/LICENSE-MIT> |

## Embedded open-source compatibility databases

- **`umu-protonfixes`** — BSD 2-Clause License, Copyright (c) 2018, Chris Simons.
  Statically extracted metadata from
  <https://github.com/Open-Wine-Components/umu-protonfixes> at commit
  `7a19a38fd73de69ef658bf99dd02bbacc1448595` lives in
  `databases/umu-protonfixes/index.toml` alongside the full upstream
  [BSD 2-Clause license text](databases/umu-protonfixes/LICENSE).
- **Winetricks verb mappings** — `databases/winetricks-map.toml` references
  public verb identifiers from <https://github.com/Winetricks/winetricks>
  (LGPL-2.1-or-later) without bundling Winetricks scripts or Windows payloads.
- **PCGamingWiki metadata** — Creative Commons Attribution-ShareAlike 4.0
  International (CC BY-SA 4.0). Extracted technical reference fields (graphics
  APIs, game engines, Windows save/config paths, launch flags) in
  `databases/pcgamingwiki/index.toml` retain each page's exact URL and revision
  ID; see [databases/pcgamingwiki/LICENSE.md](databases/pcgamingwiki/LICENSE.md).
- **ProtonDB community summaries** — Read-only Linux/Proton summary snapshots
  in `databases/protondb/index.toml` link back to <https://www.protondb.com/>;
  see [databases/protondb/README.md](databases/protondb/README.md).

## Open-source runtime components (installed or bundled in All-in-One releases)

When PortCellar downloads or bundles open-source runtime archives via
`portcellar runtime setup` or release builds, the following upstream licenses
and corresponding-source obligations apply:

| Component | License | Upstream source |
| --- | --- | --- |
| Selected native support libraries and Gecko (`Gcenx/macOS_Wine_builds` 11.0_1) | Mixed (`LGPL-2.1-or-later`, `LGPL-3.0-or-later`, `Apache-2.0`, `FTL`, `Libpng`, `Zlib`, `MIT`, `BSD` — see `licenses/libraries.tsv` and `licenses/SupportLibraries.md`) | <https://github.com/Gcenx/macOS_Wine_builds> / individual GNU & upstream repositories |
| CodeWeavers LGPL Wine (`crossover-sources-26.3.0.tar.gz`, WineCX runtime) | LGPL-2.1-or-later | <https://www.codeweavers.com/crossover/source> |
| DXMT (`v0.81`, excluding `nvapi`/`nvngx`) | LGPL-2.1-or-later (includes Zlib DXVK util, MIT DXBCParser, and statically linked LLVM under Apache-2.0 WITH LLVM-exception) | <https://github.com/3Shain/dxmt/tree/v0.81> |
| DXVK / DXVK-macOS (`v1.10.3-20230507-repack`) | Zlib | <https://github.com/doitsujin/dxvk> / <https://github.com/Gcenx/DXVK-macOS> |
| MoltenVK | Apache-2.0 | <https://github.com/KhronosGroup/MoltenVK> |
| vkd3d (`1.18`, built from `sources/vkd3d` in `crossover-sources-26.3.0.tar.gz`) | LGPL-2.1-or-later | <https://www.codeweavers.com/crossover/source> / <https://gitlab.winehq.org/wine/vkd3d> |
| Liberation Fonts (`2.1.5`) | OFL-1.1 | <https://github.com/liberationfonts/liberation-fonts> |
| GStreamer (`1.28.1`, 27 LGPL plugins + LGPL FFmpeg/libav & deps via Cerbero) | LGPL-2.1-or-later (plus BSD/MIT/Zlib deps; see `licenses/libraries.tsv`) | <https://gstreamer.freedesktop.org/> / <https://gstreamer.freedesktop.org/pkg/src/1.28.1/cerbero-1.28.1.tar.gz> |
| SDL2 | Zlib | <https://www.libsdl.org/> |
| Wine Mono (`10.4.1`) | MIT / GPL / LGPL (mixed upstream; see `licenses/WineMono.txt`) | <https://github.com/wine-mono/wine-mono/releases/tag/wine-mono-10.4.1> |
| Wine Gecko (`2.47.4`) | MPL-2.0 / LGPL-2.1-or-later (see `licenses/MPL-2.0.txt`, `licenses/WineGecko.txt`) | <https://dl.winehq.org/wine/wine-gecko/2.47.4/> |

All LGPL-2.1-or-later runtime bundles built by `script/build_runtime.sh` include
this file and a `CORRESPONDING_SOURCE.md` pointer to the exact upstream source
archive and PortCellar patch queue.

## Source patches and wrappers in this repository

- The Steam WebHelper wrapper retains its source-specific notice at
  `crates/portcellar-core/assets/steamwebhelper-wrapper.LICENSE`.
- The SCGL-derived patch under `modules/simcity-4/patches/scgl/` is governed by
  LGPL-2.1-or-later, as stated in the upstream source headers at revision
  `dc80faec59980da7436e792171e3ce55778f41cd`. Copyright (C) 2025 Nelson Gomez
  (nsgomez). Its [license text](modules/simcity-4/patches/scgl/LICENSE) is retained
  alongside the patch. Binary distribution must include the applicable notices
  and corresponding modified source and build material; see the
  [provenance review](modules/simcity-4/docs/investigation.md#source-and-license-review).
- The repository also references pinned upstream source projects under
  `upstreams/`. Each upstream keeps its own license and notice files.
- The WineCX macOS driver, audio, gamepad, Media Foundation, and wineserver
  patches (`runtimes/wine/patches/winecx/recall-*.patch`) are adapted from
  [Recall](https://github.com/AsherJN/recall) (Copyright 2026 Joshua Asher
  Nelson, Apache-2.0, including contributions from SteamDriver/@Seglats and
  @sookcha) and retain LGPL-2.1-or-later terms when applied to Wine. Notice
  text is retained in `runtimes/cellar-runtime/licenses/Recall-NOTICE.txt` and
  MIT Media Lab KEMAR HRTF attribution in
  `runtimes/cellar-runtime/licenses/MIT-KEMAR-HRTF.txt`.
- The WineCX patches `runtimes/wine/patches/winecx/alloy-*.patch` are adapted
  from the Wine changes in [Alloy](https://github.com/FlakeIdea/alloy) by Flake,
  published under Wine's LGPL-2.1-or-later. Some were merged by hand with the
  existing PortCellar and Recall patches; they keep LGPL-2.1-or-later terms.
  No other Alloy code (GPL-3.0) is included.
- Upstream DXMT bundles `nvapi64.dll` and `nvngx.dll` built against MIT-licensed
  NVIDIA NVAPI headers for MetalFX upscaling (`DXMT_ENABLE_NVEXT=1`).
- The optional patched DXMT source-build queue (`runtimes/dxmt/patches/*.patch`,
  `runtimes/dxmt/profiles/overwatch.conf`, `script/portable_metal.py`, and
  `script/sign_pe.py`) is adapted from [Recall](https://github.com/AsherJN/recall)
  (Copyright 2026 Joshua Asher Nelson, Apache-2.0) and retains DXMT's
  LGPL-2.1-or-later license terms when applied to DXMT.
- The prefix-only DigiCert Assured ID Root CA / cross-signed Trusted Root G4
  provisioning data (`digicert-assured-root`) follows Recall's Apache-2.0
  implementation and uses DigiCert's public root certificates.
- The anti-cheat compatibility warning dataset (`databases/anticheat-denied.json`)
  is derived from [Are We Anti-Cheat Yet?](https://areweanticheatyet.com/)
  under the MIT License.

PortCellar does not distribute Windows game files, Steam account data, Apple
D3DMetal frameworks, or proprietary CrossOver files (`cxcompatdb.so`, CrossTie
databases, or CrossOver GUI binaries).
