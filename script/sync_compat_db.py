#!/usr/bin/env python3
"""Safe static AST importer for Open-Wine-Components/umu-protonfixes (BSD-2-Clause).

Never executes upstream Python scripts. Parses every `gamefixes-<store>/*.py`
file with Python's `ast` module and extracts declarative, macOS-safe metadata:
  - store & store_id (e.g. steam/250900, gog/1207658924, egs/..., ubisoft/...)
  - title & summary (from module docstring)
  - winetricks/protontricks verbs
  - WINEDLLOVERRIDES (`util.winedll_override`)
  - safe environment variables (`util.set_environment`, filtering Linux-only PROTON_*/DXVK_HUD vars)
  - appended launch arguments (`util.append_argument`)
  - registry edits (`util.regedit_add`)
  - exact upstream source path & commit SHA so every rule remains inspectable.

Usage:
  ./script/sync_compat_db.py --commit 7a19a38fd73de69ef658bf99dd02bbacc1448595
  ./script/sync_compat_db.py --source-dir /path/to/umu-protonfixes --commit <SHA>
"""

from __future__ import annotations

import argparse
import ast
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import tomllib

DEFAULT_COMMIT = "7a19a38fd73de69ef658bf99dd02bbacc1448595"
UPSTREAM_REPO = "https://github.com/Open-Wine-Components/umu-protonfixes"

# Linux/Proton-specific env vars that should not be applied blindly on macOS Wine.
SKIP_ENV_PREFIXES = (
    "PROTON_",
    "STEAM_COMPAT_",
    "LD_",
    "MESA_",
    "RADV_",
    "AMD_VULKAN_",
    "VK_ICD_",
    "ENABLE_VKBASALT",
    "MANGOHUD",
    "GAMESCOPE",
    "WINEESYNC",
    "WINEFSYNC",
)

STORE_MAP = {
    "gamefixes-steam": "steam",
    "gamefixes-gog": "gog",
    "gamefixes-egs": "epic",
    "gamefixes-ubisoft": "ubisoft",
    "gamefixes-ea": "ea",
    "gamefixes-battlenet": "battlenet",
    "gamefixes-amazon": "amazon",
    "gamefixes-humble": "humble",
    "gamefixes-itchio": "itchio",
    "gamefixes-zoomplatform": "zoomplatform",
    "gamefixes-umu": "umu",
}


def const_str(node: ast.AST | None) -> str | None:
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    return None


def is_safe_macos_env(key: str) -> bool:
    upper = key.upper()
    return not any(upper.startswith(p) for p in SKIP_ENV_PREFIXES)


def extract_fix(py_path: pathlib.Path, store: str, rel_path: str) -> dict | None:
    try:
        source = py_path.read_text(encoding="utf-8", errors="replace")
        tree = ast.parse(source, filename=str(py_path))
    except SyntaxError:
        return None

    doc = (ast.get_docstring(tree) or "").strip()
    lines = [line.strip() for line in doc.splitlines() if line.strip()]
    title = lines[0] if lines else py_path.stem
    for prefix in ("Game fix for ", "Gamefix for "):
        if title.startswith(prefix):
            title = title[len(prefix) :].strip()
    summary = " ".join(lines[1:]) if len(lines) > 1 else ""

    verbs: list[str] = []
    dll_overrides: dict[str, str] = {}
    env: dict[str, str] = {}
    args_append: list[str] = []
    registry: list[dict[str, str]] = []
    has_custom_python = False

    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        func_name = None
        if isinstance(node.func, ast.Attribute):
            func_name = node.func.attr
        elif isinstance(node.func, ast.Name):
            func_name = node.func.id

        if func_name in ("protontricks", "winetricks"):
            for arg in node.args:
                val = const_str(arg)
                if val:
                    for token in val.split():
                        if token and token not in verbs:
                            verbs.append(token)
        elif func_name == "winedll_override" and len(node.args) >= 2:
            dll = const_str(node.args[0])
            mode = const_str(node.args[1])
            if dll and mode:
                dll_overrides[dll] = mode
        elif func_name == "set_environment" and len(node.args) >= 2:
            k = const_str(node.args[0])
            v = const_str(node.args[1])
            if k and v is not None and is_safe_macos_env(k):
                env[k] = v
        elif func_name == "append_argument" and node.args:
            val = const_str(node.args[0])
            if val and val not in args_append:
                args_append.append(val)
        elif func_name == "regedit_add" and len(node.args) >= 4:
            key = const_str(node.args[0])
            val_name = const_str(node.args[1])
            reg_type = const_str(node.args[2])
            data = const_str(node.args[3])
            if key and val_name is not None and reg_type and data is not None:
                registry.append({
                    "key": key,
                    "name": val_name,
                    "type": reg_type,
                    "data": data,
                })
        elif func_name in ("replace_command", "patch_file", "install_eac_runtime", "install_battleye_runtime"):
            has_custom_python = True

    if not (verbs or dll_overrides or env or args_append or registry or doc):
        return None

    entry: dict = {
        "store": store,
        "store_id": py_path.stem,
        "title": title,
        "source": "umu-protonfixes",
        "source_file": rel_path,
    }
    if summary:
        entry["summary"] = summary
    if verbs:
        entry["winetricks_verbs"] = verbs
    if dll_overrides:
        entry["dll_overrides"] = dict(sorted(dll_overrides.items()))
    if env:
        entry["env"] = dict(sorted(env.items()))
    if args_append:
        entry["args_append"] = args_append
    if registry:
        entry["registry"] = registry
    if has_custom_python:
        entry["has_additional_script_logic"] = True
    return entry


def fetch_upstream(commit: str, tmp_dir: pathlib.Path) -> pathlib.Path:
    archive = tmp_dir / "umu-protonfixes.tar.gz"
    url = f"{UPSTREAM_REPO}/archive/{commit}.tar.gz"
    subprocess.run(
        [
            "/usr/bin/curl",
            "-q",
            "--proto",
            "=https",
            "--location",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--output",
            str(archive),
            url,
        ],
        check=True,
    )
    subprocess.run(["/usr/bin/tar", "-xzf", str(archive), "-C", str(tmp_dir)], check=True)
    extracted = tmp_dir / f"umu-protonfixes-{commit}"
    if not extracted.is_dir():
        raise RuntimeError(f"expected extracted directory {extracted}")
    return extracted


def toml_str(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def render_toml(payload: dict) -> str:
    lines = [
        "# Generated by script/sync_compat_db.py — do not hand-edit.",
        "# Source: Open-Wine-Components/umu-protonfixes (BSD-2-Clause; see LICENSE).",
        f"format_version = {payload['format_version']}",
        f"source = {toml_str(payload['source'])}",
        f"license = {toml_str(payload['license'])}",
        f"repository = {toml_str(payload['repository'])}",
        f"commit = {toml_str(payload['commit'])}",
        f"entry_count = {payload['entry_count']}",
        "",
        "[store_counts]",
    ]
    for store, count in payload["store_counts"].items():
        lines.append(f"{store} = {count}")
    lines.append("")

    for entry in payload["entries"]:
        lines.append("[[entries]]")
        lines.append(f"store = {toml_str(entry['store'])}")
        lines.append(f"store_id = {toml_str(entry['store_id'])}")
        lines.append(f"title = {toml_str(entry['title'])}")
        lines.append(f"source = {toml_str(entry['source'])}")
        lines.append(f"source_file = {toml_str(entry['source_file'])}")
        if "summary" in entry:
            lines.append(f"summary = {toml_str(entry['summary'])}")
        if "winetricks_verbs" in entry:
            arr = ", ".join(toml_str(v) for v in entry["winetricks_verbs"])
            lines.append(f"winetricks_verbs = [{arr}]")
        if "args_append" in entry:
            arr = ", ".join(toml_str(a) for a in entry["args_append"])
            lines.append(f"args_append = [{arr}]")
        if entry.get("has_additional_script_logic"):
            lines.append("has_additional_script_logic = true")
        if "dll_overrides" in entry:
            pairs = ", ".join(
                f"{toml_str(k)} = {toml_str(v)}" for k, v in entry["dll_overrides"].items()
            )
            lines.append(f"dll_overrides = {{ {pairs} }}")
        if "env" in entry:
            pairs = ", ".join(
                f"{toml_str(k)} = {toml_str(v)}" for k, v in entry["env"].items()
            )
            lines.append(f"env = {{ {pairs} }}")
        if "registry" in entry:
            items = []
            for r in entry["registry"]:
                items.append(
                    "{ "
                    + ", ".join(
                        f"{k} = {toml_str(v)}" for k, v in r.items()
                    )
                    + " }"
                )
            lines.append("registry = [" + ", ".join(items) + "]")
        lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", default=DEFAULT_COMMIT, help="Pinned upstream commit SHA")
    parser.add_argument("--source-dir", type=pathlib.Path, help="Existing local umu-protonfixes checkout")
    parser.add_argument(
        "--out-dir",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent / "databases/umu-protonfixes",
    )
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="pc-sync-compat-") as tmp:
        src_root = args.source_dir if args.source_dir else fetch_upstream(args.commit, pathlib.Path(tmp))

        license_src = src_root / "LICENSE"
        if not license_src.is_file():
            raise RuntimeError(f"upstream LICENSE missing in {src_root}")

        entries: list[dict] = []
        store_counts: dict[str, int] = {}

        for dir_name, store in sorted(STORE_MAP.items()):
            fix_dir = src_root / dir_name
            if not fix_dir.is_dir():
                continue
            for py_file in sorted(fix_dir.glob("*.py")):
                if py_file.name in ("__init__.py", "default.py"):
                    continue
                rel = f"{dir_name}/{py_file.name}"
                parsed = extract_fix(py_file, store, rel)
                if parsed:
                    entries.append(parsed)
                    store_counts[store] = store_counts.get(store, 0) + 1

        entries.sort(key=lambda e: (e["store"], e["store_id"]))
        args.out_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(license_src, args.out_dir / "LICENSE")

        payload = {
            "format_version": 1,
            "source": "umu-protonfixes",
            "license": "BSD-2-Clause",
            "repository": UPSTREAM_REPO,
            "commit": args.commit,
            "entry_count": len(entries),
            "store_counts": dict(sorted(store_counts.items())),
            "entries": entries,
        }
        out_toml = args.out_dir / "index.toml"
        rendered = render_toml(payload)
        # Validate generated TOML strictly before writing.
        parsed_check = tomllib.loads(rendered)
        assert parsed_check["entry_count"] == len(entries)
        out_toml.write_text(rendered, encoding="utf-8")
        print(f"Synced {len(entries)} entries ({store_counts}) -> {out_toml}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
