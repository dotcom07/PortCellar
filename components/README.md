# Launchers

PortCellar installs each launcher into its own Wine prefix under
`.portcellar/stores/<id>/`. Each directory holds the launcher's
[Cellar Recipe and Cellar Shim](../docs/architecture/compatibility-stack.md).
The rules mirror what CrossOver 26.3 applies to the same launcher
([findings](../docs/debugging/crossover-launchers.md)). A listed launcher has a
recipe; it is not a compatibility claim. The status column records what was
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
Building Shim wrappers requires `x86_64-w64-mingw32-gcc` (Homebrew `mingw-w64`).

| ID | Launcher | Installer | Status |
| --- | --- | --- | --- |
| `steam` | [Steam](steam/README.md) | Silent, pinned | Sign-in window drawn on Wine Stable 11.0 (2026-12-12) |
| `epic-games` | Epic Games Launcher | Silent MSI | Not working on Wine Stable yet |
| `ea-app` | EA app | Silent | Not working on Wine Stable yet |
| `ubisoft-connect` | Ubisoft Connect | Silent | Not working on Wine Stable yet |
| `gog-galaxy` | GOG Galaxy | Silent, pinned | Filesystem warning shown; further steps untested |
| `rockstar-games` | Rockstar Games Launcher | Interactive: choose a language and location | Untested |
| `battle-net` | Battle.net | Interactive: continue in its window | Untested |

CrossOver also lists Quicken Classic, a finance application; PortCellar does not
include it.

## Observations

Steam: the sign-in window was drawn on Wine Stable 11.0 with its Shim on
2026-12-12, using an earlier build of the same wrapper ([record](../docs/debugging/steam-black-window.md)).

The other launchers were installed silently and started on Wine Stable 11.0 on
2026-12-12, using a copy of a CrossOver bottle rather than `launcher setup`.
None showed a usable sign-in screen, with or without CrossOver's rules; GOG
Galaxy reached the same filesystem warning as under CrossOver
([details](../docs/debugging/crossover-launchers.md#wine-stable-comparison-incomplete)).
Epic, EA and Ubisoft keep CrossOver's rules in their `shim.toml` as the
starting point; GOG Galaxy's rule was rejected. The new `launcher setup` and
`launcher open` commands have only been exercised by unit tests so far.
