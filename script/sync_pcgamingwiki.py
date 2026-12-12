#!/usr/bin/env python3
"""Polite public MediaWiki API importer for PCGamingWiki metadata (CC BY-SA 4.0).

Fetches official PCGamingWiki wikitext pages via `action=query&prop=revisions`
and extracts declarative Windows metadata:
  - Steam App ID & GOG ID
  - Game engine(s)
  - Graphics APIs (Direct3D versions, OpenGL versions, Vulkan versions)
  - Windows save file locations (`{{Game data/saves|Windows|...}}`)
  - Windows config file locations (`{{Game data/config|Windows|...}}`)
  - Common command-line / launch arguments mentioned in wikitext
  - Exact PCGamingWiki page URL & revision ID for CC BY-SA 4.0 attribution.

Usage:
  ./script/sync_pcgamingwiki.py
"""

from __future__ import annotations

import json
import pathlib
import re
import subprocess
import sys
import tomllib
import urllib.parse

PCGW_API = "https://www.pcgamingwiki.com/w/api.php"
PCGW_WIKI = "https://www.pcgamingwiki.com/wiki/"

# Curated seed list of PCGamingWiki page titles covering PortCellar modules,
# popular Windows PC titles across D3D9/D3D11/D3D12/OpenGL/Vulkan, and umu-protonfixes overlap.
DEFAULT_PAGES = [
    "SimCity 4",
    "The Binding of Isaac: Rebirth",
    "The Witcher 3: Wild Hunt",
    "Cyberpunk 2077",
    "Elden Ring",
    "Baldur's Gate 3",
    "Red Dead Redemption 2",
    "The Elder Scrolls V: Skyrim Special Edition",
    "Fallout 4",
    "Dark Souls III",
    "Sekiro: Shadows Die Twice",
    "Monster Hunter: World",
    "Resident Evil 2 (2019)",
    "Resident Evil 4 (2023)",
    "NieR:Automata",
    "Persona 5 Royal",
    "Final Fantasy VII Remake Intergrade",
    "Control",
    "Grand Theft Auto V",
    "Stardew Valley",
    "Hollow Knight",
    "Hades",
    "Terraria",
    "Factorio",
    "RimWorld",
    "Subnautica",
    "Portal 2",
    "Half-Life 2",
    "Sid Meier's Civilization VI",
    "Age of Empires II: Definitive Edition",
    "Mafia II: Definitive Edition",
    "Postal III",
    "Batman: Arkham Asylum",
    "Mass Effect Legendary Edition",
    "Divinity: Original Sin 2",
]


def fetch_batch(titles: list[str]) -> dict:
    params = urllib.parse.urlencode({
        "action": "query",
        "format": "json",
        "redirects": "1",
        "titles": "|".join(titles),
        "prop": "revisions",
        "rvprop": "ids|content",
        "rvslots": "main",
    })
    url = f"{PCGW_API}?{params}"
    raw = subprocess.check_output(
        [
            "/usr/bin/curl",
            "-q",
            "--proto",
            "=https",
            "--location",
            "--fail",
            "--silent",
            "--user-agent",
            "PortCellarCompatSync/0.1 (+https://github.com/dotcom07/PortCellar)",
            url,
        ],
        text=True,
    )
    return json.loads(raw)


def clean_wiki_path(raw: str) -> str:
    text = raw.strip()
    text = re.sub(r"\{\{p\|([^}]+)\}\}", r"<\1>", text, flags=re.I)
    text = re.sub(r"\{\{path\|([^}]+)\}\}", r"<\1>", text, flags=re.I)
    text = re.sub(r"<ref[^>]*>.*?</ref>", "", text, flags=re.S | re.I)
    text = re.sub(r"<ref[^/>]*/>", "", text, flags=re.I)
    text = re.sub(r"\[\[[^|\]]+\|([^\]]+)\]\]", r"\1", text)
    text = re.sub(r"\[\[([^\]]+)\]\]", r"\1", text)
    text = re.sub(r"\{\{[^}]+\}\}", "", text)
    return " ".join(text.split()).strip(" |")


def extract_field(txt: str, field: str) -> str:
    m = re.search(rf"^\|\s*{re.escape(field)}\s*=\s*(.*)$", txt, re.M | re.I)
    if not m:
        return ""
    val = re.sub(r"<ref[^>]*>.*?</ref>", "", m.group(1), flags=re.S | re.I)
    val = re.sub(r"<ref[^/>]*/>", "", val, flags=re.I)
    return val.strip()


def extract_game_data(txt: str, kind: str) -> list[str]:
    paths: list[str] = []
    marker = f"{{{{Game data/{kind}|"
    lower_txt = txt.lower()
    marker_lower = marker.lower()
    pos = 0
    while True:
        start = lower_txt.find(marker_lower, pos)
        if start == -1:
            break
        i = start + len(marker)
        depth = 1
        while i < len(txt) and depth > 0:
            if txt[i : i + 2] == "{{":
                depth += 1
                i += 2
            elif txt[i : i + 2] == "}}":
                depth -= 1
                i += 2
            else:
                i += 1
        body = txt[start + len(marker) : max(start + len(marker), i - 2)]
        pos = i
        # Split top-level pipes (ignoring pipes inside nested {{...}}).
        parts: list[str] = []
        p_depth = 0
        buf: list[str] = []
        j = 0
        while j < len(body):
            if body[j : j + 2] == "{{":
                p_depth += 1
                buf.append("{{")
                j += 2
            elif body[j : j + 2] == "}}":
                p_depth = max(0, p_depth - 1)
                buf.append("}}")
                j += 2
            elif body[j] == "|" and p_depth == 0:
                parts.append("".join(buf))
                buf = []
                j += 1
            else:
                buf.append(body[j])
                j += 1
        parts.append("".join(buf))
        if not parts:
            continue
        platform = parts[0].strip().lower()
        if platform not in ("windows", "steam", "gog.com", "microsoft store"):
            continue
        for p in parts[1:]:
            head = p.split("{{", 1)[0]
            if "=" in head and not head.strip().startswith("<"):
                continue
            cleaned = clean_wiki_path(p)
            if cleaned and cleaned not in paths:
                paths.append(cleaned)
    return paths[:6]


def parse_page(title: str, rev_id: int, txt: str) -> dict | None:
    steam_raw = extract_field(txt, "steam appid")
    steam_id = re.search(r"\b(\d+)\b", steam_raw)
    gog_raw = extract_field(txt, "gogcom id")
    gog_id = re.search(r"\b(\d+)\b", gog_raw)
    if not steam_id and not gog_id:
        return None

    engines: list[str] = []
    for m in re.finditer(r"\{\{Infobox game/row/engine\|([^|}]+)", txt, re.I):
        eng = clean_wiki_path(m.group(1))
        if eng and eng not in engines:
            engines.append(eng)

    graphics_apis: list[str] = []
    d3d = extract_field(txt, "direct3d versions")
    for ver in re.findall(r"\b(12|11|10(?:\.1)?|9(?:\.0[a-c])?|8|7)\b", d3d):
        api = f"Direct3D {ver}"
        if api not in graphics_apis:
            graphics_apis.append(api)
    vk = extract_field(txt, "vulkan versions")
    if re.search(r"\b[1-9](?:\.[0-9]+)?\b|\btrue\b", vk, re.I) and "false" not in vk.lower():
        graphics_apis.append("Vulkan")
    gl = extract_field(txt, "opengl versions")
    if re.search(r"\b[1-9](?:\.[0-9]+)?\b|\btrue\b", gl, re.I) and "false" not in gl.lower():
        graphics_apis.append("OpenGL")

    save_paths = extract_game_data(txt, "saves")
    config_paths = extract_game_data(txt, "config")

    # Extract explicit command-line flags mentioned inside {{code|...}} near command line sections.
    launch_args: list[str] = []
    for m in re.finditer(r"\{\{code\|(-[A-Za-z0-9_:=.-]+)\}\}", txt):
        flag = m.group(1).strip()
        if 2 <= len(flag) <= 32 and flag not in launch_args:
            launch_args.append(flag)
            if len(launch_args) >= 6:
                break

    page_url = PCGW_WIKI + urllib.parse.quote(title.replace(" ", "_"), safe=":/()'")
    entry: dict = {
        "title": title,
        "page_url": page_url,
        "revision_id": rev_id,
    }
    if steam_id:
        entry["steam_app_id"] = steam_id.group(1)
    if gog_id:
        entry["gog_id"] = gog_id.group(1)
    if engines:
        entry["engines"] = engines
    if graphics_apis:
        entry["graphics_apis"] = graphics_apis
    if save_paths:
        entry["save_paths"] = save_paths
    if config_paths:
        entry["config_paths"] = config_paths
    if launch_args:
        entry["launch_args"] = launch_args
    return entry


def toml_str(val: str) -> str:
    return json.dumps(val, ensure_ascii=False)


def render_toml(entries: list[dict]) -> str:
    lines = [
        "# Generated by script/sync_pcgamingwiki.py — do not hand-edit.",
        "# Source: PCGamingWiki (https://www.pcgamingwiki.com/) under CC BY-SA 4.0.",
        "# Reference metadata only; does not establish verified macOS playability.",
        "format_version = 1",
        'source = "pcgamingwiki"',
        'license = "CC-BY-SA-4.0"',
        f"entry_count = {len(entries)}",
        "",
    ]
    for e in entries:
        lines.append("[[entries]]")
        lines.append(f"title = {toml_str(e['title'])}")
        if "steam_app_id" in e:
            lines.append(f"steam_app_id = {toml_str(e['steam_app_id'])}")
        if "gog_id" in e:
            lines.append(f"gog_id = {toml_str(e['gog_id'])}")
        lines.append(f"page_url = {toml_str(e['page_url'])}")
        lines.append(f"revision_id = {e['revision_id']}")
        for key in ("engines", "graphics_apis", "save_paths", "config_paths", "launch_args"):
            if key in e:
                arr = ", ".join(toml_str(v) for v in e[key])
                lines.append(f"{key} = [{arr}]")
        lines.append("")
    return "\n".join(lines)


def main() -> int:
    out_dir = pathlib.Path(__file__).resolve().parent.parent / "databases/pcgamingwiki"
    out_dir.mkdir(parents=True, exist_ok=True)
    entries: list[dict] = []
    # MediaWiki allows up to 20 titles per batch cleanly.
    for i in range(0, len(DEFAULT_PAGES), 15):
        batch = DEFAULT_PAGES[i : i + 15]
        data = fetch_batch(batch)
        pages = data.get("query", {}).get("pages", {})
        for page in pages.values():
            if "missing" in page or "revisions" not in page:
                continue
            rev = page["revisions"][0]
            txt = rev.get("slots", {}).get("main", {}).get("*", "")
            parsed = parse_page(page["title"], int(rev.get("revid", 0)), txt)
            if parsed:
                entries.append(parsed)

    entries.sort(key=lambda e: (e.get("steam_app_id", ""), e["title"]))
    rendered = render_toml(entries)
    checked = tomllib.loads(rendered)
    assert checked["entry_count"] == len(entries)
    out_toml = out_dir / "index.toml"
    out_toml.write_text(rendered, encoding="utf-8")
    print(f"Synced {len(entries)} PCGamingWiki entries -> {out_toml}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
