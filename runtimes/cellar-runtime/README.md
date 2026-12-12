# Cellar Runtime

This directory defines PortCellar's open-source runtime bundle specification
([manifest.toml](manifest.toml)), corresponding-source record
([CORRESPONDING_SOURCE.md](CORRESPONDING_SOURCE.md)), verbatim license texts
([licenses/](licenses/)), and helper scripts under `script/`.

## What `cellar-wine-11.0-cx26` bundles (open-source components only)

- **Cellar Wine** (`LGPL-2.1-or-later`): compiled from the LGPL `sources/wine`
  subtree of CodeWeavers' public CrossOver 26.3.0 source tarball (Wine 11.0
  baseline with `WINEMSYNC`, macOS driver improvements, and `macdrv_functions`
  for DXMT) plus the reviewed WineCX patch queue under
  [../wine/patches/README.md](../wine/patches/README.md).
- **DXMT v0.81** (`LGPL-2.1-or-later`, excluding `nvapi`/`nvngx`): Direct3D
  10/11 to Apple Metal translation (see [licenses/DXMT.txt](licenses/DXMT.txt)
  for embedded Zlib, MIT, and LLVM notices).
- **DXVK-macOS v1.10.3** (`Zlib`) + **MoltenVK** (`Apache-2.0`): Direct3D
  9/10/11 to Vulkan to Metal.
- **Wine Mono 10.4.1**, **Wine Gecko 2.47.4**, **GStreamer 1.28.1** (21
  reviewed LGPL plugins), **SDL2**, and reviewed native support libraries (see
  `licenses/libraries.tsv` and [licenses/SupportLibraries.md](licenses/SupportLibraries.md)).
- **vkd3d** (`LGPL-2.1-or-later`): optional source-build component, not bundled
  in `cellar-wine-11.0-cx26`.

## What is never bundled

- Proprietary CrossOver GUI, encrypted compatibility databases
  (`cxcompatdb.so`), or CrossTie archives (`crossover.tie`).
- Apple's `D3DMetal.framework` / `libd3dshared.dylib` (restricted by Apple's
  Game Porting Toolkit EULA). Users who already have a local copy may
  optionally bind it by path and SHA-256 digest:

```sh
cargo run --locked -- runtime bind-d3dmetal --path /path/to/gptk/lib --confirm
```

## Verify, build, and probe locally (Apple Silicon macOS)

```sh
# Read-only manifest & toolchain inspection
./script/build_runtime.sh --verify-manifest
./script/build_runtime.sh --plan

# Verify that the WineCX core patch queue applies cleanly to pristine source
./script/build_runtime.sh --check-winecx

# Build a fresh relocatable cellar-wine-11.0-cx26 candidate
./script/build_runtime.sh --build-winecx

# Audit, run isolated runtime probes, and package the runtime tarball
./script/package_winecx.sh <candidate-dir>/cellar-wine-11.0-cx26 <artifacts-dir>

# Assemble the LGPL corresponding-source companion archive
./script/package_source_companion.sh <artifacts-dir>
```

To stage a separate local development runtime (with a non-release `--id`), use:

```sh
./script/build_runtime.sh --stage-from /path/to/assembled-foss-wine --id local-dev-wine
cargo run --locked -- runtime list
```
