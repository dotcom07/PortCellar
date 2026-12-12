# Compatibility stack

PortCellar separates what it does for an application into three layers. The
names are used in code, data files and documentation.

| Layer | Name | Responsibility | Applied |
| --- | --- | --- | --- |
| Provisioning | **Cellar Recipe** | Installer, environment, registry, dependencies, pre-launch lock cleanup, companion files, graphics backend | At setup, and before each start |
| Adaptation | **Cellar Shim** | Per-application rules between the application and Wine: argument injection, per-process env, DLL overrides, graphics backend | Before every start |
| Runtime | **Cellar Runtime** | Wine, open-source DXMT/DXVK/MoltenVK/vkd3d bundles, and manifest-pinned Wine patches (`PORTCELLAR_WINE_FIX_*` gated) | While running |

A Shim corrects behavior from outside Wine, the way Windows' own Application
Compatibility shims do. Prefer a Recipe value, then a Shim Rule, and change the
Runtime only when neither can express the fix.

## Components

| Component | Role | Location |
| --- | --- | --- |
| Recipe | Specification of one application's prefix | `components/<id>/recipe.toml` |
| Provisioner | Reads a Recipe, installs and opens the application in an owned prefix | [`runtime/installation/launcher.rs`](../../crates/portcellar-core/src/runtime/installation/launcher.rs), [`runtime/recipe.rs`](../../crates/portcellar-core/src/runtime/recipe.rs) |
| Shim Rule | One compatibility rule: executable, appended arguments, exception | `[[rule]]` in `components/<id>/shim.toml` |
| Shim Database | All rules of one application | `components/<id>/shim.toml` |
| Shim Engine | Compiles a wrapper per rule and installs it before each start | [`runtime/shim.rs`](../../crates/portcellar-core/src/runtime/shim.rs), [`assets/shim-wrapper.c`](../../crates/portcellar-core/assets/shim-wrapper.c) |
| Runtime | The Wine build that runs the prefix (currently Wine Stable) | selected at setup; `PORTCELLAR_WINE` |
| Runtime Patch | A source change to Wine | [`runtimes/wine/patches/`](../../runtimes/wine/patches/README.md) |

Example: Steam's black window is fixed by one Shim Rule
(`steam-webhelper-gpu`), which appends three Chromium flags to the main web
helper. The wrapper is how the Shim Engine applies that rule.

## Layout

```text
components/
  steam/              README.md, recipe.toml, shim.toml
  epic-games/         recipe.toml, shim.toml
  ...
crates/portcellar-core/
  assets/shim-wrapper.c
  src/runtime/recipe.rs, shim.rs, installation/launcher.rs
runtimes/wine/patches/
```

One directory per application keeps its Recipe, Shim and evidence together,
the same way `modules/<game>/` does for games. Both files are compiled into the
binary, so the CLI and the Mac app need no repository checkout at run time.
The layers are modules of `portcellar-core`, not separate crates: the
repository extracts a crate only once a second consumer needs the boundary.

## Recipe format

```toml
id = "example"               # lowercase; also the store directory name
name = "Example"
graphics_backend = "auto-64" # optional: auto-64, dxmt, dxvk, or wined3d
dependencies = []            # optional: e.g. ["game-launcher-base"]
cleanup_paths = []           # optional: stale lock paths below drive_c removed before launch

[installer]
url = "https://…"            # HTTPS only, redirects included
file = "Setup.exe"           # .exe runs directly, .msi through msiexec /i
sha256 = "…"                 # optional pin; otherwise the first download is recorded
max_bytes = 33554432
args = ["/S"]
timeout_seconds = 600
stop_on_exit = false         # end the Wine session when the installer exits
installed_sha256 = "…"       # optional: digest the launch executable must have

[launch]
exe = 'C:\Program Files\Example\*\Example.exe'   # one * for versioned directories
args = []
restart_exit_code = 42       # optional: the app restarts itself after updates

[environment]
WINEDLLOVERRIDES = "winemenubuilder.exe=;mscoree,mshtml="

[[registry]]                 # REG_SZ, applied once per change of this list
key = 'HKCU\Software\Wine\Mac Driver'
name = "AllowImmovableWindows"
data = "N"

[[files]]                    # optional declarative companion files below drive_c
path = "Program Files/Example/config.json"
only_if_parent_exists = true
content = "{}\n"
```

## Shim format (v2)

```toml
[[rule]]
id = "steam-webhelper-gpu"
exe = "Steam/bin/cef/cef.win*/steamwebhelper.exe"   # below drive_c; one * per rule
append = ["--no-sandbox", "--in-process-gpu", "--disable-gpu"]
unless = "--type="           # leave Chromium child processes unchanged
env = { }                    # optional per-process environment variables
dll_overrides = { }          # optional per-process WINEDLLOVERRIDES additions
graphics_backend = "dxmt"    # optional: dxmt, dxvk, d3dmetal, vkd3d, wined3d
steam_app_id = "250900"      # optional numeric Steam App ID metadata
reason = "…"                 # why, and the evidence
```

The engine renames the vendor binary to `<name>_real.exe`, installs a wrapper
compiled for the rule, and restores this state before every start because
application updates replace their files. A wrapper built for an older version
of the rule is replaced; the original is kept. A missing original stops the
start and leaves the files unchanged. Arguments are limited to a safe character
set because they are compiled into the wrapper.

## Not implemented

- Executable replacement (`replace_exe`) in Shim rules.
- Automated binary release builds of the LGPL `cellar-wine` bundle in CI (manifest, patch SHA-256 verification, and local staging via `script/build_runtime.sh` are implemented).
- Ownership of a running session: `open` holds the installation lock until all
  Wine processes end, including background services some launchers leave running.
