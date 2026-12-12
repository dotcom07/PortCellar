# Compatibility Databases & Agent Feedback Workflow

This document defines how PortCellar agents and contributors **read from** and
**contribute back to** PortCellar's layered compatibility databases while
preserving our project identity: **free, open-source, inspectable, and
evidence-first macOS game compatibility**.

## Project identity & separation of evidence

PortCellar strictly separates **first-party macOS verification** from **external
community reference databases**:

| Layer | Location | License | Authority on macOS |
| --- | --- | --- | --- |
| **1. First-party Game Modules** | `modules/<id>/` | MIT / Apache-2.0 | **Highest** — edition-specific macOS profiles and observed evidence |
| **2. PortCellar macOS Overrides** | `databases/macos-overrides.toml` | MIT / Apache-2.0 | **High** — macOS / Apple Silicon graphics backend, Rosetta, and native-Mac guidance |
| **3. umu-protonfixes** | `databases/umu-protonfixes/index.toml` | BSD-2-Clause | External Linux/Proton reference (DLL overrides, verbs, launch flags) |
| **4. PCGamingWiki** | `databases/pcgamingwiki/index.toml` | CC BY-SA 4.0 | External Windows technical reference (graphics APIs, engine, save/config paths, flags) |
| **5. ProtonDB** | `databases/protondb/index.toml` | Public summary API | External Linux/Proton signal (`linux_proton_only = true`) — **never** macOS proof |
| **6. Winetricks Map & Engine** | `databases/winetricks-map.toml` + `provision.rs` | MIT / Apache-2.0 (+ LGPL-2.1 local `winetricks` fallback) | Translates verbs to PortCellar's native SHA-256-verified provisioner or opt-in local `winetricks` |

**Core rule:** Presence in `databases/` or a `platinum` ProtonDB rating **never**
proves a game renders or plays on macOS. PortCellar first-party macOS data always
overrides external hints, and every compatibility claim must cite real macOS
observations.

## How agents use all 4 databases during investigation

Before mutating any prefix or creating a new module:

1. **Inspect merged knowledge (read-only):**
   ```sh
   cargo run --locked -- compat lookup --steam <APP_ID>
   cargo run --locked -- compat lookup --gog <GOG_ID>
   cargo run --locked -- compat search "<title>"
   ```
2. **Use PCGamingWiki metadata** to identify:
   - Graphics APIs (`Direct3D 9/10/11/12`, `OpenGL`, `Vulkan`) for automatic
     `DXMT` / `DXVK` / `D3DMetal` / `WineD3D` selection.
   - Windows save and config paths so saves are backed up before any experiment.
   - Engine family (e.g., Unreal, Unity, REDengine) and known command-line flags.
3. **Use ProtonDB metadata** as an early warning signal:
   - Check for `borked` tiers or anti-cheat blockers before investing hours.
   - Never treat Linux Proton ratings as verified macOS results.
4. **Use `umu-protonfixes` + Winetricks provisioning:**
   - Preview dependencies first (zero mutations):
     ```sh
     cargo run --locked -- game installation provision-compat --root <INST_DIR> --steam <APP_ID> --dry-run
     ```
   - Apply verified native PortCellar dependencies (`base-fonts`,
     `vcredist-latest`, `d3dcompiler-47`, `dotnet-desktop-8`) with `--confirm`,
     or opt in to local `winetricks` for unmapped verbs with `--allow-winetricks --confirm`.

## Feeding verified findings back (PortCellar & upstream DBs)

PortCellar is an open-source citizen: verified discoveries should help both
PortCellar players and the broader open-source Wine ecosystem.

### 1. Always update PortCellar first (within task scope)

When a game investigation produces verified macOS observations:

- Record the exact game edition, Mac hardware, macOS version, runtime
  fingerprint, observed scenario, and remaining unknowns in `modules/<id>/`.
- Add macOS-specific backend recommendations or Rosetta hints to
  `databases/macos-overrides.toml` (never overstating verification status).
- Map newly encountered Winetricks verbs to PortCellar's native provisioner in
  `databases/winetricks-map.toml` (and add new native installers to
  `crates/portcellar-core/src/runtime/provision.rs` when broadly useful).
- Keep imported snapshots fresh using the reproducible scripts:
  ```sh
  ./script/sync_compat_db.py
  ./script/sync_pcgamingwiki.py
  ./script/sync_protondb.py
  ```

### 2. Contributing back to external databases (ONLY with explicit user approval)

Per `AGENTS.md`, **never** open external PRs, edit public wikis, or submit
community reports automatically without the user explicitly asking. Before
preparing any external submission, sanitize all private paths, account IDs, raw
logs, and local configuration.

When the user explicitly asks to share verified findings upstream:

- **PCGamingWiki (CC BY-SA 4.0):** Contribute factual, verifiable technical edits
  (missing graphics API versions, Windows save/config paths, command-line flags,
  or macOS-specific technical notes with citations).
- **`umu-protonfixes` (BSD-2-Clause):** Submit minimal, clean Python fixes
  (`gamefixes-steam/<app_id>.py`, `gamefixes-gog/<gog_id>.py`, etc.) using
  declarative `util.protontricks`, `util.winedll_override`, and
  `util.append_argument` when the fix applies to Wine/Proton broadly.
- **Winetricks (LGPL-2.1-or-later):** Contribute reproducible verb fixes or
  updated redistributable hashes when an upstream Wine DLL/runtime verb is
  missing or broken.
- **ProtonDB:** ProtonDB tracks **Linux / Valve Proton** reports — **do not**
  submit macOS Wine runs as Linux Proton reports. Only reference ProtonDB as an
  external signal or submit genuine Linux/Proton runs when explicitly requested.
