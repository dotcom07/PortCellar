# PortCellar

PortCellar helps people investigate Windows games on macOS and turn a working
setup into a reusable game module. The goal is a free, open-source Mac app
where players can run a reviewed setup without an AI account or compiler.
An optional agent can help investigate a new title or a regression.

**Current state** — an experimental Rust CLI, core library and a read-only
[SwiftUI game library](apps/PortCellar/README.md) for development. The app
does not bundle Wine, install games or launch them. A module describes a
configuration. Its own evidence explains what actually ran.

## Start here

- **Browse local games** in Cellar. On macOS 14 or later with Xcode and Rust
  installed, run `./script/build_and_run.sh --verify` from this checkout.
- **Find a game** in the [catalog](modules/README.md). Check the exact
  edition, runtime and tested scenarios before trying a profile.
- **Investigate a new game** with the [authoring guide](modules/README.md#adding-a-game)
  and [agent workflow](agents/README.md).
- **Run a standalone game** with the [managed installation guide](docs/runtime/managed-installations.md).
  It covers new installations, foreground launch, stop and recovery.
- **Diagnose Windows Steam** with the [shared client guide](components/steam/README.md).
  Existing Steam workflows still lack managed ownership and update detection.
- **Contribute** using the [architecture and roadmap](docs/roadmap.md),
  [current contracts](docs/architecture/foundation-decisions.md) and
  [Wine patch index](runtimes/wine/patches/README.md).

## Inspect from source

Use Rust 1.89 or newer on macOS. Building the CLI does not require the Wine
source submodule. From the repository root, run

```sh
cargo run --locked -- --help
cargo run --locked -- game modules --root modules
cargo run --locked -- game discover
cargo run --locked -- doctor
cargo test --locked --all-targets
```

The catalog validates descriptors and profiles without launching a game.
Host diagnostics inspect local engines and Steam. If several Windows Steam
prefixes are detected, set `PORTCELLAR_WINEPREFIX` to select one.

Development state defaults to the ignored `.portcellar/` directory.
`PORTCELLAR_STATE_ROOT` overrides that default. Managed commands take an
explicit installation root. Keep originals, saves and recovery data private.
A Wine prefix does not sandbox Windows programs.

PortCellar does not include games, accounts or proprietary CrossOver
components. See [licensing](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
The [original concept](PortCellar.md) and [migration proposal](docs/architecture/portcellar-plan.md)
provide historical context.
