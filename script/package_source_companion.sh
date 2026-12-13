#!/usr/bin/env bash
# Assemble the LGPL corresponding-source companion archive for cellar-wine-11.0-cx26.
#
# Includes:
# - Pristine LGPL sources/wine subtree extracted from the SHA-256-verified
#   crossover-sources-26.3.0.tar.gz archive
# - Complete patch queues under runtimes/wine/patches/
# - Runtime manifest, notices, and verbatim license texts
# - Build, assemble, audit, probe, comparison, and packaging scripts
# - Launcher recipes/shims and wrapper source
# - Checksum record for verified upstream source archives
#
# Usage:
#   ./script/package_source_companion.sh <OUTPUT_DIR> [CELLAR_ROOT]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
OUT_DIR="${1:?output directory is required}"
CELLAR_ROOT="${2:-${PORTCELLAR_CELLAR_ROOT:-${PORTCELLAR_STATE_ROOT:-$REPO_ROOT/.portcellar}}}"

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
CELLAR_ROOT="$(cd "$CELLAR_ROOT" && pwd)"

ID="cellar-wine-11.0-cx26"
NAME="${ID}-source-companion"
export COPYFILE_DISABLE=1

# 1. Verify patch manifest hashes before staging anything.
python3 "$REPO_ROOT/script/wine_sources.py" verify-manifest "$CELLAR_ROOT" "" all

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/${NAME}.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT
STAGE="$TMP_DIR/$NAME"
mkdir -p "$STAGE"

# 2. Extract ONLY the verified LGPL sources/wine and sources/vkd3d subtrees from crossover-sources-26.3.0.tar.gz.
python3 "$REPO_ROOT/script/wine_sources.py" fetch-winecx "$CELLAR_ROOT" "$STAGE" core >/dev/null

# 3. Verify that the WineCX core patch queue applies cleanly to a disposable copy.
python3 "$REPO_ROOT/script/wine_sources.py" check-patches "$CELLAR_ROOT" "$STAGE/sources/wine" core

# 4. Copy PortCellar build recipe, patch queues, scripts, notices, licenses, and tests.
# Only tracked files: ignored local notes and build output must not ship.
copy_rel() {
  git -C "$REPO_ROOT" ls-files -z -- "$1" | (cd "$REPO_ROOT" && tar --null -T - -cf -) | tar -xf - -C "$STAGE"
}

copy_rel "LICENSE"
copy_rel "THIRD_PARTY_NOTICES.md"
copy_rel "runtimes/cellar-runtime"
copy_rel "runtimes/dxmt"
copy_rel "runtimes/wine/patches"
copy_rel "components"
copy_rel "crates/portcellar-core/assets"
for f in \
  script/build_runtime.sh \
  script/build_dxmt.py \
  script/portable_metal.py \
  script/sign_pe.py \
  script/wine_sources.py \
  script/build_winecx.py \
  script/compile_winecx.sh \
  script/assemble_winecx.py \
  script/audit_winecx.py \
  script/verify_winecx.sh \
  script/package_winecx.sh \
  script/package_apps.sh \
  script/compare_runtime_trees.py \
  script/test_runtime_scripts.py \
  script/package_source_companion.sh
do
  copy_rel "$f"
done

# 5. Record verified SHA-256 digests for the upstream source archives present locally.
{
  echo "# Verified upstream corresponding source archive SHA-256 digests"
  echo "# WineCX LGPL source tree is bundled verbatim under sources/wine/ in this archive."
  for archive in \
    "$CELLAR_ROOT/sources/crossover-sources-26.3.0.tar.gz" \
    "$CELLAR_ROOT/sources/wine-gecko-2.47.4-src.tar.xz" \
    "$CELLAR_ROOT/sources/cerbero-1.28.1.tar.gz" \
    "$CELLAR_ROOT/cx26/dxmt-src.tar.gz" \
    "$CELLAR_ROOT/cx26/mono-src.tar.xz"
  do
    if [[ -f "$archive" ]]; then
      printf "%s  %s\n" "$(shasum -a 256 "$archive" | awk '{print $1}')" "$(basename "$archive")"
    fi
  done
} > "$STAGE/SOURCE_CHECKSUMS.txt"

# 6. Create deterministic-friendly compressed tarball and checksum.
ARCHIVE="$OUT_DIR/${NAME}.tar.xz"
tar -cf - -C "$TMP_DIR" "$NAME" | xz -T6 -2 > "${ARCHIVE}.partial"
mv "${ARCHIVE}.partial" "$ARCHIVE"
(cd "$OUT_DIR" && shasum -a 256 "${NAME}.tar.xz" > "${NAME}.sha256")
cat "$OUT_DIR/${NAME}.sha256"
ls -lh "$ARCHIVE"
