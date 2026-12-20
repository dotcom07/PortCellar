//! Managed launchers: each application is a Cellar Recipe (provisioning) and a
//! Cellar Shim (launch-time compatibility rules) under `components/<id>/`.

use super::super::{
    bundle::{discover_graphics_layers, discover_runtime_bundles},
    cellar::CellarSpace,
    compat_db::{lookup_compat_fix, macos_steam_launch_args},
    provision::provision_dependencies,
    recipe::{Recipe, RegistryValue},
    shim::{self, ShimDatabase},
};
use super::*;
mod steam_options;
use crate::{app_roots, state_root, EngineKind};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LauncherStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_path: Option<PathBuf>,
    pub store_root: PathBuf,
}

/// Every application PortCellar installs and opens: (recipe, shim rules).
const APPLICATIONS: [(&str, &str); 7] = [
    (
        include_str!("../../../../../components/steam/recipe.toml"),
        include_str!("../../../../../components/steam/shim.toml"),
    ),
    (
        include_str!("../../../../../components/epic-games/recipe.toml"),
        include_str!("../../../../../components/epic-games/shim.toml"),
    ),
    (
        include_str!("../../../../../components/ea-app/recipe.toml"),
        include_str!("../../../../../components/ea-app/shim.toml"),
    ),
    (
        include_str!("../../../../../components/ubisoft-connect/recipe.toml"),
        include_str!("../../../../../components/ubisoft-connect/shim.toml"),
    ),
    (
        include_str!("../../../../../components/gog-galaxy/recipe.toml"),
        include_str!("../../../../../components/gog-galaxy/shim.toml"),
    ),
    (
        include_str!("../../../../../components/rockstar-games/recipe.toml"),
        include_str!("../../../../../components/rockstar-games/shim.toml"),
    ),
    (
        include_str!("../../../../../components/battle-net/recipe.toml"),
        include_str!("../../../../../components/battle-net/shim.toml"),
    ),
];

/// Compile every bundled application's shim wrappers into `directory`, for the app bundle.
pub fn prebuild_shim_wrappers(directory: &Path) -> Result<usize> {
    let mut built = std::collections::BTreeSet::new();
    for (recipe, shims) in APPLICATIONS {
        for rule in &Application::parse(recipe, shims)?.shims.rules {
            built.insert(shim::compile_wrapper(rule, directory)?);
        }
    }
    Ok(built.len())
}

struct Application {
    recipe: Recipe,
    shims: ShimDatabase,
}

impl Application {
    fn parse(recipe: &str, shims: &str) -> Result<Self> {
        Ok(Self {
            recipe: Recipe::parse(recipe)?,
            shims: ShimDatabase::parse(shims)?,
        })
    }

    fn profile(&self) -> GenericGameProfile {
        let recipe = &self.recipe;
        let mut profile = GenericGameProfile::new(
            format!("{}-client", recipe.id),
            &recipe.name,
            recipe.exe_name(),
        )
        .with_steam_integration(SteamIntegration::None);
        for (key, value) in &recipe.environment {
            profile = profile.with_runtime_environment(key, value);
        }
        profile
    }

    fn marker(&self) -> String {
        format!(".portcellar-{}-installed.toml", self.recipe.id)
    }
}

fn application(id: &str) -> Result<Application> {
    APPLICATIONS
        .iter()
        .map(|(recipe, shims)| Application::parse(recipe, shims))
        .find(|app| app.as_ref().map_or(true, |app| app.recipe.id == id))
        .unwrap_or_else(|| Err(invalid(format!("Unknown application: {id}"))))
}

/// Supported applications as (id, name).
pub fn managed_applications() -> Result<Vec<(String, String)>> {
    APPLICATIONS
        .iter()
        .map(|(recipe, shims)| {
            Application::parse(recipe, shims).map(|app| (app.recipe.id, app.recipe.name))
        })
        .collect()
}

/// Read-only status of all supported managed launchers in the current Cellar state.
pub fn managed_launcher_statuses() -> Result<Vec<LauncherStatus>> {
    managed_launcher_statuses_at(&state_root())
}

pub(crate) fn managed_launcher_statuses_at(state: &Path) -> Result<Vec<LauncherStatus>> {
    let mut statuses = Vec::with_capacity(APPLICATIONS.len());
    for (recipe, shims) in APPLICATIONS {
        let app = Application::parse(recipe, shims)?;
        let client_path = managed_client(state, &app);
        let store_root = state.join("stores").join(&app.recipe.id);
        statuses.push(LauncherStatus {
            id: app.recipe.id,
            name: app.recipe.name,
            installed: client_path.is_some(),
            client_path,
            store_root,
        });
    }
    Ok(statuses)
}

pub(crate) fn managed_steam_client(state: &Path) -> Option<PathBuf> {
    managed_client(state, &application("steam").ok()?)
}

fn managed_client(state: &Path, app: &Application) -> Option<PathBuf> {
    let root = confined(state, &format!("stores/{}", app.recipe.id)).ok()?;
    let marker = confined(&root, &app.marker()).ok()?;
    let receipt: BTreeMap<String, String> = read_record(&marker).ok()?;
    managed_files::digest(receipt.get("installer_sha256")?).ok()?;
    regular_file(&find_client(&root, &app.recipe).ok()??).ok()
}

/// The installed launch executable. With a `*` in the recipe (versioned
/// directories), the most recently modified match.
fn find_client(root: &Path, recipe: &Recipe) -> Result<Option<PathBuf>> {
    let mut newest = None;
    for relative in shim::expand(root, &recipe.client_path()?)? {
        let path = confined(root, &relative)?;
        if path.is_file() {
            let modified = fs::metadata(&path)?.modified()?;
            if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
                newest = Some((modified, path));
            }
        }
    }
    Ok(newest.map(|(_, path)| path))
}

fn windows_path(root: &Path, client: &Path) -> Result<OsString> {
    let relative = client
        .strip_prefix(confined(root, "prefix/drive_c")?)
        .map_err(|_| invalid("launch executable outside drive C"))?;
    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
    Ok(format!(r"C:\{}", parts.join(r"\")).into())
}

fn load_owned(
    root: &Path,
    wine: &Path,
    source: &Path,
    app: &Application,
) -> Result<ManagedInstallation> {
    let existing = ManagedInstallation::load(root)?;
    if existing.binding.module_id != format!("{}-client", app.recipe.id)
        || existing.binding.wine != wine
        || existing.binding.source_root != source
        || existing.profile.to_profile_toml()? != app.profile().to_profile_toml()?
    {
        return Err(invalid(format!(
            "The existing {} environment differs. It was left intact.",
            app.recipe.name
        )));
    }
    Ok(existing)
}

pub fn open_windows_steam() -> Result<()> {
    open_application("steam")
}

/// Open an installed application in its own prefix. Applications restart
/// themselves after updates, so the lock is held until the whole Wine session ends.
pub fn open_application(id: &str) -> Result<()> {
    open_with_extra_args(&state_root(), &selected_wine()?, &application(id)?, &[])
}

/// Launch a Steam game by numeric App ID through the managed Windows Steam prefix,
/// applying any matching Compatibility DB environment variables and DLL overrides.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SteamGameOverridesRecord {
    #[serde(default)]
    backends: BTreeMap<String, String>,
}

fn steam_overrides_path(state: &Path) -> PathBuf {
    state.join("stores/steam-game-overrides.toml")
}

fn read_steam_overrides(state: &Path) -> SteamGameOverridesRecord {
    read_record(&steam_overrides_path(state)).unwrap_or_default()
}

/// Read the user's explicit graphics backend override for a Steam App ID, if set.
pub fn get_steam_game_backend(app_id: &str) -> Option<String> {
    get_steam_game_backend_in(&state_root(), app_id)
}

fn get_steam_game_backend_in(state: &Path, app_id: &str) -> Option<String> {
    read_steam_overrides(state).backends.get(app_id).cloned()
}

/// Set or clear (`None` / `"auto"` / `"reset"`) a per-game graphics backend
/// override for a managed Steam game (`dxmt`, `dxvk`, `d3dmetal`, `wined3d`).
pub fn set_steam_game_backend(app_id: &str, backend: Option<&str>) -> Result<()> {
    set_steam_game_backend_in(&state_root(), app_id, backend)
}

fn set_steam_game_backend_in(state: &Path, app_id: &str, backend: Option<&str>) -> Result<()> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("Steam App ID must contain only ASCII digits."));
    }
    let mut record = read_steam_overrides(state);
    match backend.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "auto" | "reset" | "default") => {
            record.backends.remove(app_id);
        }
        Some(valid @ ("dxmt" | "dxvk" | "d3dmetal" | "wined3d")) => {
            record.backends.insert(app_id.to_owned(), valid.to_owned());
        }
        Some(other) => {
            return Err(invalid(format!(
                "unsupported Steam graphics backend '{other}'; expected auto, dxmt, dxvk, d3dmetal, or wined3d"
            )));
        }
    }
    replace_record(&steam_overrides_path(state), &record)
}

fn replace_record<T: Serialize>(path: &Path, record: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("toml.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    write_record(&tmp, record)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn launch_steam_game(app_id: &str) -> Result<()> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("Steam App ID must contain only ASCII digits."));
    }
    let state = state_root();
    let compat = lookup_compat_fix("steam", app_id).ok().flatten();
    let mut extra_envs = BTreeMap::new();
    let mut compat_overrides = None;
    let mut extra = vec![OsString::from("-applaunch"), OsString::from(app_id)];
    let compat_backend = compat
        .as_ref()
        .and_then(|fix| fix.recommended_backend.clone());
    if let Some(fix) = compat {
        extra_envs = fix.env.clone();
        compat_overrides = fix.dll_overrides_string();
        for arg in &fix.args_append {
            extra.push(OsString::from(arg));
        }
    }
    // Precedence: user per-game override > curated macOS compat override > Steam default (DXMT).
    let backend_override = get_steam_game_backend_in(&state, app_id).or(compat_backend);
    open_with_extra_args_and_env(
        &state,
        &selected_wine()?,
        &application("steam")?,
        &extra,
        &extra_envs,
        compat_overrides.as_deref(),
        backend_override.as_deref(),
    )
}

/// Cleanly stop, optionally back up saves, and delete a managed launcher store.
pub fn delete_application(id: &str, backup_saves: bool) -> Result<DeleteReport> {
    let app = application(id)?;
    let state = state_root();
    let root = confined(&state, &format!("stores/{}", app.recipe.id))?;
    let installation = ManagedInstallation::load(&root)?;
    let report = installation.delete_with_saves_root(
        backup_saves,
        &CellarSpace::at(&state).saves_dir(),
        Duration::from_secs(30),
    )?;
    let setup_dir = confined(&state, &format!("stores/{}-setup", app.recipe.id))?;
    if setup_dir.is_dir() {
        let _ = fs::remove_dir_all(&setup_dir);
    }
    Ok(report)
}

#[cfg(test)]
fn open(state: &Path, wine: &Path, app: &Application) -> Result<()> {
    open_with_extra_args(state, wine, app, &[])
}

fn open_with_extra_args(
    state: &Path,
    wine: &Path,
    app: &Application,
    extra_args: &[OsString],
) -> Result<()> {
    open_with_extra_args_and_env(state, wine, app, extra_args, &BTreeMap::new(), None, None)
}

fn open_with_extra_args_and_env(
    state: &Path,
    wine: &Path,
    app: &Application,
    extra_args: &[OsString],
    extra_envs: &BTreeMap<String, String>,
    compat_overrides: Option<&str>,
    backend_override: Option<&str>,
) -> Result<()> {
    let recipe = &app.recipe;
    let stores = regular_directory(&confined(state, "stores")?)?;
    let root = confined(&stores, &recipe.id)?;
    // Existing installations keep their pinned engine when the default changes.
    let bound = ManagedInstallation::read_binding(&root)?.0.wine;
    let wine = if bound != wine && std::env::var_os("PORTCELLAR_WINE").is_none() {
        let known = discover_runtime_bundles(&CellarSpace::at(state))
            .iter()
            .any(|rt| rt.wine == bound)
            || app_roots()
                .iter()
                .any(|dir| dir.join("Wine Stable.app/Contents/Resources/wine/bin/wine") == bound);
        if !known {
            return Err(invalid(
                "The original Wine runtime is unavailable. The prefix was preserved.",
            ));
        }
        &bound
    } else {
        wine
    };
    let installation = load_owned(
        &root,
        wine,
        &stores.join(format!("{}-setup", recipe.id)),
        app,
    )?;
    if !recipe.dependencies.is_empty() {
        provision_dependencies(&installation, &recipe.dependencies, false)?;
    }
    let korean_overwatch = std::env::var("PORTCELLAR_KOREAN_OVERWATCH")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if recipe.id == "battle-net" && korean_overwatch {
        let _ = provision_dependencies(&installation, &["digicert-assured-root".to_owned()], false);
    }
    if recipe.id == "steam" {
        if let Ok(mounted_drives) =
            super::super::store_library::sync_steam_library_symlinks(&CellarSpace::at(state))
        {
            if !mounted_drives.is_empty() {
                let sys_reg = fs::read_to_string(installation.root.join("prefix/system.reg"))
                    .unwrap_or_default();
                let missing: Vec<(String, &'static str)> = mounted_drives
                    .iter()
                    .map(|(letter, _)| format!("{letter}:"))
                    .filter(|key| !sys_reg.contains(&format!("\"{key}\"=\"hd\"")))
                    .map(|key| (key, "hd"))
                    .collect();
                if !missing.is_empty() {
                    let pairs: Vec<(&str, &str)> =
                        missing.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                    let _ = installation.apply_registry_pairs(
                        r"HKLM\Software\Wine\Drives",
                        &pairs,
                        Duration::from_secs(60),
                    );
                }
            }
        }
    }
    let _lock = installation.acquire()?;
    installation.ensure_idle()?;
    let mut client = managed_client(state, app)
        .ok_or_else(|| invalid(format!("{} setup has not completed.", recipe.name)))?;
    provision_registry(&installation, wine, app)?;
    let drive_c = confined(&installation.root, "prefix/drive_c")?;
    apply_recipe_prelaunch(&drive_c, recipe)?;
    if recipe.id == "steam" {
        // Missing launch options must not keep Steam from opening.
        let written = macos_steam_launch_args()
            .and_then(|wanted| steam_options::apply(state, &drive_c, &wanted));
        if let Err(error) = written {
            eprintln!("Could not update Steam launch options: {error}");
        }
    }
    let effective_graphics = backend_override.or(recipe.graphics_backend.as_deref());
    let graphics_plan = provision_launcher_graphics(state, wine, &client, effective_graphics)?;
    // The bootstrapper can replace itself twice (Steam: bootstrap, then x64).
    // A bare restart code is insufficient evidence of an update.
    let mut previous = sha256(&client)?;
    let mut restarts = 0;
    loop {
        let shimmed = shim::apply(&drive_c, &app.shims, shim::build_wrapper)?;
        let mut args = vec![windows_path(&installation.root, &client)?];
        args.extend(recipe.launch.args.iter().map(OsString::from));
        if shimmed > 0 {
            args.extend(recipe.launch.args_when_shimmed.iter().map(OsString::from));
        }
        args.extend(extra_args.iter().cloned());
        let mut envs = installation.environment(false)?;
        for (k, v) in extra_envs {
            envs.entry(k.clone()).or_insert_with(|| v.clone());
        }
        if korean_overwatch {
            envs.entry("WINEMAC_SCREEN_READBACK".into())
                .or_insert_with(|| "1".into());
        }
        if let Some(compat_ov) = compat_overrides {
            let existing = envs.get("WINEDLLOVERRIDES").cloned().unwrap_or_default();
            envs.insert(
                "WINEDLLOVERRIDES".into(),
                if existing.is_empty() {
                    compat_ov.to_owned()
                } else {
                    format!("{existing};{compat_ov}")
                },
            );
        }
        if let Some(extra_overrides) = &graphics_plan.dll_overrides {
            let existing = envs.get("WINEDLLOVERRIDES").cloned().unwrap_or_default();
            envs.insert(
                "WINEDLLOVERRIDES".into(),
                if existing.is_empty() {
                    extra_overrides.clone()
                } else {
                    format!("{extra_overrides};{existing}")
                },
            );
        }
        if let Some(layer) = graphics_plan.builtin {
            envs.insert("PORTCELLAR_WINE_GRAPHICS".into(), layer.into());
        }
        if let Some(graphics_dir) = &graphics_plan.graphics_dir {
            envs.insert(
                "PORTCELLAR_WINE_GRAPHICS_DIR".into(),
                graphics_dir.to_string_lossy().into_owned(),
            );
        }
        if let Some(d3d_root) = &graphics_plan.d3dmetal_root {
            super::super::bundle::insert_metal_guard(&mut envs);
            let external = if d3d_root.join("external").is_dir() {
                d3d_root.join("external")
            } else {
                d3d_root.clone()
            };
            let shared = external.join("libd3dshared.dylib");
            if shared.is_file() {
                envs.insert(
                    "CX_APPLEGPTK_LIBD3DSHARED_PATH".into(),
                    shared.to_string_lossy().into_owned(),
                );
            }
            let existing_dyld = envs
                .get("DYLD_FALLBACK_LIBRARY_PATH")
                .cloned()
                .unwrap_or_default();
            let ext_str = external.to_string_lossy();
            envs.insert(
                "DYLD_FALLBACK_LIBRARY_PATH".into(),
                if existing_dyld.is_empty() {
                    ext_str.into_owned()
                } else {
                    format!("{ext_str}:{existing_dyld}")
                },
            );
            let prefix_dir = installation.root.join("prefix");
            if super::super::bundle::prepare_d3dmetal_metalfx_bridge(
                d3d_root,
                prefix_dir.is_dir().then_some(prefix_dir.as_path()),
            )
            .unwrap_or(false)
            {
                envs.entry("D3DM_ENABLE_METALFX".into())
                    .or_insert_with(|| "1".into());
            }
        }
        if let Some(prepend_dir) = &graphics_plan.dll_path_prepend {
            let dir_str = prepend_dir.to_string_lossy();
            for var in ["WINEDLLPATH", "WINEDLLPATH_PREPEND"] {
                let existing = envs.get(var).cloned().unwrap_or_default();
                envs.insert(
                    var.into(),
                    if existing.is_empty() {
                        dir_str.clone().into_owned()
                    } else {
                        format!("{dir_str}:{existing}")
                    },
                );
            }
        }
        let plan = CommandPlan {
            program: installation.binding.wine.clone(),
            args,
            envs,
            current_dir: client.parent().map(Path::to_path_buf),
        };
        let code = installation.run_owned(&plan, None, &AtomicBool::new(false), false)?;
        if code == 0 {
            return Ok(());
        }
        if Some(code) != recipe.launch.restart_exit_code || restarts >= 2 {
            return Err(invalid(format!("{} exited with code {code}.", recipe.name)));
        }
        installation.recheck()?;
        installation.ensure_idle()?;
        client = find_client(&installation.root, recipe)?
            .ok_or_else(|| invalid(format!("{} is no longer installed.", recipe.name)))?;
        let current = sha256(&client)?;
        if current == previous {
            return Err(invalid(format!(
                "{} requested a restart without updating its executable.",
                recipe.name
            )));
        }
        previous = current;
        restarts += 1;
    }
}

/// Remove stale lock files and write declarative companion files below `drive_c`.
pub(crate) fn apply_recipe_prelaunch(drive_c: &Path, recipe: &Recipe) -> Result<()> {
    for rel in &recipe.cleanup_paths {
        let target = confined(drive_c, rel)?;
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_file()) {
            fs::remove_file(&target)?;
        }
    }
    for file in &recipe.files {
        let target = confined(drive_c, &file.path)?;
        let Some(parent) = target.parent() else {
            continue;
        };
        if file.only_if_parent_exists && !parent.is_dir() {
            continue;
        }
        fs::create_dir_all(parent)?;
        if fs::read_to_string(&target).ok().as_deref() != Some(file.content.as_str()) {
            fs::write(&target, file.content.as_bytes())?;
        }
    }
    Ok(())
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct LauncherGraphicsPlan {
    pub dll_overrides: Option<String>,
    pub dll_path_prepend: Option<PathBuf>,
    builtin: Option<&'static str>,
    graphics_dir: Option<PathBuf>,
    d3dmetal_root: Option<PathBuf>,
}

/// Wire open-source DXMT (LGPL-2.1-or-later), DXVK-macOS (Zlib), or a user-bound
/// local Apple D3DMetal installation for a 64-bit launcher or Steam game.
pub(crate) fn provision_launcher_graphics(
    state: &Path,
    wine: &Path,
    client_exe: &Path,
    requested: Option<&str>,
) -> Result<LauncherGraphicsPlan> {
    let Some(mode) = requested else {
        return Ok(LauncherGraphicsPlan::default());
    };
    if mode == "wined3d" {
        return Ok(LauncherGraphicsPlan {
            dll_overrides: Some("d3d10core,d3d11,dxgi=b".into()),
            ..LauncherGraphicsPlan::default()
        });
    }
    if mode == "d3dmetal" {
        let cellar = CellarSpace::at(state);
        if let Some(bound) = super::super::bundle::read_local_d3dmetal(&cellar) {
            let wine_dir = bound.path.join("wine");
            return Ok(LauncherGraphicsPlan {
                dll_overrides: Some(
                    "d3d10,d3d11,d3d12,d3d12core,dxgi=b;d3d11,d3d12,dxgi=n,b".into(),
                ),
                dll_path_prepend: None,
                builtin: wine_dir.is_dir().then_some("d3dmetal"),
                graphics_dir: wine_dir.is_dir().then_some(wine_dir),
                d3dmetal_root: Some(bound.path),
            });
        }
    }
    let Some(client_dir) = client_exe.parent() else {
        return Ok(LauncherGraphicsPlan::default());
    };
    let wine_root = wine.parent().and_then(Path::parent);
    let bundle = wine_root.and_then(inspect_runtime_bundle);
    let has_winemetal = bundle.as_ref().is_some_and(|rt| rt.supports_dxmt_macdrv);
    if has_winemetal
        && bundle.as_ref().is_some_and(|rt| rt.id == CELLAR_WINE)
        && matches!(mode, "auto-64" | "bundled" | "dxmt" | "dxvk")
    {
        let layer = if mode == "dxvk" { "dxvk" } else { "dxmt" };
        return Ok(LauncherGraphicsPlan {
            dll_overrides: Some("d3d10core,d3d11,dxgi,winemetal=b".into()),
            dll_path_prepend: None,
            builtin: Some(layer),
            graphics_dir: None,
            d3dmetal_root: None,
        });
    }

    let cellar = CellarSpace::at(state);
    let layers = discover_graphics_layers(&cellar);

    // Prefer open-source DXMT when Wine ships winemetal; otherwise DXVK-macOS.
    if matches!(mode, "auto-64" | "dxmt") && has_winemetal {
        if let Some(dxmt_root) = layers.dxmt_root {
            if let Ok(subdir) = payload_arch_dir(&dxmt_root, "x64") {
                if DXMT_LIBRARIES
                    .iter()
                    .all(|dll| dxmt_root.join(subdir).join(dll).is_file())
                {
                    for dll in DXMT_LIBRARIES {
                        let src = dxmt_root.join(subdir).join(dll);
                        let dst = client_dir.join(dll);
                        if !dst.is_file() || sha256(&dst).ok() != sha256(&src).ok() {
                            fs::copy(&src, &dst)?;
                        }
                    }
                    let prepend = dxmt_root
                        .join("x86_64-unix/winemetal.so")
                        .is_file()
                        .then_some(dxmt_root);
                    return Ok(LauncherGraphicsPlan {
                        dll_overrides: Some("d3d10core,d3d11,dxgi=n,b;winemetal=b".into()),
                        dll_path_prepend: prepend,
                        ..LauncherGraphicsPlan::default()
                    });
                }
            }
        }
    }

    if matches!(mode, "auto-64" | "dxvk") {
        if let Some(dxvk_root) = layers.dxvk_root {
            if let Ok(subdir) = payload_arch_dir(&dxvk_root, "x64") {
                // Standalone DXVK on stock Wine requires BOTH d3d11.dll and dxgi.dll.
                let required = ["d3d11.dll", "dxgi.dll", "d3d10core.dll"];
                if required
                    .iter()
                    .all(|dll| dxvk_root.join(subdir).join(dll).is_file())
                {
                    for dll in required {
                        let src = dxvk_root.join(subdir).join(dll);
                        let dst = client_dir.join(dll);
                        if !dst.is_file() || sha256(&dst).ok() != sha256(&src).ok() {
                            fs::copy(&src, &dst)?;
                        }
                    }
                    return Ok(LauncherGraphicsPlan {
                        dll_overrides: Some("d3d10core,d3d11,dxgi=n,b".into()),
                        ..LauncherGraphicsPlan::default()
                    });
                }
                // Verified DXVK-macOS builtin archive (installed with component.toml) uses
                // WINEDLLPATH_PREPEND alongside Wine's built-in dxgi.dll without mutating drive_c.
                if dxvk_root.join("component.toml").is_file()
                    && dxvk_root.join("x86_64-windows/d3d11.dll").is_file()
                    && dxvk_root.join("x86_64-windows/d3d10core.dll").is_file()
                {
                    return Ok(LauncherGraphicsPlan {
                        dll_overrides: Some("d3d10core,d3d11=b".into()),
                        dll_path_prepend: Some(dxvk_root),
                        ..LauncherGraphicsPlan::default()
                    });
                }
            }
        }
    }

    Ok(LauncherGraphicsPlan::default())
}

/// Apply the recipe's registry values once per version of the recipe's list.
fn provision_registry(
    installation: &ManagedInstallation,
    wine: &Path,
    app: &Application,
) -> Result<()> {
    let values = BTreeMap::from([("registry", &app.recipe.registry)]);
    let text = toml::to_string(&values).map_err(|error| invalid(error.to_string()))?;
    let digest = managed_files::sha256_bytes(text.as_bytes())?;
    let record = confined(
        &installation.root,
        &format!(
            ".portcellar-{}-registry-{}.toml",
            app.recipe.id,
            &digest[..16]
        ),
    )?;
    if record.try_exists()? {
        return Ok(());
    }
    let runtime = installation.runtime();
    for RegistryValue {
        key,
        name,
        value_type,
        data,
    } in &app.recipe.registry
    {
        let reg_type = value_type.as_deref().unwrap_or("REG_SZ");
        let mut plan =
            super::super::wine::wine_reg_add_typed_plan(wine, &runtime, key, name, reg_type, data);
        plan.envs = installation.environment(false)?;
        if installation.run_owned(
            &plan,
            Some(Duration::from_secs(30)),
            &AtomicBool::new(false),
            false,
        )? != 0
        {
            return Err(invalid(format!("Could not set {key}\\{name}.")));
        }
    }
    write_record(&record, &values)
}

pub fn install_windows_steam() -> Result<PathBuf> {
    install_application("steam")
}

/// Install the vendor's application into a dedicated, owned prefix.
/// Never enroll a user's existing installation or run the client to test login.
pub fn install_application(id: &str) -> Result<PathBuf> {
    macos_execution()?;
    let state = state_root();
    let app = application(id)?;
    if let Some(client) = managed_client(&state, &app) {
        return Ok(client);
    }
    setup(&state, &selected_wine()?, &app, download)
}

fn selected_wine() -> Result<PathBuf> {
    let wine = match std::env::var_os("PORTCELLAR_WINE") {
        Some(path) => PathBuf::from(path),
        None => {
            let cellar = CellarSpace::open_default();
            if let Some(bundle) = discover_runtime_bundles(&cellar).into_iter().next() {
                bundle.wine
            } else {
                app_roots()
                    .into_iter()
                    .map(|root| root.join("Wine Stable.app/Contents/Resources/wine/bin/wine"))
                    .find(|path| path.is_file())
                    .ok_or_else(|| {
                        invalid(
                            "Install Wine Stable in Applications or build a Cellar runtime first.",
                        )
                    })?
            }
        }
    };
    let wine = regular_file(&wine)?;
    if crate::wine_engine_kind_for_path(&wine) != EngineKind::Wine {
        return Err(invalid("Setup requires a standalone Wine installation."));
    }
    Ok(wine)
}

fn download(url: &str, max_bytes: u64, output: &Path) -> Result<()> {
    let status = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--proto",
            "=https",
            "--location",
            "--proto-redir",
            "=https",
        ])
        .args(["--fail", "--silent", "--max-time", "1800"])
        .args(["--speed-limit", "10240", "--speed-time", "60"])
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg("--output")
        .arg(output)
        .arg(url)
        .env_clear()
        .status()?;
    if !status.success() {
        return Err(invalid(
            "Could not download the installer. Check your connection and try again.",
        ));
    }
    Ok(())
}

fn setup(
    state: &Path,
    wine: &Path,
    app: &Application,
    fetch: impl FnOnce(&str, u64, &Path) -> Result<()>,
) -> Result<PathBuf> {
    let recipe = &app.recipe;
    reject_managed_path(state)?;
    let stores = confined(state, "stores")?;
    fs::create_dir_all(&stores)?;
    let stores = regular_directory(&stores)?;
    let root = confined(&stores, &recipe.id)?;
    let source = confined(&stores, &format!("{}-setup", recipe.id))?;
    if root.try_exists()? && find_client(&root, recipe)?.is_none() {
        // A setup that never produced the application (for example one bound to a
        // runtime removed by an app update) is kept aside instead of blocking a retry.
        if let Err(err) = load_owned(&root, wine, &source, app) {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let aside = confined(&stores, &format!("{}.incomplete-{stamp}", recipe.id))?;
            fs::rename(&root, &aside).map_err(|_| err)?;
        }
    }
    let installation = if root.try_exists()? {
        load_owned(&root, wine, &source, app)?
    } else {
        fs::create_dir_all(&source)?;
        let request = InstallationRequest {
            id: recipe.id.clone(),
            module_id: format!("{}-client", recipe.id),
            variant_id: "windows".into(),
            profile_id: "bootstrap".into(),
            source_root: source.clone(),
            wine: wine.to_owned(),
            dxmt_root: None,
        };
        let shared_g = match recipe.id.as_str() {
            "steam" => {
                let dir = CellarSpace::at(state).steam_library_dir();
                fs::create_dir_all(&dir)?;
                Some(dir)
            }
            "gog-galaxy" => {
                let dir = CellarSpace::at(state).gog_library_dir();
                fs::create_dir_all(&dir)?;
                Some(dir)
            }
            _ => None,
        };
        ManagedInstallation::create_from_profile_extended(
            &root,
            &request,
            &app.profile(),
            None,
            None,
            shared_g.as_deref(),
            false,
        )?
    };
    let _lock = installation.acquire()?;
    installation.ensure_idle()?;
    if let Some(client) = managed_client(state, app) {
        return Ok(client);
    }
    if find_client(&root, recipe)?.is_some() {
        return Err(invalid(format!(
            "An incomplete {} setup already contains the application. Files were preserved.",
            recipe.name
        )));
    }
    let extension = recipe.installer.extension().unwrap_or("exe");
    let existing = match &recipe.installer.sha256 {
        Some(hash) => {
            Some(confined(&source, &format!("{hash}.{extension}"))?).filter(|p| p.is_file())
        }
        None => latest_download(&source, extension)?,
    };
    let installer = match existing {
        Some(installer) => installer,
        None => {
            let partial = confined(&source, ".download.part")?;
            let _ = fs::remove_file(&partial);
            fetch(&recipe.installer.url, recipe.installer.max_bytes, &partial)?;
            let hash = sha256(&partial)?;
            if recipe
                .installer
                .sha256
                .as_ref()
                .is_some_and(|pinned| *pinned != hash)
            {
                fs::remove_file(&partial)?;
                return Err(invalid(format!(
                    "The vendor's download differs from the verified {} installer. Update PortCellar before retrying.",
                    recipe.name
                )));
            }
            let installer = confined(&source, &format!("{hash}.{extension}"))?;
            fs::rename(&partial, &installer)?;
            installer
        }
    };
    let hash = sha256(&installer)?;
    let args: Vec<OsString> = recipe.installer.args.iter().map(OsString::from).collect();
    let code = installation.install_locked(
        &installer,
        &args,
        Duration::from_secs(recipe.installer.timeout_seconds),
        Some(&hash),
        recipe.installer.stop_on_exit,
    )?;
    let produced = find_client(&root, recipe)?;
    let verified = match (&produced, &recipe.installer.installed_sha256) {
        (Some(client), Some(expected)) => sha256(client)? == *expected,
        (produced, _) => produced.is_some(),
    };
    if code != 0 || !verified {
        return Err(invalid(format!(
            "{} setup did not produce the expected application (exit code {code}). The installation was retained.",
            recipe.name
        )));
    }
    write_record(
        &confined(&root, &app.marker())?,
        &BTreeMap::from([("installer_sha256", hash)]),
    )?;
    produced.ok_or_else(|| invalid("installed application disappeared"))
}

/// An unpinned installer downloaded earlier, so a failed setup can be retried offline.
fn latest_download(source: &Path, extension: &str) -> Result<Option<PathBuf>> {
    let mut found = None;
    for entry in fs::read_dir(source)? {
        let path = entry?.path();
        let named = path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| managed_files::digest(stem).is_ok());
        if named && path.extension().and_then(|s| s.to_str()) == Some(extension) {
            found = Some(path);
        }
    }
    Ok(found)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn every_application_parses() {
        let apps = managed_applications().unwrap();
        assert!(apps.iter().any(|(id, _)| id == "steam"));
        let mut ids: Vec<_> = apps.iter().map(|(id, _)| id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), apps.len());
    }

    #[test]
    fn prelaunch_cleans_gog_stale_lock_and_provisions_ubisoft_vulkan_json() {
        let tmp = std::env::temp_dir().join(format!("pc-prelaunch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let drive_c = tmp.join("drive_c");
        let lock_dir = drive_c.join("ProgramData/GOG.com/Galaxy/lock-files");
        let lock_file = lock_dir.join("GalaxyClient.exe-galaxy-client.lock");
        fs::create_dir_all(&lock_dir).unwrap();
        fs::write(&lock_file, b"stale").unwrap();

        let gog = application("gog-galaxy").unwrap();
        apply_recipe_prelaunch(&drive_c, &gog.recipe).unwrap();
        assert!(!lock_file.exists());

        let ubisoft = application("ubisoft-connect").unwrap();
        // Parent missing -> file not created when only_if_parent_exists = true.
        apply_recipe_prelaunch(&drive_c, &ubisoft.recipe).unwrap();
        let icd = drive_c
            .join("Program Files (x86)/Ubisoft/Ubisoft Game Launcher/vk_swiftshader_icd.json");
        assert!(!icd.exists());

        // Parent present -> vk_swiftshader_icd.json written cleanly as valid JSON.
        fs::create_dir_all(icd.parent().unwrap()).unwrap();
        apply_recipe_prelaunch(&drive_c, &ubisoft.recipe).unwrap();
        let written = fs::read_to_string(&icd).unwrap();
        assert!(
            !written.contains("\\n"),
            "unexpected literal \\n in {written:?}"
        );
        assert!(
            written.ends_with("}\n"),
            "expected JSON object followed by newline: {written:?}"
        );
        assert!(
            written.contains(r#""library_path": ".\\vk_swiftshader.dll""#),
            "expected valid escaped Windows path in {written:?}"
        );
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn launcher_graphics_prefers_dxmt_with_winemetal_and_requires_standalone_dxgi_for_dxvk() {
        let tmp = std::env::temp_dir().join(format!("pc-lfx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let state = tmp.join("state");
        let rt = state.join("runtimes/cellar-wine-test");
        fs::create_dir_all(rt.join("bin")).unwrap();
        fs::create_dir_all(rt.join("lib/dxmt/x86_64-unix")).unwrap();
        fs::create_dir_all(rt.join("lib/dxmt/x86_64-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxmt/i386-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxvk/x86_64-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxvk/i386-windows")).unwrap();
        fs::write(rt.join("bin/wine"), b"wine").unwrap();
        fs::write(rt.join("bin/wineserver"), b"WINEMSYNC").unwrap();
        fs::write(rt.join("lib/dxmt/x86_64-unix/winemetal.so"), b"wm").unwrap();
        for dir in ["x86_64-windows", "i386-windows"] {
            for dll in DXMT_LIBRARIES {
                fs::write(rt.join("lib/dxmt").join(dir).join(dll), b"dxmt").unwrap();
            }
            // Standalone DXVK with d3d11 + dxgi + d3d10core.
            for dll in ["d3d11.dll", "dxgi.dll", "d3d10core.dll"] {
                fs::write(rt.join("lib/dxvk").join(dir).join(dll), b"dxvk").unwrap();
            }
        }

        let client_dir = tmp.join("client");
        fs::create_dir_all(&client_dir).unwrap();
        let client_exe = client_dir.join("Launcher.exe");
        fs::write(&client_exe, b"exe").unwrap();

        fs::write(rt.join("runtime.toml"), "supports_dxmt_macdrv = true\n").unwrap();
        let plan =
            provision_launcher_graphics(&state, &rt.join("bin/wine"), &client_exe, Some("auto-64"))
                .unwrap();
        let ov = plan.dll_overrides.expect("DXMT override");
        assert!(ov.contains("winemetal=b"));
        assert_eq!(fs::read(client_dir.join("d3d11.dll")).unwrap(), b"dxmt");

        // Games never load DLLs from Steam's folder, so `bundled` copies nothing there.
        fs::remove_file(client_dir.join("d3d11.dll")).unwrap();
        let bundled = |wine: &Path| {
            provision_launcher_graphics(&state, wine, &client_exe, Some("bundled")).unwrap()
        };
        assert_eq!(
            bundled(&rt.join("bin/wine")),
            LauncherGraphicsPlan::default()
        );
        assert!(!client_dir.join("d3d11.dll").exists());
        let cellar = state.join("runtimes").join(CELLAR_WINE);
        fs::create_dir_all(cellar.join("bin")).unwrap();
        fs::write(cellar.join("bin/wine"), b"wine").unwrap();
        fs::write(cellar.join("bin/wineserver"), b"WINEMSYNC").unwrap();
        fs::write(cellar.join("runtime.toml"), "supports_dxmt_macdrv = true\n").unwrap();
        assert_eq!(bundled(&cellar.join("bin/wine")).builtin, Some("dxmt"));

        // Without winemetal (stock Wine), auto-64 falls back to standalone DXVK.
        let stock = tmp.join("stock-wine/bin");
        fs::create_dir_all(&stock).unwrap();
        fs::write(stock.join("wine"), b"stock").unwrap();
        let plan2 =
            provision_launcher_graphics(&state, &stock.join("wine"), &client_exe, Some("auto-64"))
                .unwrap();
        assert_eq!(
            plan2.dll_overrides.as_deref(),
            Some("d3d10core,d3d11,dxgi=n,b")
        );
        assert_eq!(fs::read(client_dir.join("d3d11.dll")).unwrap(), b"dxvk");

        // Without dxgi.dll and without a verified component.toml receipt, DXVK is cleanly skipped.
        fs::remove_file(rt.join("lib/dxvk/x86_64-windows/dxgi.dll")).unwrap();
        let plan3 =
            provision_launcher_graphics(&state, &stock.join("wine"), &client_exe, Some("auto-64"))
                .unwrap();
        assert!(plan3.dll_overrides.is_none());

        // With a verified DXVK-macOS builtin receipt, auto-64 uses WINEDLLPATH_PREPEND cleanly.
        fs::write(
            rt.join("lib/dxvk/component.toml"),
            "id = \"dxvk\"\nversion = \"test\"\nlicense = \"zlib\"\nurl = \"https://example.invalid\"\nsha256 = \"0\"\n",
        )
        .unwrap();
        let plan4 =
            provision_launcher_graphics(&state, &stock.join("wine"), &client_exe, Some("auto-64"))
                .unwrap();
        assert_eq!(plan4.dll_overrides.as_deref(), Some("d3d10core,d3d11=b"));
        assert!(plan4.dll_path_prepend.is_some());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn setup_verifies_payloads_and_retries_in_its_own_prefix() {
        let state = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("pc-steam-setup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir(&state).unwrap();
        let wine = state.join("wine");
        let server = state.join("wineserver");
        fs::write(&server, "#!/bin/sh\nexit 0\n").unwrap();
        fs::write(
            &wine,
            r#"#!/bin/sh
set -eu
case "$1" in
wineboot.exe) mkdir -p "$WINEPREFIX/drive_c"; touch "$WINEPREFIX/system.reg";;
reg.exe|reg) echo "$*" >> "$WINEPREFIX/reg.log";;
'C:\Steam\Steam.exe')
   case "$(cat Steam.exe)" in
       client)
           test "${2:-}" != -noverifyfiles
           printf update > Steam.exe
           exit 42;;
       update)
           printf ready > Steam.exe
           exit 42;;
       ready) exit 0;;
       stuck) echo attempt >> attempts; exit 42;;
       loop*) printf x >> Steam.exe; exit 42;;
       *) exit 1;;
   esac;;
*) test "$2" = /S
   test "$3" = '/D=C:\Steam'
   mkdir -p "$WINEPREFIX/drive_c/Steam"
   printf client > "$WINEPREFIX/drive_c/Steam/Steam.exe";;
esac
"#,
        )
        .unwrap();
        for path in [&wine, &server] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let installer = managed_files::sha256_bytes(b"installer").unwrap();
        let bootstrap = managed_files::sha256_bytes(b"client").unwrap();
        let mut app = application("steam").unwrap();
        app.recipe.installer.sha256 = Some(installer);
        app.recipe.installer.installed_sha256 = Some(bootstrap);
        let run = |bytes: &'static [u8]| {
            setup(&state, &wine, &app, |_, _, path| {
                Ok(fs::write(path, bytes)?)
            })
        };
        assert!(run(b"wrong").is_err());
        assert!(!state.join("stores/steam/prefix").exists());
        assert!(managed_steam_client(&state).is_none());
        let client = run(b"installer").unwrap();
        assert_eq!(managed_client(&state, &app), Some(client.clone()));
        assert_eq!(run(b"wrong").unwrap(), client);
        open(&state, &wine, &app).unwrap();
        assert_eq!(fs::read(&client).unwrap(), b"ready");
        let registry = state.join("stores/steam/prefix/reg.log");
        assert!(fs::read_to_string(&registry)
            .unwrap()
            .contains("AllowImmovableWindows"));
        let provisioned = fs::read_to_string(&registry).unwrap();
        fs::write(&client, b"stuck").unwrap();
        assert!(open(&state, &wine, &app).is_err());
        assert_eq!(
            fs::read(client.with_file_name("attempts")).unwrap(),
            b"attempt\n"
        );
        assert_eq!(fs::read_to_string(&registry).unwrap(), provisioned);
        fs::write(&client, b"loop").unwrap();
        assert!(open(&state, &wine, &app).is_err());
        assert_eq!(fs::read(&client).unwrap(), b"loopxxx");
        let root = state.join("stores/steam");
        fs::write(root.join(app.marker()), "invalid").unwrap();
        assert!(managed_client(&state, &app).is_none());
        assert!(run(b"installer").is_err());
        assert!(open(&state, &wine, &app).is_err());
        fs::remove_file(root.join(BINDING)).unwrap();
        assert!(run(b"installer").is_err());
        assert_eq!(fs::read(&client).unwrap(), b"loopxxx");
        assert!(!state.join("prefixes").exists());
        fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn preserves_old_binding_rejects_changed_recipe_and_handles_runtime_loss() {
        let state = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("pc-migration-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir_all(state.join("runtimes")).unwrap();

        let make_runtime = |id: &str, tag: &str| {
            let root = state.join("runtimes").join(id);
            let bin = root.join("bin");
            fs::create_dir_all(&bin).unwrap();
            let wine = bin.join("wine");
            let server = bin.join("wineserver");
            fs::write(&server, "#!/bin/sh\nexit 0\n").unwrap();
            fs::write(
                &wine,
                format!(
                    r#"#!/bin/sh
set -eu
case "$1" in
wineboot.exe) mkdir -p "$WINEPREFIX/drive_c"; touch "$WINEPREFIX/system.reg";;
reg.exe|reg) : ;;
'C:\Steam\Steam.exe') printf '%s\n' "{tag}" >> "$WINEPREFIX/runs.log";;
*) mkdir -p "$WINEPREFIX/drive_c/Steam"; printf client > "$WINEPREFIX/drive_c/Steam/Steam.exe";;
esac
"#
                ),
            )
            .unwrap();
            for path in [&wine, &server] {
                fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            wine
        };

        let alpha1_wine = make_runtime("wine-staging-11.23", "alpha1");
        let alpha2_wine = make_runtime(CELLAR_WINE, "alpha2");

        let mut app = application("steam").unwrap();
        app.recipe.installer.sha256 = Some(managed_files::sha256_bytes(b"inst").unwrap());
        app.recipe.installer.installed_sha256 =
            Some(managed_files::sha256_bytes(b"client").unwrap());

        setup(&state, &alpha1_wine, &app, |_, _, p| {
            Ok(fs::write(p, b"inst")?)
        })
        .unwrap();
        let save_file = state.join("stores/steam/prefix/drive_c/user_save.dat");
        fs::write(&save_file, b"important-save").unwrap();

        // Opening with alpha2_wine as the new default keeps the existing alpha1 binding.
        open(&state, &alpha2_wine, &app).unwrap();
        assert_eq!(
            fs::read_to_string(state.join("stores/steam/prefix/runs.log")).unwrap(),
            "alpha1\n"
        );
        assert_eq!(fs::read(&save_file).unwrap(), b"important-save");

        // Changed recipe settings fail safely without mutating the prefix or saves.
        let mut changed = application("steam").unwrap();
        changed.recipe.installer.sha256 = app.recipe.installer.sha256.clone();
        changed.recipe.installer.installed_sha256 = app.recipe.installer.installed_sha256.clone();
        changed
            .recipe
            .environment
            .insert("PORTCELLAR_TEST_DRIFT".into(), "1".into());
        let drift_err = open(&state, &alpha2_wine, &changed)
            .unwrap_err()
            .to_string();
        assert!(
            drift_err.contains("differs"),
            "unexpected error: {drift_err}"
        );
        assert_eq!(fs::read(&save_file).unwrap(), b"important-save");

        // An unfinished setup bound to a removed runtime is set aside, not a dead end.
        let fresh = state.join("fresh");
        fs::create_dir_all(fresh.join("runtimes")).unwrap();
        let old_wine = fresh.join("runtimes/old-wine");
        fs::create_dir_all(&old_wine).unwrap();
        fs::copy(&alpha1_wine, old_wine.join("wine")).unwrap();
        fs::copy(
            alpha1_wine.with_file_name("wineserver"),
            old_wine.join("wineserver"),
        )
        .unwrap();
        assert!(setup(&fresh, &old_wine.join("wine"), &app, |_, _, p| {
            Ok(fs::write(p, b"wrong")?)
        })
        .is_err());
        assert!(find_client(&fresh.join("stores/steam"), &app.recipe)
            .unwrap()
            .is_none());
        fs::remove_dir_all(&old_wine).unwrap();
        setup(&fresh, &alpha2_wine, &app, |_, _, p| {
            Ok(fs::write(p, b"inst")?)
        })
        .unwrap();
        assert!(managed_client(&fresh, &app).is_some());
        let aside: Vec<_> = fs::read_dir(fresh.join("stores"))
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().into_string().ok())
            .filter(|n| n.starts_with("steam.incomplete-"))
            .collect();
        assert_eq!(aside.len(), 1);

        // Removing the originally bound runtime reports loss clearly and preserves the prefix.
        fs::remove_dir_all(state.join("runtimes/wine-staging-11.23")).unwrap();
        let loss_err = open(&state, &alpha2_wine, &app).unwrap_err().to_string();
        assert!(
            loss_err.contains("original Wine runtime is unavailable"),
            "unexpected error: {loss_err}"
        );
        assert_eq!(fs::read(&save_file).unwrap(), b"important-save");

        fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn steam_passes_noverifyfiles_only_when_shim_is_active() {
        let state = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("pc-steam-shim-arg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir(&state).unwrap();
        let wine = state.join("wine");
        let server = state.join("wineserver");
        fs::write(&server, "#!/bin/sh\nexit 0\n").unwrap();
        fs::write(
            &wine,
            r#"#!/bin/sh
set -eu
case "$1" in
wineboot.exe) mkdir -p "$WINEPREFIX/drive_c"; touch "$WINEPREFIX/system.reg";;
reg.exe|reg) : ;;
'C:\Steam\Steam.exe') printf '%s\n' "${2:-<none>}" >> "$WINEPREFIX/args.log";;
*) mkdir -p "$WINEPREFIX/drive_c/Steam"; printf client > "$WINEPREFIX/drive_c/Steam/Steam.exe";;
esac
"#,
        )
        .unwrap();
        for path in [&wine, &server] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut app = application("steam").unwrap();
        app.recipe.installer.sha256 = Some(managed_files::sha256_bytes(b"inst").unwrap());
        app.recipe.installer.installed_sha256 =
            Some(managed_files::sha256_bytes(b"client").unwrap());
        setup(&state, &wine, &app, |_, _, p| Ok(fs::write(p, b"inst")?)).unwrap();

        // Pristine install has no steamwebhelper.exe yet -> must NOT pass -noverifyfiles.
        open(&state, &wine, &app).unwrap();
        assert_eq!(
            fs::read_to_string(state.join("stores/steam/prefix/args.log")).unwrap(),
            "<none>\n"
        );

        // Once steamwebhelper.exe exists and is wrapped by Shim -> MUST pass -noverifyfiles.
        let cef_dir = state.join("stores/steam/prefix/drive_c/Steam/bin/cef/cef.win64");
        fs::create_dir_all(&cef_dir).unwrap();
        fs::write(cef_dir.join("steamwebhelper.exe"), b"vendor").unwrap();
        let applied = shim::apply(
            &state.join("stores/steam/prefix/drive_c"),
            &app.shims,
            |r| {
                let p = state.join(format!("wrap-{}.exe", r.id));
                fs::write(&p, r.marker()?)?;
                Ok(p)
            },
        )
        .unwrap();
        assert_eq!(applied, 1);

        open(&state, &wine, &app).unwrap();
        assert_eq!(
            fs::read_to_string(state.join("stores/steam/prefix/args.log")).unwrap(),
            "<none>\n-noverifyfiles\n"
        );
        fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn maps_runtime_share_drive_r_when_gecko_present_without_restoring_z() {
        let state = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("pc-drive-r-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        let rt_root = state.join("runtimes/cellar-wine-11.0-cx26");
        fs::create_dir_all(rt_root.join("bin")).unwrap();
        fs::create_dir_all(rt_root.join("share/wine/gecko")).unwrap();
        let wine = rt_root.join("bin/wine");
        let server = rt_root.join("bin/wineserver");
        fs::write(&server, "#!/bin/sh\nexit 0\n").unwrap();
        fs::write(
            &wine,
            r#"#!/bin/sh
set -eu
case "$1" in
wineboot.exe)
  mkdir -p "$WINEPREFIX/drive_c" "$WINEPREFIX/dosdevices"
  ln -s / "$WINEPREFIX/dosdevices/z:"
  touch "$WINEPREFIX/system.reg"
  ;;
reg.exe|reg) : ;;
*) mkdir -p "$WINEPREFIX/drive_c/Steam"; printf client > "$WINEPREFIX/drive_c/Steam/Steam.exe";;
esac
"#,
        )
        .unwrap();
        for path in [&wine, &server] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut app = application("steam").unwrap();
        app.recipe.installer.sha256 = Some(managed_files::sha256_bytes(b"inst").unwrap());
        app.recipe.installer.installed_sha256 =
            Some(managed_files::sha256_bytes(b"client").unwrap());
        setup(&state, &wine, &app, |_, _, p| Ok(fs::write(p, b"inst")?)).unwrap();

        let dos = state.join("stores/steam/prefix/dosdevices");
        assert!(
            fs::symlink_metadata(dos.join("z:")).is_err(),
            "Z: must stay removed"
        );
        assert_eq!(
            fs::read_link(dos.join("r:")).unwrap(),
            rt_root.join("share/wine")
        );
        fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn steam_per_game_backend_overrides_persist_and_reset() {
        let state = std::env::temp_dir().join(format!("pc-steam-ov-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        assert_eq!(get_steam_game_backend_in(&state, "374320"), None);

        set_steam_game_backend_in(&state, "374320", Some("dxvk")).unwrap();
        assert_eq!(
            get_steam_game_backend_in(&state, "374320").as_deref(),
            Some("dxvk")
        );

        set_steam_game_backend_in(&state, "374320", Some("d3dmetal")).unwrap();
        assert_eq!(
            get_steam_game_backend_in(&state, "374320").as_deref(),
            Some("d3dmetal")
        );

        set_steam_game_backend_in(&state, "374320", Some("auto")).unwrap();
        assert_eq!(get_steam_game_backend_in(&state, "374320"), None);

        assert!(set_steam_game_backend_in(&state, "374320", Some("bogus")).is_err());
        assert!(set_steam_game_backend_in(&state, "not-digits", Some("dxvk")).is_err());
        let _ = fs::remove_dir_all(&state);
    }
}
