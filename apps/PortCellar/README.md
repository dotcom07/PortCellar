# Cellar

Cellar is the game library in PortCellar. On macOS 14 or later,
use Xcode with Swift 5.10 or newer and Rust 1.89 or newer. From the repository
root, use the Codex Run action or run

```sh
./script/build_and_run.sh --verify
swift test --package-path apps/PortCellar
```

The script builds the SwiftPM app and Rust CLI, then opens
`dist/PortCellar.app`. Keep it in this checkout for development. The helper
uses the project root as its working directory to find modules and local state.
This build has no distribution signing, notarization or bundled runtime.

## Browse games

- **Game Stores** lists all managed Windows launchers (Steam, Epic Games
  Launcher, EA app, Ubisoft Connect, GOG Galaxy, Rockstar Games Launcher, and
  Battle.net). **Install** asks before downloading the vendor's installer into
  an isolated Cellar container; **Open** launches it with its Shim rules;
  **Delete Store…** stops Wine and removes the container cleanly (with an
  optional save backup). See the [launcher catalog](../../components/README.md)
  and [Steam setup guide](../../components/steam/README.md#install-with-cellar).
- **My Games** shows managed containers (catalog modules grouped by module ID
  plus independent generic containers created via **Add Game**), installed
  Steam games inside managed Steam, and detected GOG games. Managed containers
  support **Play**, per-container **Graphics Backend** switching (`Auto`,
  `WineD3D`, `DXMT`, `DXVK`, `D3DMetal`), and clean deletion with optional save
  backup.
- **Add Game** runs its own copy of the game folder you choose. **Store In** sets
  where that container lives. It defaults to a `PortCellar` folder on the game's
  own drive when that is a writable local drive other than the Cellar's, and to
  the Cellar otherwise; **Change…** picks any other folder. On the same APFS
  drive the copy shares its blocks with the original, so it takes almost no
  extra space. Other formats, such as exFAT, and a different drive need room for
  a full second copy. The sheet shows how much and refuses when it does not fit.
  When a second copy would be needed on the game's own drive, **Game Files**
  offers **Move** instead. The folder moves into the container on first play, and
  the game then changes its only copy. Deleting the game or uninstalling Cellar
  puts the folder back, with its saves and without PortCellar's graphics files.
  **Copy** needs the original folder only until the first play has copied it. You
  can delete it afterwards, but then the container holds the last copy. Later
  changes to the original, such as patches, do not reach the copy; add the game
  again to use them. Games on a disconnected drive
  leave **My Games** until the drive is connected again.
- **Scan Folder** (⌘O) inspects a directory you choose. Search (⌘F) filters
  the current view. Refresh (⌘R) repeats the scan. Closing the app discards
  the folder selection. There is no background watcher or automatic import.
- **Settings** (⌘,) has two tabs. **Runtime** lists the graphics backends:
  the open-source DXMT, DXVK and WineD3D layers, and optional Apple D3DMetal
  with links to Apple's Game Porting Toolkit pages, the license notice and
  acknowledgement, **Detect**, **Choose Folder…**, **Unlink** and **Roll Back**.
  See the [D3DMetal guide](../../docs/runtime/d3dmetal.md). **Developer** shows
  the Cellar root, detected runtime bundles, individual installation records,
  paths, catalog profiles, and raw folder results.
- Once the runtime is installed, the library shows a dismissible one-line hint
  pointing to the optional D3DMetal setup.
- The app reads embedded Windows icons from local executables on demand.
  It displays an initial when artwork is unavailable. Game icons stay local.

## Discovery contract

```sh
cargo run --locked -- game discover
cargo run --locked -- game discover --root "/path/to/game folder"
cargo run --locked -- game discover --modules modules
```

The default reads managed records under the state root's `installations/`,
including the links there to containers on other drives.
It also reports an optional `windows_steam` array of client paths separately
from games. The `managed_steam` flag indicates a completed Cellar setup.
For other clients it checks `PORTCELLAR_STEAM_EXE`, then `PORTCELLAR_WINEPREFIX`,
otherwise up to 1,000 entries in the state root's `prefixes/`. An explicit
override limits that additional scan. See the [Windows Steam paths](../../components/steam/README.md#select-the-local-installation).
An executable header and location cannot verify client identity or login.
A folder scan looks for managed records, Steam manifests with matching IDs,
Windows executable headers and Shell Link headers. It skips symlink children,
stops at managed installations and limits traversal to 12 directory levels,
25,000 entries and 1,000 results. The module query returns catalog profiles.

Successful commands return JSON version 1 with `entries`, `skipped` and
`truncated`. Entries include `kind`, `name`, `detail`, `path`, optional
`module_id` and optional `icon_source`. Paths are private. Discovery does
not resolve shortcut targets, validate launch readiness, execute files or
create per-game Mac apps. A folder may contain installers and helper programs.
