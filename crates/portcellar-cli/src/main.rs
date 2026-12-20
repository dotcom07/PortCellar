use portcellar_core::{
    analyze_game, analyze_local_game, apply_game_runtime_profile, apply_steam_cef_patch,
    apply_steam_session_reset, collect_porting_analysis, collect_steam_client_analysis,
    doctor_report, game_launch_plan, game_runtime_profile_plan, inspect_game_runtime,
    inspect_game_runtime_preflight, isaac_launch_plan, isaac_profile, kill_wine_steam_processes,
    prepare_game_runtime_stage, run_plan, run_plan_detached, run_plan_detached_with_log,
    state_root, system_report, wine_steam_cef_patch_plan_for, wine_steam_configure_plans_for,
    wine_steam_login_plan, wine_steam_login_plan_for, wine_steam_session_reset_plan,
    wine_steam_stop_plan, CompatibilityStatus, EngineKind, GameProfile, GenericGameProfile,
    GenericGameProfileCatalog, LaunchMode, Result, SteamClientAnalysisOptions, SteamIntegration,
};
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

mod analyze_cmd;
mod game_bottle;
mod game_evidence;
mod game_installation;
mod game_installer;
mod game_modules;
mod game_observer;
mod game_steam;
mod game_support;

fn main() {
    if let Err(error) = run(env::args_os().skip(1).collect()) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run(args: Vec<OsString>) -> Result<()> {
    let args = args
        .into_iter()
        .map(|arg| arg.to_string_lossy().to_string())
        .collect::<Vec<_>>();

    match args.as_slice() {
        [cmd] if cmd == "--version" || cmd == "-V" => {
            println!("portcellar {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [] => {
            print_help();
            Ok(())
        }
        [cmd] if cmd == "help" || cmd == "--help" || cmd == "-h" => {
            print_help();
            Ok(())
        }
        [area, cmd, confirm] if area == "steam" && cmd == "setup" && confirm == "--confirm" => {
            let client = portcellar_core::install_windows_steam()?;
            println!("{}", client.display());
            Ok(())
        }
        [area, cmd] if area == "steam" && cmd == "open" => portcellar_core::open_windows_steam(),
        [area, cmd, rest @ ..] if area == "steam" && cmd == "games" => {
            let games = portcellar_core::discover_managed_steam_games(
                &portcellar_core::CellarSpace::open_default(),
            );
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&games)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if games.is_empty() {
                println!("no managed Steam games detected");
            } else {
                for game in games {
                    println!(
                        "{}\t{}\t{}\t{}",
                        game.app_id,
                        game.name,
                        if game.ready { "ready" } else { "pending" },
                        game.install_dir.display()
                    );
                }
            }
            Ok(())
        }
        [area, cmd, app_id] if area == "steam" && cmd == "launch" => {
            portcellar_core::launch_steam_game(app_id)
        }
        [area, cmd, app_id, backend] if area == "steam" && cmd == "set-backend" => {
            portcellar_core::set_steam_game_backend(app_id, Some(backend))?;
            println!("steam app {app_id} backend set to {backend}");
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "steam" && cmd == "libraries" => {
            let drives = portcellar_core::list_steam_libraries(
                &portcellar_core::CellarSpace::open_default(),
            );
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&drives)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if drives.is_empty() {
                println!("no external Steam library drives configured");
            } else {
                for drive in drives {
                    println!(
                        "{}:\\\t{}\t{}",
                        drive.drive,
                        if drive.mounted {
                            "mounted"
                        } else {
                            "unmounted"
                        },
                        drive.path.display()
                    );
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "steam" && cmd == "add-library" => {
            let mut path: Option<String> = None;
            let mut drive: Option<char> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--path" => {
                        i += 1;
                        path = rest.get(i).cloned();
                    }
                    "--drive" => {
                        i += 1;
                        let val = rest.get(i).ok_or_else(|| {
                            portcellar_core::PortCellarError::Message(
                                "--drive requires a single drive letter".into(),
                            )
                        })?;
                        let trimmed = val.trim().trim_end_matches(':');
                        let mut chars = trimmed.chars();
                        let ch =
                            chars
                                .next()
                                .filter(|_| chars.next().is_none())
                                .ok_or_else(|| {
                                    portcellar_core::PortCellarError::Message(format!(
                                        "invalid drive letter: {val}"
                                    ))
                                })?;
                        drive = Some(ch);
                    }
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown steam add-library option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let path = path.ok_or_else(|| {
                portcellar_core::PortCellarError::Message(
                    "steam add-library requires --path DIR".into(),
                )
            })?;
            let added = portcellar_core::add_steam_library(
                &portcellar_core::CellarSpace::open_default(),
                Path::new(&path),
                drive,
            )?;
            println!("mapped {}:\\ -> {}", added.drive, added.path.display());
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "steam" && cmd == "remove-library" => {
            let mut target: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--drive" | "--path" => {
                        i += 1;
                        target = rest.get(i).cloned();
                    }
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown steam remove-library option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let target = target.ok_or_else(|| {
                portcellar_core::PortCellarError::Message(
                    "steam remove-library requires --drive LETTER or --path DIR".into(),
                )
            })?;
            let removed = portcellar_core::remove_steam_library(
                &portcellar_core::CellarSpace::open_default(),
                &target,
            )?;
            println!("unlinked {}:\\ ({})", removed.drive, removed.path.display());
            Ok(())
        }
        [area, cmd] if area == "launcher" && cmd == "list" => {
            for (id, name) in portcellar_core::managed_applications()? {
                println!("{id}\t{name}");
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "launcher" && cmd == "status" => {
            let statuses = portcellar_core::managed_launcher_statuses()?;
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&statuses)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                for st in statuses {
                    println!(
                        "{}\t{}\t{}",
                        st.id,
                        st.name,
                        if st.installed {
                            "installed"
                        } else {
                            "available"
                        }
                    );
                }
            }
            Ok(())
        }
        [area, cmd, id, confirm]
            if area == "launcher" && cmd == "setup" && confirm == "--confirm" =>
        {
            println!("{}", portcellar_core::install_application(id)?.display());
            Ok(())
        }
        [area, cmd, id] if area == "launcher" && cmd == "open" => {
            portcellar_core::open_application(id)
        }
        [area, cmd, id, rest @ ..] if area == "launcher" && cmd == "delete" => {
            if !rest.iter().any(|a| a == "--confirm") {
                return Err(portcellar_core::PortCellarError::Message(
                    "launcher delete requires --confirm".into(),
                ));
            }
            let backup = rest.iter().any(|a| a == "--backup-saves");
            let report = portcellar_core::delete_application(id, backup)?;
            println!("deleted: {}", report.removed_root.display());
            if let Some(save_dir) = report.save_backup {
                println!("saves backed up to: {}", save_dir.display());
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "deps" && cmd == "list" => {
            let deps = portcellar_core::list_dependencies();
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&deps)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                for dep in deps {
                    println!("{}\t{}\t{}", dep.id, dep.name, dep.description);
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "list" => {
            let cellar = portcellar_core::CellarSpace::open_default();
            let bundles = portcellar_core::discover_runtime_bundles(&cellar);
            let graphics = portcellar_core::discover_graphics_layers(&cellar);
            let d3dmetal = portcellar_core::read_local_d3dmetal(&cellar);
            if rest.iter().any(|a| a == "--json") {
                let payload = serde_json::json!({
                    "cellar_root": cellar.root(),
                    "bundles": bundles,
                    "graphics": graphics,
                    "d3dmetal_release": d3dmetal.as_ref().and_then(|b| portcellar_core::d3dmetal_release(b.version.as_deref())),
                    "local_d3dmetal": d3dmetal,
                    "previous_d3dmetal": portcellar_core::read_previous_d3dmetal(&cellar),
                    "host_macos": portcellar_core::host_macos_major(),
                    "runtime_update_available": portcellar_core::runtime_update_available(&cellar),
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                println!("cellar root: {}", cellar.root().display());
                if let Some(app_rt) = &graphics.app_bundled_runtime {
                    println!("app-bundled runtime: {}", app_rt.display());
                }
                if bundles.is_empty() {
                    println!(
                        "runtime bundles: none installed (see ./script/build_runtime.sh --plan)"
                    );
                } else {
                    for b in bundles {
                        println!(
                            "{}\tmsync={}\tdxmt_macdrv={}\tmoltenvk={}\tvkd3d={}\tgstreamer={}\tsdl2={}\tmono={}\tgecko={}\t{}",
                            b.id,
                            b.supports_msync,
                            b.supports_dxmt_macdrv,
                            b.moltenvk.is_some(),
                            b.has_vkd3d,
                            b.gstreamer_plugins.is_some(),
                            b.has_sdl2,
                            b.has_mono,
                            b.has_gecko,
                            b.wine.display()
                        );
                    }
                }
                println!(
                    "graphics layers: dxvk={} dxmt={}",
                    graphics
                        .dxvk_root
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "missing".into()),
                    graphics
                        .dxmt_root
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "missing".into()),
                );
                if let Some(dm) = d3dmetal {
                    let verified = portcellar_core::d3dmetal_release(dm.version.as_deref())
                        .is_some_and(|r| r.rendering_verified);
                    println!(
                        "local D3DMetal linked: {} (version {}, {})",
                        dm.path.display(),
                        dm.version.as_deref().unwrap_or("unknown"),
                        if verified {
                            "rendering verified"
                        } else {
                            "not rendering-verified; Auto will not select it"
                        }
                    );
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "setup" => {
            let mut confirm = false;
            let mut dry_run = false;
            let mut json = false;
            for arg in rest {
                match arg.as_str() {
                    "--confirm" => confirm = true,
                    "--dry-run" => dry_run = true,
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown runtime setup option: {other}"
                        )));
                    }
                }
            }
            let effective_dry_run = dry_run || !confirm;
            let cellar = portcellar_core::CellarSpace::open_default();
            let results = portcellar_core::setup_complete_runtime(&cellar, effective_dry_run)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&results)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                for r in results {
                    println!(
                        "{}\t{}\t{}\t{}\t{}",
                        r.id,
                        r.version,
                        r.license,
                        r.status,
                        r.destination.display()
                    );
                }
                if effective_dry_run {
                    println!(
                        "dry-run only; pass --confirm to download and verify the complete open-source Cellar runtime (Wine + MoltenVK + GStreamer + SDL2 + Mono + Gecko + DXVK + DXMT)"
                    );
                }
            }
            Ok(())
        }
        [area, cmd, out] if area == "runtime" && cmd == "prebuild-shims" => {
            let count = portcellar_core::prebuild_shim_wrappers(Path::new(out))?;
            println!("built {count} shim wrappers in {out}");
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "setup-graphics" => {
            let mut component = String::from("all");
            let mut confirm = false;
            let mut dry_run = false;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--component" => {
                        i += 1;
                        component = rest
                            .get(i)
                            .ok_or_else(|| {
                                portcellar_core::PortCellarError::Message(
                                    "--component requires dxvk, dxmt, or all".into(),
                                )
                            })?
                            .clone();
                    }
                    "--confirm" => confirm = true,
                    "--dry-run" => dry_run = true,
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown runtime setup-graphics option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let effective_dry_run = dry_run || !confirm;
            let cellar = portcellar_core::CellarSpace::open_default();
            let results = portcellar_core::setup_open_source_graphics(
                &cellar,
                &component,
                effective_dry_run,
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&results)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                for r in results {
                    println!(
                        "{}\t{}\t{}\t{}\t{}",
                        r.id,
                        r.version,
                        r.license,
                        r.status,
                        r.destination.display()
                    );
                }
                if effective_dry_run {
                    println!("dry-run only; pass --confirm to download and verify open-source graphics layers");
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "import-d3dmetal" => {
            let mut path: Option<PathBuf> = None;
            let mut confirm = false;
            let mut accept_license = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--path" => {
                        i += 1;
                        path = rest.get(i).map(PathBuf::from);
                    }
                    "--confirm" => confirm = true,
                    "--accept-apple-license" => accept_license = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown runtime import-d3dmetal option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let path = path.ok_or_else(|| {
                portcellar_core::PortCellarError::Message(
                    "runtime import-d3dmetal requires --path DMG_OR_DIR".into(),
                )
            })?;
            if !confirm {
                println!(
                    "dry-run: pass --confirm --accept-apple-license to copy redist/lib from {} into Cellar and link D3DMetal",
                    path.display()
                );
                return Ok(());
            }
            if !accept_license {
                return Err(portcellar_core::PortCellarError::Message(
                    "importing Apple D3DMetal requires --accept-apple-license: read the license shipped with your Game Porting Toolkit download first (see docs/runtime/d3dmetal.md)".into(),
                ));
            }
            let bound = portcellar_core::import_local_d3dmetal(
                &portcellar_core::CellarSpace::open_default(),
                &path,
            )?;
            println!(
                "imported and linked local D3DMetal: {} (version {})",
                bound.path.display(),
                bound.version.as_deref().unwrap_or("unknown")
            );
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "bind-d3dmetal" => {
            let mut path: Option<PathBuf> = None;
            let mut confirm = false;
            let mut accept_license = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--path" => {
                        i += 1;
                        path = rest.get(i).map(PathBuf::from);
                    }
                    "--confirm" => confirm = true,
                    "--accept-apple-license" => accept_license = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown runtime bind-d3dmetal option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let path = path.ok_or_else(|| {
                portcellar_core::PortCellarError::Message(
                    "runtime bind-d3dmetal requires --path DIR".into(),
                )
            })?;
            if !confirm {
                let validated = portcellar_core::validate_local_d3dmetal(&path)?;
                println!(
                    "read-only check passed for {} (D3DMetal version {}); pass --confirm --accept-apple-license to link",
                    validated.path.display(),
                    validated.version.as_deref().unwrap_or("unknown")
                );
                return Ok(());
            }
            if !accept_license {
                return Err(portcellar_core::PortCellarError::Message(
                    "linking Apple D3DMetal requires --accept-apple-license: read the License.pdf shipped with your Game Porting Toolkit download first (see docs/runtime/d3dmetal.md)".into(),
                ));
            }
            let bound = portcellar_core::bind_local_d3dmetal(
                &portcellar_core::CellarSpace::open_default(),
                &path,
            )?;
            println!(
                "linked local D3DMetal: {} (version {})",
                bound.path.display(),
                bound.version.as_deref().unwrap_or("unknown")
            );
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "detect-d3dmetal" => {
            let found = portcellar_core::detect_local_d3dmetal(
                &portcellar_core::CellarSpace::open_default(),
            );
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&found)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if found.is_empty() {
                println!("no Game Porting Toolkit D3DMetal directory found (see docs/runtime/d3dmetal.md)");
            } else {
                for b in found {
                    println!(
                        "{}\t{}",
                        b.version.as_deref().unwrap_or("unknown"),
                        b.path.display()
                    );
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..]
            if area == "runtime" && (cmd == "unbind-d3dmetal" || cmd == "rollback-d3dmetal") =>
        {
            if !rest.iter().any(|a| a == "--confirm") {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "runtime {cmd} changes the D3DMetal link; pass --confirm"
                )));
            }
            let cellar = portcellar_core::CellarSpace::open_default();
            if cmd == "unbind-d3dmetal" {
                match portcellar_core::unbind_local_d3dmetal(&cellar)? {
                    Some(b) => println!(
                        "unlinked local D3DMetal: {} (files left in place; games pinned to it keep their own copy of the path until you change their backend)",
                        b.path.display()
                    ),
                    None => println!("no local D3DMetal was linked"),
                }
            } else {
                let b = portcellar_core::rollback_local_d3dmetal(&cellar)?;
                println!(
                    "rolled back to local D3DMetal: {} (version {})",
                    b.path.display(),
                    b.version.as_deref().unwrap_or("unknown")
                );
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "runtime" && cmd == "patches" => {
            let mut manifest = PathBuf::from("runtimes/cellar-runtime/manifest.toml");
            let mut repo_root = PathBuf::from(".");
            let mut tier = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--manifest" => {
                        i += 1;
                        manifest = PathBuf::from(rest.get(i).ok_or_else(|| {
                            portcellar_core::PortCellarError::Message(
                                "--manifest requires a path".into(),
                            )
                        })?);
                    }
                    "--repo-root" => {
                        i += 1;
                        repo_root = PathBuf::from(rest.get(i).ok_or_else(|| {
                            portcellar_core::PortCellarError::Message(
                                "--repo-root requires a path".into(),
                            )
                        })?);
                    }
                    "--tier" => {
                        i += 1;
                        tier = match rest.get(i).map(String::as_str) {
                            Some("core") => Some(portcellar_core::PatchTier::Core),
                            Some("opt-in") => Some(portcellar_core::PatchTier::OptIn),
                            Some("all") => None,
                            _ => {
                                return Err(portcellar_core::PortCellarError::Message(
                                    "--tier must be core, opt-in, or all".into(),
                                ));
                            }
                        };
                    }
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown runtime patches option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let verified = portcellar_core::verify_wine_patches(&repo_root, &manifest, tier)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&verified)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                for p in verified {
                    println!(
                        "{}\t{:?}\t{}\t{}\tgate={}",
                        p.id,
                        p.tier,
                        p.subsystem,
                        p.target_base,
                        p.env_gate.as_deref().unwrap_or("-")
                    );
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "compat" && cmd == "stats" => {
            let stats = portcellar_core::compat_db_stats()?;
            if rest.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&stats)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                println!(
                    "compat db: {} unique entries (umu-protonfixes={}, pcgamingwiki={}, protondb={}, macos-overrides={}, winetricks-map={})",
                    stats.total_entries,
                    stats.umu_protonfixes_entries,
                    stats.pcgamingwiki_entries,
                    stats.protondb_entries,
                    stats.macos_override_entries,
                    stats.winetricks_native_mappings
                );
                println!(
                    "upstream: {} ({}) @ {}",
                    stats.upstream_repository, stats.upstream_license, stats.upstream_commit
                );
                for (store, count) in stats.store_counts {
                    println!("  {store}: {count}");
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "compat" && cmd == "lookup" => {
            let mut store: Option<String> = None;
            let mut store_id: Option<String> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--steam" => {
                        i += 1;
                        store = Some("steam".into());
                        store_id = rest.get(i).cloned();
                    }
                    "--gog" => {
                        i += 1;
                        store = Some("gog".into());
                        store_id = rest.get(i).cloned();
                    }
                    "--store" => {
                        i += 1;
                        store = rest.get(i).cloned();
                    }
                    "--id" => {
                        i += 1;
                        store_id = rest.get(i).cloned();
                    }
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown compat lookup option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let store = store.ok_or_else(|| {
                portcellar_core::PortCellarError::Message(
                    "compat lookup requires --steam ID, --gog ID, or --store STORE --id ID".into(),
                )
            })?;
            let store_id = store_id.ok_or_else(|| {
                portcellar_core::PortCellarError::Message("compat lookup requires a game ID".into())
            })?;
            let found = portcellar_core::lookup_compat_fix(&store, &store_id)?;
            let caps = portcellar_core::RuntimeGraphicsCapabilities::detect(
                &portcellar_core::CellarSpace::open_default(),
            );
            let decision = found.as_ref().map(|fix| fix.recommend_backend(caps));
            if json {
                let payload = match (&found, &decision) {
                    (Some(fix), Some(dec)) => {
                        let mut val = serde_json::to_value(fix).map_err(|e| {
                            portcellar_core::PortCellarError::Message(e.to_string())
                        })?;
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert(
                                "backend_decision".into(),
                                serde_json::to_value(dec).map_err(|e| {
                                    portcellar_core::PortCellarError::Message(e.to_string())
                                })?,
                            );
                        }
                        val
                    }
                    _ => serde_json::Value::Null,
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if let Some(fix) = found {
                println!("{} ({}/{})", fix.title, fix.store, fix.store_id);
                println!("  sources: {}", fix.sources.join(", "));
                if let Some(dec) = &decision {
                    println!(
                        "  [Auto Backend Decision] {:?} ({}) — {}",
                        dec.backend, dec.evidence_tier, dec.reason
                    );
                }
                if let Some(mac) = &fix.portcellar_macos {
                    println!("  [PortCellar macOS ({})]", mac.authority);
                    if let Some(m) = &mac.module_id {
                        println!("    first-party module: modules/{m}");
                    }
                    if let Some(b) = &mac.recommended_backend {
                        println!("    preferred backend: {b}");
                    }
                    if let Some(n) = &mac.notes {
                        println!("    note: {n}");
                    }
                }
                println!("  [External Reference — not verified macOS playability]");
                if let Some(pcgw) = &fix.external_reference.pcgamingwiki {
                    if !pcgw.engines.is_empty() {
                        println!("    PCGamingWiki engine: {}", pcgw.engines.join(", "));
                    }
                    if !pcgw.graphics_apis.is_empty() {
                        println!(
                            "    PCGamingWiki graphics APIs: {}",
                            pcgw.graphics_apis.join(", ")
                        );
                    }
                    if !pcgw.save_paths.is_empty() {
                        println!(
                            "    PCGamingWiki save paths: {}",
                            pcgw.save_paths.join(" | ")
                        );
                    }
                    if !pcgw.config_paths.is_empty() {
                        println!(
                            "    PCGamingWiki config paths: {}",
                            pcgw.config_paths.join(" | ")
                        );
                    }
                    if !pcgw.launch_args.is_empty() {
                        println!(
                            "    PCGamingWiki launch flags: {}",
                            pcgw.launch_args.join(" ")
                        );
                    }
                    println!(
                        "    PCGamingWiki page: {} (rev {})",
                        pcgw.page_url, pcgw.revision_id
                    );
                }
                if let Some(pdb) = &fix.external_reference.protondb {
                    println!(
                        "    ProtonDB (Linux/Proton only): tier={} confidence={} score={:.2} reports={} ({})",
                        pdb.tier, pdb.confidence, pdb.score, pdb.total_reports, pdb.url
                    );
                }
                if !fix.dependencies.is_empty() {
                    println!("    native dependencies: {}", fix.dependencies.join(", "));
                }
                if !fix.unmapped_verbs.is_empty() {
                    println!(
                        "    winetricks verbs (opt-in): {}",
                        fix.unmapped_verbs.join(", ")
                    );
                }
                if let Some(ov) = fix.dll_overrides_string() {
                    println!("    WINEDLLOVERRIDES: {ov}");
                }
                if !fix.env.is_empty() {
                    let pairs: Vec<String> =
                        fix.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    println!("    env: {}", pairs.join(" "));
                }
                if !fix.args_append.is_empty() {
                    println!("    launch args: {}", fix.args_append.join(" "));
                }
                if let Some(url) = &fix.source_url {
                    println!("    umu-protonfixes source: {url}");
                }
            } else {
                println!("no compatibility DB entry for {store}/{store_id}");
            }
            Ok(())
        }
        [area, cmd, query, rest @ ..] if area == "compat" && cmd == "search" => {
            let mut limit = 20usize;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--limit" => {
                        i += 1;
                        limit = rest.get(i).and_then(|s| s.parse().ok()).ok_or_else(|| {
                            portcellar_core::PortCellarError::Message(
                                "--limit requires a positive integer".into(),
                            )
                        })?;
                    }
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown compat search option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let hits = portcellar_core::search_compat_db(query, limit)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&hits)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if hits.is_empty() {
                println!("no compatibility DB matches for '{query}'");
            } else {
                for fix in hits {
                    println!(
                        "{}/{}\t{}\t[{}]",
                        fix.store,
                        fix.store_id,
                        fix.title,
                        fix.sources.join(",")
                    );
                }
            }
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "gog" && cmd == "inspect" => {
            let mut root: Option<PathBuf> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--root" => {
                        i += 1;
                        root = rest.get(i).map(PathBuf::from);
                    }
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown gog inspect option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let root = root
                .unwrap_or_else(|| portcellar_core::CellarSpace::open_default().gog_library_dir());
            let games = portcellar_core::discover_gog_games(&root)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&games)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if games.is_empty() {
                println!("no GOG games found in {}", root.display());
            } else {
                for g in games {
                    println!(
                        "{}\t{}\t{}",
                        g.game_id,
                        g.name,
                        g.primary_exe
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "-".into())
                    );
                }
            }
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "update" => {
            let mut options = portcellar_core::UpdateOptions::default();
            let mut confirm = false;
            let mut stage_only = false;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--check" => {
                        confirm = false;
                        stage_only = false;
                    }
                    "--confirm" => confirm = true,
                    "--stage" => stage_only = true,
                    "--stable-only" => options.include_prereleases = false,
                    "--include-prereleases" => options.include_prereleases = true,
                    "--force" => options.force = true,
                    "--variant" => {
                        i += 1;
                        options.variant = rest.get(i).cloned();
                    }
                    "--app-path" => {
                        i += 1;
                        options.app_path = rest.get(i).map(PathBuf::from);
                    }
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown update option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let cellar = portcellar_core::CellarSpace::open_default();
            if stage_only {
                let staged = portcellar_core::stage_update(&cellar, &options)?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&staged).map_err(|e| {
                            portcellar_core::PortCellarError::Message(e.to_string())
                        })?
                    );
                } else {
                    println!(
                        "staged {} ({}) at {} -> {}",
                        staged.check.latest_tag,
                        staged.check.variant,
                        staged.staged_app.display(),
                        staged.target_app.display()
                    );
                }
                return Ok(());
            }
            if !confirm {
                let check = portcellar_core::check_for_updates(&options)?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&check).map_err(|e| {
                            portcellar_core::PortCellarError::Message(e.to_string())
                        })?
                    );
                } else if check.update_available {
                    println!(
                        "update available: {} -> {} ({}, {})",
                        check.current_version, check.latest_tag, check.variant, check.release_url
                    );
                    if check.in_place_supported {
                        println!(
                            "run `portcellar update --confirm` to download, verify, and install"
                        );
                    } else {
                        println!("run `curl -fsSL https://raw.githubusercontent.com/dotcom07/PortCellar/main/script/install.sh | bash` to update");
                    }
                } else {
                    println!(
                        "PortCellar {} is up to date (latest: {})",
                        check.current_version, check.latest_tag
                    );
                }
                return Ok(());
            }
            let report = portcellar_core::execute_update(&cellar, &options)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else if report.status == "up-to-date" {
                println!(
                    "PortCellar {} is already up to date (latest: {})",
                    report.previous_version, report.tag
                );
            } else {
                println!(
                    "updated PortCellar {} -> {} ({}) at {}",
                    report.previous_version,
                    report.updated_version,
                    report.variant,
                    report
                        .target_app
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "-".into())
                );
            }
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "uninstall" => {
            let mut keep_saves = true;
            let mut remove_app = false;
            let mut app_path: Option<PathBuf> = None;
            let mut confirm = false;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--keep-saves" => keep_saves = true,
                    "--delete-saves" => keep_saves = false,
                    "--remove-app" => remove_app = true,
                    "--app-path" => {
                        i += 1;
                        app_path = rest.get(i).map(PathBuf::from);
                    }
                    "--confirm" => confirm = true,
                    "--json" => json = true,
                    other => {
                        return Err(portcellar_core::PortCellarError::Message(format!(
                            "unknown uninstall option: {other}"
                        )));
                    }
                }
                i += 1;
            }
            let cellar = portcellar_core::CellarSpace::open_default();
            let options = portcellar_core::UninstallOptions {
                keep_saves,
                remove_app,
                app_path,
            };
            if !confirm {
                let plan = portcellar_core::plan_uninstall(&cellar, &options);
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&plan).map_err(|e| {
                            portcellar_core::PortCellarError::Message(e.to_string())
                        })?
                    );
                } else {
                    for t in &plan.targets {
                        println!("{}\t{}\t{}", t.kind, t.bytes, t.path.display());
                    }
                    for p in &plan.preserved {
                        println!("preserve\t0\t{}", p.display());
                    }
                    println!(
                        "dry-run: {} bytes across {} targets; pass --confirm to delete",
                        plan.total_bytes,
                        plan.targets.len()
                    );
                }
                return Ok(());
            }
            let report = portcellar_core::execute_uninstall(&cellar, &options)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| portcellar_core::PortCellarError::Message(e.to_string()))?
                );
            } else {
                println!(
                    "removed {} paths ({} bytes freed, {} sessions stopped)",
                    report.removed.len(),
                    report.freed_bytes,
                    report.stopped_sessions
                );
                for p in &report.preserved {
                    println!("preserved: {}", p.display());
                }
            }
            Ok(())
        }
        [cmd] if cmd == "doctor" => {
            print_doctor(&system_report()?);
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "analyze" && cmd == "collect" => analyze_collect(rest),
        [area, cmd, rest @ ..] if area == "analyze" && cmd == "local" => analyze_local(rest),
        [area, cmd, rest @ ..] if area == "analyze" && cmd == "steam-client" => {
            analyze_steam_client(rest)
        }
        [area, cmd, rest @ ..] if area == "analyze" => analyze_cmd::dispatch(cmd, rest),
        [area, cmd] if area == "isaac" && cmd == "doctor" => {
            print_isaac_doctor();
            Ok(())
        }
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "configure-wine" => {
            configure_wine(rest)
        }
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "run" => isaac_run(rest),
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "play" => isaac_play(rest),
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "launch" => launch(rest),
        [area, cmd, rest @ ..] if area == "game" && cmd == "profiles" => game_profiles(rest),
        [area, cmd, rest @ ..] if area == "game" && cmd == "discover" => {
            game_modules::discover(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "installation" => {
            game_installation::installation(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && (cmd == "modules" || cmd == "module") => {
            game_modules::inspect(rest, cmd == "module")
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "evidence" => {
            game_evidence::evidence(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "mutation-plan" => {
            game_bottle::mutation_plan(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "mutation" => {
            game_bottle::mutation(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "rollback-plan" => {
            game_bottle::rollback_plan(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "rollback" => {
            game_bottle::rollback(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "install-plan" => {
            game_installer::install_plan(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "install" => {
            game_installer::install(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "steam-install" => {
            game_steam::install(rest)
        }
        [area, cmd, rest @ ..] if area == "game" && cmd == "launch" => game_launch(rest),
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "steam-login" => steam_login(rest),
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "steam-stop" => steam_stop(rest),
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "steam-reset-session" => {
            steam_reset_session(rest)
        }
        [area, cmd, rest @ ..] if area == "isaac" && cmd == "steam-patch-cef" => {
            steam_patch_cef(rest)
        }
        [cmd] if cmd == "engines" => {
            print_engines_from_report(&system_report()?);
            Ok(())
        }
        _ => {
            print_help();
            Err(portcellar_core::PortCellarError::Message(
                "unknown command".to_string(),
            ))
        }
    }
}

fn print_help() {
    println!("portcellar runtime CLI");
    println!();
    println!("Commands:");
    println!("  portcellar doctor");
    println!("  portcellar engines");
    println!("  portcellar analyze collect --app-id APPID");
    println!(
        "  portcellar analyze local --path DIR [--name NAME] [--app-id APPID] [--exe RELATIVE.EXE]"
    );
    println!(
        "  portcellar analyze steam-client [--probe] [--probe-seconds N] [--stop-after] [--legacy-login]"
    );
    println!(
        "  portcellar analyze pe --file PATH [--rva HEX] [--disasm-bytes N] [--strings] [--json]"
    );
    println!("  portcellar analyze dir --path DIR [--exe REL] [--app-id ID] [--strings] [--scaffold-module DIR] [--json]");
    println!("  portcellar analyze disasm --file PATH --rva HEX [--bytes N] [--json]");
    println!("  portcellar analyze crash --log PATH [--game-dir DIR] [--json]");
    println!("  portcellar analyze dump --file PATH [--game-dir DIR] [--json]");
    println!("  portcellar analyze trace --root DIR [--channels LIST] [--timeout-seconds N] [--capture-window] [--confirm] [--json]");
    println!("  portcellar analyze matrix --root DIR [--backends LIST] [--timeout-seconds N] [--capture-window] [--confirm] [--json]");
    println!("  portcellar isaac doctor");
    println!("  portcellar isaac configure-wine [--dry-run]");
    println!("  portcellar isaac play [run options]");
    println!(
        "  portcellar isaac run [--dry-run] [--legacy-login] [--capture-wine-log] [--login-timeout-seconds N] [--launch-timeout-seconds N] [--stable-seconds N]"
    );
    println!(
        "  portcellar isaac steam-login [--dry-run] [--detach] [--wait] [--legacy-login] [--timeout-seconds N]"
    );
    println!("  portcellar isaac steam-stop [--dry-run]");
    println!("  portcellar isaac steam-reset-session [--dry-run]");
    println!("  portcellar isaac steam-patch-cef [--dry-run]");
    println!(
        "  portcellar isaac launch [--mode steam|native|direct|wine-steam|wine-direct] [--dry-run] [--detach] [--wait] [--wait-login] [--legacy-login] [--capture-wine-log] [--login-timeout-seconds N] [--launch-timeout-seconds N] [--stable-seconds N]"
    );
    println!("  portcellar steam setup --confirm");
    println!("  portcellar steam open");
    println!("  portcellar steam games [--json]");
    println!("  portcellar steam launch APPID");
    println!("  portcellar launcher list");
    println!("  portcellar steam libraries [--json]");
    println!("  portcellar steam add-library --path DIR [--drive LETTER]");
    println!("  portcellar steam remove-library (--drive LETTER | --path DIR)");
    println!("  portcellar launcher status [--json]");
    println!("  portcellar launcher setup ID --confirm");
    println!("  portcellar launcher open ID");
    println!("  portcellar launcher delete ID [--backup-saves] --confirm");
    println!("  portcellar deps list [--json]");
    println!("  portcellar runtime list [--json]");
    println!("  portcellar runtime patches [--manifest PATH] [--tier core|opt-in|all] [--json]");
    println!(
        "  portcellar runtime import-d3dmetal --path DMG_OR_DIR [--confirm --accept-apple-license]"
    );
    println!("  portcellar runtime bind-d3dmetal --path DIR [--confirm --accept-apple-license]");
    println!("  portcellar runtime detect-d3dmetal [--json]");
    println!("  portcellar runtime prebuild-shims <dir>");
    println!("  portcellar runtime unbind-d3dmetal --confirm");
    println!("  portcellar runtime rollback-d3dmetal --confirm");
    println!("  portcellar update [--check|--stage|--confirm] [--variant all-in-one|lite] [--app-path PATH] [--stable-only] [--force] [--json]");
    println!("  portcellar uninstall [--keep-saves|--delete-saves] [--remove-app] [--app-path PATH] [--confirm] [--json]");
    println!("  portcellar gog inspect [--root DIR] [--json]");
    println!("  portcellar game discover [--skip-linked | --root DIR | --modules DIR]");
    println!("  portcellar game profiles [--root PATH]");
    println!("  portcellar game installation create --root DIR --id ID --module MODULE --variant VARIANT --profile PROFILE --source-root DIR --wine FILE [--module-root DIR] [--dxmt-root DIR]");
    println!("  portcellar game installation create-generic --root DIR --id ID --name NAME --exe REL.EXE --source-root DIR --wine FILE [--backend auto|dxmt|dxvk|vkd3d|d3dmetal|wined3d] [--dxmt-root DIR] [--dxvk-root DIR] [--d3dmetal-root DIR] [--move-source]");
    println!("  portcellar game installation set-backend --root DIR --backend BACKEND [--dxmt-root DIR] [--dxvk-root DIR] [--d3dmetal-root DIR]");
    println!(
        "  portcellar game installation set-env --root DIR --key KEY (--value VALUE | --unset)"
    );
    println!(
        "  portcellar game installation set-dll-overrides --root DIR (--value VALUE | --unset)"
    );
    println!("  portcellar game installation set-exe --root DIR --exe REL.EXE");
    println!("  portcellar game installation info --root DIR [--json]");
    println!(
        "  portcellar game installation provision --root DIR --dep ID [--dry-run | --confirm]"
    );
    println!("  portcellar game installation install-detect --root DIR --installer EXE [--installer-arg VALUE] [--timeout-seconds N]");
    println!("  portcellar game installation delete --root DIR [--backup-saves] --confirm [--timeout-seconds N]");
    println!(
        "  portcellar game installation plan --root DIR [--installer EXE] [--installer-arg VALUE]"
    );
    println!("  portcellar game installation prepare --root DIR");
    println!("  portcellar game installation launch --root DIR [--timeout-seconds N] (default unlimited; 0 also means unlimited)");
    println!("  portcellar game installation stop|recover --root DIR [--timeout-seconds N]");
    println!("  portcellar game installation install --root DIR --installer EXE [--installer-arg VALUE] [--timeout-seconds N]");
    println!("  portcellar game installation replace --root DIR --target RELATIVE --artifact FILE --original-sha256 HASH|absent --replacement-sha256 HASH");
    println!("  portcellar game installation restore --root DIR --target RELATIVE");
    println!("  portcellar game modules [--root PATH]");
    println!("  portcellar game module [--root PATH] --id MODULE");
    println!("  portcellar game evidence [--app-id APPID] [--root PATH]");
    println!(
        "  portcellar game mutation-plan [--from-profile PATH | --from-catalog APPID] --snapshot-id ID [--profile-root PATH]"
    );
    println!(
        "  portcellar game mutation [--from-profile PATH | --from-catalog APPID] --snapshot-id ID --confirm [--profile-root PATH]"
    );
    println!(
        "  portcellar game rollback-plan [--from-profile PATH | --from-catalog APPID] --snapshot-id ID [--profile-root PATH]"
    );
    println!(
        "  portcellar game rollback [--from-profile PATH | --from-catalog APPID] --snapshot-id ID --confirm [--profile-root PATH]"
    );
    println!(
        "  portcellar game install-plan [--from-profile PATH | --from-catalog APPID] --installer PATH [--installer-arg VALUE] [--profile-root PATH]"
    );
    println!(
        "  portcellar game install [--from-profile PATH | --from-catalog APPID] --installer PATH [--installer-arg VALUE] --snapshot-id ID --confirm [--profile-root PATH]"
    );
    println!(
        "  portcellar game steam-install --app-id APPID [--name NAME] [--dry-run] [--confirm]"
    );
    println!(
        "  portcellar game launch [--from-catalog APPID --profile-root PATH | --from-profile PATH | --from-analysis APPID | --app-id APPID --name NAME --exe GAME.EXE] [--launch-arg VALUE] [--install-dir DIR] [--wine-engine PATH] [--no-steam --windows-path C:\\Games\\Example] [--mode wine-steam|wine-direct|steam|native|direct] [--dry-run] [--detach] [--wait] [--wait-login] [--legacy-login] [--capture-wine-log] [--login-timeout-seconds N] [--launch-timeout-seconds N] [--stable-seconds N]"
    );
}

fn game_profiles(args: &[String]) -> Result<()> {
    let mut root = default_profile_catalog_root();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--root" => {
                index += 1;
                root = PathBuf::from(args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message("--root requires a path".to_string())
                })?);
            }
            value if value.starts_with("--root=") => {
                root = PathBuf::from(value.trim_start_matches("--root="));
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown game profiles option: {value}"
                )));
            }
        }
        index += 1;
    }

    let catalog = GenericGameProfileCatalog::load(&root)?;
    println!("profile catalog: {}", catalog.root().display());
    if catalog.entries().is_empty() {
        println!("no profiles found");
        return Ok(());
    }
    for entry in catalog.entries() {
        println!(
            "{}\t{}\t{}\t{}",
            entry.app_id(),
            entry.name(),
            entry.profile().runtime_profile_version(),
            entry.path().display()
        );
    }
    Ok(())
}

pub(crate) fn default_profile_catalog_root() -> PathBuf {
    env::var_os("PORTCELLAR_PROFILE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| state_root().join("profiles"))
}

fn analyze_collect(args: &[String]) -> Result<()> {
    let mut app_id = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--app-id" => {
                index += 1;
                app_id = args.get(index).cloned();
            }
            value if value.starts_with("--app-id=") => {
                app_id = Some(value.trim_start_matches("--app-id=").to_string());
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown analyze collect option: {value}"
                )));
            }
        }
        index += 1;
    }

    let app_id = app_id.ok_or_else(|| {
        portcellar_core::PortCellarError::Message(
            "analyze collect requires --app-id APPID".to_string(),
        )
    })?;
    let artifacts = collect_porting_analysis(&app_id)?;

    println!("Porting analysis collected");
    println!("  root: {}", artifacts.root.display());
    println!("  report: {}", artifacts.report_path.display());
    println!(
        "  profile draft: {}",
        artifacts.profile_draft_path.display()
    );
    if let Some(profile_path) = artifacts.profile_path {
        println!("  profile: {}", profile_path.display());
    }
    println!("  reproduce: {}", artifacts.reproduce_path.display());
    println!("  raw doctor: {}", artifacts.raw_doctor_path.display());
    println!("  experiment: {}", artifacts.experiment_path.display());

    Ok(())
}

fn analyze_local(args: &[String]) -> Result<()> {
    let mut path = None;
    let mut name = None;
    let mut app_id = None;
    let mut executable = None;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--path" => {
                index += 1;
                path = args.get(index).map(PathBuf::from);
            }
            value if value.starts_with("--path=") => {
                path = Some(PathBuf::from(value.trim_start_matches("--path=")));
            }
            "--name" => {
                index += 1;
                name = args.get(index).cloned();
            }
            value if value.starts_with("--name=") => {
                name = Some(value.trim_start_matches("--name=").to_string());
            }
            "--app-id" => {
                index += 1;
                app_id = args.get(index).cloned();
            }
            value if value.starts_with("--app-id=") => {
                app_id = Some(value.trim_start_matches("--app-id=").to_string());
            }
            "--exe" => {
                index += 1;
                executable = args.get(index).cloned();
            }
            value if value.starts_with("--exe=") => {
                executable = Some(value.trim_start_matches("--exe=").to_string());
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown analyze local option: {value}"
                )));
            }
        }
        index += 1;
    }

    let path = path.ok_or_else(|| {
        portcellar_core::PortCellarError::Message("analyze local requires --path DIR".to_string())
    })?;
    let analysis = analyze_local_game(
        &path,
        name.as_deref(),
        app_id.as_deref(),
        executable.as_deref(),
    )?;
    let artifacts = portcellar_core::write_local_game_analysis_artifacts(&analysis)?;

    println!("Local game analysis collected");
    println!("  name: {}", analysis.name);
    println!("  root: {}", analysis.root.display());
    println!("  app id: {}", analysis.app_id);
    println!(
        "  selected executable: {}",
        analysis
            .selected_exe
            .as_ref()
            .map(|candidate| candidate.relative_path.as_str())
            .unwrap_or("none")
    );
    for candidate in &analysis.exe_candidates {
        let selected = analysis
            .selected_exe
            .as_ref()
            .map(|value| value.relative_path == candidate.relative_path)
            .unwrap_or(false);
        println!(
            "  candidate{}: {} score={} layers={}",
            if selected { " (selected)" } else { "" },
            candidate.relative_path,
            candidate.score,
            candidate
                .pe
                .as_ref()
                .map(|pe| pe.detected_layers.join(","))
                .unwrap_or_else(|| "unknown".to_string())
        );
    }
    for item in &analysis.review_items {
        println!("  review: {item}");
    }
    println!("  report: {}", artifacts.report_path.display());
    println!("  profile: {}", artifacts.profile_path.display());
    println!("  reproduce: {}", artifacts.reproduce_path.display());

    Ok(())
}

fn analyze_steam_client(args: &[String]) -> Result<()> {
    let mut options = SteamClientAnalysisOptions::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--probe" => {
                options.probe = true;
            }
            "--stop-after" => {
                options.stop_after = true;
            }
            "--legacy-login" => {
                options.legacy_login = true;
            }
            "--probe-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--probe-seconds requires a numeric value".to_string(),
                    )
                })?;
                options.probe_seconds = parse_u64(value, "--probe-seconds")?;
            }
            value if value.starts_with("--probe-seconds=") => {
                options.probe_seconds = parse_u64(
                    value.trim_start_matches("--probe-seconds="),
                    "--probe-seconds",
                )?;
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown analyze steam-client option: {value}"
                )));
            }
        }
        index += 1;
    }

    let artifacts = collect_steam_client_analysis(options)?;

    println!("Steam client analysis collected");
    println!("  root: {}", artifacts.root.display());
    println!("  report: {}", artifacts.report_path.display());
    println!(
        "  process before: {}",
        artifacts.raw_process_before_path.display()
    );
    println!(
        "  process after: {}",
        artifacts.raw_process_after_path.display()
    );
    println!("  probe log: {}", artifacts.raw_probe_log_path.display());
    println!("  experiment: {}", artifacts.experiment_path.display());

    Ok(())
}

fn print_doctor(report: &portcellar_core::DoctorReport) {
    println!("Host");
    println!("  native arch: {}", report.host.native_arch);
    println!(
        "  translated: {}",
        report
            .host
            .translated
            .map(|value| value.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    );
    println!(
        "  Rosetta x86_64: {}",
        pass_fail(report.host.rosetta_x86_64)
    );
    println!();

    println!("Steam");
    println!(
        "  root: {}",
        report
            .steam
            .root
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!("  running: {}", pass_fail(report.steam.running));
    println!("  libraries:");
    for library in &report.steam.libraries {
        println!("    - {}", library.display());
    }
    println!();

    println!("Wine Steam");
    println!("  prefix: {}", report.wine_steam.prefix.display());
    println!(
        "  wine: {}",
        report
            .wine_steam
            .wine
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!(
        "  wine version: {}",
        report
            .wine_steam
            .wine_version
            .as_deref()
            .unwrap_or("unknown")
    );
    println!(
        "  Windows version: {}",
        report
            .wine_steam
            .windows_version
            .as_deref()
            .unwrap_or("default")
    );
    println!(
        "  DXMT root: {}",
        report
            .wine_steam
            .dxmt_root
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!(
        "  Steam exe: {}",
        report
            .wine_steam
            .steam_exe
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!("  running: {}", pass_fail(report.wine_steam.running));
    for issue in &report.wine_steam.readiness_issues {
        println!("    - {issue}");
    }
    println!(
        "  logged in: {}",
        report
            .wine_steam
            .logged_in
            .map(|value| if value { "likely" } else { "no" })
            .unwrap_or("unknown")
    );
    println!(
        "  active session: {}",
        report
            .wine_steam
            .active_session
            .map(|value| if value { "yes" } else { "no" })
            .unwrap_or("unknown")
    );
    println!(
        "  cached credentials: {}",
        report
            .wine_steam
            .cached_credentials
            .map(|value| if value { "present" } else { "missing" })
            .unwrap_or("unknown")
    );
    println!(
        "  login status: {}",
        report
            .wine_steam
            .login_status
            .as_deref()
            .unwrap_or("unknown")
    );
    println!(
        "  connection status: {}",
        report
            .wine_steam
            .connection_status
            .as_deref()
            .unwrap_or("unknown")
    );
    println!(
        "  CEF status: {}",
        report.wine_steam.cef_status.as_deref().unwrap_or("unknown")
    );
    println!(
        "  macOS window status: {}",
        report
            .wine_steam
            .mac_window_status
            .as_deref()
            .unwrap_or("unknown")
    );
    println!(
        "  virtual desktop: {}",
        report
            .wine_steam
            .virtual_desktop
            .as_deref()
            .unwrap_or("disabled")
    );
    println!(
        "  macdrv AllowImmovableWindows: {}",
        report
            .wine_steam
            .mac_driver
            .allow_immovable_windows
            .as_deref()
            .unwrap_or("default")
    );
    println!(
        "  macdrv RetinaMode: {}",
        report
            .wine_steam
            .mac_driver
            .retina_mode
            .as_deref()
            .unwrap_or("default")
    );
    println!();
    print_engines_from_report(report);
}

fn print_isaac_doctor() {
    let report = doctor_report();
    print_doctor(&report);
    println!();
    println!("Isaac");
    if let Some(isaac) = &report.game {
        println!("  app id: {}", isaac.app_id);
        println!("  name: {}", isaac.name);
        println!(
            "  build id: {}",
            isaac.build_id.as_deref().unwrap_or("<unknown>")
        );
        println!("  manifest: {}", isaac.manifest_path.display());
        println!("  install dir: {}", isaac.install_dir.display());
        println!(
            "  app bundle: {}",
            isaac
                .app_bundle
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "<not found>".to_string())
        );
        println!(
            "  executable: {}",
            isaac
                .executable
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "<not found>".to_string())
        );
        println!(
            "  executable kind: {}",
            isaac
                .executable_kind
                .as_deref()
                .unwrap_or("<not inspected>")
        );
        println!(
            "  steam_appid.txt: {}",
            isaac.steam_appid_txt.as_deref().unwrap_or("<missing>")
        );
    } else {
        println!("  not installed in detected Steam libraries");
    }
    println!();
    println!(
        "  Isaac process: {}",
        pass_fail(report.wine_steam.game_running)
    );
    println!(
        "  launch ready after login: {}",
        pass_fail(report.wine_steam.launch_ready_after_login)
    );
    println!(
        "  Isaac manifest: {}",
        report
            .wine_steam
            .game_manifest
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!(
        "  Isaac install dir: {}",
        report
            .wine_steam
            .game_install_dir
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!(
        "  Isaac executable: {}",
        report
            .wine_steam
            .game_executable
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<not found>".to_string())
    );
    println!();

    println!("Latest Isaac crash");
    if let Some(crash) = &report.latest_crash {
        println!("  report: {}", crash.path.display());
        println!(
            "  translated: {}",
            crash
                .translated
                .map(|value| value.to_string())
                .unwrap_or_else(|| "unknown".to_string())
        );
        println!("  cpu: {}", crash.cpu_type.as_deref().unwrap_or("unknown"));
        println!(
            "  exception: {}",
            crash.exception.as_deref().unwrap_or("<not found>")
        );
        println!(
            "  termination: {}",
            crash.termination.as_deref().unwrap_or("<not found>")
        );
        if !crash.suspect_symbols.is_empty() {
            println!("  suspect symbols: {}", crash.suspect_symbols.join(", "));
        }
        if !crash.suspect_images.is_empty() {
            println!("  suspect images: {}", crash.suspect_images.join(", "));
        }
        if let Some(diagnosis) = &crash.diagnosis {
            println!("  diagnosis: {diagnosis}");
        }
    } else {
        println!("  no local Isaac crash reports found");
    }

    match isaac_launch_plan(LaunchMode::WineSteam).or_else(|_| isaac_launch_plan(LaunchMode::Steam))
    {
        Ok(plan) => println!("\nRecommended launch: {}", plan.display()),
        Err(error) => println!("\nRecommended launch unavailable: {error}"),
    }
}

fn print_engines_from_report(report: &portcellar_core::DoctorReport) {
    println!("Engines");
    for engine in &report.engines {
        let kind = match engine.kind {
            EngineKind::NativeSteam => "native-steam",
            EngineKind::NativeApp => "native-app",
            EngineKind::CrossOver => "crossover",
            EngineKind::Wine => "wine",
            EngineKind::GamePortingToolkit => "gptk",
        };
        println!(
            "  [{}] {} ({})",
            pass_fail(engine.available),
            engine.name,
            kind
        );
        println!("      path: {}", engine.path.display());
        if let Some(version) = &engine.version {
            println!("      version: {version}");
        }
        if let Some(detail) = &engine.detail {
            println!("      detail: {detail}");
        }
        if !engine.components.is_empty() {
            let components = engine
                .components
                .iter()
                .map(|component| format!("{component:?}"))
                .collect::<Vec<_>>()
                .join(", ");
            println!("      runtime components: {components}");
        }
        if !engine.backend_candidates.is_empty() {
            let backends = engine
                .backend_candidates
                .iter()
                .map(|backend| format!("{backend:?}"))
                .collect::<Vec<_>>()
                .join(", ");
            println!("      backend candidates: {backends}");
        }
        if !engine.backend_matrix.is_empty() {
            let matrix = engine
                .backend_matrix
                .iter()
                .filter(|entry| entry.status != CompatibilityStatus::Unsupported)
                .map(|entry| {
                    format!(
                        "{:?}={}",
                        entry.backend,
                        compatibility_status_label(entry.status)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            println!("      compatibility matrix: {matrix}");
        }
    }
}

fn compatibility_status_label(status: CompatibilityStatus) -> &'static str {
    match status {
        CompatibilityStatus::Verified => "verified",
        CompatibilityStatus::Candidate => "candidate",
        CompatibilityStatus::ExternalDependency => "external-dependency",
        CompatibilityStatus::Unsupported => "unsupported",
    }
}

fn launch(args: &[String]) -> Result<()> {
    let mut mode = LaunchMode::Steam;
    let mut dry_run = false;
    let mut detach = false;
    let mut wait = false;
    let mut wait_login = false;
    let mut legacy_login = false;
    let mut capture_wine_log = false;
    let mut login_timeout = Duration::from_secs(600);
    let mut launch_timeout = Duration::from_secs(90);
    let mut stable_duration = Duration::from_secs(10);
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--dry-run" => dry_run = true,
            "--detach" => detach = true,
            "--wait" => wait = true,
            "--wait-login" => wait_login = true,
            "--legacy-login" => legacy_login = true,
            "--capture-wine-log" => capture_wine_log = true,
            "--login-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--login-timeout-seconds requires a number".to_string(),
                    )
                })?;
                login_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--login-timeout-seconds=") => {
                login_timeout =
                    parse_timeout(value.trim_start_matches("--login-timeout-seconds="))?;
            }
            "--launch-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--launch-timeout-seconds requires a number".to_string(),
                    )
                })?;
                launch_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--launch-timeout-seconds=") => {
                launch_timeout =
                    parse_timeout(value.trim_start_matches("--launch-timeout-seconds="))?;
            }
            "--stable-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--stable-seconds requires a number".to_string(),
                    )
                })?;
                stable_duration = parse_timeout(value)?;
            }
            value if value.starts_with("--stable-seconds=") => {
                stable_duration = parse_timeout(value.trim_start_matches("--stable-seconds="))?;
            }
            "--mode" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--mode requires steam, native, direct, wine-steam, or wine-direct"
                            .to_string(),
                    )
                })?;
                mode = parse_mode(value)?;
            }
            value if value.starts_with("--mode=") => {
                mode = parse_mode(value.trim_start_matches("--mode="))?;
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown launch option: {value}"
                )));
            }
        }
        index += 1;
    }

    if wait && !matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        return Err(portcellar_core::PortCellarError::Message(
            "--wait is only supported with --mode wine-steam or wine-direct".to_string(),
        ));
    }
    if wait_login && mode != LaunchMode::WineSteam {
        return Err(portcellar_core::PortCellarError::Message(
            "--wait-login is only supported with --mode wine-steam".to_string(),
        ));
    }
    if legacy_login && !wait_login {
        return Err(portcellar_core::PortCellarError::Message(
            "--legacy-login is only used with --wait-login".to_string(),
        ));
    }
    if capture_wine_log && !matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        return Err(portcellar_core::PortCellarError::Message(
            "--capture-wine-log is only supported with --mode wine-steam or wine-direct"
                .to_string(),
        ));
    }

    if wait {
        detach = true;
    }
    if capture_wine_log {
        detach = true;
    }

    if matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        run_and_print_wine_configure_for(dry_run, &isaac_profile())?;
    }
    if mode == LaunchMode::WineSteam {
        run_and_print_steam_cef_patch(dry_run, true, &isaac_profile())?;
    }
    if matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        run_and_print_game_profile(dry_run, &isaac_profile())?;
    }

    if mode == LaunchMode::WineSteam && wait_login {
        let login_plan = wine_steam_login_plan(legacy_login)?;
        println!("{}", login_plan.display());
        if !dry_run {
            let pid = run_plan_detached(&login_plan)?;
            println!("detached login pid: {pid}");
            game_observer::wait_for_wine_login(&isaac_profile(), login_timeout)?;
        }
    }

    let plan = isaac_launch_plan(mode)?;
    println!("{}", plan.display());

    if !dry_run {
        if detach {
            let pid = run_launch_plan_detached(&plan, capture_wine_log)?;
            println!("detached pid: {pid}");
            if wait {
                wait_for_wine_isaac(launch_timeout, stable_duration)?;
            }
        } else {
            let code = run_plan(&plan)?;
            if code != 0 {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "launch command exited with {code}"
                )));
            }
        }
    }

    Ok(())
}

fn game_launch(args: &[String]) -> Result<()> {
    let mut app_id = None;
    let mut from_analysis = None;
    let mut profile_source = game_support::ProfileSource::default();
    let mut name = None;
    let mut windows_exe = None;
    let mut launch_arguments = Vec::new();
    let mut install_dir_hint = None;
    let mut windows_install_path = None;
    let mut wine_engine_path = None;
    let mut steam_integration = SteamIntegration::Required;
    let mut mode = LaunchMode::WineSteam;
    let mut dry_run = false;
    let mut detach = false;
    let mut wait = false;
    let mut wait_login = false;
    let mut legacy_login = false;
    let mut capture_wine_log = false;
    let mut login_timeout = Duration::from_secs(600);
    let mut launch_timeout = Duration::from_secs(90);
    let mut stable_duration = Duration::from_secs(10);
    let mut index = 0;

    while index < args.len() {
        if profile_source.parse_arg(args, &mut index)? {
            index += 1;
            continue;
        }
        match args[index].as_str() {
            "--dry-run" => dry_run = true,
            "--detach" => detach = true,
            "--wait" => wait = true,
            "--wait-login" => wait_login = true,
            "--legacy-login" => legacy_login = true,
            "--capture-wine-log" => capture_wine_log = true,
            "--no-steam" => steam_integration = SteamIntegration::None,
            "--login-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--login-timeout-seconds requires a number".to_string(),
                    )
                })?;
                login_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--login-timeout-seconds=") => {
                login_timeout =
                    parse_timeout(value.trim_start_matches("--login-timeout-seconds="))?;
            }
            "--from-analysis" => {
                index += 1;
                from_analysis = args.get(index).cloned();
            }
            value if value.starts_with("--from-analysis=") => {
                from_analysis = Some(value.trim_start_matches("--from-analysis=").to_string());
            }
            "--launch-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--launch-timeout-seconds requires a number".to_string(),
                    )
                })?;
                launch_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--launch-timeout-seconds=") => {
                launch_timeout =
                    parse_timeout(value.trim_start_matches("--launch-timeout-seconds="))?;
            }
            "--stable-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--stable-seconds requires a number".to_string(),
                    )
                })?;
                stable_duration = parse_timeout(value)?;
            }
            value if value.starts_with("--stable-seconds=") => {
                stable_duration = parse_timeout(value.trim_start_matches("--stable-seconds="))?;
            }
            "--app-id" => {
                index += 1;
                app_id = args.get(index).cloned();
            }
            value if value.starts_with("--app-id=") => {
                app_id = Some(value.trim_start_matches("--app-id=").to_string());
            }
            "--name" => {
                index += 1;
                name = args.get(index).cloned();
            }
            value if value.starts_with("--name=") => {
                name = Some(value.trim_start_matches("--name=").to_string());
            }
            "--exe" => {
                index += 1;
                windows_exe = args.get(index).cloned();
            }
            value if value.starts_with("--exe=") => {
                windows_exe = Some(value.trim_start_matches("--exe=").to_string());
            }
            "--launch-arg" => {
                index += 1;
                launch_arguments.push(args.get(index).cloned().ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--launch-arg requires a value".to_string(),
                    )
                })?);
            }
            value if value.starts_with("--launch-arg=") => {
                launch_arguments.push(value.trim_start_matches("--launch-arg=").to_string());
            }
            "--install-dir" => {
                index += 1;
                install_dir_hint = args.get(index).cloned();
            }
            value if value.starts_with("--install-dir=") => {
                install_dir_hint = Some(value.trim_start_matches("--install-dir=").to_string());
            }
            "--windows-path" => {
                index += 1;
                windows_install_path = args.get(index).cloned();
            }
            value if value.starts_with("--windows-path=") => {
                windows_install_path =
                    Some(value.trim_start_matches("--windows-path=").to_string());
            }
            "--wine-engine" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--wine-engine requires a path".to_string(),
                    )
                })?;
                wine_engine_path = Some(PathBuf::from(value));
            }
            value if value.starts_with("--wine-engine=") => {
                wine_engine_path = Some(PathBuf::from(value.trim_start_matches("--wine-engine=")));
            }
            "--mode" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--mode requires a launch mode".to_string(),
                    )
                })?;
                mode = parse_mode(value)?;
            }
            value if value.starts_with("--mode=") => {
                mode = parse_mode(value.trim_start_matches("--mode="))?;
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown game launch option: {value}"
                )));
            }
        }
        index += 1;
    }

    let source_count = [
        from_analysis.is_some(),
        profile_source.from_profile.is_some(),
        profile_source.from_catalog.is_some(),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    if source_count > 1 {
        return Err(portcellar_core::PortCellarError::Message(
            "--from-catalog, --from-profile, and --from-analysis cannot be combined".to_string(),
        ));
    }
    profile_source.validate("game launch", false)?;

    let profile = if let Some(analysis_app_id) = from_analysis {
        if steam_integration == SteamIntegration::None {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-analysis uses a Steam manifest and cannot be combined with --no-steam"
                    .to_string(),
            ));
        }
        if app_id.is_some()
            || name.is_some()
            || windows_exe.is_some()
            || !launch_arguments.is_empty()
            || install_dir_hint.is_some()
            || windows_install_path.is_some()
            || wine_engine_path.is_some()
        {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-analysis cannot be combined with manual profile fields".to_string(),
            ));
        }
        let analysis = analyze_game(&analysis_app_id)?;
        let candidate = analysis.to_generic_profile_candidate()?;
        for item in &candidate.review_items {
            println!("profile review: {item}");
        }
        candidate.profile
    } else if profile_source.from_profile.is_some() {
        if steam_integration == SteamIntegration::None {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-profile cannot be combined with --no-steam; set steam_integration in the profile document"
                    .to_string(),
            ));
        }
        if app_id.is_some()
            || name.is_some()
            || windows_exe.is_some()
            || !launch_arguments.is_empty()
            || install_dir_hint.is_some()
            || windows_install_path.is_some()
            || wine_engine_path.is_some()
        {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-profile cannot be combined with manual profile fields".to_string(),
            ));
        }
        let profile = profile_source.load("game launch")?;
        println!(
            "profile loaded: {} ({})",
            profile.name(),
            profile.runtime_profile_version()
        );
        profile
    } else if profile_source.from_catalog.is_some() {
        if steam_integration == SteamIntegration::None {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-catalog cannot be combined with --no-steam; set steam_integration in the profile document"
                    .to_string(),
            ));
        }
        if app_id.is_some()
            || name.is_some()
            || windows_exe.is_some()
            || !launch_arguments.is_empty()
            || install_dir_hint.is_some()
            || windows_install_path.is_some()
            || wine_engine_path.is_some()
        {
            return Err(portcellar_core::PortCellarError::Message(
                "--from-catalog cannot be combined with manual profile fields".to_string(),
            ));
        }
        let profile = profile_source.load("game launch")?;
        println!(
            "profile loaded: {} ({})",
            profile.name(),
            profile.runtime_profile_version()
        );
        profile
    } else {
        let app_id = app_id.unwrap_or_else(|| "local".to_string());
        if steam_integration != SteamIntegration::None
            && (app_id.is_empty() || !app_id.chars().all(|ch| ch.is_ascii_digit()))
        {
            return Err(portcellar_core::PortCellarError::Message(
                "Steam game launch requires a numeric app id".to_string(),
            ));
        }
        let windows_exe = windows_exe.ok_or_else(|| {
            portcellar_core::PortCellarError::Message(
                "game launch requires --exe GAME.EXE".to_string(),
            )
        })?;
        let name = name.unwrap_or_else(|| {
            if steam_integration == SteamIntegration::None {
                "Standalone Windows app".to_string()
            } else {
                format!("Steam app {app_id}")
            }
        });
        let mut profile = GenericGameProfile::new(&app_id, &name, &windows_exe);
        profile = profile.with_steam_integration(steam_integration);
        if let Some(install_dir_hint) = install_dir_hint {
            profile = profile.with_install_dir_hint(install_dir_hint);
        }
        if let Some(windows_install_path) = windows_install_path {
            profile = profile.with_windows_install_path(windows_install_path);
        }
        if let Some(wine_engine_path) = wine_engine_path {
            profile = profile.with_wine_engine_path(wine_engine_path);
        }
        for argument in launch_arguments {
            profile = profile.with_launch_argument(argument);
        }
        profile
    };
    if profile.steam_integration() == SteamIntegration::None
        && profile.windows_install_path_hint().is_none()
    {
        return Err(portcellar_core::PortCellarError::Message(
            "no-steam requires --windows-path C:\\Games\\Example".to_string(),
        ));
    }
    if profile.steam_integration() == SteamIntegration::None && mode != LaunchMode::WineDirect {
        return Err(portcellar_core::PortCellarError::Message(
            "no-steam currently supports only --mode wine-direct".to_string(),
        ));
    }
    if (wait || capture_wine_log) && !matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect)
    {
        return Err(portcellar_core::PortCellarError::Message(
            "--wait and --capture-wine-log require a Wine launch mode".to_string(),
        ));
    }
    if wait_login && profile.steam_integration() != SteamIntegration::Required {
        return Err(portcellar_core::PortCellarError::Message(
            "--wait-login requires a profile with Required Steam integration".to_string(),
        ));
    }
    if wait_login && !matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        return Err(portcellar_core::PortCellarError::Message(
            "--wait-login requires a Wine launch mode".to_string(),
        ));
    }
    let preflight = inspect_game_runtime_preflight(&profile);
    for warning in &preflight.warnings {
        println!("runtime warning: {warning}");
    }
    if !preflight.ready() {
        return Err(portcellar_core::PortCellarError::Message(format!(
            "runtime preflight failed for {}: {}",
            profile.name(),
            preflight.blockers.join("; ")
        )));
    }

    if matches!(mode, LaunchMode::WineSteam | LaunchMode::WineDirect) {
        // Validate the launch before staging, then resolve it again below so
        // execution uses the prepared copy rather than the original files.
        game_launch_plan(&profile, mode)?;
        if !dry_run {
            prepare_game_runtime_stage(&profile)?;
        }
        run_and_print_wine_configure_for(dry_run, &profile)?;
        run_and_print_game_profile(dry_run, &profile)?;
    }
    if mode == LaunchMode::WineSteam {
        run_and_print_steam_cef_patch(dry_run, true, &profile)?;
    }

    let login_plan = if wait_login {
        Some(wine_steam_login_plan_for(&profile, legacy_login)?)
    } else {
        None
    };
    if let Some(login_plan) = &login_plan {
        println!("Steam login plan: {}", login_plan.display());
    }

    let plan = game_launch_plan(&profile, mode)?;
    println!("{}", plan.display());
    if !dry_run {
        if let Some(login_plan) = &login_plan {
            let runtime = inspect_game_runtime(&profile);
            if portcellar_core::steam_session_ready(&runtime) {
                println!("Steam session: ready");
            } else {
                let pid = run_plan_detached(login_plan)?;
                println!("detached Steam login pid: {pid}");
                game_observer::wait_for_game_login(&profile, login_timeout)?;
            }
        }
        if wait {
            let pid =
                game_observer::run_game_launch_plan_detached(&profile, &plan, capture_wine_log)?;
            println!("detached pid: {pid}");
            game_observer::wait_for_game(&profile, mode, launch_timeout, stable_duration)?;
        } else if detach {
            println!(
                "detached pid: {}",
                game_observer::run_game_launch_plan_detached(&profile, &plan, capture_wine_log,)?
            );
        } else {
            let code = run_plan(&plan)?;
            if code != 0 {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "launch command exited with {code}"
                )));
            }
        }
    }

    Ok(())
}

fn isaac_run(args: &[String]) -> Result<()> {
    let mut dry_run = false;
    let mut legacy_login = false;
    let mut capture_wine_log = false;
    let mut login_timeout = Duration::from_secs(600);
    let mut launch_timeout = Duration::from_secs(90);
    let mut stable_duration = Duration::from_secs(10);
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--dry-run" => dry_run = true,
            "--legacy-login" => legacy_login = true,
            "--capture-wine-log" => capture_wine_log = true,
            "--login-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--login-timeout-seconds requires a number".to_string(),
                    )
                })?;
                login_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--login-timeout-seconds=") => {
                login_timeout =
                    parse_timeout(value.trim_start_matches("--login-timeout-seconds="))?;
            }
            "--launch-timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--launch-timeout-seconds requires a number".to_string(),
                    )
                })?;
                launch_timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--launch-timeout-seconds=") => {
                launch_timeout =
                    parse_timeout(value.trim_start_matches("--launch-timeout-seconds="))?;
            }
            "--stable-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--stable-seconds requires a number".to_string(),
                    )
                })?;
                stable_duration = parse_timeout(value)?;
            }
            value if value.starts_with("--stable-seconds=") => {
                stable_duration = parse_timeout(value.trim_start_matches("--stable-seconds="))?;
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown run option: {value}"
                )));
            }
        };
        index += 1;
    }

    run_and_print_wine_configure_for(dry_run, &isaac_profile())?;
    run_and_print_steam_cef_patch(dry_run, true, &isaac_profile())?;
    run_and_print_game_profile(dry_run, &isaac_profile())?;

    let login_plan = wine_steam_login_plan(legacy_login)?;
    let launch_plan = isaac_launch_plan(LaunchMode::WineSteam)?;

    if dry_run {
        println!("{}", login_plan.display());
        println!("{}", launch_plan.display());
        return Ok(());
    }

    if portcellar_core::steam_session_ready(&inspect_game_runtime(&isaac_profile())) {
        println!("Steam session: ready");
    } else {
        println!("{}", login_plan.display());
        let pid = run_plan_detached(&login_plan)?;
        println!("detached login pid: {pid}");
        game_observer::wait_for_wine_login(&isaac_profile(), login_timeout)?;
    }

    println!("{}", launch_plan.display());
    let pid = run_launch_plan_detached(&launch_plan, capture_wine_log)?;
    println!("detached launch pid: {pid}");
    wait_for_wine_isaac(launch_timeout, stable_duration)
}

fn isaac_play(args: &[String]) -> Result<()> {
    let mut defaults = vec![
        "--capture-wine-log".to_string(),
        "--launch-timeout-seconds".to_string(),
        "300".to_string(),
        "--stable-seconds".to_string(),
        "45".to_string(),
    ];
    defaults.extend(args.iter().cloned());
    isaac_run(&defaults)
}

fn run_launch_plan_detached(
    plan: &portcellar_core::CommandPlan,
    capture_wine_log: bool,
) -> Result<u32> {
    if !capture_wine_log {
        return run_plan_detached(plan);
    }

    let log_path = isaac_wine_log_path();
    println!("capturing Wine launch log: {}", log_path.display());
    run_plan_detached_with_log(plan, &log_path)
}

fn run_and_print_game_profile(dry_run: bool, profile: &dyn GameProfile) -> Result<()> {
    if profile.runtime_policy().runtime_options.is_empty() {
        return Ok(());
    }

    let plan = game_runtime_profile_plan(profile)?;
    println!(
        "{} runtime profile: {}",
        profile.name(),
        plan.options_path.display()
    );
    for (key, value) in &plan.values {
        println!("  {key}={value}");
    }
    if !dry_run {
        apply_game_runtime_profile(profile)?;
    }
    Ok(())
}

fn isaac_wine_log_path() -> PathBuf {
    inspect_game_runtime(&isaac_profile())
        .prefix
        .join("drive_c/Steam/logs/portcellar-isaac-launch.log")
}

fn wait_for_wine_isaac(timeout: Duration, stable_duration: Duration) -> Result<()> {
    game_observer::wait_for_game(
        &isaac_profile(),
        LaunchMode::WineSteam,
        timeout,
        stable_duration,
    )
}

fn configure_wine(args: &[String]) -> Result<()> {
    let mut dry_run = false;

    for value in args {
        match value.as_str() {
            "--dry-run" => dry_run = true,
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown configure-wine option: {value}"
                )));
            }
        }
    }

    run_and_print_wine_configure_for(dry_run, &isaac_profile())
}

fn parse_mode(value: &str) -> Result<LaunchMode> {
    match value {
        "steam" => Ok(LaunchMode::Steam),
        "native" => Ok(LaunchMode::Native),
        "direct" | "native-direct" => Ok(LaunchMode::Direct),
        "wine-steam" | "wine" => Ok(LaunchMode::WineSteam),
        "wine-direct" => Ok(LaunchMode::WineDirect),
        _ => Err(portcellar_core::PortCellarError::Message(format!(
            "unsupported launch mode: {value}"
        ))),
    }
}

fn steam_login(args: &[String]) -> Result<()> {
    let mut dry_run = false;
    let mut detach = false;
    let mut wait = false;
    let mut legacy_login = false;
    let mut timeout = Duration::from_secs(600);
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--dry-run" => dry_run = true,
            "--detach" => detach = true,
            "--wait" => wait = true,
            "--legacy-login" => legacy_login = true,
            "--timeout-seconds" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    portcellar_core::PortCellarError::Message(
                        "--timeout-seconds requires a number".to_string(),
                    )
                })?;
                timeout = parse_timeout(value)?;
            }
            value if value.starts_with("--timeout-seconds=") => {
                timeout = parse_timeout(value.trim_start_matches("--timeout-seconds="))?;
            }
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown steam-login option: {value}"
                )));
            }
        };
        index += 1;
    }

    if wait {
        detach = true;
    }

    run_and_print_wine_configure_for(dry_run, &isaac_profile())?;
    run_and_print_steam_cef_patch(dry_run, true, &isaac_profile())?;

    let plan = wine_steam_login_plan(legacy_login)?;
    println!("{}", plan.display());

    if !dry_run {
        if detach {
            let pid = run_plan_detached(&plan)?;
            println!("detached pid: {pid}");
            if wait {
                game_observer::wait_for_wine_login(&isaac_profile(), timeout)?;
            }
        } else {
            let code = run_plan(&plan)?;
            if code != 0 {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "steam-login command exited with {code}"
                )));
            }
        }
    }

    Ok(())
}

fn steam_login_action_for_runtime(runtime: &portcellar_core::WineSteamRuntime) -> &'static str {
    let login = runtime.login_status.as_deref().unwrap_or("unknown");
    let connection = runtime.connection_status.as_deref().unwrap_or("unknown");
    let cef = runtime.cef_status.as_deref().unwrap_or("unknown");
    let login_window_ready = cef.starts_with("login-window-ready");
    let transport_ready = matches!(
        connection,
        "cm-transport-ready" | "webui-transport-ready" | "internet-connected"
    );

    if runtime.active_session == Some(false) && login_window_ready {
        return "complete Steam sign-in in the Wine window; cached login status is not an active session";
    }
    if login == "waiting-for-credentials" && transport_ready && login_window_ready {
        "enter Steam credentials or approve QR login in the Wine window"
    } else {
        "inspect login, connection, and CEF status in the selected Wine prefix"
    }
}

fn parse_timeout(value: &str) -> Result<Duration> {
    let seconds = value.parse::<u64>().map_err(|_| {
        portcellar_core::PortCellarError::Message(format!("invalid timeout seconds: {value}"))
    })?;
    Ok(Duration::from_secs(seconds))
}

fn parse_u64(value: &str, name: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .map_err(|_| portcellar_core::PortCellarError::Message(format!("invalid {name}: {value}")))
}

fn steam_stop(args: &[String]) -> Result<()> {
    let mut dry_run = false;

    for value in args {
        match value.as_str() {
            "--dry-run" => dry_run = true,
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown steam-stop option: {value}"
                )));
            }
        }
    }

    let plan = wine_steam_stop_plan()?;
    println!("{}", plan.display());
    if !dry_run {
        let code = run_plan(&plan)?;
        if code == 1 {
            println!("no active Wine server for this prefix");
        } else if code != 0 {
            return Err(portcellar_core::PortCellarError::Message(format!(
                "steam-stop command exited with {code}"
            )));
        }
        let killed = kill_wine_steam_processes()?;
        if !killed.is_empty() {
            println!("terminated {} orphan Wine Steam process(es)", killed.len());
        }
    }

    Ok(())
}

fn steam_reset_session(args: &[String]) -> Result<()> {
    let mut dry_run = false;

    for value in args {
        match value.as_str() {
            "--dry-run" => dry_run = true,
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown steam-reset-session option: {value}"
                )));
            }
        }
    }

    let plan = wine_steam_session_reset_plan()?;
    println!("backup dir: {}", plan.backup_dir.display());
    if plan.targets.is_empty() {
        println!("nothing to reset");
        return Ok(());
    }

    for target in &plan.targets {
        println!(
            "move {} -> {}",
            target.source.display(),
            target.backup.display()
        );
    }

    if !dry_run {
        let moved = apply_steam_session_reset(&plan)?;
        println!("moved {} item(s)", moved.len());
    }

    Ok(())
}

fn steam_patch_cef(args: &[String]) -> Result<()> {
    let mut dry_run = false;

    for value in args {
        match value.as_str() {
            "--dry-run" => dry_run = true,
            value => {
                return Err(portcellar_core::PortCellarError::Message(format!(
                    "unknown steam-patch-cef option: {value}"
                )));
            }
        }
    }

    run_and_print_steam_cef_patch(dry_run, false, &isaac_profile())
}

fn run_and_print_steam_cef_patch(
    dry_run: bool,
    only_if_needed: bool,
    profile: &dyn GameProfile,
) -> Result<()> {
    let plan = wine_steam_cef_patch_plan_for(profile)?;
    let needs_patch = plan
        .cef_targets
        .iter()
        .any(|target| !target.already_patched)
        || !plan.htmlcache_locks.is_empty();

    if only_if_needed && !needs_patch {
        println!("Steam CEF patch: up to date");
        return Ok(());
    }

    println!("Steam dir: {}", plan.steam_dir.display());
    if plan.cef_targets.is_empty() {
        println!("no Steam CEF helper targets found");
    } else {
        for target in &plan.cef_targets {
            println!(
                "patch {} ({:?}, already patched: {})",
                target.target.display(),
                target.arch,
                target.already_patched
            );
            println!("  preserve real helper at {}", target.real.display());
        }
    }

    for lock in &plan.htmlcache_locks {
        println!("remove htmlcache lock {}", lock.display());
    }

    if !dry_run {
        let result = apply_steam_cef_patch(&plan)?;
        println!("patched {} helper(s)", result.patched_targets.len());
        println!("removed {} htmlcache lock(s)", result.removed_locks.len());
    }

    Ok(())
}

fn run_and_print_wine_configure_for(
    dry_run: bool,
    profile: &dyn portcellar_core::GameProfile,
) -> Result<()> {
    let plans = wine_steam_configure_plans_for(profile)?;
    run_wine_configure_plans(dry_run, plans)
}

fn run_wine_configure_plans(dry_run: bool, plans: Vec<portcellar_core::CommandPlan>) -> Result<()> {
    for plan in plans {
        println!("{}", plan.display());
        if dry_run {
            continue;
        }
        let code = run_plan(&plan)?;
        if code != 0 {
            return Err(portcellar_core::PortCellarError::Message(format!(
                "configure-wine command exited with {code}"
            )));
        }
    }

    Ok(())
}

fn pass_fail(value: bool) -> &'static str {
    if value {
        "ok"
    } else {
        "missing"
    }
}
