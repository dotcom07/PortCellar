# Cellar

Cellar is the read-only game library in PortCellar. On macOS 14 or later,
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

- **My Games** groups managed records by module ID and uses the catalog title
  when available. The folder button reveals a representative record in Finder.
  Records with a staged executable take priority. A record may describe an
  unfinished setup.
- **Scan Folder** (⌘O) inspects a directory you choose. Search (⌘F) filters
  the current view. Refresh (⌘R) repeats the scan. Closing the app discards
  the folder selection. There is no background watcher or automatic import.
- **Settings** (⌘,) opens **Developer Tools** for individual installation
  records, paths, catalog profiles and raw folder results.
- The app reads embedded Windows icons from local executables on demand.
  It displays an initial when artwork is unavailable. Game icons stay local.

## Discovery contract

```sh
cargo run --locked -- game discover
cargo run --locked -- game discover --root "/path/to/game folder"
cargo run --locked -- game discover --modules modules
```

The default reads managed records under the state root's `installations/`.
A folder scan looks for managed records, Steam manifests with matching IDs,
Windows executable headers and Shell Link headers. It skips symlink children,
stops at managed installations and limits traversal to 12 directory levels,
25,000 entries and 1,000 results. The module query returns catalog profiles.

Successful commands return JSON version 1 with `entries`, `skipped` and
`truncated`. Entries include `kind`, `name`, `detail`, `path`, optional
`module_id` and optional `icon_source`. Paths are private. Discovery does
not resolve shortcut targets, validate launch readiness, execute files or
create per-game Mac apps. A folder may contain installers and helper programs.
