# PortCellar Open-Source Compatibility Databases

PortCellar layers community compatibility metadata cleanly underneath verified
first-party game modules so new Windows games get helpful dependency, DLL
override, and launch-argument defaults while keeping every rule human-readable
and inspectable.

## Precedence (highest to lowest)

1. **Verified PortCellar Game Modules (`modules/<id>/`)** — first-party,
   edition-specific macOS profiles and evidence.
2. **macOS Overrides (`databases/macos-overrides.toml`)** — PortCellar's
   macOS/Apple Silicon backend recommendations and Rosetta hints (MIT / Apache-2.0).
3. **Community Fixes (`databases/umu-protonfixes/index.toml`)** — statically
   extracted via AST (never executed) from
   [Open-Wine-Components/umu-protonfixes](https://github.com/Open-Wine-Components/umu-protonfixes)
   under the **BSD 2-Clause License** (retained in
   `databases/umu-protonfixes/LICENSE`).
4. **Winetricks Verb Map (`databases/winetricks-map.toml`)** — maps common
   Winetricks/Protontricks verbs to PortCellar's native dependency provisioner
   (`vcredist-latest`, `d3dcompiler-47`, `base-fonts`, `dotnet-desktop-8`) or
   inspectable advisory notes.

## Refreshing the imported database

```sh
./script/sync_compat_db.py --commit <UPSTREAM_COMMIT_SHA>
```

> **Note:** Presence in a community compatibility database does **not** verify
> macOS compatibility or gameplay. Verified macOS observations belong strictly
> in `modules/<id>/`.
