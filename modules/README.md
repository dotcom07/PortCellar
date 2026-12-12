# Game catalog

Find instructions, investigation records, and known limitations for each game.
All current modules are experimental; there is no turnkey player download yet.
A catalog entry means that a module exists, not that the game is compatible.

| Game | Distribution covered | What you will find |
| --- | --- | --- |
| [SimCity 4](simcity-4/README.md) | Windows Deluxe 1.1.610.0; GOG 1.1.641 investigation | SCGL texture/ABI patch and checker, historical 1.1.610 observations, and a controlled 1.1.641 video-mode vtable comparison. |
| [The Binding of Isaac: Rebirth](binding-of-isaac-rebirth/README.md) | Windows Steam, App ID 250900 | Existing launch workflow, historical gameplay/save observations, and a later failed login precondition. Current compatibility needs reverification. |
| [Arknights](arknights/README.md) | Windows Korea, Yostar | Wine/DXMT profiles, scoped helper notes, and managed standalone execution. A visible game window and windowed launch were reported on 2026-10-11; login and gameplay remain unverified. |

Read the linked module before testing: it defines the configuration observed,
what was verified, and what remains unknown. Historical observations are not a
fresh verification of the current game, Steam client, or runtime.

For shared client setup and diagnosis, see the [Windows Steam guide](../components/steam/README.md).
Other Windows launchers are listed in the [launcher catalog](../components/README.md).

## Inspect modules from source

Run from the repository root. Set `MODULE` to a listed ID before the second command.

```sh
cargo run -- game modules --root modules
cargo run -- game module --root modules --id "${MODULE:?}"
```

These commands validate module descriptors and their referenced profiles. They
do not install or launch games, and their success does not verify gameplay.

## Adding a game

A new title should usually require only its module directory and a row in
this catalog. Choose a stable, lowercase hyphenated ID. Use a variant for
an edition, region or build and a profile for an execution route.

1. **Inspect the local files.** For a standalone installation, run
   `cargo run -- analyze local --path "$GAME_DIR"` from the repository root.
   Use `--exe` with a relative path to disambiguate candidates. This writes
   private analysis and a profile with a local path. Review the executable,
   imports and store requirements before running anything. For a Steam
   installation see the [client guide](../components/steam/README.md).
2. **Draft privately.** Use a separate catalog such as
   `.portcellar/drafts/modules/<id>/`. Create `module.toml` following the
   [descriptor example](../docs/architecture/foundation-decisions.md#module-descriptor-v1-descriptive-catalog-first)
   and a matching `profiles/baseline.toml`. A standalone example follows.
   Replace the sample values with the real inputs.

   ```toml
   format_version = "game-profile-v1"
   app_id = "local-example-game"
   name = "Example Game"
   bottle_name = "example-game"
   windows_exe = "Game.exe"
   runtime_profile_version = "example-game-baseline-1"
   wine_windows_version = "win10"
   graphics_backend = "auto"
   steam_integration = "none"
   ```

3. **Validate** with `cargo run -- game modules --root .portcellar/drafts/modules`.
   For a supported standalone route, pass the same directory as
   `--module-root` to [installation create](../docs/runtime/managed-installations.md#create-and-plan).
   Keep paths, prefixes and payloads in the private binding. The legacy
   `game profiles` command keys by `app_id` and cannot represent every
   multi-profile module.
4. **Investigate** one scenario at a time. Compare a baseline with one
   controlled change. Record failures, observer, exact inputs, what was
   visible, save locations and recovery steps. Separate process survival,
   rendering, login, gameplay and save/load. Keep raw artifacts private.
5. **Prepare for review.** Put portable files under `modules/<id>/`. Include
   a README with scope, prerequisites, reproduction, evidence and limits.
   Use `docs/` for detailed records, `tools/` for reviewed checks and
   `patches/<component>/` for game-local source changes only when needed.
   Put Wine changes in the [engine patch index](../runtimes/wine/patches/README.md).
   Add the catalog row and run `cargo test --locked --all-targets`.

Every immediate subdirectory of a catalog is validated as a module. Keep
templates and work in progress outside the public catalog. Changing a
profile never proves a new game build works.
