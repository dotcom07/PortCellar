# Windows Steam on Wine

Shared client behavior belongs in the runtime; game metadata belongs in modules.
Generic diagnostics inspect the client independently of any game. Login,
patch, stop and reset commands remain legacy operations. A Steam client
update can invalidate any earlier observation.

## Install with Cellar

Install Wine Stable in `~/Applications` or `/Applications` on macOS, or set
`PORTCELLAR_WINE` to a standalone Wine executable for the CLI. In
[Cellar](../../apps/PortCellar/README.md), choose **Install Steam**, confirm
setup, then choose **Open**. Equivalent commands from the checkout are

```sh
cargo run --locked -- steam setup --confirm
cargo run --locked -- steam open
```

Setup downloads the Windows installer from Valve to `stores/steam-setup/`
under the state root. It checks the installer SHA-256 before running it
silently and checks the initial `C:\Steam\Steam.exe` before recording success.
A changed payload requires review of the [pinned hashes](recipe.toml).
Setup preserves incomplete installations and does not adopt other prefixes.

Open holds the installation lock while Steam runs. The first launch downloads
client updates from Valve. PortCellar retries up to twice when the updater
exits with code 42 and the executable changes. These checks do not verify the
identity or compatibility of subsequent client builds. Sign-in is manual.
The client has its own prefix under `stores/steam/prefix/`. The legacy game
launch commands do not automatically use this prefix.

Stock Wine draws Steam's sign-in window black. Before every start, Open wraps
`steamwebhelper.exe` to add three flags
(`--no-sandbox --in-process-gpu --disable-gpu`, main helper only), keeps Valve's
binary as `steamwebhelper_real.exe`, and starts Steam with `-noverifyfiles`.
The app build compiles the Shim wrappers into `Contents/Resources/shims`, so
players need no compiler. Builds without them, such as `cargo run`, compile a
wrapper at first use with `x86_64-w64-mingw32-gcc` (Homebrew `mingw-w64`).
These settings live in [`recipe.toml`](recipe.toml) and [`shim.toml`](shim.toml);
other launchers use the same [format](../README.md).

With the bundled Cellar runtime, Steam and every game started from it use DXMT
for Direct3D 10/11. Stock Wine keeps its own default. DXMT does not provide
Direct3D 12, so a game that only supports Direct3D 12 needs another backend:
choose one in PortCellar's library and start the game there. That choice does
not apply to games started from the Steam window.

Before Steam starts, PortCellar also writes the launch arguments from
[`macos-overrides.toml`](../../databases/macos-overrides.toml) into the Steam
launch options of each signed-in account, so **Play** in the Steam window uses
them too. It never replaces options you set, and does not restore ones you
change or remove. The previous file is kept as
`localconfig.vdf.portcellar-backup`. After the first sign-in, quit Steam and
open it again once so the options can be written.

Exit Steam normally when possible. To stop all Wine processes in this
dedicated environment from the project root, run

```sh
cargo run --locked -- game installation stop --root "${PORTCELLAR_STATE_ROOT:-$PWD/.portcellar}/stores/steam"
```

## Select the local installation

Set these to your own paths when discovery is ambiguous:

| Environment variable | Purpose |
| --- | --- |
| `PORTCELLAR_WINE` | Wine executable |
| `PORTCELLAR_WINEPREFIX` | Windows prefix |
| `PORTCELLAR_STEAM_EXE` | Windows Steam executable |
| `PORTCELLAR_DXMT_ROOT` | Optional local DXMT root |
| `PORTCELLAR_STATE_ROOT` | Private PortCellar analysis/evidence state |

Without an explicit Steam path, discovery checks `C:\Steam`,
`C:\Program Files (x86)\Steam`, and `C:\Program Files\Steam` in the selected
prefix. Legacy workflows require an existing client and game. PortCellar ships
neither Valve account data nor proprietary third-party binaries.

## Inspect the client

```sh
cargo run -- doctor
cargo run -- engines
cargo run -- analyze steam-client
```

These commands use `PORTCELLAR_WINEPREFIX` when set. Otherwise they look for
Windows Steam under the state root's `prefixes/` directory. A single detected
prefix is selected. With none, diagnostics look under `prefixes/steam`. With
more than one, select a prefix explicitly. Set any `PORTCELLAR_STEAM_EXE`
override consistently with that prefix. The analyzer writes a private report.
A probe keeps the selected prefix and Wine path through observation and stop.

For a game-specific investigation use `cargo run -- analyze collect --app-id "$APP_ID"`
with the intended prefix. This collects private artifacts. Review the selected
executable, store metadata and profile before attempting a launch.

## Sign in and launch

For an existing Steam-required private profile, preview the legacy route with

```sh
cargo run -- game launch --from-profile "${PROFILE_FILE:?}" --mode wine-steam --wait-login --dry-run
```

The profile selects the game and bottle. An explicit prefix overrides that
selection. Review the Wine settings and CEF changes before any execution.
The [built-in workflow](../../modules/binding-of-isaac-rebirth/README.md#legacy-client-commands)
documents the original game-specific commands and prefix selection.

Inspect evidence as separate questions: client alive, WebUI available,
transport connected, current login active, library visible, game launched,
game rendering, and owned processes stopped. Cached credentials, old logon
messages, and a WebUI websocket connection are not a current authenticated
session. A CoreGraphics window count is not proof of a visible login screen.

## CEF and client diagnosis

Steam uses `steamwebhelper.exe` for its Chromium UI. Historical investigations
found black login surfaces, restart loops, and orphan WebHelpers after Steam
exited. The runtime distinguishes main-client and helper liveness. For
`analyze steam-client`, `--probe` additionally
starts a client probe; `--stop-after` requests cleanup. Review and sanitize any
report before sharing it: ignored state and summarized account fields do not
make all paths or logs publication-safe.

CEF preparation builds a MinGW wrapper and retains the original helper as
`steamwebhelper_real.exe`. Login and Wine Steam launch may apply it automatically.
This legacy wrapper is separate from the managed one described above.
A profile can request the same GPU/ANGLE flags. Steam
can overwrite that wrapper during updates. Marker-based detection currently
does not establish exact original/wrapper identity across client versions.

`--legacy-login` enables the older `-noreactlogin` experiment.
`PORTCELLAR_STEAM_CEF_SINGLE_PROCESS=1` enables an optional CEF fallback that may
increase CPU use; it is not the default. `PORTCELLAR_STEAM_ARGS` adds
whitespace-separated client arguments. None of these bypasses authentication.

## Stop and recovery limits

The legacy stop path calls the selected prefix's `wineserver -k` and may
terminate residual processes. Reset moves selected session/cache/log targets
to `portcellar-backups` under Steam; it retains `steamapps` and `config.vdf`.
It can require another login. Inspect the proposed targets before using it.

Legacy detached launches create a Unix process group, but the CLI does not hold
a managed resource lock for the entire Wine session. Existing process attribution
and group cleanup are not verified isolation boundaries. Do not run preparation,
reset, patching, or other mutation concurrently against a live/shared prefix.
Wine prefixes are configuration environments, not security sandboxes.

The next [execution contract](../../docs/architecture/foundation-decisions.md)
requires prefix ownership/locking before conditional wrapper recovery. It also
requires separate SHA-256 identities for Steam, original CEF, wrapper, runtime,
and profile; changed or missing identities must require reverification. These
guards are not implemented yet. There is no automatic client downgrade policy.

## Reverification checklist

Record client build/channel, game build, Wine/macOS/architecture, selected
profile, and artifact identities when available. Missing values remain unknown.
Check client startup, WebUI, interactive login, library, an owned installed game,
and shutdown separately after updates. Preserve prior evidence as historical.
Keep game-specific observations and login preconditions in the [game catalog](../../modules/README.md).

- [Steam inspection](../../crates/portcellar-core/src/analyze/steam_client.rs)
- [CEF implementation](../../crates/portcellar-core/src/runtime/steam_cef.rs)
- [Engine patch candidates](../../runtimes/wine/patches/README.md)
- [Session reset implementation](../../crates/portcellar-core/src/runtime/session.rs)
- [Valve command-line reference](https://developer.valvesoftware.com/wiki/Command_line_options_(Steam))
