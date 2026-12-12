#!/usr/bin/env bash
set -euo pipefail

# PortCellar open-source Cellar Runtime build planner and bundle stager.
# Never downloads or copies proprietary CrossOver components or Apple D3DMetal.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
MANIFEST="$REPO_ROOT/runtimes/cellar-runtime/manifest.toml"
CELLAR_ROOT="${PORTCELLAR_CELLAR_ROOT:-${PORTCELLAR_STATE_ROOT:-$REPO_ROOT/.portcellar}}"

MODE="plan"
STAGE_SRC=""
RUNTIME_ID="cellar-wine-11.0-cx26"

usage() {
  cat <<'EOF'
Usage:
  ./script/build_runtime.sh --plan
  ./script/build_runtime.sh --stage-from <DIR> [--id <RUNTIME_ID>]

Options:
  --plan               Read-only check of manifest, target layout, and build toolchain.
  --stage-from <DIR>   Validate and stage an open-source Wine/DXMT/DXVK tree into
                       <CELLAR_ROOT>/runtimes/<RUNTIME_ID> with runtime.toml.
  --id <RUNTIME_ID>    Target runtime bundle ID (lowercase alphanumeric and hyphens).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --plan)
      MODE="plan"
      shift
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

if [[ "$MODE" == "plan" ]]; then
  echo "Cellar Runtime build plan (read-only)"
  echo "  manifest:    $MANIFEST"
  echo "  cellar root: $CELLAR_ROOT"
  echo "  target dir:  $CELLAR_ROOT/runtimes/$RUNTIME_ID"
  echo "  wine source: https://www.codeweavers.com/crossover/source (LGPL-2.1)"
  echo "  components:  DXMT (MIT), DXVK (Zlib), MoltenVK (Apache-2.0), vkd3d (LGPL-2.1)"
  echo "  d3dmetal:    not bundled (bind local GPTK path via 'portcellar runtime bind-d3dmetal')"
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

MSYNC="false"
if grep -q "WINEMSYNC" "$TMP_DEST/bin/wineserver" 2>/dev/null; then
  MSYNC="true"
fi

cat > "$TMP_DEST/runtime.toml" <<EOF
id = "$RUNTIME_ID"
supports_msync = $MSYNC
source_note = "Staged from local FOSS build via script/build_runtime.sh; see runtimes/cellar-runtime/manifest.toml"
EOF

cp "$REPO_ROOT/THIRD_PARTY_NOTICES.md" "$TMP_DEST/THIRD_PARTY_NOTICES.md"
mv "$TMP_DEST" "$DEST"
echo "Staged Cellar Runtime bundle at: $DEST (supports_msync=$MSYNC)"
