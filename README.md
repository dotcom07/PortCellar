<p align="center">
  <a href="https://dotcom07.github.io/PortCellar/">
    <img src="docs/assets/portcellar.webp" alt="PortCellar — Windows games on Mac with Wine" width="100%">
  </a>
</p>

<p align="center">
  <a href="#install-early-preview"><strong>Install Early Preview</strong></a>
  &nbsp; · &nbsp;
  <a href="https://dotcom07.github.io/PortCellar/#games">Games</a>
  &nbsp; · &nbsp;
  <a href="modules/README.md">Game catalog</a>
  &nbsp; · &nbsp;
  <a href="https://dotcom07.github.io/PortCellar/#guides">Guides</a>
  &nbsp; · &nbsp;
  <a href="https://dotcom07.github.io/PortCellar/#faq">FAQ</a>
  &nbsp; · &nbsp;
  <a href="docs/roadmap.md">Roadmap</a>
</p>

# PortCellar — Windows games on Mac with Wine

**PortCellar** is an open-source Wine toolkit and game compatibility project for
running Windows games on macOS (Apple Silicon and Intel). Our goal is a free
CrossOver alternative for Mac gamers, including guidance for users migrating
from Whisky. Its built-in macOS SwiftUI app is named **Cellar**.

> [!NOTE]
> **Early Preview (`v0.1.0-alpha.13`) — still experimental.** Install the
> macOS 14+ preview with the [one-line installer](#install-early-preview) or
> [build it from source](#build-from-source--open-cellar).
> Compatibility across individual games and PC stores is still being verified,
> and the WineCX runtime is still being tested. Back up your saves before testing.

## Install (Early Preview)

The preview app is not notarized by Apple, so macOS blocks it when it is
downloaded in a browser. Install it from Terminal instead:

```sh
curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/install.sh | bash
```

The [installer](script/install.sh) downloads the app from the
[v0.1.0-alpha.13 release](https://github.com/dotcom07/PortCellar/releases/tag/v0.1.0-alpha.13),
checks it against the release's `SHA256SUMS.txt` and its code signature, and
copies `PortCellar.app` to `/Applications` (or `~/Applications`). Read the
script before running it if you prefer. By default it installs the all-in-one
app with the open-source WineCX 26.3.0 runtime (Wine 11.0 with MSync,
vkd3d 1.18, MoltenVK, GStreamer, SDL2, Wine Mono, Wine Gecko, Liberation Fonts), DXVK-macOS (zlib) and DXMT (LGPL-2.1-or-later) in
`Contents/SharedSupport/Runtime/`. For the small app that downloads the runtime
when you click **Install Runtime** in Cellar, run the same command with
`PORTCELLAR_VARIANT=lite` before `bash`:

```sh
curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/install.sh | PORTCELLAR_VARIANT=lite bash
```

Developers can also [build from source](#build-from-source--open-cellar).
Apple Silicon Macs require Rosetta 2 (`softwareupdate --install-rosetta`).
Apple D3DMetal and proprietary CrossOver binaries are never redistributed.

**Update:** Cellar checks GitHub Releases automatically on launch and under
**PortCellar → Check for Updates…** (or **Settings → Runtime → App Updates**).
Updates verify `SHA256SUMS.txt`, bundle identifier, and code signature before
replacing `PortCellar.app` in place (with rollback on failure), while keeping
game prefixes and saves intact. Lite installs also show an **Update Runtime**
prompt whenever a newer verified WineCX build is available. From Terminal, you
can also run `portcellar update --confirm` or re-run the installer with
`PORTCELLAR_VERSION=latest`.

**Clean uninstall:** Open **Cellar → Settings → Runtime → Uninstall Cellar…**
to remove the app along with its runtimes, Wine prefixes, caches, preferences,
and saved state (preserving `saves/` by default). This includes PortCellar's
copies of games added with **Add Game**. Connect any external drive that holds
them first; containers on a disconnected drive are left there. Or run the
[uninstaller script](script/uninstall.sh) from Terminal (set
`PORTCELLAR_KEEP_SAVES=0` to also remove save backups):

```sh
curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/uninstall.sh | bash
```

**Optional: Apple D3DMetal (Game Porting Toolkit).** Some DirectX 11/12 games
may run better with Apple's D3DMetal, which ships in Apple's Game Porting
Toolkit (GPTK). PortCellar works without it and never downloads or redistributes
Apple's toolkit. To use it:

1. Download the official DMG from
   [Apple Developer](https://developer.apple.com/download/all/?q=game%20porting%20toolkit)
   and read its license.
2. In **Cellar → Settings → Runtime**, accept Apple's license and click
   **Import DMG or Folder…** to select the downloaded `.dmg` (or `redist/lib`
   folder). Cellar copies `redist/lib` into
   `~/Library/Application Support/PortCellar/d3dmetal/<version>` and links it
   automatically.
3. If importing fails or you prefer agent-assisted setup, ask your AI coding
   agent (Claude Code, Codex, Antigravity, Cursor, etc.):

> *"Link my downloaded Apple Game Porting Toolkit DMG at `/path/to/Game_Porting_Toolkit.dmg` to PortCellar for D3DMetal."*

No GPTK version is rendering-verified on the Cellar runtime yet, so D3DMetal is
a per-game opt-in and `Auto` does not select it. See the
[D3DMetal guide](docs/runtime/d3dmetal.md).

## Start here

| I want to… | Where to start |
| --- | --- |
| Explore games | Browse [games](https://dotcom07.github.io/PortCellar/#games) and [Mac gaming guides](https://dotcom07.github.io/PortCellar/#guides). |
| Find settings and fixes | Look up your Windows edition in the [game catalog](modules/README.md) (currently covering SimCity 4 with SCGL, The Binding of Isaac: Rebirth, and Korean Arknights with DXMT). |
| Browse games on my Mac | Build [Cellar](apps/PortCellar/README.md) to scan a folder or view managed installations. |
| Run a standalone game | Follow the [setup guide](docs/runtime/managed-installations.md) to prepare, launch, stop or recover a new installation. |
| Fix a Windows Steam issue | Check the [Steam guide](components/steam/README.md) for sign-in and troubleshooting steps. |

Back up your saves and keep the original game files separate before testing.
A Wine prefix does not sandbox Windows programs.

### Build from source & open Cellar

On macOS 14 or later, install Xcode and Rust 1.89 or newer. From the repository
root, install the verified open-source runtime (optional if you already have a
Wine bundle) and build/open Cellar:

```sh
cargo run --locked -- runtime setup --confirm
./script/build_and_run.sh --verify
```

Choose **Scan Folder** (⌘O) to look for games, **Add Game** to create an isolated
container for a standalone/GOG folder on any connected drive, or install a managed PC game store directly
from Cellar. Game discovery is read-only.

## Inspect from source

The Rust CLI and core library handle game discovery, diagnostics and launches.
Building the CLI on macOS requires Rust 1.89 or newer. You can inspect the
catalog without the Wine source submodule or any game files.

```sh
cargo run --locked -- --help
cargo run --locked -- game modules --root modules
cargo run --locked -- game discover
cargo run --locked -- doctor
cargo test --locked --all-targets
```

<details>
<summary><strong>Diagnostics and local data</strong></summary>

The catalog validates descriptors and profiles without launching a game.
A valid profile alone doesn’t establish compatibility. Check the observations
in the game’s module.

Host diagnostics inspect local engines and Steam. If several Windows Steam
prefixes are detected, set `PORTCELLAR_WINEPREFIX` to select one. Existing
legacy Steam workflows still lack managed ownership and update detection.

Development state defaults to the ignored `.portcellar/` directory.
`PORTCELLAR_STATE_ROOT` overrides that default. Managed commands take an
explicit installation root. Keep originals, saves and recovery data private.

</details>

## Port a game with your agent

If a game doesn't run in PortCellar yet, an AI coding agent can investigate it,
write a game module and open a pull request for you. Install the skill for
Claude Code, Codex, Antigravity, Cursor and [other agents](https://github.com/vercel-labs/skills):

```sh
npx skills add dotcom07/PortCellar
```

In Claude Code you can also run `/plugin marketplace add dotcom07/PortCellar`,
then `/plugin install portcellar@portcellar`. Then ask, for example,
*"Port the Windows game in ~/Games/Example to PortCellar and open a PR."*
The agent asks before launching anything or publishing, and you confirm what
works on screen. See the [skill](skills/portcellar-port-game/SKILL.md).

## Help another player

Each game module collects settings, fixes and test results for a specific
edition. If you find a working setup, follow the [authoring guide](modules/README.md#adding-a-game)
and record what you tried, including anything that still fails.
The [agent workflow](agents/README.md) shows how AI can help investigate
a problem. You don’t need an AI account to use the results.

- **Development** · [Architecture and roadmap](docs/roadmap.md) · [Runtime contracts](docs/architecture/foundation-decisions.md) · [Compatibility DBs](databases/README.md) · [Wine patches](runtimes/wine/patches/README.md)

## Sister project

- **[PortConduit](https://github.com/dotcom07/PortConduit)** — A separate project for running general non-gaming Windows executables and local browser-to-Wine bridges on macOS (such as legacy web certificate and document viewers).
  - **PortCellar** remains focused on Windows games on macOS (DXMT/D3DMetal, PC game stores such as Steam and Battle.net, and the game catalog).
  - **PortConduit** focuses on general Windows EXEs and browser communication bridges.
  - Both repositories are currently independent; sharing common Rust `crates/` (for Wine runtime download/verification, prefix lifecycle management, and registry rules) is planned as future work rather than an implemented dependency.

---

PortCellar is available under [MIT or Apache 2.0](LICENSE). It does not include
games, accounts or proprietary CrossOver components. See the
[third-party notices](THIRD_PARTY_NOTICES.md).
