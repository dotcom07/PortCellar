# Optional Apple D3DMetal

D3DMetal is Apple's Direct3D 11/12 to Metal translator. Apple ships it inside
the Game Porting Toolkit (GPTK). PortCellar can use a copy you download
yourself as one more per-game graphics backend. It is optional: the open-source
Cellar runtime (DXMT, DXVK, WineD3D and vkd3d where bundled) works without it.

D3DMetal may improve compatibility for some DirectX 11/12 games. It does not
guarantee that any game runs or renders correctly.

## What PortCellar does and does not do

- PortCellar never downloads, bundles, or redistributes D3DMetal. Release
  archives that contain Apple's `apple_gptk` payload are refused.
- PortCellar records the directory you link, its version, and SHA-256 digests
  of `D3DMetal.framework`, `libd3dshared.dylib` and the `d3d11`, `d3d12` and
  `dxgi` DLLs. Games linked to D3DMetal refuse to launch if those files change.
- PortCellar does not use the copy embedded in CrossOver or other apps.
  That copy is licensed to its vendor, not to you.

## Apple's license

Apple licenses the Game Porting Toolkit, including D3DMetal, separately. As
publicly quoted, its grant covers installing and using the software to
develop, test, or evaluate games for Apple platforms, and it restricts
redistribution. PortCellar maintainers have not reviewed the License.pdf of
every GPTK version. The copy shipped with your download is the authority.
Read it before linking. Linking requires an explicit acknowledgement: the
**Apple License** toggle in the app, or `--accept-apple-license` on the CLI.

## Install and link

1. Download the Game Porting Toolkit from Apple
   ([product page](https://developer.apple.com/games/game-porting-toolkit/),
   [Apple Developer downloads](https://developer.apple.com/download/all/?q=game%20porting%20toolkit);
   an Apple Account is required).
2. Read Apple's license included in the disk image.
3. In **Cellar → Settings → Runtime**, turn on the license acknowledgement and
   click **Import DMG or Folder…** to pick the downloaded
   `Game_Porting_Toolkit_*.dmg` (or a `redist/lib` folder). Cellar mounts the
   disk image read-only (including GPTK 4.x's nested `Evaluation environment for
   Windows games *.dmg`), copies `redist/lib` into
   `$HOME/Library/Application Support/PortCellar/d3dmetal/<version>`, detaches
   the image, and links it automatically.
4. In a game's ⋯ menu, choose **Graphics Backend → D3DMetal**.

CLI equivalent:

```sh
portcellar runtime import-d3dmetal --path /path/to/Game_Porting_Toolkit.dmg --confirm --accept-apple-license
portcellar runtime detect-d3dmetal
portcellar runtime bind-d3dmetal --path DIR                                   # read-only check for an existing folder
portcellar runtime bind-d3dmetal --path DIR --confirm --accept-apple-license
portcellar game installation set-backend --root GAME --backend d3dmetal
```

**Fallback with an AI coding agent:** If automatic import fails (for example on
a new Apple DMG layout), ask your agent (Claude Code, Codex, Cursor,
Antigravity, etc.):

> *"Link my downloaded Apple Game Porting Toolkit DMG at `/path/to/Game_Porting_Toolkit.dmg` to PortCellar for D3DMetal."*

The agent should read the DMG's `License.rtf` / `Read Me.rtf` with you, copy
`redist/lib` into `$HOME/Library/Application Support/PortCellar/d3dmetal/<version>`,
and run `portcellar runtime bind-d3dmetal --confirm --accept-apple-license`
after you agree to Apple's license.

**Detect** looks in `<Cellar>/d3dmetal/*`, mounted disk images at
`/Volumes/*/redist/lib`, and Homebrew `game-porting-toolkit/lib` prefixes. It
only reads files.

## Switching versions, unlinking and rolling back

- Linking another directory replaces the current link and keeps the old one
  as the rollback target. Keep one folder per version under `<Cellar>/d3dmetal/`.
- `portcellar runtime unbind-d3dmetal --confirm` (**Unlink**) removes the link
  and leaves Apple's files in place.
- `portcellar runtime rollback-d3dmetal --confirm` (**Roll Back**) restores the
  previous link after re-checking that its files are byte-identical.
- Each game pins its own D3DMetal path and digests. Unlinking or switching the
  global link does not change existing games. To move a game to the new
  version, choose **D3DMetal** again in its menu. To stop using D3DMetal,
  choose another backend.

## Per-game backends

Each managed game can use `Auto`, `DXVK`, `DXMT`, `D3DMetal`, or `WineD3D`
(and `vkd3d` from the CLI). `Auto` reads the game's Direct3D imports and the
compatibility database. It selects D3DMetal only for a linked version that
PortCellar has rendering-verified. Otherwise it falls back to the open-source
layers.

## Versions, ABI and macOS

D3DMetal reaches Wine through the WineCX `apple_gptk` hook
(`CX_APPLEGPTK_LIBD3DSHARED_PATH`). Each D3DMetal release is therefore an ABI
pairing with the Cellar Wine build that must be verified, not assumed. The
version is read from `D3DMetal.framework/Versions/A/Resources/Info.plist`.
Linking is refused when the Mac runs an older macOS than the release requires.
Unknown versions can be linked but are treated as unverified.

| D3DMetal / GPTK | Minimum macOS | Rendering verified on Cellar runtime |
| --- | --- | --- |
| 1.x | 14 | No |
| 2.x | 14 | No |
| 3.x | 14 | No |
| 4.x (beta) | 15 | No |

The minimum macOS values for 1.x–3.x come from public release notes, and the
4.x (beta) value (`15`) was verified against Apple's GPTK 4.0 beta 4
`Read Me.rtf` ("macOS 15 Sequoia or higher"; binary `minos 14.0`). Correct the
table in `crates/portcellar-core/src/runtime/bundle.rs` (`D3DMETAL_RELEASES`)
if a newer Apple README changes the requirement.

A version is marked verified only after a recorded, manual in-game rendering
observation with that version on the Cellar runtime, kept as evidence in the
relevant game module. A surviving process is not enough.
