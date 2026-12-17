#!/bin/bash
# Cleanly uninstall PortCellar.app and all associated macOS caches, preferences,
# downloaded runtimes, and Wine prefixes.
#
#   curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/uninstall.sh | bash
#
# Environment:
#   PORTCELLAR_KEEP_SAVES   1 to preserve save backups (default: 1), 0 to delete saves too
#   PORTCELLAR_DRY_RUN      1 to list paths without deleting anything (default: 0)
#   PORTCELLAR_CELLAR_ROOT  override data directory (default: ~/Library/Application Support/PortCellar)
set -euo pipefail

[ "$(uname -s)" = "Darwin" ] || { echo "error: macOS only" >&2; exit 1; }

BUNDLE_ID="org.portcellar.PortCellar"
KEEP_SAVES="${PORTCELLAR_KEEP_SAVES:-1}"
DRY_RUN="${PORTCELLAR_DRY_RUN:-0}"
CELLAR_ROOT="${PORTCELLAR_CELLAR_ROOT:-$HOME/Library/Application Support/PortCellar}"

is_portcellar_app() {
  local app="$1"
  [ -d "$app" ] && [ "$(defaults read "$app/Contents/Info" CFBundleIdentifier 2>/dev/null || true)" = "$BUNDLE_ID" ]
}

remove_entry() {
  local target="$1"
  if [ ! -e "$target" ] && [ ! -L "$target" ]; then
    return
  fi
  if [ "$DRY_RUN" = "1" ]; then
    echo "[dry-run] would remove: $target"
  else
    rm -rf "$target"
    echo "removed: $target"
  fi
}

# A game moved into PortCellar has no other copy. The app and CLI return it; this script cannot.
for container in "$CELLAR_ROOT"/installations/*; do
  if [ -d "$container/stage/game" ] && grep -q '^moved = true$' "$container/.portcellar-installation.toml" 2>/dev/null; then
    echo "error: $container holds a game folder that was moved into PortCellar." >&2
    echo "Delete that game in the app first, or uninstall from Settings; both return the folder." >&2
    exit 1
  fi
done

if [ "$DRY_RUN" != "1" ]; then
  if pgrep -f "PortCellar.app/Contents/MacOS/PortCellar" >/dev/null 2>&1; then
    osascript -e 'tell application "PortCellar" to quit' >/dev/null 2>&1 || true
    sleep 1
    pkill -f "PortCellar.app/Contents/MacOS/PortCellar" >/dev/null 2>&1 || true
  fi
  if [ -d "$CELLAR_ROOT/runtimes" ]; then
    while IFS= read -r ws; do
      WINEPREFIX="" "$ws" -k >/dev/null 2>&1 || true
    done < <(find "$CELLAR_ROOT/runtimes" -maxdepth 3 -name wineserver -type f 2>/dev/null || true)
  fi
fi

for app in "/Applications/PortCellar.app" "$HOME/Applications/PortCellar.app"; do
  if is_portcellar_app "$app"; then
    remove_entry "$app"
  fi
done

for rel in \
  "Library/Caches/org.portcellar.PortCellar" \
  "Library/Caches/org.portcellar.wineloader" \
  "Library/Caches/PortCellar" \
  "Library/Preferences/org.portcellar.PortCellar.plist" \
  "Library/Preferences/org.portcellar.wineloader.plist" \
  "Library/Saved Application State/org.portcellar.PortCellar.savedState" \
  "Library/HTTPStorages/org.portcellar.PortCellar" \
  "Library/WebKit/org.portcellar.PortCellar" \
  "Library/Logs/PortCellar"
do
  remove_entry "$HOME/$rel"
done

if [ -d "$CELLAR_ROOT" ]; then
  # Games stored on other drives are linked from installations/.
  for link in "$CELLAR_ROOT"/installations/*; do
    [ -L "$link" ] || continue
    container="$(readlink "$link")"
    if [ -f "$container/.portcellar-installation.toml" ]; then
      remove_entry "$container"
    else
      echo "not connected, left in place: $container"
    fi
  done
  for sub in runtimes cache stores installations library d3dmetal analysis drafts local; do
    remove_entry "$CELLAR_ROOT/$sub"
  done
  if [ "$KEEP_SAVES" = "0" ]; then
    remove_entry "$CELLAR_ROOT/saves"
    remove_entry "$CELLAR_ROOT"
  else
    if [ -d "$CELLAR_ROOT/saves" ]; then
      echo "preserved saves: $CELLAR_ROOT/saves"
    else
      rmdir "$CELLAR_ROOT" >/dev/null 2>&1 || true
    fi
  fi
fi

if [ "$DRY_RUN" = "1" ]; then
  echo "Dry run complete. Re-run without PORTCELLAR_DRY_RUN=1 to delete."
else
  echo "PortCellar uninstall complete."
fi
