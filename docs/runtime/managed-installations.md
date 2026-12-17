# Managed standalone installations

`game installation` is implemented for macOS and standalone profiles, using the
existing core/CLI crates and staging behavior. Rust 1.89 or newer is required
for standard-library file locking. The first route creates new prefixes; it
does not enroll existing prefixes, share Steam prefixes, run detached, refresh
stages/reconcile saves, or download/verify whole runtime packages.
Supported backends are `auto`, `wine-d3-d`, `scgl`, and `dxmt`. Additional
runtime dependencies, DXVK, VKD3D and D3DMetal are refused until their inputs
can be explicitly bound. The legacy routes keep their existing backend support.

## Create and plan

From the repository root, list profiles with
`cargo run -- game modules --root modules`. Select a standalone game profile
and check its [module instructions](../../modules/README.md) first.
Set `MODULE`, `VARIANT`, and `PROFILE` to the three IDs printed together.
Choose a new lowercase, hyphen-separated `INSTALL_ID` and absolute local
paths for `GAME_DIR` and `WINE`. Keep these variables in the same shell.

```sh
mkdir -p .portcellar/installations
ROOT="$PWD/.portcellar/installations/${INSTALL_ID:?}"
cargo run -- game installation create \
  --root "${ROOT:?}" --id "$INSTALL_ID" \
  --module "${MODULE:?}" --variant "${VARIANT:?}" --profile "${PROFILE:?}" \
  --source-root "${GAME_DIR:?}" --wine "${WINE:?}"
cargo run -- game installation plan --root "${ROOT:?}"
```

For a DXMT profile append `--dxmt-root "$DXMT_ROOT"` to **create** with
the local payload directory. Use `--module-root` on create to select a
different catalog. Creating a binding writes private state. Only the
subsequent plan is read-only.

`--root` can be on any connected drive. For a container outside the state root's
`installations/`, create adds a link there so the library keeps listing it; an ID
already in use is refused. Delete removes the link, and uninstall also removes
linked containers on connected drives. The stage is copied with APFS clones when
source and container share an APFS volume; otherwise it needs the full size again.

`create-generic --move-source` avoids that second copy on one volume. The first
prepare or launch renames the source folder to `stage/game/`; there is no
untouched original afterwards. Delete and
`portcellar uninstall` restore replaced graphics files and move the folder back,
choosing a new name if the old path is taken. `script/uninstall.sh` refuses to
run while a moved game remains.

The parent must exist; creation refuses any existing installation directory
and any parent already inside a managed installation.
Wine must have a sibling `wineserver`. The source is a real local directory;
source and runtime remain outside the new installation. Creation captures an
exact catalog tuple and profile, SHA-256 of Wine and wineserver, and SHA-256 of
every selected DXMT DLL. It does not hash Wine's entire library/dependency closure
or verify signing, translation requirements or packaging. No third-party setup
script executes.

Plans inspect without creating prefix, stage, locks, logs or recovery files.
They are advisory; execution rechecks inputs after taking the OS lock.

## Owned state and execution

| Path under the installation | Purpose |
| --- | --- |
| `.portcellar-installation.toml` | Private binding and captured profile |
| `.portcellar-locks/installation.lock` | Stable OS lock outside prefix/stage |
| `prefix/` | Wine state and installer output |
| `stage/game/` | Game copy, applied files and durable game-local saves |
| `home/` | Controlled home, temporary, XDG and cache paths |
| `logs/` | Wine output and module logs |
| `recovery/` | Original/replacement files and durable change records |
| `.portcellar-session.toml` | In-flight/interrupted Wine session marker |
| `.portcellar-stop-request.toml` | Pending stop; prevents a preparing launch from starting another process |

Keep the entire directory private and ignored. Prefixes can contain accounts
and game payloads. Core-owned prefix/home/temp values override profile settings;
children use a controlled environment. `G:` maps to the game copy and `L:` to
owned logs. The standard `Z:` host-root mapping is removed after initialization.
These controls reduce accidental access; Wine is not a host security sandbox.

```sh
cargo run -- game installation prepare --root "${ROOT:?}"
cargo run -- game installation launch --root "${ROOT:?}"
```

Launch runs in the foreground. To request a stop from a second shell, set
`ROOT` there to the same absolute installation directory and run
`cargo run -- game installation stop --root "${ROOT:?}"` from the repository root.

Prepare copies the game once and checks that every file arrived with its full
size. A complete stage is reused without reading the source, which may since have
changed or been deleted; it is never refreshed or replaced. Saves remain intact. It does
not bootstrap the prefix or start the game; if a prefix exists, it can probe
server quiescence. Launch prepares the prefix, applies typed module registry
settings, installs architecture-selected DXMT files beside the selected
executable when requested, and runs
foreground. DXMT and game-specific DLL exceptions are scoped to the profile.

The one lock covers this installation's fixed child resources. Filesystem aliases
refer to the same lock file; separate installations can run independently.
Locks are never unlinked or stolen. Game launch has no time limit by default;
`--timeout-seconds 0` also selects unlimited play. A positive value up to 86400
seconds sets a game deadline. Prefix initialization remains bounded (3600 seconds
per subprocess when launch is unlimited). Other operations require a positive
timeout. The existing core `launch(Duration)` API remains bounded;
`launch_cancellable(None, &AtomicBool)` selects unlimited execution.

The selected game executable defines the session lifetime: when it exits, the
runtime terminates this prefix's remaining Wine helpers with the bound
`wineserver -k` and confirms quiescence with `wineserver -w` before releasing
ownership. Use the game executable directly; a launcher that exits while handing
off to another game process is not supported by this launch route. Initializers
and installers still wait for their Wine children to finish normally.

The CLI handles Ctrl+C, SIGTERM and terminal SIGHUP during managed game launch.
Cancellation and game timeouts reap the direct child and perform prefix-scoped
shutdown. Automatic cleanup allows 30 seconds per subprocess. Stop defaults to
30 seconds and sends its request before waiting for the launch lock; pending
requests also prevent another launch. The marker is cleared only under ownership
after server quiescence. A failed cleanup retains state and returns an error.
Core preserves numeric exit codes; the CLI reports nonzero codes, cancellation
and timeouts as errors. Process/session completion does not verify gameplay.

## Installer experiment

Use a separate installation root for this experiment. If the module documents
an installer profile, create that binding with its required inputs first.
An empty real directory can supply the source for an installer-only experiment.
Set `INSTALLER_ROOT` to that binding. Review any silent installation argument
against the specific installer before use.

```sh
cargo run -- game installation plan --root "${INSTALLER_ROOT:?}" \
  --installer /path/to/setup.exe --installer-arg /quiet
cargo run -- game installation install --root "${INSTALLER_ROOT:?}" \
  --installer /path/to/setup.exe --installer-arg /quiet --timeout-seconds 3600
```

The selected EXE is hashed, copied inside the owned prefix,
rechecked and invoked by its `C:` path; the original is preserved. Install does
not launch a game or rebind the source automatically. Inspect the output, then
explicitly create a game binding from the installed directory. Keep the original
installer experiment. Do not direct an installer at preserved input files.
The installer's own host-path/network behavior still requires review.

## Exact file changes

```sh
cargo run -- game installation replace --root "${ROOT:?}" \
  --target helper.dll --artifact /path/to/reviewed/helper.dll \
  --original-sha256 ORIGINAL_SHA256 --replacement-sha256 REPLACEMENT_SHA256
cargo run -- game installation restore --root "${ROOT:?}" \
  --target helper.dll
```

Supply actual 64-character lowercase hashes. `--original-sha256 absent` adds
a file only when its target is absent. Targets are relative to the staged game;
traversal, absolute/drive paths, symlinks, reserved paths and unknown preimages
are refused. Original and replacement bytes are retained and checked. The change
record is flushed before same-directory activation. Repeating an unchanged
operation is idempotent. Restore accepts only the applied or already restored
content; updater/user changes are preserved and refused. Added files are removed
only when their exact owned postimage remains, retaining the recovery copy.

Interrupted copies can leave partial retained files or pending activation.
Validated retained copies can complete activation; mismatching partial files
remain for manual inspection. Do not erase recovery files to force a retry.
Helper-specific sibling backups and dependency order belong to the module.

## Recovery and legacy routes

An interrupted supervisor or unconfirmed server shutdown leaves a marker that
blocks subsequent mutations. Close the owned game normally, then run:

```sh
cargo run -- game installation recover --root "${ROOT:?}" \
  --timeout-seconds 30
```

Recovery acquires ownership, rechecks inputs and waits for the selected Wine
server before clearing session/stop markers. Use `installation stop` to terminate
this installation's Wine session, including leftovers from an interrupted
supervisor. SIGKILL, host shutdown and runtime failures cannot be caught by the
supervisor; stop/recover is required after such interruptions. Recovery does not
kill unknown processes, reset a prefix or restore saves. A changed engine
requires manual reconciliation.
External Wine tools do not honor PortCellar locks; do not launch them against
this prefix concurrently. Legacy runners and filesystem mutation entry points
refuse managed resources. Existing unmanaged launch routes retain
their limitations; the broader migration contract remains in
[foundation decisions](../architecture/foundation-decisions.md).

Synthetic core/CLI tests use temporary directories and shell fixtures, not
downloaded Wine, games or accounts. They exercise source/save preservation,
planning purity, exact changes, stale-restore refusal, Unicode paths/settings,
typed registry arguments, runtime/payload changes, architecture selection,
two-process contention, signal/stop cleanup and supervisor interruption. They do
not prove a real Wine build's server semantics or game compatibility.
