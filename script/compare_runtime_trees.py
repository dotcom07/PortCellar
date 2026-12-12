#!/usr/bin/env python3
"""Compare two unpacked Cellar runtime trees without following directory symlinks."""
import argparse
import hashlib
import os
import stat
import sys
from pathlib import Path


def inventory(root: Path) -> dict[str, tuple]:
    entries: dict[str, tuple] = {}
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        rel_dir = Path(dirpath).relative_to(root)
        real_dirs = []
        for name in sorted(dirnames):
            path = Path(dirpath) / name
            rel = name if str(rel_dir) == "." else f"{rel_dir}/{name}"
            st = os.lstat(path)
            if stat.S_ISLNK(st.st_mode):
                entries[rel] = ("symlink", os.readlink(path))
            elif stat.S_ISDIR(st.st_mode):
                entries[rel] = ("dir", stat.S_IMODE(st.st_mode))
                real_dirs.append(name)
            else:
                entries[rel] = ("other", st.st_mode)
        dirnames[:] = real_dirs
        for name in sorted(filenames):
            path = Path(dirpath) / name
            rel = name if str(rel_dir) == "." else f"{rel_dir}/{name}"
            st = os.lstat(path)
            if stat.S_ISLNK(st.st_mode):
                entries[rel] = ("symlink", os.readlink(path))
            elif stat.S_ISREG(st.st_mode):
                digest = hashlib.sha256()
                with path.open("rb") as fh:
                    for chunk in iter(lambda: fh.read(1 << 20), b""):
                        digest.update(chunk)
                entries[rel] = ("file", stat.S_IMODE(st.st_mode), digest.hexdigest())
            else:
                entries[rel] = ("other", st.st_mode)
    return entries


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left", type=Path)
    parser.add_argument("right", type=Path)
    parser.add_argument("--allow-left-only", action="append", default=[])
    args = parser.parse_args()

    left_inv = inventory(args.left)
    right_inv = inventory(args.right)
    allowed_left = set(args.allow_left_only)

    only_left = sorted(set(left_inv) - set(right_inv) - allowed_left)
    only_right = sorted(set(right_inv) - set(left_inv))
    mismatched = sorted(
        key for key in (set(left_inv) & set(right_inv)) if left_inv[key] != right_inv[key]
    )

    if only_left or only_right or mismatched:
        if only_left:
            print(f"Unexpected entries only in {args.left}: {only_left[:20]}", file=sys.stderr)
        if only_right:
            print(f"Unexpected entries only in {args.right}: {only_right[:20]}", file=sys.stderr)
        if mismatched:
            for key in mismatched[:20]:
                print(
                    f"Mismatch at {key}: left={left_inv[key]} right={right_inv[key]}",
                    file=sys.stderr,
                )
        return 1

    print(
        f"Runtime trees match exactly ({len(right_inv)} shared entries; "
        f"allowed left-only: {sorted(set(left_inv) - set(right_inv))})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
