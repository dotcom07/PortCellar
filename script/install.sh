#!/bin/bash
# Install PortCellar.app from a GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/install.sh | bash
#
# Environment:
#   PORTCELLAR_VERSION      release tag or "latest" (default: v0.1.0-alpha.12)
#   PORTCELLAR_VARIANT      all-in-one (bundled runtime) or lite (default: all-in-one)
#   PORTCELLAR_INSTALL_DIR  destination folder (default: /Applications, or
#                           ~/Applications when /Applications is not writable)
#
# The archive is checked against the release's SHA256SUMS.txt before anything
# is installed. That detects a damaged download; it does not replace a
# publisher signature, because both files come from the same release.
set -euo pipefail

REPO="dotcom07/PortCellar"
VERSION="${PORTCELLAR_VERSION:-v0.1.0-alpha.12}"
VARIANT="${PORTCELLAR_VARIANT:-all-in-one}"
APP="PortCellar.app"
BUNDLE_ID="org.portcellar.PortCellar"

fail() { echo "error: $*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || fail "PortCellar runs on macOS only"
case "$VARIANT" in all-in-one|lite) ;; *) fail "PORTCELLAR_VARIANT must be all-in-one or lite" ;; esac
if [ "$VERSION" = "latest" ]; then
  VERSION="$(curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --tlsv1.2 \
    -H 'Accept: application/vnd.github+json' \
    "https://api.github.com/repos/${REPO}/releases?per_page=10" \
    | /usr/bin/python3 -c 'import json,sys; rels=[r for r in json.load(sys.stdin) if not r.get("draft") and r.get("tag_name","").startswith("v")]; print(rels[0]["tag_name"] if rels else "")')"
  [ -n "$VERSION" ] || fail "could not resolve latest release tag from GitHub"
fi
case "$VERSION" in v[0-9]*) ;; *) fail "PORTCELLAR_VERSION must be a release tag such as v0.1.0-alpha.12 or 'latest'" ;; esac

if [ -n "${PORTCELLAR_INSTALL_DIR:-}" ]; then
  DEST="$PORTCELLAR_INSTALL_DIR"
elif [ -w /Applications ]; then
  DEST="/Applications"
else
  DEST="$HOME/Applications"
fi
mkdir -p "$DEST"

ASSET="PortCellar-${VERSION}-macos-${VARIANT}.zip"
BASE="https://github.com/${REPO}/releases/download/${VERSION}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

fetch() {
  curl --fail --location --proto '=https' --proto-redir '=https' --tlsv1.2 \
    --retry 2 --progress-bar --output "$2" "$1"
}

echo "Downloading $ASSET"
fetch "$BASE/SHA256SUMS.txt" "$WORK/SHA256SUMS.txt"
fetch "$BASE/$ASSET" "$WORK/$ASSET"

expected="$(awk -v f="$ASSET" '$2 == f || $2 == "*" f { print $1 }' "$WORK/SHA256SUMS.txt")"
[ -n "$expected" ] || fail "$ASSET is not listed in SHA256SUMS.txt"
actual="$(shasum -a 256 "$WORK/$ASSET" | awk '{ print $1 }')"
[ "$expected" = "$actual" ] || fail "checksum mismatch for $ASSET"
echo "Checksum verified"

ditto -x -k "$WORK/$ASSET" "$WORK/unpacked"
NEW="$WORK/unpacked/$APP"
[ -d "$NEW" ] || fail "$APP not found in $ASSET"
[ "$(defaults read "$NEW/Contents/Info" CFBundleIdentifier 2>/dev/null)" = "$BUNDLE_ID" ] \
  || fail "unexpected bundle identifier in $ASSET"
codesign --verify --deep --strict "$NEW" || fail "$APP failed code signature verification"

if [ "$(uname -m)" = "arm64" ] && ! arch -x86_64 /usr/bin/true 2>/dev/null; then
  echo "note: Rosetta 2 is required. Install it with: softwareupdate --install-rosetta"
fi

TARGET="$DEST/$APP"
if [ -e "$TARGET" ]; then
  [ "$(defaults read "$TARGET/Contents/Info" CFBundleIdentifier 2>/dev/null)" = "$BUNDLE_ID" ] \
    || fail "$TARGET exists and is not PortCellar; move it away first"
  pgrep -f "$TARGET/Contents/MacOS/" >/dev/null && fail "quit PortCellar before updating it"
  # Keep the old copy until the new one is in place.
  mv "$TARGET" "$WORK/previous.app"
fi
if ! ditto "$NEW" "$TARGET" || ! codesign --verify --deep --strict "$TARGET"; then
  rm -rf "$TARGET"
  [ -d "$WORK/previous.app" ] && mv "$WORK/previous.app" "$TARGET"
  fail "could not copy $APP to $DEST"
fi

echo "Installed $TARGET ($VERSION, $VARIANT)"
echo "Open it with: open \"$TARGET\""
