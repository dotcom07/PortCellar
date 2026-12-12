#!/usr/bin/env python3
"""Conservative runtime diet for PortCellar.app/Contents/SharedSupport/Runtime/.

Removes ONLY items that are strictly unused by Wine/games on macOS, keeping
every CrossOver 26.3 GStreamer plugin AND every other playback/decoder/audio/
subtitle GStreamer plugin intact:
  1. Unused ARM64 DXMT binaries (`aarch64-unix`, `aarch64-windows`) that cannot
     be loaded by x86_64/i386 Wine under Rosetta 2 (~44.5 MB).
  2. Explicitly non-playback GStreamer plugins and their orphaned libraries:
     video encoders (x265, x264, SVT-AV1), frei0r video editor effects, WebRTC
     conferencing, GStreamer's duplicate MoltenVK/Vulkan plugin (Wine uses its
     own top-level libMoltenVK.dylib), and GStreamer CLI tools (`bin/`).

Verifies after pruning that every CrossOver 26.3 GStreamer plugin exists and
every `@rpath` dependency of `winegstreamer.so`, `gst-plugin-scanner`, and every
remaining GStreamer plugin/library resolves cleanly on disk.
"""

from __future__ import annotations

import os
import pathlib
import shutil
import subprocess
import sys

# Required baseline: all 17 runtime GStreamer plugins shipped by CrossOver 26.3.
CROSSOVER_GSTREAMER_PLUGINS = frozenset({
    "libgstapplemedia.dylib",
    "libgstasf.dylib",
    "libgstaudioconvert.dylib",
    "libgstaudioparsers.dylib",
    "libgstaudioresample.dylib",
    "libgstavi.dylib",
    "libgstcoreelements.dylib",
    "libgstdeinterlace.dylib",
    "libgstid3demux.dylib",
    "libgstisomp4.dylib",
    "libgstopengl.dylib",
    "libgstplayback.dylib",
    "libgsttypefindfunctions.dylib",
    "libgstvideoconvertscale.dylib",
    "libgstvideofilter.dylib",
    "libgstvideoparsersbad.dylib",
    "libgstwavparse.dylib",
})

# Strict blocklist of GStreamer plugins never used by Wine game/cutscene playback.
UNUSED_GSTREAMER_PLUGINS = frozenset({
    # Video encoders (Wine decodes game cutscenes; it does not encode HEVC/H264/AV1):
    "libgstx265.dylib",
    "libgstx264.dylib",
    "libgstsvtav1.dylib",
    # Video editor effects & WebRTC conferencing:
    "libgstfrei0r.dylib",
    "libgstwebrtc.dylib",
    "libgstwebrtcdsp.dylib",
    "libgstrswebrtc.dylib",
    # Duplicate Vulkan/MoltenVK inside GStreamer (Wine ships its own lib/libMoltenVK.dylib):
    "libgstvulkan.dylib",
})

UNUSED_GSTREAMER_SUBDIRS = frozenset({
    "frei0r-1",
})


def otool_rpath_deps(binary: pathlib.Path) -> list[str]:
    out = subprocess.check_output(["otool", "-L", str(binary)], text=True)
    deps: list[str] = []
    for line in out.splitlines()[1:]:
        dep = line.strip().split(" (", 1)[0]
        if "@rpath/" in dep or "GStreamer.framework" in dep:
            deps.append(os.path.basename(dep))
    return deps


def prune_dxmt(runtime_root: pathlib.Path) -> int:
    saved = 0
    for dxmt_dir in (runtime_root / "dxmt", *runtime_root.glob("*/lib/dxmt")):
        if not dxmt_dir.is_dir():
            continue
        for arch_dir in ("aarch64-unix", "aarch64-windows"):
            target = dxmt_dir / arch_dir
            if target.is_dir():
                saved += sum(
                    f.stat().st_size
                    for f in target.rglob("*")
                    if f.is_file() and not f.is_symlink()
                )
                shutil.rmtree(target)
    return saved


def prune_gstreamer(wine_root: pathlib.Path) -> tuple[int, int]:
    gst_ver = wine_root / "lib/GStreamer.framework/Versions/1.0"
    gst_lib = gst_ver / "lib"
    gst_plugins = gst_lib / "gstreamer-1.0"
    if not gst_plugins.is_dir():
        return 0, 0

    saved = 0
    # 1. Remove only the explicit non-playback plugins (never touch CrossOver plugins).
    assert CROSSOVER_GSTREAMER_PLUGINS.isdisjoint(UNUSED_GSTREAMER_PLUGINS)
    for name in UNUSED_GSTREAMER_PLUGINS:
        plugin = gst_plugins / name
        if plugin.exists() or plugin.is_symlink():
            if plugin.is_file() and not plugin.is_symlink():
                saved += plugin.stat().st_size
            plugin.unlink()

    for subdir_name in UNUSED_GSTREAMER_SUBDIRS:
        subdir = gst_lib / subdir_name
        if subdir.is_dir():
            saved += sum(
                f.stat().st_size
                for f in subdir.rglob("*")
                if f.is_file() and not f.is_symlink()
            )
            shutil.rmtree(subdir)

    # Remove unused CLI utilities inside GStreamer.framework/bin.
    gst_bin = gst_ver / "bin"
    if gst_bin.is_dir():
        saved += sum(
            f.stat().st_size
            for f in gst_bin.rglob("*")
            if f.is_file() and not f.is_symlink()
        )
        shutil.rmtree(gst_bin)
    # Drop the framework's `Commands` links into the removed bin/; dangling links
    # make `codesign --verify --strict` fail for the whole app bundle.
    for link in (gst_ver / "Commands", gst_ver.parent.parent / "Commands"):
        if link.is_symlink() and not link.exists():
            link.unlink()

    # 2. Compute exact Mach-O transitive dependency closure of ALL remaining plugins + roots.
    wine_gst = wine_root / "lib/wine/x86_64-unix/winegstreamer.so"
    roots: list[pathlib.Path] = [
        p for p in gst_plugins.glob("*.dylib") if p.exists()
    ]
    for candidate in (
        wine_gst,
        gst_ver / "GStreamer",
        gst_ver / "libexec/gstreamer-1.0/gst-plugin-scanner",
    ):
        if candidate.exists():
            roots.append(candidate)

    needed: set[str] = set()
    visited: set[pathlib.Path] = set()
    queue = list(roots)
    while queue:
        cur = queue.pop()
        if cur in visited or not cur.exists():
            continue
        visited.add(cur)
        for dep in otool_rpath_deps(cur):
            if dep in needed:
                continue
            needed.add(dep)
            cand = gst_lib / dep
            if cand.exists():
                queue.append(cand)
                if cand.is_symlink():
                    real = cand.resolve()
                    needed.add(real.name)
                    queue.append(real)

    for entry in gst_lib.iterdir():
        if entry.is_symlink():
            try:
                if entry.resolve().name in needed:
                    needed.add(entry.name)
            except OSError:
                pass

    # Drop ONLY dylibs in gst_lib that are no longer referenced by ANY kept plugin/binary.
    for entry in list(gst_lib.iterdir()):
        if entry.name == "gstreamer-1.0" or entry.is_dir():
            continue
        if entry.name not in needed:
            if entry.is_file() and not entry.is_symlink():
                saved += entry.stat().st_size
            entry.unlink()

    # 3. Post-prune integrity check: all 17 CrossOver plugins + all remaining @rpath deps.
    missing_cx = sorted(
        p for p in CROSSOVER_GSTREAMER_PLUGINS if not (gst_plugins / p).is_file()
    )
    if missing_cx:
        raise RuntimeError(f"missing required CrossOver GStreamer plugins: {missing_cx}")

    wine_lib = wine_root / "lib"
    wine_unix = wine_root / "lib/wine/x86_64-unix"
    kept_plugins = list(gst_plugins.glob("*.dylib"))
    check_targets = kept_plugins + [
        p for p in gst_lib.glob("*.dylib") if not p.is_symlink()
    ]
    if wine_gst.is_file():
        check_targets.append(wine_gst)
    scanner = gst_ver / "libexec/gstreamer-1.0/gst-plugin-scanner"
    if scanner.is_file():
        check_targets.append(scanner)

    for binary in check_targets:
        for dep in otool_rpath_deps(binary):
            if dep == binary.name:
                continue
            found = any(
                (d / dep).exists()
                for d in (gst_lib, gst_plugins, wine_lib, wine_unix)
            )
            if not found:
                raise RuntimeError(f"broken @rpath dependency {dep} in {binary}")

    return saved, len(kept_plugins)


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {sys.argv[0]} <RUNTIME_ROOT>", file=sys.stderr)
        return 2
    runtime_root = pathlib.Path(sys.argv[1]).resolve()
    if not runtime_root.is_dir():
        print(f"error: runtime root not found: {runtime_root}", file=sys.stderr)
        return 1

    saved = prune_dxmt(runtime_root)
    kept_plugins = 0
    for child in sorted(runtime_root.iterdir()):
        if child.is_dir() and (child / "lib/GStreamer.framework").is_dir():
            s, k = prune_gstreamer(child)
            saved += s
            kept_plugins += k
    if (runtime_root / "lib/GStreamer.framework").is_dir():
        s, k = prune_gstreamer(runtime_root)
        saved += s
        kept_plugins += k

    print(
        f"Conservative runtime diet complete ({kept_plugins} GStreamer plugins kept, "
        f"all {len(CROSSOVER_GSTREAMER_PLUGINS)} CrossOver plugins verified): "
        f"saved {saved / 1024 / 1024:.1f} MB"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
