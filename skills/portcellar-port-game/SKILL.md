---
name: portcellar-port-game
description: Make a Windows game that PortCellar cannot run yet work on a Mac, then contribute the result. Use when the user asks to port, fix or add a Windows game to PortCellar or Cellar, or says the game does not start, render or play there. Analyzes the user's own local copy, tests one change at a time in an isolated Wine prefix, writes a PortCellar game module and opens a pull request to dotcom07/PortCellar after the user approves.
license: MIT OR Apache-2.0
---

# Port a game to PortCellar

Turn "this Windows game doesn't work in PortCellar" into a reviewed game module
and a pull request. The user owns the game; you investigate, they observe.

## Requirements

- An Apple Silicon Mac with macOS 14 or later and Rosetta 2.
- Rust 1.89 or newer, Xcode command line tools, and `gh` signed in.
- A legally obtained Windows copy of the game already on disk. Never download
  the game, cracks, or binaries the user did not ask for.

If something is missing, tell the user what to install and stop.

## Rules that always apply

- Ask before you run an installer or downloaded binary, before every launch
  the user has not already allowed, and before you push or open the pull request.
- Leave the user's game folder and saves untouched. Work through a managed
  installation under `.portcellar/`, which keeps the prefix separate. A Wine
  prefix is not a security sandbox.
- Never commit game files, saves, prefixes, raw logs, traces, crash dumps,
  window captures, account names, or absolute paths from the user's Mac.
  Analysis writes these under `.portcellar/`, which stays private.
- Never quote or cite proprietary compatibility databases or binaries (for
  example CrossOver's), including their rule names or hack and bug numbers.
  Express a setting as configuration with a short reason you observed.
- Only the user can confirm rendering, login, gameplay or saves. A running
  process proves none of them.

## 1. Get the repository

Use the current directory if it is a PortCellar checkout. Otherwise:

```sh
gh repo fork dotcom07/PortCellar --clone --default-branch-only
cd PortCellar
```

Read `AGENTS.md`, `agents/README.md` and `modules/README.md` before editing.
Run every command below from the repository root.

## 2. Check what already exists

```sh
cargo run --locked -- game modules --root modules
cargo run --locked -- compat search "GAME NAME"
cargo run --locked -- analyze dir --path "$GAME_DIR" --strings
```

If a module already covers this edition, follow its README instead of
creating a new one. External database entries are hints, not evidence for
the Mac. `analyze dir` reads the files without running them and reports the
main executable, engine, graphics APIs, a suggested backend, dependencies and
blockers; add `--exe REL.EXE` if it picks the wrong executable and `--json`
for the full report. Inspect one binary further with
`analyze pe --file "$GAME_DIR/$REL_EXE" --strings`.

Stop and report if it lists an `anti-cheat` or `isa` blocker, or the game
needs a kernel anti-cheat driver or an online service that refuses Wine. Do
not try to bypass DRM or anti-cheat.

## 3. Reproduce the failure

Find a Wine runtime with `cargo run --locked -- runtime list`, or install the
verified one with `cargo run --locked -- runtime setup --confirm`. Create a
generic installation, the same route Cellar uses for **Add Game**:

```sh
ROOT="$PWD/.portcellar/installations/${ID:?}"
mkdir -p .portcellar/installations
cargo run --locked -- game installation create-generic --root "$ROOT" --id "$ID" \
  --name "$NAME" --exe "$REL_EXE" --source-root "$GAME_DIR" --wine "$WINE"
cargo run --locked -- game installation plan --root "$ROOT"
cargo run --locked -- game installation prepare --root "$ROOT"
cargo run --locked -- game installation launch --root "$ROOT" --timeout-seconds 120
```

Ask the user what they saw. If the game already works, tell them to add it in
Cellar and stop; a working default does not need a pull request.

## 4. Investigate one change at a time

Keep a private log in `.portcellar/drafts/notes/$ID.md`: each run's inputs,
the single change, the outcome and who observed it. Try the cheapest change first.

1. Graphics backend. Sweep them in one approved batch:

   ```sh
   cargo run --locked -- analyze matrix --root "$ROOT" --backends dxmt,dxvk,vkd3d,wined3d
   cargo run --locked -- analyze matrix --root "$ROOT" --backends dxmt,dxvk,vkd3d,wined3d \
     --timeout-seconds 30 --capture-window --confirm
   ```

   The first command only lists the runs. Tell the user how many launches
   the second one makes, and get one yes for the batch. It traces each run,
   scores it and restores the original backend. `--capture-window` needs
   Screen Recording permission for the terminal. A score or capture is your
   observation, not the user's; ask them to confirm the best cell. Pin the
   winner with `game installation set-backend --root "$ROOT" --backend NAME`.
   D3DMetal needs the user's own Apple toolkit; see `docs/runtime/d3dmetal.md`.
2. Dependencies: `cargo run --locked -- deps list`, then
   `game installation provision --root "$ROOT" --dep ID --dry-run` and
   `--confirm` after the user agrees. Prefer the one package a trace asks
   for over bundles such as `game-common-runtimes`.
3. Profile settings: Windows version, DLL overrides and registry values in the
   module profile, validated through a draft module (step 5).
4. A game file replacement only through `game installation replace` with both
   SHA-256 hashes, so `restore` can undo it.
5. A Wine source patch only as a last resort, following
   `runtimes/wine/patches/README.md`. Say so to the user first; it needs a
   runtime rebuild.

To see why a run fails, trace one launch with
`analyze trace --root "$ROOT" --timeout-seconds 60 --confirm` (missing DLLs,
exceptions, the loaded modules). For a crash, read the log or dump with
`analyze crash --log FILE --game-dir "$GAME_DIR"` or
`analyze dump --file FILE.dmp --game-dir "$GAME_DIR"`, then
`analyze disasm --file "$GAME_DIR/$REL_EXE" --rva HEX` at the faulting address.

Stop a hung run with `game installation stop --root "$ROOT"` and recover with
`game installation recover`. After three rounds without progress, report what
you learned and ask whether to continue.

## 5. Write the module

Draft in `.portcellar/drafts/modules/<id>/` as `modules/README.md` describes.
`analyze dir --path "$GAME_DIR" --scaffold-module .portcellar/drafts/modules/<id>
--id <id> --name "Game Name"` writes a starting `module.toml` and
`profiles/default.toml`; keep only the settings your runs justified. Validate with `cargo run --locked -- game modules --root .portcellar/drafts/modules`,
and test it with `game installation create --module-root`. When it works,
move it to `modules/<id>/` and add:

- `README.md`: edition and build, prerequisites, how to reproduce, what was
  observed (date, observer, rendering, login, gameplay, save and load), known
  failures and what remains unverified.
- A row in the `modules/README.md` catalog table.

Write in English and claim only what the user observed.

## 6. Check before publishing

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo run --locked -- game modules --root modules
git ls-files -ci --exclude-standard   # must print nothing
git diff main --stat
```

Search the diff for the user's home path, user name, email, machine name and
private notes. Fix anything found.

## 7. Open the pull request

Create a branch `module/<id>` and commit with the user's existing git identity.
Show the user the file list and the pull request text, and wait for a clear yes.
Then push to their fork and run `gh pr create --repo dotcom07/PortCellar`.

Use this body:

```md
## Game
Title, edition/store, build, executable.

## What changed
Module, profile settings, dependencies, patches.

## Observed
Date, who observed, and the result for launch, rendering, login, gameplay and save/load.

## Not verified
Anything left unchecked or still failing.

## Checks
Commands run and their results.
```

Report the pull request URL to the user and what is still unverified.
