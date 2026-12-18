#!/bin/bash
# Show the driver crash on an empty resource entry, and the guard preventing it, natively and under Rosetta 2.
set -u
cd "$(dirname "$0")"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
clang -arch x86_64 -arch arm64 -std=gnu2x -fblocks -O2 -Wall -Wextra -Werror -dynamiclib \
    -mmacosx-version-min=14.0 metal_guard.c -o "$out/guard.dylib" || exit 1
clang -arch x86_64 -arch arm64 -fobjc-arc -framework Metal -framework Foundation check.m -o "$out/check" || exit 1
status=0
for arch in arm64 x86_64; do
    if arch -"$arch" "$out/check" >/dev/null 2>&1; then
        echo "$arch: no crash without the guard (driver fixed?)"
    else
        echo "$arch: crashes without the guard"
    fi
    if arch -"$arch" env DYLD_INSERT_LIBRARIES="$out/guard.dylib" "$out/check" 2>&1 | grep -q '^survived$'; then
        echo "$arch: guard ok"
    else
        echo "$arch: guard FAILED"; status=1
    fi
done
exit $status
