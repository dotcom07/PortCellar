# Cellar Runtime

This directory defines PortCellar's clean-room, open-source runtime bundle specification ([manifest.toml](manifest.toml)) and helper build script ([../../script/build_runtime.sh](../../script/build_runtime.sh)).

## What it bundles (100% FOSS)

- **Cellar Wine** (LGPL-2.1): built from CodeWeavers' publicly released LGPL Wine source tarball (`https://www.codeweavers.com/crossover/source`, Wine 11.0 baseline with MSync, macOS driver improvements, and `winemetal` integration) plus reviewed patches from [../wine/patches/README.md](../wine/patches/README.md).
- **DXMT** (MIT): Direct3D 10/11 to Apple Metal translation.
- **DXVK** (Zlib) + **MoltenVK** (Apache-2.0): Direct3D 9/10/11 to Vulkan to Metal.
- **vkd3d** (LGPL-2.1): Open-source Direct3D 12 to Vulkan translation.
- **Wine Mono**, **Wine Gecko**, **GStreamer**, **FAudio**, and **SDL2**: .NET, embedded HTML, video cutscenes, audio, and controller support.

## What is never bundled

- Proprietary CrossOver GUI, encrypted compatibility databases (`cxcompatdb.so`), or CrossTie XML archives.
- Apple's `D3DMetal.framework` / `libd3dshared.dylib` (restricted by Apple's Game Porting Toolkit EULA). Users who already have a local copy may optionally bind it by path and SHA-256 digest:

```sh
cargo run --locked -- runtime bind-d3dmetal --path /path/to/gptk/lib --confirm
```

## Inspect the build plan (read-only)

```sh
./script/build_runtime.sh --plan
```

## Stage an assembled open-source runtime bundle

After building or assembling a local Wine + DXMT/DXVK/MoltenVK tree, stage it into Cellar's runtime directory with a `runtime.toml` descriptor and license notice:

```sh
./script/build_runtime.sh --stage-from /path/to/assembled-foss-wine \
  --id cellar-wine-11.0-cx26
cargo run --locked -- runtime list
```
