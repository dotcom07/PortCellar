# PortCellar Open-Source Compatibility Databases

PortCellar layers community compatibility metadata cleanly underneath verified
first-party game modules so new Windows games get helpful dependency, DLL
override, and launch-argument defaults while keeping every rule human-readable
and inspectable.

## Precedence (highest to lowest)

1. **Verified PortCellar Game Modules (`modules/<id>/`)** — first-party,
   edition-specific macOS profiles and observed evidence.
2. **PortCellar macOS Overrides (`databases/macos-overrides.toml`)** — first-party
   macOS/Apple Silicon backend recommendations and Rosetta hints (MIT / Apache-2.0).
   `args_append` of a Steam entry is also written to that game's
   [Steam launch options](../components/steam/README.md#install-with-cellar).
3. **External Community Reference Databases** (strictly separated from PortCellar
   verification; never proof of macOS playability alone):
   - **`databases/umu-protonfixes/index.toml`** — statically extracted via AST
     (never executed) from
     [Open-Wine-Components/umu-protonfixes](https://github.com/Open-Wine-Components/umu-protonfixes)
     under **BSD 2-Clause** (`databases/umu-protonfixes/LICENSE`).
   - **`databases/pcgamingwiki/index.toml`** — graphics APIs, game engines,
     Windows save/config paths, and launch flags from
     [PCGamingWiki](https://www.pcgamingwiki.com/) under **CC BY-SA 4.0**
     (`databases/pcgamingwiki/LICENSE.md`). Used for automatic
     `DXMT` / `DXVK` / `D3DMetal` / `WineD3D` selection when no macOS override exists.
   - **`databases/protondb/index.toml`** — Linux/Proton community tier summaries
     from [ProtonDB](https://www.protondb.com/) (`linux_proton_only = true`,
     `databases/protondb/README.md`).
   - **`databases/winetricks-map.toml`** — maps Winetricks/Protontricks verbs to
     PortCellar's native SHA-256-verified dependency provisioner (`provision.rs`)
     or opt-in local `winetricks` execution (`provision-compat --allow-winetricks`).

## Refreshing the imported databases

```sh
./script/sync_compat_db.py --commit <UPSTREAM_COMMIT_SHA>
./script/sync_pcgamingwiki.py
./script/sync_protondb.py
```

See [agents/compatibility-databases.md](../agents/compatibility-databases.md) for
the contributor & AI agent workflow for reading from and feeding verified findings
back into these databases.

> **Note:** Presence in a community compatibility database does **not** verify
> macOS compatibility or gameplay. Verified macOS observations belong strictly
> in `modules/<id>/`.
