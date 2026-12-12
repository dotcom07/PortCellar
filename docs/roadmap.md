# From a local experiment to a macOS app

The goal is a free, open-source Mac app. A player selects a game they own,
reviews the required downloads and changes, then launches it again without
an agent, compiler or checkout. A contributor can investigate a game that
has no working profile and share the reviewed result with another Mac user.

The Rust CLI can inspect modules and manage new standalone installations.
[Cellar](../apps/PortCellar/README.md) is a development SwiftUI client for
read-only game discovery and dedicated Windows Steam setup and launch.
Game installation and launch in the app, automatic runtime
delivery, reviewed module updates and the agent protocol remain proposals.
See [current contracts](architecture/foundation-decisions.md#implementation-status)
and the [original migration proposal](architecture/portcellar-plan.md).

## Where changes belong

| Concern | Owner today | When adding another game |
| --- | --- | --- |
| Edition, executable, options, tests, evidence and release notes | [modules](../modules/README.md) | Add a variant for a different build, a profile for a different route. Keep one-off helpers here for review. |
| Store login, update behavior and shared troubleshooting | [components](../components/steam/README.md) | Document the shared behavior once. The runtime implements it. A store ID identifies only a store listing. |
| Engine source changes | [Wine patches](../runtimes/wine/patches/README.md) | Group by affected subsystem. A game records which build it used. Never apply a directory of patches by default. |
| Catalog, inspection, plans, execution and recovery | [core](../crates/portcellar-core/src/) | Add shared mechanisms with synthetic tests when a profile cannot express a real requirement. Keep game names out of shared execution. |
| Command parsing and presentation | [CLI](../crates/portcellar-cli/src/) | Reuse selection and core operations. Keep old game commands as compatibility adapters. |
| Game library and developer tools | [SwiftUI app](../apps/PortCellar/) | Display discovery results from the bundled CLI. Keep installation IDs and profile diagnostics in Settings. |
| Investigation and handoff | [Agent guide](../agents/README.md) | Record the baseline, one change, outcome, limits and next experiment. Share only reviewed material. |

A Wine prefix holds mutable Windows state. One installation owns its prefix
and game copy on the [managed route](runtime/managed-installations.md). A
module is portable data. Two users can choose the same module and still have
different game builds, local paths, saves and test results.

## Two paths through one core

```mermaid
flowchart LR
    UI[Mac app] --> CLI[CLI operations]
    Agent[Optional agent] --> CLI
    CLI --> Core[Rust core]
    Catalog[Reviewed modules] --> Core
    Local[Private installation] --> Core
    Runtime[Versioned runtime] --> Core
    Core --> Plan[Read-only plan]
    Plan -->|Authorized execution| Run[Owned session]
    Run --> Evidence[Private observations]
    Evidence -->|Select and review| Catalog
```

**Known game.** Match the edition, select a profile, check host requirements
and bind the user's files. Show the plan and any required login. A saved
installation should reopen with its captured inputs. A module update must
never silently rewrite that installation.

**Unknown game.** Start with [local analysis and a private draft](../modules/README.md#adding-a-game).
An agent can suggest a profile, compare a baseline with one change and ask
the user to check a specific scene. Keep the draft outside the reviewed
catalog. Promote only the portable profile, reproducible checks and reviewed
evidence. If the game requires unsupported authentication or anti-cheat,
report the blocker. A failed attempt is still useful evidence.

## Delivery order and checks

1. **Prove a portable module.** Reproduce a named scenario on a second Mac
   using only documented inputs. Then add a technically different game
   through the same module contract. Keep game-specific source publication
   gates [with each module](../modules/README.md). Count independent reruns
   and record setup steps that still require the maintainer.
2. **Make a run safe to repeat.** Extend ownership to remaining mutation
   paths before exposing them in a GUI. Test interruption, stale inputs,
   conflicting launches, save reconciliation and recovery. For shared Steam,
   lock by the actual prefix, fingerprint client and helper updates and
   recheck login separately from game rendering.
3. **Give the CLI and app one contract.** Expose the existing catalog and
   managed operations through [versioned results](../agents/README.md#tool-contract-requirements).
   Cover successful and failed operations, progress, cancellation and user
   action. Add a preview before binding creation, which currently writes
   state. Test that a client can reconnect or report recovery after a crash
   without repeating an installer or starting a second session.
4. **Ship a small Mac client.** Extend the library with import and plan views,
   launch/stop controls and a local diagnostic report. The development app
   already consumes versioned discovery JSON from its bundled CLI. Keep the
   foreground supervisor alive until shutdown. Do not parse terminal text
   or duplicate Wine commands in the app. Add a service only if detached
   execution needs a separate lifetime.
5. **Validate distribution.** Version the app with its CLI, each runtime
   and each module independently. Check signing, notarization, relocation,
   licenses, corresponding source and dependency closure on a clean host.
   Test install, launch, update failure, rollback and uninstall with sentinel
   saves. Players should need neither developer tools nor proprietary
   CrossOver components. Measure time to first launch and recovery success.

## Package and data boundaries

The development bundle holds the UI, its matching CLI and app icon.
It still reads modules from the checkout.
Keep versioned runtime payloads separate from per-installation data. Verify
origin, digest, archive paths and dependencies before activation. Record the
architecture of the app, Wine loader, server, graphics components and guest
executable separately. A native Apple Silicon UI alone says nothing about
translation requirements.

Use macOS Application Support for durable installed state and Caches only for
rebuildable files. Keep saves, prefixes, logs, accounts and recovery records
out of module updates. Preserve old artifacts and bindings until the replacement
passes checks and saves have been reconciled. A public report should identify
the scenario, observer, game build, profile, runtime and host, with private
paths and account data removed. Upload requires a separate decision.
