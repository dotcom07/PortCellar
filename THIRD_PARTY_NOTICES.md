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
| Wine / Wine Staging (`Gcenx/macOS_Wine_builds`) | LGPL-2.1-or-later | <https://gitlab.winehq.org/wine/wine> / <https://github.com/Gcenx/macOS_Wine_builds> |
| CodeWeavers LGPL Wine (`crossover-sources-26.3.0.tar.gz`, optional source build) | LGPL-2.1-or-later | <https://www.codeweavers.com/crossover/source> |
| DXMT | MIT | <https://github.com/3Shain/dxmt> |
| DXVK / DXVK-macOS | Zlib | <https://github.com/doitsujin/dxvk> / <https://github.com/Gcenx/DXVK-macOS> |
| MoltenVK | Apache-2.0 | <https://github.com/KhronosGroup/MoltenVK> |
| vkd3d (optional source build) | LGPL-2.1-or-later | <https://gitlab.winehq.org/wine/vkd3d> |
| GStreamer | LGPL-2.1-or-later | <https://gstreamer.freedesktop.org/> |
| SDL2 | Zlib | <https://www.libsdl.org/> |
| Wine Mono | MIT / GPL / LGPL (mixed upstream) | <https://github.com/madewokherd/wine-mono> |
| Wine Gecko | MPL-2.0 / LGPL-2.1-or-later | <https://gitlab.winehq.org/wine/wine-gecko> |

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

PortCellar does not distribute Windows game files, Steam account data, Apple
D3DMetal frameworks, or proprietary CrossOver files (`cxcompatdb.so`, CrossTie
databases, or CrossOver GUI binaries).
