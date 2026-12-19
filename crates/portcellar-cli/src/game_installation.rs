use portcellar_core::{
    provision_compat_dependencies, provision_dependencies, CellarSpace, GameModuleCatalog,
    GenericInstallationRequest, GraphicsBackend, InstallationRequest, ManagedInstallation,
    PortCellarError, Result,
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// Keep a new container visible in the library wherever it is stored.
fn listed(installation: ManagedInstallation) -> Result<ManagedInstallation> {
    if let Err(err) = CellarSpace::open_default().link_installation(&installation) {
        // It was created just now and holds only its binding record.
        std::fs::remove_dir_all(installation.root())?;
        return Err(err);
    }
    Ok(installation)
}

pub(crate) fn installation(args: &[String]) -> Result<()> {
    let operation = args
        .first()
        .ok_or_else(|| error("installation requires an operation"))?;
    let allowed: &[&str] = match operation.as_str() {
        "create" => &[
            "--root",
            "--id",
            "--module-root",
            "--module",
            "--variant",
            "--profile",
            "--source-root",
            "--wine",
            "--dxmt-root",
        ],
        "create-generic" => &[
            "--root",
            "--id",
            "--name",
            "--exe",
            "--source-root",
            "--wine",
            "--backend",
            "--dxmt-root",
            "--dxvk-root",
            "--d3dmetal-root",
            "--windows-version",
            "--launch-arg",
            "--move-source",
        ],
        "set-backend" => &[
            "--root",
            "--backend",
            "--dxmt-root",
            "--dxvk-root",
            "--d3dmetal-root",
        ],
        "set-env" => &["--root", "--key", "--value", "--unset"],
        "set-dll-overrides" => &["--root", "--value", "--unset"],
        "set-exe" => &["--root", "--exe"],
        "info" => &["--root", "--json"],
        "provision" => &["--root", "--dep", "--dry-run", "--confirm"],
        "provision-compat" => &[
            "--root",
            "--steam",
            "--gog",
            "--store",
            "--id",
            "--allow-winetricks",
            "--dry-run",
            "--confirm",
        ],
        "delete" => &["--root", "--backup-saves", "--confirm", "--timeout-seconds"],
        "plan" => &["--root", "--installer", "--installer-arg"],
        "prepare" => &["--root"],
        "launch" | "recover" | "stop" => &["--root", "--timeout-seconds"],
        "install" | "install-detect" => &[
            "--root",
            "--installer",
            "--installer-arg",
            "--timeout-seconds",
        ],
        "replace" => &[
            "--root",
            "--target",
            "--artifact",
            "--original-sha256",
            "--replacement-sha256",
        ],
        "restore" => &["--root", "--target"],
        _ => return Err(error("unknown installation operation")),
    };
    let mut options = BTreeMap::new();
    let mut flags = std::collections::BTreeSet::new();
    let mut installer_args = Vec::new();
    let mut launch_args = Vec::new();
    let mut deps = Vec::new();
    let mut index = 1;
    while index < args.len() {
        let (key, inline) = args[index]
            .split_once('=')
            .map_or((args[index].as_str(), None), |(key, value)| {
                (key, Some(value))
            });
        if !allowed.contains(&key) {
            return Err(error(format!(
                "unknown installation {operation} option: {key}"
            )));
        }
        if matches!(
            key,
            "--dry-run"
                | "--confirm"
                | "--backup-saves"
                | "--allow-winetricks"
                | "--move-source"
                | "--unset"
                | "--json"
        ) {
            if inline.is_some() {
                return Err(error(format!("{key} does not take a value")));
            }
            flags.insert(key.to_string());
            index += 1;
            continue;
        }
        let value = if let Some(value) = inline {
            value.to_string()
        } else {
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| error(format!("{key} requires a value")))?
        };
        if key == "--installer-arg" {
            installer_args.push(OsString::from(value));
        } else if key == "--launch-arg" {
            launch_args.push(value);
        } else if key == "--dep" {
            deps.push(value);
        } else if options.insert(key.to_string(), value).is_some() {
            return Err(error(format!("duplicate option: {key}")));
        }
        index += 1;
    }
    let required = |key: &str| -> Result<&str> {
        options
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| error(format!("{operation} requires {key}")))
    };
    let root = Path::new(required("--root")?);
    if operation == "create-generic" {
        let backend = options
            .get("--backend")
            .map(|s| parse_backend(s))
            .transpose()?
            .unwrap_or(GraphicsBackend::Auto);
        let request = GenericInstallationRequest {
            id: required("--id")?.into(),
            name: required("--name")?.into(),
            windows_exe: required("--exe")?.into(),
            source_root: required("--source-root")?.into(),
            move_source: flags.contains("--move-source"),
            wine: required("--wine")?.into(),
            backend,
            dxmt_root: options.get("--dxmt-root").map(PathBuf::from),
            dxvk_root: options.get("--dxvk-root").map(PathBuf::from),
            d3dmetal_root: d3dmetal_root(options.get("--d3dmetal-root"), backend),
            windows_version: options.get("--windows-version").cloned(),
            launch_arguments: launch_args,
        };
        let installation = listed(ManagedInstallation::create_generic(root, &request)?)?;
        println!(
            "generic installation created: {}",
            installation.root().display()
        );
        println!("prefix and staged game have not been prepared");
        return Ok(());
    }
    if operation == "create" {
        let catalog_root = options
            .get("--module-root")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("modules"));
        let catalog = GameModuleCatalog::load(&catalog_root)?;
        let request = InstallationRequest {
            id: required("--id")?.into(),
            module_id: required("--module")?.into(),
            variant_id: required("--variant")?.into(),
            profile_id: required("--profile")?.into(),
            source_root: required("--source-root")?.into(),
            wine: required("--wine")?.into(),
            dxmt_root: options.get("--dxmt-root").map(PathBuf::from),
        };
        let installation = listed(ManagedInstallation::create(root, &catalog, &request)?)?;
        println!("installation created: {}", installation.root().display());
        println!("prefix and staged game have not been prepared");
        return Ok(());
    }
    let timeout = options
        .get("--timeout-seconds")
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|_| error("timeout must be an integer number of seconds"))
        })
        .transpose()?
        .unwrap_or(match operation.as_str() {
            "launch" => 0,
            "stop" => 30,
            _ => 3600,
        });
    if (timeout == 0 && operation != "launch") || timeout > 86400 {
        return Err(error("timeout must be between 1 and 86400 seconds"));
    }
    let timeout = Duration::from_secs(timeout);
    let installation = ManagedInstallation::load(root)?;
    match operation.as_str() {
        "plan" => {
            let plan = if let Some(installer) = options.get("--installer") {
                installation.installer_plan(Path::new(installer), &installer_args)?
            } else {
                if !installer_args.is_empty() {
                    return Err(error("--installer-arg requires --installer"));
                }
                installation.launch_plan()?
            };
            println!("{}", plan.display());
            println!("read-only plan; prefix, stage and recovery data were not changed");
        }
        "prepare" => {
            installation.prepare()?;
            println!("staged game prepared; game process was not launched");
        }
        "launch" => {
            let _signals = LaunchSignals::new()?;
            checked(
                installation
                    .launch_cancellable((!timeout.is_zero()).then_some(timeout), &CANCELLED)?,
                "launch",
            )?;
            println!(
                "foreground launch completed and Wine server stopped; gameplay remains unverified"
            );
        }
        "install" => {
            checked(
                installation.install(
                    Path::new(required("--installer")?),
                    &installer_args,
                    timeout,
                )?,
                "installer",
            )?;
            println!("installer completed and Wine server stopped; installed files and gameplay require inspection");
        }
        "install-detect" => {
            let (code, detected) = installation.install_and_detect(
                Path::new(required("--installer")?),
                &installer_args,
                timeout,
            )?;
            checked(code, "installer")?;
            println!(
                "{}",
                serde_json::to_string_pretty(&detected).map_err(|err| error(err.to_string()))?
            );
        }
        "set-backend" => {
            let backend = parse_backend(required("--backend")?)?;
            let d3dmetal = d3dmetal_root(options.get("--d3dmetal-root"), backend);
            let updated = installation.set_backend(
                backend,
                options.get("--dxmt-root").map(Path::new),
                options.get("--dxvk-root").map(Path::new),
                d3dmetal.as_deref(),
            )?;
            println!(
                "backend updated to {:?} for {}",
                updated.graphics_backend(),
                updated.root().display()
            );
        }
        "set-env" => {
            let key = required("--key")?;
            let unset = flags.contains("--unset");
            let value = options.get("--value").map(String::as_str);
            if unset && value.is_some() {
                return Err(error("set-env accepts either --value or --unset, not both"));
            }
            if !unset && value.is_none() {
                return Err(error("set-env requires --value or --unset"));
            }
            let updated = installation.set_runtime_env(key, if unset { None } else { value })?;
            if unset {
                println!("unset {key} for {}", updated.root().display());
            } else {
                println!(
                    "set {key}={} for {}",
                    value.unwrap_or_default(),
                    updated.root().display()
                );
            }
        }
        "set-dll-overrides" => {
            let unset = flags.contains("--unset");
            let value = options.get("--value").map(String::as_str);
            if unset && value.is_some() {
                return Err(error(
                    "set-dll-overrides accepts either --value or --unset, not both",
                ));
            }
            if !unset && value.is_none() {
                return Err(error("set-dll-overrides requires --value or --unset"));
            }
            let updated = installation
                .set_runtime_env("WINEDLLOVERRIDES", if unset { None } else { value })?;
            if unset {
                println!("unset WINEDLLOVERRIDES for {}", updated.root().display());
            } else {
                println!(
                    "set WINEDLLOVERRIDES={} for {}",
                    value.unwrap_or_default(),
                    updated.root().display()
                );
            }
        }
        "set-exe" => {
            let exe = required("--exe")?;
            let updated = installation.set_executable(exe)?;
            println!(
                "executable updated to {} for {}",
                updated.windows_exe(),
                updated.root().display()
            );
        }
        "info" => {
            if flags.contains("--json") {
                let payload = serde_json::json!({
                    "id": installation.id(),
                    "name": installation.name(),
                    "root": installation.root(),
                    "windows_exe": installation.windows_exe(),
                    "game_dir": installation.game_dir(),
                    "source_root": installation.source_root(),
                    "backend": format!("{:?}", installation.graphics_backend()).to_ascii_lowercase(),
                    "effective_backend": format!("{:?}", installation.effective_backend()).to_ascii_lowercase(),
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).map_err(|err| error(err.to_string()))?
                );
            } else {
                println!("id: {}", installation.id());
                println!("name: {}", installation.name());
                println!("root: {}", installation.root().display());
                println!("windows_exe: {}", installation.windows_exe());
                println!("game_dir: {}", installation.game_dir().display());
                println!("source_root: {}", installation.source_root().display());
                println!("backend: {:?}", installation.graphics_backend());
                println!("effective_backend: {:?}", installation.effective_backend());
            }
        }
        "provision" => {
            if deps.is_empty() {
                return Err(error("provision requires at least one --dep <ID>"));
            }
            let dry_run = flags.contains("--dry-run");
            if !dry_run && !flags.contains("--confirm") {
                return Err(error(
                    "provision requires --dry-run (plan) or --confirm (execute)",
                ));
            }
            let steps = provision_dependencies(&installation, &deps, dry_run)?;
            for step in steps {
                println!("{}\t{}\t{}", step.dependency_id, step.status, step.detail);
            }
        }
        "provision-compat" => {
            let (store, store_id) = if let Some(id) = options.get("--steam") {
                ("steam", id.as_str())
            } else if let Some(id) = options.get("--gog") {
                ("gog", id.as_str())
            } else {
                (required("--store")?, required("--id")?)
            };
            let dry_run = flags.contains("--dry-run");
            if !dry_run && !flags.contains("--confirm") {
                return Err(error(
                    "provision-compat requires --dry-run (plan) or --confirm (execute)",
                ));
            }
            let steps = provision_compat_dependencies(
                &installation,
                store,
                store_id,
                flags.contains("--allow-winetricks"),
                dry_run,
            )?;
            if steps.is_empty() {
                println!("no compatibility dependencies recorded for {store}/{store_id}");
            } else {
                for step in steps {
                    println!("{}\t{}\t{}", step.dependency_id, step.status, step.detail);
                }
            }
        }
        "delete" => {
            if !flags.contains("--confirm") {
                return Err(error("delete requires --confirm"));
            }
            let report = installation.delete(flags.contains("--backup-saves"), timeout)?;
            println!("deleted: {}", report.removed_root.display());
            if let Some(game) = report.returned_game {
                println!("game folder returned to: {}", game.display());
            }
            if let Some(backup) = report.save_backup {
                println!("saves backed up to: {}", backup.display());
            }
        }
        "replace" => {
            let preimage = required("--original-sha256")?;
            installation.replace(
                required("--target")?,
                Path::new(required("--artifact")?),
                (preimage != "absent").then_some(preimage),
                required("--replacement-sha256")?,
            )?;
            println!("file change applied; recovery data retained");
        }
        "restore" => {
            installation.restore(required("--target")?)?;
            println!("owned file change restored; recovery data retained");
        }
        "stop" => {
            installation.stop(timeout)?;
            println!("Owned Wine session stopped; session marker cleared");
        }
        "recover" => {
            installation.recover(timeout)?;
            println!("Wine server stopped; interrupted-session marker cleared");
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn error(message: impl Into<String>) -> PortCellarError {
    PortCellarError::Message(message.into())
}

fn parse_backend(value: &str) -> Result<GraphicsBackend> {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => Ok(GraphicsBackend::Auto),
        "wined3d" | "wine-d3-d" | "wine-d3d" => Ok(GraphicsBackend::WineD3D),
        "dxmt" => Ok(GraphicsBackend::Dxmt),
        "dxvk" => Ok(GraphicsBackend::Dxvk),
        "d3dmetal" | "d3d-metal" => Ok(GraphicsBackend::D3dMetal),
        "vkd3d" => Ok(GraphicsBackend::Vkd3d),
        "scgl" => Ok(GraphicsBackend::Scgl),
        _ => Err(error(format!("unknown graphics backend: {value}"))),
    }
}
fn checked(code: i32, operation: &str) -> Result<()> {
    if code != 0 {
        return Err(error(format!(
            "{operation} exited with code {code}; installation retained"
        )));
    }
    Ok(())
}

static CANCELLED: AtomicBool = AtomicBool::new(false);

struct LaunchSignals {
    #[cfg(target_os = "macos")]
    previous: Vec<(libc::c_int, libc::sigaction)>,
}

impl LaunchSignals {
    fn new() -> Result<Self> {
        CANCELLED.store(false, Ordering::Relaxed);
        let mut guard = Self {
            #[cfg(target_os = "macos")]
            previous: Vec::new(),
        };
        #[cfg(target_os = "macos")]
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // The handler only sets a lock-free flag; cleanup runs on the main thread.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                let mut previous = std::mem::zeroed();
                action.sa_sigaction = request_cancellation as *const () as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, &mut previous) != 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
                guard.previous.push((signal, previous));
            }
        }
        Ok(guard)
    }
}

#[cfg(target_os = "macos")]
extern "C" fn request_cancellation(_: libc::c_int) {
    CANCELLED.store(true, Ordering::Relaxed);
}

impl Drop for LaunchSignals {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        for (signal, previous) in self.previous.iter().rev() {
            // Restore the caller's dispositions after the owned session is quiescent.
            unsafe { libc::sigaction(*signal, previous, std::ptr::null_mut()) };
        }
    }
}

/// An explicit `--d3dmetal-root` wins; a D3DMetal backend otherwise uses the linked directory.
fn d3dmetal_root(explicit: Option<&String>, backend: GraphicsBackend) -> Option<PathBuf> {
    explicit.map(PathBuf::from).or_else(|| {
        (backend == GraphicsBackend::D3dMetal)
            .then(|| {
                portcellar_core::read_local_d3dmetal(&portcellar_core::CellarSpace::open_default())
            })
            .flatten()
            .map(|b| b.path)
    })
}
