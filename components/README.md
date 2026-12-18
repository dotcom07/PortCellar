# Launchers

PortCellar installs each launcher into its own Wine prefix under
`.portcellar/stores/<id>/`. Each directory holds the launcher's
[Cellar Recipe and Cellar Shim](../docs/architecture/compatibility-stack.md).
A listed launcher has a recipe; it is not a compatibility claim. The status column records what was
observed, by whom and when.

```sh
cargo run --locked -- launcher list
cargo run --locked -- launcher setup "${ID:?}" --confirm
cargo run --locked -- launcher open "${ID:?}"
```

`setup` downloads the vendor's installer over HTTPS and runs it in the new
prefix. `open` applies the Shim before every start and holds the prefix lock
until every Wine process in it has ended, including background services some
launchers keep running. Stop a prefix with
`cargo run --locked -- game installation stop --root .portcellar/stores/<id>`.
The app build compiles the Shim wrappers into `Contents/Resources/shims`, so
players need no compiler. Builds without them, such as `cargo run`, compile a
wrapper at first use with `x86_64-w64-mingw32-gcc` (Homebrew `mingw-w64`).

| ID | Launcher | Installer | Status |
| --- | --- | --- | --- |
| `steam` | [Steam](steam/README.md) | Silent, pinned | Sign-in window drawn on Wine Stable 11.0 (2026-12-12) |
| `epic-games` | Epic Games Launcher | Silent MSI | Sign-in window drawn on WineCX 26.3 (2026-12-12) |
| `ea-app` | EA app | Silent | Sign-in window drawn on WineCX 26.3 (2026-12-12) |
| `ubisoft-connect` | Ubisoft Connect | Silent | Untested on WineCX |
| `gog-galaxy` | GOG Galaxy | Silent, pinned | Filesystem warning shown; further steps untested |
| `rockstar-games` | Rockstar Games Launcher | Silent (`/s /f`) | Sign-in window drawn on WineCX 26.3 with DXMT (2026-12-12) |
| `battle-net` | Battle.net | Silent | Sign-in window drawn on WineCX 26.3 (2026-12-12) |

## Observations

Each "drawn" status is a development screenshot of the launcher's sign-in
window, taken on an Apple Silicon Mac. Signing in, downloading and starting a
game were not tested. A prefix created before a recipe changed keeps the
settings recorded at setup.
