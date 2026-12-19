#!/usr/bin/env python3
"""Generate site/games.json and the static curated table for site/games.html
from PortCellar's public modules and compatibility databases.

Strictly separates hands-on macOS observations, first-party macOS presets,
native macOS editions, community Linux/PCGamingWiki reference entries, and
anti-cheat blocked titles.
"""
from __future__ import annotations

import html
import json
import pathlib
import re
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
SITE = ROOT / "site"

# First-party PortCellar pages and hands-on macOS observation status.
# Only titles with recorded macOS observations in the repository belong here.
FIRST_PARTY_TESTED = {
    "simcity 4 deluxe edition": {
        "title": "SimCity 4 Deluxe Edition",
        "page": "simcity-4.html",
        "backend": "SCGL",
        "note": "Early stage · region & tutorial observed",
        "stores": ["Standalone", "GOG", "Steam"],
    },
    "the binding of isaac: rebirth": {
        "title": "The Binding of Isaac: Rebirth",
        "page": "binding-of-isaac-rebirth.html",
        "backend": "WineD3D",
        "note": "Tested · Windows Steam",
        "stores": ["Steam"],
    },
    "arknights": {
        "title": "Arknights",
        "page": "arknights.html",
        "backend": "DXMT",
        "note": "Candidate · launcher & title screen observed",
        "stores": ["Standalone"],
    },
    "escape the backrooms": {
        "title": "Escape the Backrooms",
        "page": None,
        "backend": "DXMT",
        "note": "Pass -dx11 · menu observed on macOS",
        "stores": ["Steam"],
    },
}

STORE_LABELS = {
    "steam": "Steam",
    "gog": "GOG",
    "epic": "Epic",
    "battlenet": "Battle.net",
    "ubisoft": "Ubisoft",
    "humble": "Humble",
    "zoomplatform": "ZOOM",
    "umu": "Windows",
    "standalone": "Standalone",
}

BACKEND_LABELS = {
    "dxmt": "DXMT",
    "dxvk": "DXVK",
    "wined3d": "WineD3D",
    "scgl": "SCGL",
    "vkd3d": "vkd3d",
    "d3dmetal": "D3DMetal",
    "auto": "Auto",
}


def norm_key(title: str) -> str:
    s = title.lower()
    s = s.replace("™", "").replace("®", "")
    s = re.sub(r"\s*\((gog|steam|epic|battle\.net|ubisoft)\)\s*$", "", s)
    s = re.sub(r"[^a-z0-9\u3040-\u30ff\u4e00-\u9fff\uac00-\ud7af]+", " ", s)
    s = " ".join(s.split())
    aliases = {
        "gtav": "grand theft auto v",
        "gta v": "grand theft auto v",
        "simcity 4": "simcity 4 deluxe edition",
    }
    return aliases.get(s, s)


def clean_title(title: str) -> str:
    t = re.sub(r"\s*\((GOG|Steam|Epic|Battle\.net|Ubisoft)\)\s*$", "", title.strip())
    if t.lower() == "gtav":
        return "Grand Theft Auto V"
    return t


def load_toml(path: pathlib.Path) -> dict:
    with path.open("rb") as f:
        return tomllib.load(f)


def short_mac_note(entry: dict) -> str:
    notes = entry.get("notes", "")
    lower = notes.lower()
    args = entry.get("args_append") or []
    if "native macos edition" in lower:
        return "Native macOS edition available"
    if "easy anti-cheat blocks online" in lower:
        return "DX12 · offline only (EAC blocks online)"
    if "rosetta 2" in lower and "directx 12" in lower:
        return "DX12 · vkd3d or local D3DMetal"
    if args:
        return f"Launch flag: {' '.join(args)}"
    if "overwatch" in entry.get("title", "").lower():
        return "DX11 · raw mouse & Battle.net ready"
    if "directx 11" in lower:
        return "DirectX 11 preset"
    return "macOS preset (unverified)"


def short_api_label(apis: list[str]) -> str:
    joined = " ".join(apis).lower()
    if "direct3d 12" in joined or "directx 12" in joined:
        return "DX12"
    if "direct3d 11" in joined or "directx 11" in joined:
        return "DX11"
    if "direct3d 9" in joined or "directx 9" in joined:
        return "DX9"
    if "vulkan" in joined:
        return "Vulkan"
    if "opengl" in joined:
        return "OpenGL"
    return ""


def build_entries() -> list[dict]:
    by_key: dict[str, dict] = {}
    steam_to_key: dict[str, str] = {}

    def ensure(title: str, steam_id: str | None = None) -> dict:
        if steam_id and steam_id in steam_to_key:
            return by_key[steam_to_key[steam_id]]
        key = norm_key(title)
        if key not in by_key:
            by_key[key] = {
                "title": clean_title(title),
                "status": "db",
                "backend": "",
                "note": "",
                "stores": [],
                "page": None,
                "steam_id": steam_id,
                "featured": False,
            }
        rec = by_key[key]
        if steam_id:
            rec["steam_id"] = rec["steam_id"] or steam_id
            steam_to_key[steam_id] = key
        return rec

    def add_store(rec: dict, store: str) -> None:
        label = STORE_LABELS.get(store.lower(), store)
        if label not in rec["stores"]:
            rec["stores"].append(label)

    # 1. Seed first-party tested titles.
    for key, info in FIRST_PARTY_TESTED.items():
        rec = ensure(info["title"])
        rec["status"] = "tested"
        rec["backend"] = info["backend"]
        rec["note"] = info["note"]
        rec["page"] = info["page"]
        rec["featured"] = True
        for st in info["stores"]:
            add_store(rec, st)

    # 2. First-party macOS overrides.
    mac = load_toml(ROOT / "databases/macos-overrides.toml")["entries"]
    featured_presets = {
        "overwatch 2",
        "the witcher 3 wild hunt",
        "cyberpunk 2077",
        "elden ring",
        "the elder scrolls v skyrim special edition",
        "dark souls iii",
        "phasmophobia",
        "outer wilds",
    }
    for e in mac:
        steam_id = e["store_id"] if e.get("store") == "steam" else None
        rec = ensure(e["title"], steam_id=steam_id)
        add_store(rec, e["store"])
        if rec["status"] == "tested":
            continue
        notes = e.get("notes", "")
        if "native macos edition" in notes.lower():
            rec["status"] = "native"
            rec["backend"] = "Native"
            rec["note"] = "Native macOS edition available"
        else:
            rec["status"] = "preset"
            rec["backend"] = (
                "DX12"
                if "directx 12" in notes.lower()
                else BACKEND_LABELS.get(e.get("recommended_backend", ""), "")
            )
            rec["note"] = short_mac_note(e)
            if norm_key(rec["title"]) in featured_presets:
                rec["featured"] = True

    # 3. PCGamingWiki reference entries.
    pcgw = load_toml(ROOT / "databases/pcgamingwiki/index.toml")["entries"]
    for e in pcgw:
        steam_id = e.get("steam_app_id")
        rec = ensure(e["title"], steam_id=steam_id)
        if steam_id:
            add_store(rec, "steam")
        if e.get("gog_id"):
            add_store(rec, "gog")
        api = short_api_label(e.get("graphics_apis") or [])
        if not rec["backend"] and api:
            rec["backend"] = api
        if rec["status"] == "db" and not rec["note"]:
            rec["note"] = f"{api} · DB reference" if api else "DB reference"

    # 4. ProtonDB reference entries (clearly marked as Linux/Proton DB reference).
    pdb = load_toml(ROOT / "databases/protondb/index.toml")["entries"]
    for e in pdb:
        steam_id = e.get("steam_app_id")
        rec = ensure(e["title"], steam_id=steam_id)
        if steam_id:
            add_store(rec, "steam")
        if rec["status"] == "db" and not rec["note"]:
            rec["note"] = "DB reference (unverified on macOS)"

    # 5. umu-protonfixes reference entries.
    umu = load_toml(ROOT / "databases/umu-protonfixes/index.toml")["entries"]
    for e in umu:
        store = e.get("store", "umu")
        steam_id = e["store_id"] if store == "steam" and str(e["store_id"]).isdigit() else None
        rec = ensure(e["title"], steam_id=steam_id)
        add_store(rec, store)
        if rec["status"] == "db" and not rec["note"]:
            rec["note"] = "DB fix entry (unverified on macOS)"

    # 6. Anti-cheat denied list (Are We Anti-Cheat Yet? — MIT).
    ac_data = json.loads((ROOT / "databases/anticheat-denied.json").read_text())
    for g in ac_data["games"]:
        steam_id = g.get("appid")
        rec = ensure(g["title"], steam_id=steam_id)
        if steam_id:
            add_store(rec, "steam")
        elif not rec["stores"]:
            add_store(rec, "Windows")
        ac_name = g.get("anticheat", "Kernel anti-cheat")
        # Keep tested/native statuses intact; mark others as anti-cheat blocked.
        if rec["status"] not in ("tested", "native"):
            rec["status"] = "anticheat"
            rec["backend"] = "Blocked"
            rec["note"] = f"Anti-cheat: {ac_name}"

    # Sort order: Tested -> macOS Preset (featured first) -> Native Mac -> DB -> Anti-Cheat, then A-Z.
    rank = {"tested": 0, "preset": 1, "native": 2, "db": 3, "anticheat": 4}
    items = list(by_key.values())
    items.sort(
        key=lambda r: (
            rank[r["status"]],
            0 if r["featured"] else 1,
            r["title"].casefold(),
        )
    )

    # Compact JSON schema for fast client-side search.
    compact = []
    for r in items:
        entry = {
            "t": r["title"],
            "s": r["status"],
            "b": r["backend"] or "Auto",
            "n": r["note"],
            "p": r["stores"] or ["Windows"],
        }
        if r["page"]:
            entry["u"] = r["page"]
        if r["featured"]:
            entry["f"] = 1
        compact.append(entry)
    return compact


STATUS_META = {
    "tested": ("Tested", "status-tested"),
    "preset": ("macOS Preset", "status-preset"),
    "native": ("Native Mac", "status-native"),
    "db": ("In DB", "status-db"),
    "anticheat": ("Anti-Cheat", "status-ac"),
}


def render_row_html(item: dict) -> str:
    label, cls = STATUS_META[item["s"]]
    title_html = html.escape(item["t"])
    if item.get("u"):
        title_cell = f'<a class="game-link" href="{html.escape(item["u"])}">{title_html}</a>'
    else:
        title_cell = f'<span class="game-title">{title_html}</span>'
    stores = html.escape(" · ".join(item["p"][:3]))
    backend = html.escape(item["b"])
    note = html.escape(item["n"])
    return (
        f'          <tr data-status="{item["s"]}">\n'
        f'            <td>{title_cell}<span class="game-stores">{stores}</span></td>\n'
        f'            <td><span class="pill {cls}">{label}</span></td>\n'
        f'            <td><span class="backend-tag">{backend}</span></td>\n'
        f'            <td class="game-note">{note}</td>\n'
        f'          </tr>'
    )


def render_games_html(items: list[dict]) -> str:
    total = len(items)
    counts = {k: sum(1 for i in items if i["s"] == k) for k in STATUS_META}
    # Pre-render curated rows statically for zero-JS SEO/AI crawlers.
    static_rows = [
        i for i in items if i["s"] in ("tested", "preset", "native")
    ] + [i for i in items if i["s"] == "anticheat"][:10]
    rows_html = "\n".join(render_row_html(i) for i in static_rows)

    return f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Windows Games Compatibility Catalog for Mac | PortCellar</title>
  <meta name="description" content="Search {total} Windows games in PortCellar’s Mac compatibility catalog: hands-on macOS tests, DXMT and DXVK presets, native Mac notices, and anti-cheat blocks.">
  <link rel="canonical" href="https://dotcom07.github.io/PortCellar/games.html">
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="PortCellar">
  <meta property="og:title" content="Windows Games Compatibility Catalog for Mac | PortCellar">
  <meta property="og:description" content="Search {total} Windows games in PortCellar — tested Mac setups, macOS graphics presets, database entries, and anti-cheat status.">
  <meta property="og:url" content="https://dotcom07.github.io/PortCellar/games.html">
  <meta property="og:image" content="https://dotcom07.github.io/PortCellar/cellar.webp">
  <meta property="og:image:alt" content="A retro Mac and a gamepad in a pixel art wine cellar">
  <meta name="twitter:card" content="summary_large_image">
  <link rel="icon" href="mark.svg">
  <link rel="stylesheet" href="style.css">
  <script type="application/ld+json">
  {{
    "@context": "https://schema.org",
    "@graph": [
      {{
        "@type": "BreadcrumbList",
        "itemListElement": [
          {{ "@type": "ListItem", "position": 1, "name": "PortCellar", "item": "https://dotcom07.github.io/PortCellar/" }},
          {{ "@type": "ListItem", "position": 2, "name": "Games", "item": "https://dotcom07.github.io/PortCellar/games.html" }}
        ]
      }},
      {{
        "@type": "CollectionPage",
        "name": "PortCellar Mac Games Compatibility Catalog",
        "description": "Searchable catalog of {total} Windows games covering PortCellar macOS tests, graphics presets, open-source compatibility database references, and anti-cheat blocks.",
        "inLanguage": "en",
        "url": "https://dotcom07.github.io/PortCellar/games.html",
        "isPartOf": {{ "@id": "https://dotcom07.github.io/PortCellar/#website" }}
      }}
    ]
  }}
  </script>
</head>
<body>
  <header>
    <nav class="wrap" aria-label="Main">
      <a class="brand" href="./"><img src="mark.svg" width="32" height="38" alt="">PortCellar</a>
      <a href="./#download">Download</a>
      <a href="games.html" aria-current="page">Games</a>
      <a href="./#guides">Guides</a>
      <a href="./#faq">FAQ</a>
      <a class="github" href="https://github.com/dotcom07/PortCellar">GitHub <span aria-hidden="true">↗</span></a>
    </nav>
  </header>
  <main>
    <section class="wrap catalog-page">
      <a href="./">← Back to PortCellar</a>
      <h1>Games Catalog <span class="badge">{total} titles</span></h1>
      <p>Search PortCellar’s built-in compatibility catalog. Every entry keeps only the essentials: status, recommended graphics backend, and key launch note.</p>

      <div class="catalog-controls" role="search">
        <label class="sr-only" for="catalog-search">Search games</label>
        <input id="catalog-search" class="catalog-search" type="search" placeholder="Search {total} games (e.g. Witcher, Overwatch, Skyrim, Cyberpunk, Valorant)…" autocomplete="off">
        <div class="filter-bar" role="group" aria-label="Filter by status">
          <button type="button" class="filter-chip is-active" data-filter="all">All ({total})</button>
          <button type="button" class="filter-chip" data-filter="tested">Tested ({counts["tested"]})</button>
          <button type="button" class="filter-chip" data-filter="preset">macOS Presets ({counts["preset"]})</button>
          <button type="button" class="filter-chip" data-filter="native">Native Mac ({counts["native"]})</button>
          <button type="button" class="filter-chip" data-filter="db">In DB ({counts["db"]})</button>
          <button type="button" class="filter-chip" data-filter="anticheat">Anti-Cheat ({counts["anticheat"]})</button>
        </div>
      </div>

      <p id="catalog-count" class="catalog-meta">Showing {len(static_rows)} curated entries of {total} total. Type above or choose a filter to search the full catalog.</p>

      <div class="table-wrap">
        <table class="catalog-table">
          <thead>
            <tr>
              <th scope="col">Game</th>
              <th scope="col">Status</th>
              <th scope="col">Backend</th>
              <th scope="col">Note</th>
            </tr>
          </thead>
          <tbody id="catalog-body">
{rows_html}
          </tbody>
        </table>
      </div>

      <p class="catalog-legend">
        <strong>Tested</strong> = hands-on macOS run recorded in PortCellar.
        <strong>macOS Preset</strong> = built-in macOS graphics/launch preset (unverified unless marked Tested).
        <strong>In DB</strong> = open-source reference from umu-protonfixes, PCGamingWiki, or ProtonDB (Linux/Windows metadata — not yet verified on macOS).
        <strong>Anti-Cheat</strong> = kernel anti-cheat blocks Wine/macOS (from Are We Anti-Cheat Yet?).
      </p>
      <p class="catalog-legend">Don’t see your game? You can still add any standalone, Steam, or GOG Windows game in the <strong>Cellar</strong> app using the <code>Auto</code> backend, or <a href="./#agent">port a game with your AI agent</a>.</p>
    </section>
  </main>
  <footer class="wrap">
    <a class="brand" href="./"><img src="mark.svg" width="26" height="32" alt="">PortCellar</a>
    <a href="https://github.com/dotcom07/PortCellar#readme">View on GitHub ↗</a>
  </footer>
  <script src="games.js" defer></script>
</body>
</html>
"""


def main() -> None:
    items = build_entries()
    (SITE / "games.json").write_text(
        json.dumps(items, ensure_ascii=False, separators=(",", ":")) + "\n",
        encoding="utf-8",
    )
    (SITE / "games.html").write_text(render_games_html(items), encoding="utf-8")
    counts = {k: sum(1 for i in items if i["s"] == k) for k in STATUS_META}
    print(f"Generated site/games.json and site/games.html ({len(items)} games): {counts}")


if __name__ == "__main__":
    main()
