mod launcher;
use super::{
    bundle::{inspect_runtime_bundle, validate_local_d3dmetal, CELLAR_WINE},
    cellar::{
        backup_container_saves, detect_new_executables, isolate_user_profile_dirs,
        recommend_graphics_backend, snapshot_executables, CellarSpace, DetectedExecutable,
    },
    managed_files::{self, confined, invalid, read_record, sha256, write_record},
    stage::prepare_game_runtime_stage_at,
    wine::{game_wine_installer_env, game_wine_launch_env},
    GameRuntimeStage,
};
use crate::{
    CommandPlan, GameModuleCatalog, GameProfile, GenericGameProfile, GraphicsBackend, Result,
    SteamIntegration, WineMacDriverConfig, WineSteamRuntime,
};
pub(crate) use launcher::managed_steam_client;
pub use launcher::{
    delete_application, get_steam_game_backend, install_application, install_windows_steam,
    launch_steam_game, managed_applications, managed_launcher_statuses, open_application,
    open_windows_steam, prebuild_shim_wrappers, set_steam_game_backend, LauncherStatus,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const BINDING: &str = ".portcellar-installation.toml";
const SESSION: &str = ".portcellar-session.toml";
const STOP_REQUEST: &str = ".portcellar-stop-request.toml";

#[derive(Debug, Clone)]
pub struct InstallationRequest {
    pub id: String,
    pub module_id: String,
    pub variant_id: String,
    pub profile_id: String,
    pub source_root: PathBuf,
    pub wine: PathBuf,
    pub dxmt_root: Option<PathBuf>,
}

/// Request to create a standalone managed installation without a catalog module.
#[derive(Debug, Clone)]
pub struct GenericInstallationRequest {
    pub id: String,
    pub name: String,
    pub windows_exe: String,
    pub source_root: PathBuf,
    /// Move the game folder into the container on first use instead of copying it.
    pub move_source: bool,
    pub wine: PathBuf,
    pub backend: GraphicsBackend,
    pub dxmt_root: Option<PathBuf>,
    pub dxvk_root: Option<PathBuf>,
    pub d3dmetal_root: Option<PathBuf>,
    pub windows_version: Option<String>,
    pub launch_arguments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteReport {
    pub removed_root: PathBuf,
    /// Where a game folder that had been moved into the container was put back.
    pub returned_game: Option<PathBuf>,
    pub save_backup: Option<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    format_version: String,
    id: String,
    module_id: String,
    variant_id: String,
    profile_id: String,
    source_root: PathBuf,
    /// `stage/game` is the original folder itself; `source_root` is where it came from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    moved: bool,
    wine: PathBuf,
    wine_sha256: String,
    wineserver_sha256: String,
    dxmt_root: Option<PathBuf>,
    dxmt_sha256: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dxvk_root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dxvk_sha256: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    d3dmetal_root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    d3dmetal_sha256: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shared_drive_g: Option<PathBuf>,
    profile: toml::Table,
}

pub(crate) struct InstallationSummary {
    pub id: String,
    pub module_id: String,
    pub profile_name: String,
    pub staged_exe: Option<PathBuf>,
}

#[derive(Debug)]
pub struct ManagedInstallation {
    root: PathBuf,
    binding: Binding,
    binding_sha256: String,
    profile: GenericGameProfile,
}

impl ManagedInstallation {
    pub fn create(
        root: &Path,
        catalog: &GameModuleCatalog,
        request: &InstallationRequest,
    ) -> Result<Self> {
        let profile = catalog
            .profile(&request.module_id, &request.variant_id, &request.profile_id)
            .ok_or_else(|| invalid("module/variant/profile tuple was not found"))?;
        Self::create_from_profile(root, request, profile)
    }

    /// Create a managed standalone container without requiring a catalog module.
    pub fn create_generic(root: &Path, request: &GenericInstallationRequest) -> Result<Self> {
        slug(&request.id)?;
        if request.name.trim().is_empty() {
            return Err(invalid("generic installation requires a non-empty name"));
        }
        let mut profile = GenericGameProfile::new(
            format!("generic-{}", request.id),
            &request.name,
            &request.windows_exe,
        )
        .with_steam_integration(SteamIntegration::None)
        .with_graphics_backend(request.backend)
        .with_wine_windows_version(request.windows_version.as_deref().unwrap_or("win10"));
        // Automatically inherit Compatibility DB defaults and select graphics backend
        // (PortCellar macOS overrides first, then PCGamingWiki graphics API) when GOG metadata is present.
        if let Some(gog) = super::cellar::discover_gog_games(&request.source_root)
            .ok()
            .and_then(|games| games.into_iter().next())
        {
            if let Ok(Some(fix)) = super::compat_db::lookup_compat_fix("gog", &gog.game_id) {
                if request.backend == GraphicsBackend::Auto {
                    let caps = super::compat_db::RuntimeGraphicsCapabilities::detect(
                        &super::cellar::CellarSpace::open_default(),
                    );
                    let decision = fix.recommend_backend(caps);
                    if !matches!(
                        decision.backend,
                        GraphicsBackend::Scgl | GraphicsBackend::Vkd3d
                    ) {
                        profile = profile.with_graphics_backend(decision.backend);
                    }
                }
                for (k, v) in &fix.env {
                    profile = profile.with_runtime_environment(k, v);
                }
                if let Some(ov) = fix.dll_overrides_string() {
                    profile = profile.with_runtime_environment("WINEDLLOVERRIDES", ov);
                }
                for arg in &fix.args_append {
                    profile = profile.with_launch_argument(arg);
                }
            }
        }
        for arg in &request.launch_arguments {
            profile = profile.with_launch_argument(arg);
        }
        let bundle = request
            .wine
            .parent()
            .and_then(Path::parent)
            .and_then(inspect_runtime_bundle)
            .filter(|rt| rt.id == CELLAR_WINE);
        let backend = profile.graphics_backend();
        let dxmt = request.dxmt_root.clone().or_else(|| {
            bundle
                .as_ref()
                .filter(|rt| {
                    rt.supports_dxmt_macdrv
                        && matches!(backend, GraphicsBackend::Auto | GraphicsBackend::Dxmt)
                })
                .and_then(|rt| rt.dxmt_root.clone())
        });
        let dxvk = request.dxvk_root.as_deref().or_else(|| {
            bundle
                .as_ref()
                .filter(|rt| {
                    rt.supports_dxmt_macdrv
                        && matches!(backend, GraphicsBackend::Auto | GraphicsBackend::Dxvk)
                })
                .and_then(|rt| rt.dxvk_root.as_deref())
        });
        let base_request = InstallationRequest {
            id: request.id.clone(),
            module_id: "generic".into(),
            variant_id: "windows-standalone".into(),
            profile_id: "default".into(),
            source_root: request.source_root.clone(),
            wine: request.wine.clone(),
            dxmt_root: dxmt,
        };
        Self::create_from_profile_extended(
            root,
            &base_request,
            &profile,
            dxvk,
            request.d3dmetal_root.as_deref(),
            None,
            request.move_source,
        )
    }

    fn create_from_profile(
        root: &Path,
        request: &InstallationRequest,
        profile: &GenericGameProfile,
    ) -> Result<Self> {
        Self::create_from_profile_extended(root, request, profile, None, None, None, false)
    }

    fn create_from_profile_extended(
        root: &Path,
        request: &InstallationRequest,
        profile: &GenericGameProfile,
        dxvk_root: Option<&Path>,
        d3dmetal_root: Option<&Path>,
        shared_drive_g: Option<&Path>,
        moved: bool,
    ) -> Result<Self> {
        macos_execution()?;
        for value in [
            &request.id,
            &request.module_id,
            &request.variant_id,
            &request.profile_id,
        ] {
            slug(value)?;
        }
        if root.file_name().and_then(|s| s.to_str()) != Some(&request.id) {
            return Err(invalid("installation directory must match its id"));
        }
        let parent = root
            .parent()
            .ok_or_else(|| invalid("installation needs an existing parent"))?
            .canonicalize()?;
        reject_managed_path(&parent)?;
        let root = parent.join(&request.id);
        if fs::symlink_metadata(&root).is_ok() {
            return Err(invalid(
                "installation already exists; refusing enrollment or replacement",
            ));
        }
        validate_managed_profile(profile)?;
        let source = regular_directory(&request.source_root)?;
        let wine = regular_file(&request.wine)?;
        let wineserver = wine
            .parent()
            .ok_or_else(|| invalid("Wine has no executable directory"))?
            .join("wineserver");
        let dxmt_root = request
            .dxmt_root
            .as_deref()
            .map(regular_directory)
            .transpose()?;
        let dxvk_root = dxvk_root.map(regular_directory).transpose()?;
        let d3dmetal_root = d3dmetal_root.map(regular_directory).transpose()?;
        let shared_drive_g = shared_drive_g.map(regular_directory).transpose()?;
        if root.starts_with(&source) || source.starts_with(&root) || wine.starts_with(&root) {
            return Err(invalid(
                "installation resources must not overlap the source or runtime",
            ));
        }
        if moved {
            if fs::metadata(&source)?.dev() != fs::metadata(&parent)?.dev() {
                return Err(invalid(
                    "a game can be moved only within one drive; store it on the game's drive or copy it",
                ));
            }
            if !confined(&source, &profile.windows_exe().replace('\\', "/"))?.is_file() {
                return Err(invalid("the game folder does not contain the executable"));
            }
            super::stage::collect_files(&source, &mut Vec::new())?;
        }
        let dxmt_sha256 = dxmt_fingerprints(dxmt_root.as_deref(), profile.graphics_backend())?;
        let dxvk_sha256 = dxvk_fingerprints(dxvk_root.as_deref(), profile.graphics_backend())?;
        let d3dmetal_sha256 =
            d3dmetal_fingerprints(d3dmetal_root.as_deref(), profile.graphics_backend())?;
        let captured_profile = toml::from_str(&profile.to_profile_toml()?)
            .map_err(|error| invalid(format!("could not capture profile: {error}")))?;
        let binding = Binding {
            format_version: "portcellar-managed-standalone-v1".into(),
            id: request.id.clone(),
            module_id: request.module_id.clone(),
            variant_id: request.variant_id.clone(),
            profile_id: request.profile_id.clone(),
            source_root: source,
            moved,
            wine_sha256: sha256(&wine)?,
            wineserver_sha256: sha256(&wineserver)?,
            wine,
            dxmt_root,
            dxmt_sha256,
            dxvk_root,
            dxvk_sha256,
            d3dmetal_root,
            d3dmetal_sha256,
            shared_drive_g,
            profile: captured_profile,
        };
        fs::create_dir(&root)?;
        write_record(&root.join(BINDING), &binding)?;
        Self::load(&root)
    }

    pub fn load(root: &Path) -> Result<Self> {
        let root = regular_directory(root)?;
        reject_managed_path(
            root.parent()
                .ok_or_else(|| invalid("installation has no parent"))?,
        )?;
        let (binding, profile) = Self::read_binding(&root)?;
        let staged = confined(&root, "stage/game")?
            .join(super::stage::STAGE_MARKER)
            .is_file();
        let source = if binding.moved || staged {
            binding.source_root.clone()
        } else {
            regular_directory(&binding.source_root)?
        };
        if source.starts_with(&root) || root.starts_with(&source) || binding.wine.starts_with(&root)
        {
            return Err(invalid("overlapping installation inputs"));
        }
        let binding_sha256 = sha256(&root.join(BINDING))?;
        let installation = Self {
            root,
            binding,
            binding_sha256,
            profile,
        };
        installation.recheck()?;
        Ok(installation)
    }

    fn read_binding(root: &Path) -> Result<(Binding, GenericGameProfile)> {
        let binding: Binding = read_record(&root.join(BINDING))?;
        for value in [
            &binding.id,
            &binding.module_id,
            &binding.variant_id,
            &binding.profile_id,
        ] {
            slug(value)?;
        }
        if binding.format_version != "portcellar-managed-standalone-v1"
            || root.file_name().and_then(|s| s.to_str()) != Some(&binding.id)
        {
            return Err(invalid("invalid installation identity or format"));
        }
        let profile_text =
            toml::to_string(&binding.profile).map_err(|error| invalid(error.to_string()))?;
        let profile = crate::games::public_module_profile(&profile_text)?;
        validate_managed_profile(&profile)?;
        if !binding.source_root.is_absolute() || !binding.wine.is_absolute() {
            return Err(invalid("installation inputs must be absolute"));
        }
        Ok((binding, profile))
    }

    // Discovery must not follow paths supplied by an untrusted binding or probe Wine.
    pub(crate) fn discover(root: &Path) -> Result<Option<InstallationSummary>> {
        match fs::symlink_metadata(root.join(BINDING)) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
            Ok(_) => {}
        }
        let (binding, profile) = Self::read_binding(root)?;
        let relative = profile.windows_exe().replace('\\', "/");
        let staged_exe = confined(root, &format!("stage/game/{relative}"))
            .ok()
            .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()));
        Ok(Some(InstallationSummary {
            id: binding.id,
            module_id: binding.module_id,
            profile_name: profile.name().to_owned(),
            staged_exe,
        }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn wine_path(&self) -> &Path {
        &self.binding.wine
    }

    pub(crate) fn acquire_installation_lock(&self) -> Result<File> {
        self.acquire()
    }

    pub(crate) fn ensure_installation_idle(&self) -> Result<()> {
        self.ensure_idle()
    }

    pub fn id(&self) -> &str {
        &self.binding.id
    }

    pub fn name(&self) -> &str {
        self.profile.name()
    }

    pub fn windows_exe(&self) -> &str {
        self.profile.windows_exe()
    }

    pub fn source_root(&self) -> &Path {
        &self.binding.source_root
    }

    /// Directory currently holding the game's files (the staged copy once prepared, or `source_root`).
    pub fn game_dir(&self) -> PathBuf {
        let staged = self.root.join("stage/game");
        if staged.is_dir() {
            staged
        } else {
            self.binding.source_root.clone()
        }
    }

    pub fn graphics_backend(&self) -> GraphicsBackend {
        self.profile.graphics_backend()
    }

    pub fn runtime_environment(&self) -> BTreeMap<String, String> {
        self.profile.runtime_environment()
    }

    /// Resolve `Auto` to a bound graphics backend using PE imports when available.
    pub fn effective_backend(&self) -> GraphicsBackend {
        let configured = self.profile.graphics_backend();
        if configured != GraphicsBackend::Auto {
            return configured;
        }
        let exe = self
            .root
            .join("stage/game")
            .join(self.profile.windows_exe().replace('\\', "/"));
        let source_exe = self
            .binding
            .source_root
            .join(self.profile.windows_exe().replace('\\', "/"));
        let candidate = if exe.is_file() { exe } else { source_exe };
        match recommend_graphics_backend(&candidate) {
            GraphicsBackend::D3dMetal if self.binding.d3dmetal_root.is_some() => {
                GraphicsBackend::D3dMetal
            }
            GraphicsBackend::D3dMetal => GraphicsBackend::Vkd3d,
            GraphicsBackend::Dxmt if self.binding.dxmt_root.is_some() => GraphicsBackend::Dxmt,
            GraphicsBackend::Dxmt if self.binding.dxvk_root.is_some() => GraphicsBackend::Dxvk,
            GraphicsBackend::Dxvk if self.binding.dxvk_root.is_some() => GraphicsBackend::Dxvk,
            GraphicsBackend::WineD3D => GraphicsBackend::WineD3D,
            // No readable graphics imports (often a packed executable): DXMT replaces only the
            // DXGI family, so Direct3D 9, DirectDraw and OpenGL games are unaffected.
            GraphicsBackend::Auto if self.binding.dxmt_root.is_some() => GraphicsBackend::Dxmt,
            _ => GraphicsBackend::Auto,
        }
    }

    /// Update the container's graphics backend and payload roots under the installation lock.
    pub fn set_backend(
        &self,
        backend: GraphicsBackend,
        dxmt_root: Option<&Path>,
        dxvk_root: Option<&Path>,
        d3dmetal_root: Option<&Path>,
    ) -> Result<Self> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let dxmt = dxmt_root.map(regular_directory).transpose()?.or_else(|| {
            if matches!(backend, GraphicsBackend::Dxmt | GraphicsBackend::Auto) {
                self.binding.dxmt_root.clone()
            } else {
                None
            }
        });
        let dxvk = dxvk_root.map(regular_directory).transpose()?.or_else(|| {
            if matches!(backend, GraphicsBackend::Dxvk | GraphicsBackend::Auto) {
                self.binding.dxvk_root.clone()
            } else {
                None
            }
        });
        let d3dmetal = d3dmetal_root
            .map(regular_directory)
            .transpose()?
            .or_else(|| {
                if matches!(backend, GraphicsBackend::D3dMetal | GraphicsBackend::Auto) {
                    self.binding.d3dmetal_root.clone()
                } else {
                    None
                }
            });
        let dxmt_sha256 = dxmt_fingerprints(dxmt.as_deref(), backend)?;
        let dxvk_sha256 = dxvk_fingerprints(dxvk.as_deref(), backend)?;
        let d3dmetal_sha256 = d3dmetal_fingerprints(d3dmetal.as_deref(), backend)?;
        let updated_profile = self.profile.clone().with_graphics_backend(backend);
        validate_managed_profile(&updated_profile)?;
        let captured_profile = toml::from_str(&updated_profile.to_profile_toml()?)
            .map_err(|error| invalid(format!("could not capture profile: {error}")))?;
        let new_binding = Binding {
            format_version: self.binding.format_version.clone(),
            id: self.binding.id.clone(),
            module_id: self.binding.module_id.clone(),
            variant_id: self.binding.variant_id.clone(),
            profile_id: self.binding.profile_id.clone(),
            source_root: self.binding.source_root.clone(),
            moved: self.binding.moved,
            wine: self.binding.wine.clone(),
            wine_sha256: self.binding.wine_sha256.clone(),
            wineserver_sha256: self.binding.wineserver_sha256.clone(),
            dxmt_root: dxmt,
            dxmt_sha256,
            dxvk_root: dxvk,
            dxvk_sha256,
            d3dmetal_root: d3dmetal,
            d3dmetal_sha256,
            shared_drive_g: self.binding.shared_drive_g.clone(),
            profile: captured_profile,
        };
        let tmp_path = self
            .root
            .join(format!(".binding-update-{}", std::process::id()));
        write_record(&tmp_path, &new_binding)?;
        fs::rename(&tmp_path, self.root.join(BINDING))?;
        drop(_guard);
        Self::load(&self.root)
    }

    /// Set or unset a per-installation runtime environment variable under the installation lock.
    pub fn set_runtime_env(&self, key: &str, value: Option<&str>) -> Result<Self> {
        if key.is_empty() || key.contains(['=', '\0']) || key.chars().any(char::is_whitespace) {
            return Err(invalid(format!(
                "invalid environment variable name: {key:?}"
            )));
        }
        if let Some(val) = value {
            if val.contains('\0') {
                return Err(invalid("environment variable value cannot contain NUL"));
            }
        }
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let updated_profile = match value {
            Some(val) => self.profile.clone().with_runtime_environment(key, val),
            None => self.profile.clone().without_runtime_environment(key),
        };
        validate_managed_profile(&updated_profile)?;
        let captured_profile = toml::from_str(&updated_profile.to_profile_toml()?)
            .map_err(|error| invalid(format!("could not capture profile: {error}")))?;
        let new_binding = Binding {
            format_version: self.binding.format_version.clone(),
            id: self.binding.id.clone(),
            module_id: self.binding.module_id.clone(),
            variant_id: self.binding.variant_id.clone(),
            profile_id: self.binding.profile_id.clone(),
            source_root: self.binding.source_root.clone(),
            moved: self.binding.moved,
            wine: self.binding.wine.clone(),
            wine_sha256: self.binding.wine_sha256.clone(),
            wineserver_sha256: self.binding.wineserver_sha256.clone(),
            dxmt_root: self.binding.dxmt_root.clone(),
            dxmt_sha256: self.binding.dxmt_sha256.clone(),
            dxvk_root: self.binding.dxvk_root.clone(),
            dxvk_sha256: self.binding.dxvk_sha256.clone(),
            d3dmetal_root: self.binding.d3dmetal_root.clone(),
            d3dmetal_sha256: self.binding.d3dmetal_sha256.clone(),
            shared_drive_g: self.binding.shared_drive_g.clone(),
            profile: captured_profile,
        };
        let tmp_path = self
            .root
            .join(format!(".binding-update-{}", std::process::id()));
        write_record(&tmp_path, &new_binding)?;
        fs::rename(&tmp_path, self.root.join(BINDING))?;
        drop(_guard);
        Self::load(&self.root)
    }

    /// Change the container's launch executable (relative to the game folder) under the installation lock.
    pub fn set_executable(&self, windows_exe: &str) -> Result<Self> {
        let relative = windows_exe.trim().replace('\\', "/");
        if relative.is_empty() || relative.contains('\0') {
            return Err(invalid("executable path cannot be empty"));
        }
        if !Path::new(&relative)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(invalid("executable path must point to a .exe file"));
        }
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let base_dir = self.game_dir();
        if !confined(&base_dir, &relative)?.is_file() {
            return Err(invalid(format!(
                "executable not found in game folder: {relative}"
            )));
        }
        let updated_profile = self.profile.clone().with_windows_exe(&relative);
        validate_managed_profile(&updated_profile)?;
        let captured_profile = toml::from_str(&updated_profile.to_profile_toml()?)
            .map_err(|error| invalid(format!("could not capture profile: {error}")))?;
        let new_binding = Binding {
            format_version: self.binding.format_version.clone(),
            id: self.binding.id.clone(),
            module_id: self.binding.module_id.clone(),
            variant_id: self.binding.variant_id.clone(),
            profile_id: self.binding.profile_id.clone(),
            source_root: self.binding.source_root.clone(),
            moved: self.binding.moved,
            wine: self.binding.wine.clone(),
            wine_sha256: self.binding.wine_sha256.clone(),
            wineserver_sha256: self.binding.wineserver_sha256.clone(),
            dxmt_root: self.binding.dxmt_root.clone(),
            dxmt_sha256: self.binding.dxmt_sha256.clone(),
            dxvk_root: self.binding.dxvk_root.clone(),
            dxvk_sha256: self.binding.dxvk_sha256.clone(),
            d3dmetal_root: self.binding.d3dmetal_root.clone(),
            d3dmetal_sha256: self.binding.d3dmetal_sha256.clone(),
            shared_drive_g: self.binding.shared_drive_g.clone(),
            profile: captured_profile,
        };
        let tmp_path = self
            .root
            .join(format!(".binding-update-{}", std::process::id()));
        write_record(&tmp_path, &new_binding)?;
        fs::rename(&tmp_path, self.root.join(BINDING))?;
        drop(_guard);
        Self::load(&self.root)
    }

    /// Cleanly shut down, optionally back up saves, and delete the entire owned container
    /// with zero residue outside its root directory.
    pub fn delete(self, backup_saves: bool, timeout: Duration) -> Result<DeleteReport> {
        let cellar = CellarSpace::open_default();
        let id = self.binding.id.clone();
        let report = self.delete_with_saves_root(backup_saves, &cellar.saves_dir(), timeout)?;
        cellar.unlink_installation(&id, &report.removed_root)?;
        Ok(report)
    }

    pub(crate) fn delete_with_saves_root(
        self,
        backup_saves: bool,
        saves_root: &Path,
        timeout: Duration,
    ) -> Result<DeleteReport> {
        validate_timeout(timeout)?;
        macos_execution()?;
        self.recheck()?;
        self.stop_server(timeout)?;
        let guard = self.acquire_wait(Some(timeout))?;
        self.wait_server(timeout)?;
        let save_backup = if backup_saves {
            backup_container_saves(&self.root, &self.binding.id, saves_root)?
        } else {
            None
        };
        let parent = self
            .root
            .parent()
            .ok_or_else(|| invalid("installation has no parent"))?
            .to_path_buf();
        let returned_game = Self::return_moved_game(&self.root)?;
        let removed_root = self.root.clone();
        let trash = parent.join(format!(
            ".portcellar-deleting-{}-{}",
            self.binding.id,
            std::process::id()
        ));
        if trash.exists() {
            fs::remove_dir_all(&trash)?;
        }
        drop(guard);
        fs::rename(&removed_root, &trash)?;
        fs::remove_dir_all(&trash)?;
        Ok(DeleteReport {
            removed_root,
            returned_game,
            save_backup,
        })
    }

    /// Put a moved game folder back where it came from, without the files PortCellar replaced.
    /// The container holds its only copy, so this must succeed before the container is removed.
    /// It reads only the binding: a changed Wine runtime must not strand the game.
    pub(crate) fn return_moved_game(root: &Path) -> Result<Option<PathBuf>> {
        #[derive(Deserialize)]
        struct MovedSource {
            #[serde(default)]
            moved: bool,
            source_root: PathBuf,
        }
        let Ok(record) = read_record::<MovedSource>(&root.join(BINDING)) else {
            return Ok(None);
        };
        let game = confined(root, "stage/game")?;
        if !record.moved || !game.is_dir() {
            return Ok(None);
        }
        managed_files::restore_all(root, "game", &game);
        let name = record
            .source_root
            .file_name()
            .ok_or_else(|| invalid("moved game has no folder name"))?
            .to_string_lossy()
            .into_owned();
        // The drive may be mounted under another name now; fall back to beside the container.
        let mut failure = invalid("moved game has no original location");
        for parent in [record.source_root.parent(), root.parent()]
            .into_iter()
            .flatten()
        {
            let target = (1..)
                .map(|n| match n {
                    1 => parent.join(&name),
                    n => parent.join(format!("{name} {n}")),
                })
                .find(|path| fs::symlink_metadata(path).is_err())
                .unwrap();
            match fs::create_dir_all(parent).and_then(|()| fs::rename(&game, &target)) {
                Ok(()) => return Ok(Some(target)),
                Err(error) => failure = error.into(),
            }
        }
        Err(failure)
    }

    /// Run an installer inside the owned prefix and return newly created Windows executables
    /// ranked by likelihood of being the main game executable.
    pub fn install_and_detect(
        &self,
        installer: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> Result<(i32, Vec<DetectedExecutable>)> {
        validate_timeout(timeout)?;
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let drive_c = confined(&self.root, "prefix/drive_c")?;
        let before = snapshot_executables(&drive_c);
        let code = self.install_locked(installer, args, timeout, None, false)?;
        let detected = detect_new_executables(&drive_c, &before);
        Ok((code, detected))
    }

    pub(crate) fn ensure_prefix_ready(
        &self,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        self.prepare_prefix(timeout, cancelled)
    }

    pub(crate) fn apply_registry_pairs(
        &self,
        key: &str,
        pairs: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let cancelled = AtomicBool::new(false);
        self.prepare_prefix(timeout, &cancelled)?;
        let runtime = self.runtime();
        for (name, data) in pairs {
            let mut plan =
                super::wine::wine_reg_add_plan(&self.binding.wine, &runtime, key, name, data);
            plan.envs = self.environment(false)?;
            if self.run_owned(&plan, Some(timeout), &cancelled, false)? != 0 {
                return Err(invalid(format!("could not set registry {key}\\{name}")));
            }
        }
        Ok(())
    }

    pub(crate) fn apply_typed_registry_entries(
        &self,
        entries: &[(&str, &str, &str, &str)],
        timeout: Duration,
    ) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let cancelled = AtomicBool::new(false);
        self.prepare_prefix(timeout, &cancelled)?;
        let runtime = self.runtime();
        for (key, name, reg_type, data) in entries {
            let mut plan = super::wine::wine_reg_add_typed_plan(
                &self.binding.wine,
                &runtime,
                key,
                name,
                reg_type,
                data,
            );
            plan.envs = self.environment(false)?;
            if self.run_owned(&plan, Some(timeout), &cancelled, false)? != 0 {
                return Err(invalid(format!("could not set registry {key}\\{name}")));
            }
        }
        Ok(())
    }

    pub fn launch_plan(&self) -> Result<CommandPlan> {
        self.recheck()?;
        let staged_exe = confined(
            &self.root,
            &format!(
                "stage/game/{}",
                self.profile.windows_exe().replace('\\', "/")
            ),
        )?;
        let work_dir = staged_exe
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(confined(&self.root, "stage/game")?);
        let mut args = vec![OsString::from(format!(
            "G:\\{}",
            self.profile.windows_exe().replace('/', "\\")
        ))];
        args.extend(
            self.profile
                .launch_arguments()
                .into_iter()
                .map(OsString::from),
        );
        Ok(CommandPlan {
            program: self.binding.wine.clone(),
            args,
            envs: self.environment(true)?,
            current_dir: Some(work_dir),
        })
    }

    pub fn installer_plan(&self, installer: &Path, args: &[OsString]) -> Result<CommandPlan> {
        self.selected_installer_plan(installer, args)
            .map(|(plan, _)| plan)
    }

    fn selected_installer_plan(
        &self,
        installer: &Path,
        args: &[OsString],
    ) -> Result<(CommandPlan, String)> {
        self.recheck()?;
        let extension = installer_extension(installer)?;
        let hash = sha256(installer)?;
        let path = OsString::from(format!("C:\\portcellar\\installers\\{hash}.{extension}"));
        let mut arguments = match extension {
            "msi" => vec!["msiexec".into(), "/i".into(), path],
            _ => vec![path],
        };
        arguments.extend_from_slice(args);
        Ok((
            CommandPlan {
                program: self.binding.wine.clone(),
                args: arguments,
                envs: self.environment(false)?,
                current_dir: Some(confined(
                    &self.root,
                    "prefix/drive_c/portcellar/installers",
                )?),
            },
            hash,
        ))
    }

    pub fn prepare(&self) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        self.prepare_stage()
    }

    pub fn launch(&self, timeout: Duration) -> Result<i32> {
        self.launch_cancellable(Some(timeout), &AtomicBool::new(false))
    }

    pub fn launch_cancellable(
        &self,
        timeout: Option<Duration>,
        cancelled: &AtomicBool,
    ) -> Result<i32> {
        if let Some(timeout) = timeout {
            validate_timeout(timeout)?;
        }
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        self.prepare_stage()?;
        self.prepare_prefix(timeout.unwrap_or(Duration::from_secs(3600)), cancelled)?;
        self.prepare_graphics_payloads()?;
        self.run_owned(&self.launch_plan()?, timeout, cancelled, true)
    }

    pub fn install(&self, installer: &Path, args: &[OsString], timeout: Duration) -> Result<i32> {
        validate_timeout(timeout)?;
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        self.install_locked(installer, args, timeout, None, false)
    }

    fn install_locked(
        &self,
        installer: &Path,
        args: &[OsString],
        timeout: Duration,
        expected: Option<&str>,
        stop_on_exit: bool,
    ) -> Result<i32> {
        let (plan, hash) = self.selected_installer_plan(installer, args)?;
        if expected.is_some_and(|digest| digest != hash) {
            return Err(invalid("installer fingerprint changed before setup"));
        }
        let cancelled = AtomicBool::new(false);
        self.prepare_prefix(timeout, &cancelled)?;
        let directory = confined(&self.root, "prefix/drive_c/portcellar/installers")?;
        fs::create_dir_all(&directory)?;
        let target = confined(
            &self.root,
            &format!(
                "prefix/drive_c/portcellar/installers/{hash}.{}",
                installer_extension(installer)?
            ),
        )?;
        if !target.try_exists()? {
            fs::copy(installer, &target)?;
        }
        if sha256(&target)? != hash {
            return Err(invalid(
                "installer changed while copying; copied file retained",
            ));
        }
        self.run_owned(&plan, Some(timeout), &cancelled, stop_on_exit)
    }

    pub fn replace(
        &self,
        target: &str,
        artifact: &Path,
        original_sha256: Option<&str>,
        replacement_sha256: &str,
    ) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        let game = confined(&self.root, "stage/game")?;
        managed_files::replace(
            &self.root,
            "game",
            &game,
            target,
            artifact,
            original_sha256,
            replacement_sha256,
        )
    }

    pub fn restore(&self, target: &str) -> Result<()> {
        let _guard = self.acquire()?;
        self.ensure_idle()?;
        managed_files::restore(
            &self.root,
            "game",
            &confined(&self.root, "stage/game")?,
            target,
        )
    }

    pub fn stop(&self, timeout: Duration) -> Result<()> {
        validate_timeout(timeout)?;
        macos_execution()?;
        self.recheck()?;
        let request = confined(&self.root, STOP_REQUEST)?;
        match write_record(&request, &BTreeMap::from([("operation", "stop")])) {
            Ok(()) => {}
            Err(crate::PortCellarError::Io(error))
                if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        // Cancellation must reach Wine before waiting for the launcher's lock.
        self.stop_server(timeout)?;
        let _guard = self.acquire_wait(Some(timeout))?;
        self.wait_server(timeout)?;
        self.clear_session()?;
        self.clear_stop_request()
    }

    fn clear_stop_request(&self) -> Result<()> {
        let request = confined(&self.root, STOP_REQUEST)?;
        if request.try_exists()? {
            fs::remove_file(request)?;
            File::open(&self.root)?.sync_all()?;
        }
        Ok(())
    }

    fn clear_session(&self) -> Result<()> {
        let session = confined(&self.root, SESSION)?;
        if session.try_exists()? {
            fs::remove_file(session)?;
            File::open(&self.root)?.sync_all()?;
        }
        Ok(())
    }

    pub fn recover(&self, timeout: Duration) -> Result<()> {
        validate_timeout(timeout)?;
        let _guard = self.acquire()?;
        self.wait_server(timeout)?;
        self.clear_session()?;
        self.clear_stop_request()
    }

    fn recheck(&self) -> Result<()> {
        if regular_directory(&self.root)? != self.root {
            return Err(invalid(
                "installation root changed; refusing aliased resources",
            ));
        }
        if sha256(&self.root.join(BINDING))? != self.binding_sha256 {
            return Err(invalid(
                "installation binding changed; reload it before execution",
            ));
        }
        if (sha256(&self.binding.wine)? != self.binding.wine_sha256
            || sha256(&self.binding.wine.parent().unwrap().join("wineserver"))?
                != self.binding.wineserver_sha256)
            && !is_release_runtime(&self.binding.wine)
        {
            return Err(invalid(
                "Wine runtime changed; existing installation retained",
            ));
        }
        if dxmt_fingerprints(
            self.binding.dxmt_root.as_deref(),
            self.profile.graphics_backend(),
        )? != self.binding.dxmt_sha256
        {
            return Err(invalid("DXMT payload changed"));
        }
        if dxvk_fingerprints(
            self.binding.dxvk_root.as_deref(),
            self.profile.graphics_backend(),
        )? != self.binding.dxvk_sha256
        {
            return Err(invalid("DXVK payload changed"));
        }
        if d3dmetal_fingerprints(
            self.binding.d3dmetal_root.as_deref(),
            self.profile.graphics_backend(),
        )? != self.binding.d3dmetal_sha256
        {
            return Err(invalid("D3DMetal payload changed"));
        }
        for child in ["prefix", "stage/game", "home", "logs", "recovery", SESSION] {
            confined(&self.root, child)?;
        }
        Ok(())
    }

    /// Run an opt-in local `winetricks -q <verb>` cleanly scoped to this installation's
    /// owned Wine prefix, wine binary, wineserver, and foreground lock.
    pub(crate) fn run_winetricks_verb(&self, winetricks_bin: &Path, verb: &str) -> Result<()> {
        self.ensure_prefix_ready(Duration::from_secs(300), &AtomicBool::new(false))?;
        let _lock = self.acquire()?;
        self.ensure_idle()?;
        let mut envs = self.environment(false)?;
        envs.insert(
            "WINE".into(),
            self.binding.wine.to_string_lossy().into_owned(),
        );
        if let Some(wineserver) = self.binding.wine.parent().map(|dir| dir.join("wineserver")) {
            envs.insert(
                "WINESERVER".into(),
                wineserver.to_string_lossy().into_owned(),
            );
        }
        let status = Command::new(winetricks_bin)
            .args(["-q", verb])
            .envs(&envs)
            .status()?;
        if !status.success() {
            return Err(invalid(format!(
                "winetricks verb '{verb}' exited with status {status}"
            )));
        }
        Ok(())
    }

    fn acquire(&self) -> Result<File> {
        self.acquire_wait(None)
    }

    fn acquire_wait(&self, timeout: Option<Duration>) -> Result<File> {
        macos_execution()?;
        self.recheck()?;
        let directory = confined(&self.root, ".portcellar-locks")?;
        fs::create_dir_all(&directory)?;
        let path = confined(&self.root, ".portcellar-locks/installation.lock")?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock)
                    if timeout.is_some_and(|limit| start.elapsed() < limit) =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => {
                    return Err(invalid(format!(
                        "installation busy or locking unavailable: {error}"
                    )));
                }
            }
        }
        self.recheck()?;
        Ok(file)
    }

    fn ensure_idle(&self) -> Result<()> {
        if confined(&self.root, SESSION)?.try_exists()?
            || confined(&self.root, STOP_REQUEST)?.try_exists()?
        {
            return Err(invalid(
                "interrupted or active session retained; use installation recover after Wine stops",
            ));
        }
        self.wait_server(Duration::from_secs(1))
    }

    fn prepare_stage(&self) -> Result<()> {
        if self.binding.moved {
            let game = confined(&self.root, "stage/game")?;
            if !game.try_exists()? {
                fs::create_dir_all(confined(&self.root, "stage")?)?;
                fs::rename(regular_directory(&self.binding.source_root)?, &game)?;
            }
            return Ok(());
        }
        let stage = GameRuntimeStage {
            root: confined(&self.root, "stage")?,
            game_root: confined(&self.root, "stage/game")?,
        };
        prepare_game_runtime_stage_at(&self.profile, &self.binding.source_root, &stage)
    }

    fn runtime(&self) -> WineSteamRuntime {
        WineSteamRuntime {
            wine: Some(self.binding.wine.clone()),
            wine_version: None,
            windows_version: Some(self.profile.wine_windows_version().into()),
            dxmt_root: self.binding.dxmt_root.clone(),
            prefix: self.root.join("prefix"),
            steam_exe: None,
            game_manifest: None,
            game_install_dir: Some(self.root.join("stage/game")),
            game_executable: None,
            running: false,
            game_running: false,
            launch_ready_after_login: false,
            readiness_issues: vec![],
            logged_in: None,
            active_session: None,
            cached_credentials: None,
            login_status: None,
            connection_status: None,
            cef_status: None,
            mac_window_status: None,
            virtual_desktop: None,
            mac_driver: WineMacDriverConfig {
                allow_immovable_windows: None,
                retina_mode: None,
            },
        }
    }

    fn environment(&self, game: bool) -> Result<BTreeMap<String, String>> {
        let runtime = self.runtime();
        let mut environment = if game {
            game_wine_launch_env(&runtime, &self.profile)
        } else {
            game_wine_installer_env(&runtime, &self.profile)
        };
        for key in [
            "DYLD_INSERT_LIBRARIES",
            "LD_PRELOAD",
            "WINELOADER",
            "WINEWRAPPER",
            "WINESERVER",
            "PATH",
            "TMP",
            "TEMP",
            "TMPDIR",
            "WINEHOMEDIR",
            "CFFIXED_USER_HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            environment.remove(key);
        }
        for (key, relative) in [
            ("WINEPREFIX", "prefix"),
            ("HOME", "home"),
            ("WINEHOMEDIR", "home"),
            ("CFFIXED_USER_HOME", "home"),
            ("TMPDIR", "home/tmp"),
            ("TMP", "home/tmp"),
            ("TEMP", "home/tmp"),
            ("XDG_CACHE_HOME", "home/.cache"),
            ("XDG_CONFIG_HOME", "home/.config"),
            ("XDG_DATA_HOME", "home/.local/share"),
            ("XDG_STATE_HOME", "home/.local/state"),
            ("XDG_RUNTIME_DIR", "home/runtime"),
        ] {
            environment.insert(key.into(), utf8(&confined(&self.root, relative)?)?);
        }
        let bin = self.binding.wine.parent().unwrap();
        let wine_root = bin.parent().unwrap();
        let wineserver_path = bin.join("wineserver");
        environment.insert("WINESERVER".into(), utf8(&wineserver_path)?);
        environment.insert("PATH".into(), format!("{}:/usr/bin:/bin", utf8(bin)?));
        let mut dyld_paths = vec![utf8(&wine_root.join("lib"))?];
        let lib64 = wine_root.join("lib64");
        if lib64.is_dir() {
            dyld_paths.push(utf8(&lib64)?);
        }
        // High-hit macOS defaults: advertise AVX under Rosetta 2, enable copy-on-write
        // PE memory simulation, and disable .NET W^X JIT crashes.
        match environment.get("ROSETTA_ADVERTISE_AVX").map(String::as_str) {
            Some("" | "0") => {
                environment.remove("ROSETTA_ADVERTISE_AVX");
            }
            None => {
                environment.insert("ROSETTA_ADVERTISE_AVX".into(), "1".into());
            }
            Some(_) => {}
        }
        match environment
            .get("WINE_SIMULATE_WRITECOPY")
            .map(String::as_str)
        {
            Some("" | "0") => {
                environment.remove("WINE_SIMULATE_WRITECOPY");
            }
            None => {
                environment.insert("WINE_SIMULATE_WRITECOPY".into(), "1".into());
            }
            Some(_) => {}
        }
        environment
            .entry("DOTNET_EnableWriteXorExecute".into())
            .or_insert_with(|| "0".into());
        let msync_supported = inspect_runtime_bundle(wine_root).is_some_and(|rt| rt.supports_msync);
        if msync_supported
            && !matches!(
                environment.get("WINEMSYNC").map(String::as_str),
                Some("" | "0")
            )
        {
            environment.insert("WINEMSYNC".into(), "1".into());
            environment.remove("WINEESYNC");
        }
        // Isolate GStreamer plugin registry when the Wine bundle ships GStreamer plugins.
        for candidate in [
            wine_root.join("lib64/gstreamer-1.0"),
            wine_root.join("lib/gstreamer-1.0"),
        ] {
            if candidate.is_dir() {
                environment.insert("GST_PLUGIN_SYSTEM_PATH".into(), utf8(&candidate)?);
                environment.insert(
                    "GST_REGISTRY".into(),
                    utf8(&confined(
                        &self.root,
                        "home/.cache/gstreamer-1.0-registry.bin",
                    )?)?,
                );
                break;
            }
        }
        environment.insert("LANG".into(), "en_US.UTF-8".into());
        let active_backend = self.effective_backend();
        if game {
            let builtin = self.bundled_layer(active_backend);
            if let Some(layer) = builtin {
                environment.insert("PORTCELLAR_WINE_GRAPHICS".into(), layer.into());
            }
            let existing = self
                .profile
                .runtime_environment()
                .get("WINEDLLOVERRIDES")
                .cloned()
                .unwrap_or_default();
            let exe_basename = Path::new(self.profile.windows_exe())
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let flag_on = |key: &str| {
                environment
                    .get(key)
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    || std::env::var(key)
                        .ok()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            };
            let raw_mouse = flag_on("PORTCELLAR_RAW_MOUSE");
            let headphone_surround = flag_on("PORTCELLAR_HEADPHONE_SURROUND");
            let game_mode = flag_on("PORTCELLAR_GAME_MODE");
            let korean_overwatch = flag_on("PORTCELLAR_KOREAN_OVERWATCH");
            let metalfx_requested = flag_on("PORTCELLAR_METALFX")
                || environment
                    .get("DXMT_ENABLE_NVEXT")
                    .is_some_and(|v| v == "1");
            let metalfx_disabled = environment
                .get("PORTCELLAR_METALFX")
                .is_some_and(|v| v == "0")
                || std::env::var("PORTCELLAR_METALFX")
                    .ok()
                    .is_some_and(|v| v == "0");
            if raw_mouse && !exe_basename.is_empty() {
                environment
                    .entry("WINEMAC_MOUSELOOK".into())
                    .or_insert_with(|| exe_basename.clone());
                environment
                    .entry("WINEMAC_INPUT_VARIANT".into())
                    .or_insert_with(|| "precise".into());
                environment
                    .entry("WINEMAC_RAW_SOURCE".into())
                    .or_insert_with(|| "hid".into());
            }
            if headphone_surround {
                environment
                    .entry("WINE_HEADPHONE_SURROUND".into())
                    .or_insert_with(|| "1".into());
            }
            if game_mode && !exe_basename.is_empty() {
                environment
                    .entry("WINE_GAME_MODE".into())
                    .or_insert_with(|| exe_basename.clone());
            }
            if korean_overwatch {
                environment
                    .entry("WINEMAC_SCREEN_READBACK".into())
                    .or_insert_with(|| "1".into());
            }
            match active_backend {
                GraphicsBackend::Dxmt => {
                    let nvext_override = if metalfx_requested {
                        environment.insert("DXMT_ENABLE_NVEXT".into(), "1".into());
                        "nvapi64,nvngx=b;"
                    } else {
                        ""
                    };
                    environment.insert(
                        "WINEDLLOVERRIDES".into(),
                        if builtin.is_some() {
                            format!("d3d10core,d3d11,dxgi,winemetal=b;{nvext_override}{existing}")
                        } else {
                            format!(
                                "d3d10core,d3d11,dxgi=n,b;winemetal=b;{nvext_override}{existing}"
                            )
                        },
                    );
                    environment.remove("WINEDLLPATH_PREPEND");
                    environment.remove("DXMT_CONFIG");
                    if let Some(config) = self.profile.dxmt_config() {
                        environment.insert("DXMT_CONFIG".into(), config.into());
                    }
                }
                GraphicsBackend::Dxvk => {
                    environment.insert(
                        "WINEDLLOVERRIDES".into(),
                        if builtin.is_some() {
                            format!("d3d10core,d3d11,dxgi=b;{existing}")
                        } else {
                            format!("d3d9,d3d10,d3d10_1,d3d10core,d3d11,dxgi=n,b;{existing}")
                        },
                    );
                }
                GraphicsBackend::D3dMetal => {
                    if let Some(root) = &self.binding.d3dmetal_root {
                        super::bundle::insert_metal_guard(&mut environment);
                        let external = if root.join("external").is_dir() {
                            root.join("external")
                        } else {
                            root.clone()
                        };
                        dyld_paths.insert(0, utf8(&external)?);
                        let shared = external.join("libd3dshared.dylib");
                        if shared.is_file() {
                            environment
                                .insert("CX_APPLEGPTK_LIBD3DSHARED_PATH".into(), utf8(&shared)?);
                        }
                        let wine_dir = root.join("wine");
                        if wine_dir.is_dir() {
                            environment
                                .insert("PORTCELLAR_WINE_GRAPHICS".into(), "d3dmetal".into());
                            environment
                                .insert("PORTCELLAR_WINE_GRAPHICS_DIR".into(), utf8(&wine_dir)?);
                        }
                        let prefix_dir = self.root.join("prefix");
                        let metalfx_ready = super::bundle::prepare_d3dmetal_metalfx_bridge(
                            root,
                            prefix_dir.is_dir().then_some(prefix_dir.as_path()),
                        )
                        .unwrap_or(false);
                        if metalfx_ready && !metalfx_disabled {
                            environment
                                .entry("D3DM_ENABLE_METALFX".into())
                                .or_insert_with(|| "1".into());
                        }
                    }
                    environment.insert(
                        "WINEDLLOVERRIDES".into(),
                        format!(
                            "d3d10,d3d11,d3d12,d3d12core,dxgi=b;d3d11,d3d12,dxgi=n,b;{existing}"
                        ),
                    );
                }
                GraphicsBackend::Vkd3d => {
                    environment.insert("WINEDLLOVERRIDES".into(), format!("d3d12=b;{existing}"));
                }
                _ => {}
            }
            let auto_local_disabled = environment
                .get("PORTCELLAR_AUTO_LOCAL_DLLS")
                .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
                || std::env::var("PORTCELLAR_AUTO_LOCAL_DLLS")
                    .ok()
                    .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
            if !auto_local_disabled {
                let rel_exe = self.profile.windows_exe().replace('\\', "/");
                let staged_exe = self.root.join("stage/game").join(&rel_exe);
                let source_exe = self.binding.source_root.join(&rel_exe);
                let exe_dir = if staged_exe.parent().is_some_and(Path::is_dir) {
                    staged_exe.parent().map(Path::to_path_buf)
                } else {
                    source_exe
                        .parent()
                        .filter(|p| p.is_dir())
                        .map(Path::to_path_buf)
                };
                if let Some(dir) = exe_dir {
                    let current = environment
                        .get("WINEDLLOVERRIDES")
                        .cloned()
                        .unwrap_or_default();
                    if let Some(auto_local) = detect_local_game_dll_overrides(&dir, &current) {
                        environment.insert(
                            "WINEDLLOVERRIDES".into(),
                            append_dll_overrides(&current, &auto_local),
                        );
                    }
                }
            }
        }
        environment.insert("DYLD_FALLBACK_LIBRARY_PATH".into(), dyld_paths.join(":"));
        if let Some(user) = std::env::var_os("USER").and_then(|s| s.into_string().ok()) {
            environment.insert("USER".into(), user.clone());
            environment.insert("LOGNAME".into(), user);
        }
        for (key, value) in &environment {
            if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
                return Err(invalid("invalid subprocess environment"));
            }
        }
        Ok(environment)
    }

    fn prepare_prefix(&self, timeout: Duration, cancelled: &AtomicBool) -> Result<()> {
        if !confined(&self.root, "prefix/system.reg")?.try_exists()? {
            let plan = CommandPlan {
                program: self.binding.wine.clone(),
                args: vec!["wineboot.exe".into(), "-u".into()],
                envs: self.environment(false)?,
                current_dir: None,
            };
            if self.run_owned(&plan, Some(timeout), cancelled, false)? != 0 {
                return Err(invalid("Wine prefix initialization failed; state retained"));
            }
        }
        // Keep Windows user profile folders inside the prefix rather than macOS ~/Documents.
        isolate_user_profile_dirs(&confined(&self.root, "prefix")?)?;
        // Only remove the standard host-root mapping; never follow its destination.
        let z = self.root.join("prefix/dosdevices/z:");
        match fs::symlink_metadata(&z) {
            Ok(metadata) if metadata.file_type().is_symlink() => fs::remove_file(&z)?,
            Ok(_) => return Err(invalid("unexpected Z: mapping retained")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        #[cfg(unix)]
        {
            let mut drive_targets: Vec<(&str, PathBuf)> = Vec::new();
            if let Some(shared_g) = &self.binding.shared_drive_g {
                if shared_g.is_dir() {
                    drive_targets.push(("g:", shared_g.clone()));
                }
            } else {
                let stage_game = confined(&self.root, "stage/game")?;
                if stage_game.is_dir() {
                    drive_targets.push(("g:", stage_game));
                }
            }
            let logs_dir = confined(&self.root, "logs")?;
            if logs_dir.is_dir() {
                drive_targets.push(("l:", logs_dir));
            }
            let saves_dir = confined(&self.root, "saves")?;
            if saves_dir.is_dir() {
                drive_targets.push(("s:", saves_dir));
            }
            // Expose only the runtime's share/wine tree (bundled Gecko/Mono) on R: so
            // mshtml/mscoree resolve unpacked runtime payloads even with Z: removed.
            if let Some(wine_share) = self
                .binding
                .wine
                .parent()
                .and_then(Path::parent)
                .map(|root| root.join("share/wine"))
            {
                if wine_share.join("gecko").is_dir() || wine_share.join("mono").is_dir() {
                    drive_targets.push(("r:", wine_share));
                }
            }
            for (drive, destination) in drive_targets {
                let directory = confined(&self.root, "prefix/dosdevices")?;
                fs::create_dir_all(&directory)?;
                let link = directory.join(drive);
                match fs::symlink_metadata(&link) {
                    Ok(metadata) if metadata.file_type().is_symlink() => {
                        if fs::read_link(&link)? == destination {
                            continue;
                        }
                        return Err(invalid("existing drive mapping differs; mapping retained"));
                    }
                    Ok(_) => return Err(invalid("unexpected drive mapping retained")),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                std::os::unix::fs::symlink(destination, link)?;
            }
        }
        let plan = CommandPlan {
            program: self.binding.wine.clone(),
            args: vec![
                "reg.exe".into(),
                "add".into(),
                "HKCU\\Software\\Wine".into(),
                "/v".into(),
                "Version".into(),
                "/d".into(),
                self.profile.wine_windows_version().into(),
                "/f".into(),
            ],
            envs: self.environment(false)?,
            current_dir: None,
        };
        if self.run_owned(&plan, Some(timeout), cancelled, false)? != 0 {
            return Err(invalid("Wine Windows version configuration failed"));
        }
        for mut plan in super::wine::wine_registry_plans(&self.runtime(), &self.profile)? {
            plan.envs = self.environment(false)?;
            if self.run_owned(&plan, Some(timeout), cancelled, false)? != 0 {
                return Err(invalid(
                    "module registry configuration failed; prefix retained",
                ));
            }
        }
        Ok(())
    }

    fn bundled_layer(&self, backend: GraphicsBackend) -> Option<&'static str> {
        let root = self.binding.wine.parent()?.parent()?;
        let (name, payload) = match backend {
            GraphicsBackend::Dxmt => ("dxmt", self.binding.dxmt_root.as_ref()?),
            GraphicsBackend::Dxvk => ("dxvk", self.binding.dxvk_root.as_ref()?),
            _ => return None,
        };
        (root.file_name()? == CELLAR_WINE && *payload == root.join("lib").join(name))
            .then_some(name)
    }

    fn prepare_graphics_payloads(&self) -> Result<()> {
        if self.bundled_layer(self.effective_backend()).is_some() {
            return Ok(());
        }
        match self.effective_backend() {
            GraphicsBackend::Dxmt => self.prepare_arch_dlls(
                self.binding.dxmt_root.as_deref(),
                &self.binding.dxmt_sha256,
                &DXMT_LIBRARIES,
                "DXMT",
            ),
            GraphicsBackend::Dxvk => self.prepare_arch_dlls(
                self.binding.dxvk_root.as_deref(),
                &self.binding.dxvk_sha256,
                &DXVK_LIBRARIES,
                "DXVK",
            ),
            GraphicsBackend::D3dMetal => self.prepare_d3dmetal(),
            _ => Ok(()),
        }
    }

    fn prepare_arch_dlls(
        &self,
        payload: Option<&Path>,
        digests: &BTreeMap<String, String>,
        libraries: &[&str],
        label: &str,
    ) -> Result<()> {
        let Some(payload) = payload else {
            return Ok(());
        };
        let game = confined(&self.root, "stage/game")?;
        let executable = self.profile.windows_exe().replace('\\', "/");
        let architecture = pe_architecture(&confined(&game, &executable)?)?;
        let subdir = payload_arch_dir(payload, architecture)?;
        let directory = Path::new(&executable).parent().unwrap();
        for name in libraries {
            let key = format!("{subdir}/{name}");
            let source = confined(payload, &key)?;
            let relative = directory.join(name);
            let relative = utf8(&relative)?;
            let target = confined(&game, &relative)?;
            let original_sha = managed_files::shipped_sha256(&self.root, "game", &game, &relative)?;
            managed_files::replace(
                &self.root,
                "game",
                &game,
                &relative,
                &source,
                original_sha.as_deref(),
                digests
                    .get(&key)
                    .ok_or_else(|| invalid(format!("Missing {label} digest for {key}")))?,
            )?;
            if !target.is_file() {
                return Err(invalid(format!("{label} file activation failed")));
            }
        }
        Ok(())
    }

    fn prepare_d3dmetal(&self) -> Result<()> {
        let Some(payload) = &self.binding.d3dmetal_root else {
            return Ok(());
        };
        let game = confined(&self.root, "stage/game")?;
        let executable = self.profile.windows_exe().replace('\\', "/");
        if pe_architecture(&confined(&game, &executable)?)? != "x64" {
            return Err(invalid("D3DMetal supports 64-bit Windows executables only"));
        }
        let directory = Path::new(&executable).parent().unwrap();
        for name in D3DMETAL_LIBRARIES {
            let key = format!("wine/x86_64-windows/{name}");
            let source = confined(payload, &key)?;
            let relative = utf8(&directory.join(name))?;
            let target = confined(&game, &relative)?;
            let original_sha = managed_files::shipped_sha256(&self.root, "game", &game, &relative)?;
            managed_files::replace(
                &self.root,
                "game",
                &game,
                &relative,
                &source,
                original_sha.as_deref(),
                &self.binding.d3dmetal_sha256[&key],
            )?;
            if !target.is_file() {
                return Err(invalid("D3DMetal file activation failed"));
            }
        }
        Ok(())
    }

    fn run_owned(
        &self,
        plan: &CommandPlan,
        timeout: Option<Duration>,
        cancelled: &AtomicBool,
        stop_on_exit: bool,
    ) -> Result<i32> {
        for child in [
            "prefix",
            "home/tmp",
            "home/.cache",
            "home/.config",
            "home/.local/share",
            "home/.local/state",
            "home/runtime",
            "logs",
        ] {
            fs::create_dir_all(confined(&self.root, child)?)?;
        }
        let marker = confined(&self.root, SESSION)?;
        write_record(&marker, &BTreeMap::from([("operation", "foreground-wine")]))?;
        let log = confined(&self.root, "logs/wine.log")?;
        let stop_request = confined(&self.root, STOP_REQUEST)?;
        let mut result =
            run_foreground(plan, timeout, Some(&log), Some((cancelled, &stop_request)));
        if stop_on_exit || !matches!(result, Ok(0)) {
            self.stop_server(Duration::from_secs(30))?;
        } else {
            // Initializers/installers may hand off to another Wine process.
            if let Err(error) =
                self.wait_server_cancellable(timeout, Some((cancelled, &stop_request)))
            {
                self.stop_server(Duration::from_secs(30))?;
                result = Err(error);
            }
        }
        self.clear_session()?;
        result
    }

    fn stop_server(&self, timeout: Duration) -> Result<()> {
        if !self.root.join("prefix").exists() {
            return Ok(());
        }
        let plan = CommandPlan {
            program: self.binding.wine.parent().unwrap().join("wineserver"),
            args: vec!["-k".into()],
            envs: self.environment(false)?,
            current_dir: None,
        };
        // -k can return nonzero if another owner already stopped the server.
        run_foreground(&plan, Some(timeout), None, None)?;
        self.wait_server(timeout)
    }

    fn wait_server(&self, timeout: Duration) -> Result<()> {
        self.wait_server_cancellable(Some(timeout), None)
    }

    fn wait_server_cancellable(
        &self,
        timeout: Option<Duration>,
        cancelled: Option<(&AtomicBool, &Path)>,
    ) -> Result<()> {
        if let Some(limit) = timeout {
            validate_timeout(limit)?;
        }
        if !self.root.join("prefix").exists() {
            return Ok(());
        }
        let plan = CommandPlan {
            program: self.binding.wine.parent().unwrap().join("wineserver"),
            args: vec!["-w".into()],
            envs: self.environment(false)?,
            current_dir: None,
        };
        let code = run_foreground(&plan, timeout, None, cancelled)?;
        if code != 0 {
            return Err(invalid("Wine server quiescence could not be confirmed"));
        }
        Ok(())
    }
}

const DXMT_LIBRARIES: [&str; 4] = ["d3d10core.dll", "d3d11.dll", "dxgi.dll", "winemetal.dll"];
const DXVK_LIBRARIES: [&str; 6] = [
    "d3d9.dll",
    "d3d10.dll",
    "d3d10_1.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];
const D3DMETAL_LIBRARIES: [&str; 3] = ["d3d11.dll", "d3d12.dll", "dxgi.dll"];

fn validate_managed_profile(profile: &GenericGameProfile) -> Result<()> {
    if profile.steam_integration() != SteamIntegration::None
        || !profile.runtime_artifacts().is_empty()
        || profile.windows_install_path_hint().is_some()
        || profile.runtime_options_path_hint().is_some()
    {
        return Err(invalid(
            "managed profile must be standalone and contain no host artifact/options bindings",
        ));
    }
    if !profile.dependencies().is_empty() {
        return Err(invalid(
            "managed profile dependencies must be provisioned explicitly via `game installation provision`",
        ));
    }
    Ok(())
}

fn payload_arch_dir(root: &Path, arch: &str) -> Result<&'static str> {
    let (short, wine) = match arch {
        "x64" => ("x64", "x86_64-windows"),
        "x32" => ("x32", "i386-windows"),
        _ => return Err(invalid("unsupported payload architecture")),
    };
    if root.join(short).is_dir() {
        Ok(short)
    } else if root.join(wine).is_dir() {
        Ok(wine)
    } else {
        Err(invalid(format!(
            "payload directory missing {short} or {wine} architecture folder"
        )))
    }
}

fn dxmt_fingerprints(
    root: Option<&Path>,
    backend: GraphicsBackend,
) -> Result<BTreeMap<String, String>> {
    if backend == GraphicsBackend::Dxmt && root.is_none() {
        return Err(invalid(
            "DXMT profile requires an explicit local DXMT payload",
        ));
    }
    if !matches!(backend, GraphicsBackend::Dxmt | GraphicsBackend::Auto) && root.is_some() {
        return Err(invalid("DXMT payload requires the DXMT or Auto backend"));
    }
    let mut hashes = BTreeMap::new();
    if let Some(root) = root {
        for arch in ["x64", "x32"] {
            let dir = payload_arch_dir(root, arch)?;
            for name in DXMT_LIBRARIES {
                let path = format!("{dir}/{name}");
                hashes.insert(path.clone(), sha256(&confined(root, &path)?)?);
            }
        }
    }
    Ok(hashes)
}

fn dxvk_fingerprints(
    root: Option<&Path>,
    backend: GraphicsBackend,
) -> Result<BTreeMap<String, String>> {
    if backend == GraphicsBackend::Dxvk && root.is_none() {
        return Err(invalid(
            "DXVK profile requires an explicit local DXVK payload",
        ));
    }
    if !matches!(backend, GraphicsBackend::Dxvk | GraphicsBackend::Auto) && root.is_some() {
        return Err(invalid("DXVK payload requires the DXVK or Auto backend"));
    }
    let mut hashes = BTreeMap::new();
    if let Some(root) = root {
        for arch in ["x64", "x32"] {
            let dir = payload_arch_dir(root, arch)?;
            let builtin = root.parent().and_then(Path::parent).is_some_and(|p| {
                p.file_name().is_some_and(|id| id == CELLAR_WINE) && root == p.join("lib/dxvk")
            });
            let libraries: &[&str] = if builtin {
                &["d3d10core.dll", "d3d11.dll"]
            } else {
                &DXVK_LIBRARIES
            };
            for name in libraries {
                let path = format!("{dir}/{name}");
                hashes.insert(path.clone(), sha256(&confined(root, &path)?)?);
            }
        }
    }
    Ok(hashes)
}

fn d3dmetal_fingerprints(
    root: Option<&Path>,
    backend: GraphicsBackend,
) -> Result<BTreeMap<String, String>> {
    if backend == GraphicsBackend::D3dMetal && root.is_none() {
        return Err(invalid(
            "D3DMetal profile requires an explicit local Apple D3DMetal/GPTK directory",
        ));
    }
    if !matches!(backend, GraphicsBackend::D3dMetal | GraphicsBackend::Auto) && root.is_some() {
        return Err(invalid(
            "D3DMetal directory requires the D3DMetal or Auto backend",
        ));
    }
    let mut hashes = BTreeMap::new();
    if let Some(root) = root {
        let validated = validate_local_d3dmetal(root)?;
        hashes.insert("_framework".into(), validated.framework_sha256);
        hashes.insert("_libd3dshared".into(), validated.libd3dshared_sha256);
        for (rel, digest) in validated.dll_sha256 {
            hashes.insert(rel, digest);
        }
    }
    Ok(hashes)
}

fn pe_architecture(path: &Path) -> Result<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = File::open(path)?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header)?;
    if &header[..2] != b"MZ" {
        return Err(invalid("DXMT selection requires a PE executable"));
    }
    file.seek(SeekFrom::Start(
        u32::from_le_bytes(header[60..64].try_into().unwrap()).into(),
    ))?;
    let mut pe = [0u8; 6];
    file.read_exact(&mut pe)?;
    if &pe[..4] != b"PE\0\0" {
        return Err(invalid("invalid PE header"));
    }
    match u16::from_le_bytes([pe[4], pe[5]]) {
        0x8664 => Ok("x64"),
        0x14c => Ok("x32"),
        _ => Err(invalid("unsupported DXMT executable architecture")),
    }
}

fn run_foreground(
    plan: &CommandPlan,
    timeout: Option<Duration>,
    log: Option<&Path>,
    cancelled: Option<(&AtomicBool, &Path)>,
) -> Result<i32> {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    let cancellation_requested = || {
        cancelled.is_some_and(|(flag, path)| {
            // An unreadable cancellation path cannot authorize continuing execution.
            flag.load(Ordering::Relaxed) || path.try_exists().unwrap_or(true)
        })
    };
    if cancellation_requested() {
        return Err(invalid("managed command cancelled"));
    }
    let mut command = Command::new(&plan.program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Keep terminal signals on the supervisor so it can reap and clean up.
        command.process_group(0);
    }
    command
        .env_clear()
        .envs(&plan.envs)
        .args(&plan.args)
        .stdin(Stdio::null());
    if let Some(log) = log {
        let output = OpenOptions::new().create(true).append(true).open(log)?;
        command.stdout(output.try_clone()?).stderr(output);
    }
    if let Some(directory) = &plan.current_dir {
        command.current_dir(directory);
    }
    let mut child = command.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return status.code().ok_or_else(|| {
                #[cfg(unix)]
                if let Some(signal) = status.signal() {
                    return invalid(format!("managed command terminated by signal {signal}"));
                }
                invalid("managed command terminated without an exit code")
            });
        }
        let interrupted = cancellation_requested();
        if interrupted || timeout.is_some_and(|limit| start.elapsed() >= limit) {
            if let Err(error) = child.kill() {
                if child.try_wait()?.is_none() {
                    return Err(error.into());
                }
            }
            child.wait()?;
            return Err(invalid(if interrupted {
                "managed command cancelled"
            } else {
                "managed command timed out"
            }));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Non-graphics, non-core DLLs that games commonly bundle beside their executable
/// (DirectX shader compilers/helpers, audio/input middleware, or plugin/mod proxies).
/// Windows prefers files in the executable directory over System32, while Wine
/// defaults to its builtin implementation unless overridden with `n,b`.
const AUTO_LOCAL_NATIVE_DLLS: &[&str] = &[
    "bink2w64",
    "binkw32",
    "d3dcompiler_42",
    "d3dcompiler_43",
    "d3dcompiler_46",
    "d3dcompiler_47",
    "d3dcsx_42",
    "d3dcsx_43",
    "d3dcsx_46",
    "d3dx10_43",
    "d3dx11_42",
    "d3dx11_43",
    "d3dx9_42",
    "d3dx9_43",
    "dinput8",
    "dsound",
    "dxva2",
    "msacm32",
    "version",
    "winhttp",
    "winmm",
    "xaudio2_7",
    "xinput1_3",
    "xinput1_4",
    "xinput9_1_0",
];

fn parse_dll_override_names(overrides: &str) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for entry in overrides.split(';') {
        let Some((lhs, _)) = entry.split_once('=') else {
            continue;
        };
        for raw in lhs.split(',') {
            let trimmed = raw.trim().trim_start_matches('*');
            let lower = trimmed.to_ascii_lowercase();
            let stem = lower.strip_suffix(".dll").unwrap_or(&lower);
            if !stem.is_empty() {
                names.insert(stem.to_string());
            }
        }
    }
    names
}

fn detect_local_game_dll_overrides(exe_dir: &Path, existing_overrides: &str) -> Option<String> {
    let entries = fs::read_dir(exe_dir).ok()?;
    let configured = parse_dll_override_names(existing_overrides);
    let mut matched = std::collections::BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".dll") else {
            continue;
        };
        if AUTO_LOCAL_NATIVE_DLLS.binary_search(&stem).is_ok() && !configured.contains(stem) {
            matched.insert(stem.to_string());
        }
    }
    if matched.is_empty() {
        None
    } else {
        let list = matched.into_iter().collect::<Vec<_>>().join(",");
        Some(format!("{list}=n,b"))
    }
}

fn append_dll_overrides(base: &str, extra: &str) -> String {
    let base = base.trim_matches(|c: char| c == ';' || c.is_ascii_whitespace());
    let extra = extra.trim_matches(|c: char| c == ';' || c.is_ascii_whitespace());
    match (base.is_empty(), extra.is_empty()) {
        (true, true) => String::new(),
        (false, true) => base.to_string(),
        (true, false) => extra.to_string(),
        (false, false) => format!("{base};{extra}"),
    }
}

/// Managed installers run directly (EXE) or through msiexec (MSI).
fn installer_extension(installer: &Path) -> Result<&'static str> {
    match installer.extension().and_then(|s| s.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("exe") => Ok("exe"),
        Some(e) if e.eq_ignore_ascii_case("msi") => Ok("msi"),
        _ => Err(invalid("managed installer must be an EXE or MSI")),
    }
}

fn regular_file(path: &Path) -> Result<PathBuf> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(invalid("expected a regular local file"));
    }
    Ok(path.canonicalize()?)
}
fn regular_directory(path: &Path) -> Result<PathBuf> {
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        return Err(invalid("expected a real local directory"));
    }
    Ok(path.canonicalize()?)
}
fn utf8(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| invalid("managed paths must support UTF-8"))
}
fn slug(value: &str) -> Result<()> {
    if value.is_empty()
        || value.split('-').any(|p| {
            p.is_empty()
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    {
        return Err(invalid("invalid installation identifier"));
    }
    Ok(())
}
fn validate_timeout(timeout: Duration) -> Result<()> {
    if timeout.is_zero() || timeout > Duration::from_secs(86400) {
        return Err(invalid(
            "timeout must be positive and at most 86400 seconds",
        ));
    }
    Ok(())
}
/// PortCellar's own WineCX, verified when it was installed, is replaced in place by app and
/// runtime updates; games keep using it. Any other engine must stay byte-identical.
fn is_release_runtime(wine: &Path) -> bool {
    wine.parent().and_then(Path::parent).is_some_and(|runtime| {
        runtime.file_name() == Some(std::ffi::OsStr::new(super::bundle::CELLAR_WINE))
            && runtime.join("manifest.toml").is_file()
            && wine.file_name() == Some(std::ffi::OsStr::new("wine"))
            && wine.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new("bin"))
    })
}

fn macos_execution() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(invalid("managed execution currently requires macOS"));
    }
    Ok(())
}

pub(crate) fn reject_managed_path(path: &Path) -> Result<()> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let refuse_owned_ancestor = |path: &Path| -> Result<()> {
        for ancestor in path.ancestors() {
            match fs::symlink_metadata(ancestor.join(BINDING)) {
                Ok(_) => return Err(invalid(
                    "managed resource requires the installation owner; legacy execution refused",
                )),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    };
    refuse_owned_ancestor(&absolute)?;
    let mut existing = absolute.as_path();
    let mut suffix = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                suffix.push(
                    existing
                        .file_name()
                        .ok_or_else(|| invalid("path has no existing ancestor"))?,
                );
                existing = existing
                    .parent()
                    .ok_or_else(|| invalid("path has no existing ancestor"))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    let mut resolved = existing.canonicalize()?;
    for part in suffix.into_iter().rev() {
        resolved.push(part);
    }
    refuse_owned_ancestor(&resolved)
}

#[cfg(test)]
mod local_dll_override_tests {
    use super::*;

    #[test]
    fn allowlist_is_strictly_sorted_and_excludes_graphics_and_core_dlls() {
        assert!(AUTO_LOCAL_NATIVE_DLLS.windows(2).all(|w| w[0] < w[1]));
        for forbidden in [
            "d3d9",
            "d3d10",
            "d3d10core",
            "d3d11",
            "d3d12",
            "d3d12core",
            "dxgi",
            "kernel32",
            "ntdll",
            "opengl32",
            "user32",
            "vulkan-1",
            "wined3d",
            "winemetal",
        ] {
            assert!(
                AUTO_LOCAL_NATIVE_DLLS.binary_search(&forbidden).is_err(),
                "{forbidden} must never be auto-overridden"
            );
        }
    }

    #[test]
    fn detect_local_game_dll_overrides_matches_allowlist_and_respects_existing() {
        let dir =
            std::env::temp_dir().join(format!("portcellar-local-dlls-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for file in [
            "VERSION.dll",
            "d3dcompiler_46.dll",
            "D3DCSX_46.DLL",
            "d3d11.dll",
            "dxgi.dll",
            "kernel32.dll",
            "custom_game_lib.dll",
            "readme.txt",
        ] {
            fs::write(dir.join(file), b"pe").unwrap();
        }
        assert_eq!(
            detect_local_game_dll_overrides(&dir, "d3d10core,d3d11,dxgi,winemetal=b;"),
            Some("d3dcompiler_46,d3dcsx_46,version=n,b".into())
        );
        // Existing explicit entries (including *stem or .dll suffix) are not overridden.
        assert_eq!(
            detect_local_game_dll_overrides(&dir, "*version=b;d3dcompiler_46.dll=n"),
            Some("d3dcsx_46=n,b".into())
        );
        assert_eq!(
            append_dll_overrides("d3d11,dxgi=b;", "version=n,b"),
            "d3d11,dxgi=b;version=n,b"
        );
        assert_eq!(append_dll_overrides("", "version=n,b"), "version=n,b");
        let _ = fs::remove_dir_all(&dir);
    }
}
