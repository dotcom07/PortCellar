//! Managed launchers: each application is a Cellar Recipe (provisioning) and a
//! Cellar Shim (launch-time compatibility rules) under `components/<id>/`.

use super::super::{
    bundle::discover_runtime_bundles,
    cellar::CellarSpace,
    provision::provision_dependencies,
    recipe::{Recipe, RegistryValue},
    shim::{self, ShimDatabase},
};
use super::*;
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

/// Launch a Steam game by numeric App ID through the managed Windows Steam prefix.
pub fn launch_steam_game(app_id: &str) -> Result<()> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("Steam App ID must contain only ASCII digits."));
    }
    let extra = [OsString::from("-applaunch"), OsString::from(app_id)];
    open_with_extra_args(
        &state_root(),
        &selected_wine()?,
        &application("steam")?,
        &extra,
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
    let recipe = &app.recipe;
    let stores = regular_directory(&confined(state, "stores")?)?;
    let installation = load_owned(
        &confined(&stores, &recipe.id)?,
        wine,
        &stores.join(format!("{}-setup", recipe.id)),
        app,
    )?;
    if !recipe.dependencies.is_empty() {
        provision_dependencies(&installation, &recipe.dependencies, false)?;
    }
    let _lock = installation.acquire()?;
    installation.ensure_idle()?;
    let mut client = managed_client(state, app)
        .ok_or_else(|| invalid(format!("{} setup has not completed.", recipe.name)))?;
    provision_registry(&installation, wine, app)?;
    let drive_c = confined(&installation.root, "prefix/drive_c")?;
    // The bootstrapper can replace itself twice (Steam: bootstrap, then x64).
    // A bare restart code is insufficient evidence of an update.
    let mut previous = sha256(&client)?;
    let mut restarts = 0;
    loop {
        shim::apply(&drive_c, &app.shims, shim::build_wrapper)?;
        let mut args = vec![windows_path(&installation.root, &client)?];
        args.extend(recipe.launch.args.iter().map(OsString::from));
        args.extend(extra_args.iter().cloned());
        let plan = CommandPlan {
            program: installation.binding.wine.clone(),
            args,
            envs: installation.environment(false)?,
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
    for RegistryValue { key, name, data } in &app.recipe.registry {
        let mut plan = super::super::wine::wine_reg_add_plan(wine, &runtime, key, name, data);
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
   test "$2" = -noverifyfiles
   case "$(cat Steam.exe)" in
       client) printf update > Steam.exe; exit 42;;
       update) printf ready > Steam.exe; exit 42;;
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
}
