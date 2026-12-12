#!/usr/bin/env bash
set -euo pipefail

# PortCellar open-source Cellar Runtime build planner, patch verifier, and bundle stager.
# Never downloads or copies proprietary CrossOver components or Apple D3DMetal.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
MANIFEST="$REPO_ROOT/runtimes/cellar-runtime/manifest.toml"
CELLAR_ROOT="${PORTCELLAR_CELLAR_ROOT:-${PORTCELLAR_STATE_ROOT:-$REPO_ROOT/.portcellar}}"

MODE="plan"
STAGE_SRC=""
WINE_SOURCE=""
PATCH_TIER="all"
RUNTIME_ID="cellar-wine-11.0-cx26"

usage() {
  cat <<'EOF'
Usage:
  ./script/build_runtime.sh --plan
  ./script/build_runtime.sh --verify-manifest
  ./script/build_runtime.sh --check-winecx
  ./script/build_runtime.sh --check-patches --wine-source <DIR> [--tier core|opt-in|all]
  ./script/build_runtime.sh --apply-patches --wine-source <DIR> [--tier core|opt-in|all]
  ./script/build_runtime.sh --fetch-winecx [--dest <DIR>]
  ./script/build_runtime.sh --build-winecx [--id <RUNTIME_ID>]
  ./script/build_runtime.sh --build-wine --wine-source <DIR> [--id <RUNTIME_ID>] [--tier core|all]
  ./script/build_runtime.sh --stage-from <DIR> [--id <RUNTIME_ID>]

Options:
  --plan                 Read-only check of manifest, target layout, and build toolchain.
  --verify-manifest      Read-only SHA-256 verification of all patches in manifest.toml.
  --check-patches        Verify patch hashes and run `git apply --check` against --wine-source.
  --apply-patches        Verify patch hashes and apply matching patches to --wine-source.
  --fetch-winecx         Download official public CodeWeavers LGPL crossover-sources-26.3.0.tar.gz
                         and extract ONLY the LGPL open-source Wine tree for inspection or building.
  --build-winecx         Fetch CodeWeavers public LGPL Wine source and build cellar-wine-cx26
                         with WINEMSYNC, macdrv_functions (DXMT), and corresponding-source notices.
  --build-wine           Apply core patches and compile a self-contained LGPL cellar-wine
                         bundle (x86_64+i386 WoW64, Vulkan/MoltenVK, vkd3d, GStreamer, SDL2)
                         into <CELLAR_ROOT>/runtimes/<RUNTIME_ID>.
  --wine-source <DIR>    Disposable local Wine source checkout for patch checks/application.
  --tier <TIER>          Patch tier filter: core, opt-in, or all (default: all).
  --stage-from <DIR>     Validate and stage an open-source Wine/DXMT/DXVK tree into
                         <CELLAR_ROOT>/runtimes/<RUNTIME_ID> with runtime.toml.
  --id <RUNTIME_ID>      Target runtime bundle ID (lowercase alphanumeric, dots, hyphens).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --plan)
      MODE="plan"
      shift
      ;;
    --verify-manifest)
      MODE="verify-manifest"
      shift
      ;;
    --check-patches)
      MODE="check-patches"
      shift
      ;;
    --apply-patches)
      MODE="apply-patches"
      shift
      ;;
    --build-wine)
      MODE="build-wine"
      RUNTIME_ID="upstream-local"
      PATCH_TIER="core"
      shift
      ;;
    --check-winecx) MODE=check-winecx; shift ;;
    --fetch-winecx)
      MODE="fetch-winecx"
      shift
      ;;
    --build-winecx)
      MODE="build-winecx"
      shift
      ;;
    --dest)
      WINE_SOURCE="${2:-}"
      shift 2
      ;;
    --wine-source)
      WINE_SOURCE="${2:-}"
      shift 2
      ;;
    --tier)
      PATCH_TIER="${2:-}"
      shift 2
      ;;
    --stage-from)
      MODE="stage"
      STAGE_SRC="${2:-}"
      shift 2
      ;;
    --id)
      RUNTIME_ID="${2:-}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ ! -f "$MANIFEST" ]]; then
  echo "error: runtime manifest not found: $MANIFEST" >&2
  exit 1
fi

if [[ ! "$RUNTIME_ID" =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ || "$RUNTIME_ID" == *".."* ]]; then
  echo "error: invalid runtime id '$RUNTIME_ID' (use lowercase letters, digits, dots, hyphens)" >&2
  exit 2
fi

if [[ "$PATCH_TIER" != "all" && "$PATCH_TIER" != "core" && "$PATCH_TIER" != "opt-in" ]]; then
  echo "error: --tier must be core, opt-in, or all" >&2
  exit 2
fi

run_patch_ops() {
  python3 "$SCRIPT_DIR/wine_sources.py" "$1" "$CELLAR_ROOT" "$WINE_SOURCE" "$PATCH_TIER"
}

case "$MODE" in
  verify-manifest|check-patches|apply-patches|fetch-winecx|check-winecx)
    run_patch_ops "$MODE"
    exit 0 ;;
  build-winecx)
    exec python3 "$SCRIPT_DIR/build_winecx.py" "$CELLAR_ROOT" "$RUNTIME_ID" ;;
esac

if [[ "$MODE" == stage && "$RUNTIME_ID" == cellar-wine-11.0-cx26 ]]; then
  echo "Use --build-winecx for the reserved release runtime ID." >&2
  exit 2
fi

if [[ "$MODE" == "build-wine" ]]; then
  if [[ -z "$WINE_SOURCE" || ! -d "$WINE_SOURCE" ]]; then
    echo "error: --build-wine requires --wine-source <DIR>" >&2
    exit 2
  fi
  [[ "$RUNTIME_ID" != cellar-wine-11.0-cx26 ]] || exit 2
  WINE_SOURCE="$(cd "$WINE_SOURCE" && pwd)"
  run_patch_ops "apply-patches"
  BUILD_DIR="$CELLAR_ROOT/runtimes/.build-$RUNTIME_ID-$$"
  PREFIX_DIR="$BUILD_DIR/install"
  mkdir -p "$BUILD_DIR/obj" "$PREFIX_DIR"
  trap 'rm -rf "$BUILD_DIR"' EXIT
  (
    cd "$BUILD_DIR/obj"
    arch -x86_64 "$WINE_SOURCE/configure" \
      --prefix="$PREFIX_DIR" \
      --enable-archs=i386,x86_64 \
      --disable-tests \
      --without-x \
      --without-dbus \
      --without-sane \
      --without-v4l2 \
      --without-alsa \
      --without-oss \
      --without-pulse
    make -j"$(sysctl -n hw.ncpu)"
    make install
  )
  # Embed staged open-source DXMT and DXVK graphics layers when available.
  for layer in dxmt dxvk; do
    if [[ -d "$CELLAR_ROOT/runtimes/$layer" ]]; then
      mkdir -p "$PREFIX_DIR/lib"
      cp -R "$CELLAR_ROOT/runtimes/$layer" "$PREFIX_DIR/lib/$layer"
    fi
  done
  STAGE_SRC="$PREFIX_DIR"
  MODE="stage"
fi

if [[ "$MODE" == "plan" ]]; then
  echo "Cellar Runtime build plan (read-only)"
  echo "  manifest:    $MANIFEST"
  echo "  cellar root: $CELLAR_ROOT"
  echo "  target dir:  $CELLAR_ROOT/runtimes/$RUNTIME_ID"
  echo "  wine source: https://www.codeweavers.com/crossover/source (LGPL-2.1)"
  echo "  components:  DXMT (LGPL-2.1-or-later), DXVK (Zlib), MoltenVK (Apache-2.0), vkd3d (LGPL-2.1)"
  echo "  d3dmetal:    not bundled (bind local GPTK path via 'portcellar runtime bind-d3dmetal')"
  echo "Declared Wine patches:"
  run_patch_ops "verify-manifest"
  echo "Toolchain check:"
  for tool in clang cmake meson ninja pkg-config bison flex x86_64-w64-mingw32-gcc i686-w64-mingw32-gcc; do
    if command -v "$tool" >/dev/null 2>&1; then
      printf "  [ok]      %s (%s)\n" "$tool" "$(command -v "$tool")"
    else
      printf "  [missing] %s\n" "$tool"
    fi
  done
  exit 0
fi

if [[ -z "$STAGE_SRC" || ! -d "$STAGE_SRC" ]]; then
  echo "error: --stage-from must point to an existing directory" >&2
  exit 1
fi

if [[ ! -f "$STAGE_SRC/bin/wine" && ! -f "$STAGE_SRC/bin/wine64" ]]; then
  echo "error: source runtime missing bin/wine or bin/wine64" >&2
  exit 1
fi

if [[ ! -f "$STAGE_SRC/bin/wineserver" ]]; then
  echo "error: source runtime missing bin/wineserver" >&2
  exit 1
fi

# Refuse staging proprietary Apple D3DMetal or CrossOver encrypted compatdb into a FOSS bundle.
if [[ -e "$STAGE_SRC/lib64/apple_gptk" || -e "$STAGE_SRC/lib/wine/x86_64-unix/cxcompatdb.so" ]]; then
  echo "error: refusing to stage proprietary D3DMetal or cxcompatdb into a Cellar FOSS runtime" >&2
  exit 1
fi

DEST="$CELLAR_ROOT/runtimes/$RUNTIME_ID"
if [[ -e "$DEST" ]]; then
  echo "error: destination already exists: $DEST" >&2
  exit 1
fi

mkdir -p "$CELLAR_ROOT/runtimes"
TMP_DEST="$CELLAR_ROOT/runtimes/.staging-$RUNTIME_ID-$$"
rm -rf "$TMP_DEST"
cp -a "$STAGE_SRC" "$TMP_DEST"

cat > "$TMP_DEST/runtime.toml" <<EOF
id = "$RUNTIME_ID"
source_note = "Local development runtime. Capabilities have not been verified."
EOF
cp "$REPO_ROOT/THIRD_PARTY_NOTICES.md" "$TMP_DEST/THIRD_PARTY_NOTICES.md"
mv "$TMP_DEST" "$DEST"
echo "Staged local development runtime at: $DEST"
