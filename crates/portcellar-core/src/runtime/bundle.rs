//! Cellar Runtime Bundle discovery, open-source graphics layer provisioning,
//! and optional local D3DMetal binding.
//!
//! Runtime bundles hold open-source builds (LGPL Wine/winecx, LGPL DXMT, zlib DXVK,
//! Apache-2.0 MoltenVK, LGPL vkd3d, GStreamer, Wine Mono/Gecko) either bundled inside
//! `PortCellar.app/Contents/SharedSupport/Runtime/` or installed under
//! `<CELLAR_ROOT>/runtimes/<id>/`. Standalone open-source graphics layers (`dxmt`,
//! `dxvk`) may also live directly under `Contents/SharedSupport/Runtime/` or
//! `<CELLAR_ROOT>/runtimes/`. Apple's D3DMetal is never redistributed; users may
//! optionally bind a local Apple Game Porting Toolkit directory by path and digest.

use super::{
    cellar::CellarSpace,
    managed_files::{confined, invalid, read_record, sha256, write_record},
};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const LOCAL_LINKS_FILE: &str = "local-links.toml";
const D3DMETAL_DLLS: [&str; 3] = ["d3d11.dll", "d3d12.dll", "dxgi.dll"];

/// Pinned official open-source graphics component descriptor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GraphicsComponentSpec {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub url: String,
    pub sha256: String,
    pub max_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GraphicsLayers {
    pub dxmt_root: Option<PathBuf>,
    pub dxvk_root: Option<PathBuf>,
    pub app_bundled_runtime: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GraphicsInstallResult {
    pub id: String,
    pub version: String,
    pub license: String,
    pub destination: PathBuf,
    pub sha256: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstalledComponentReceipt {
    id: String,
    version: String,
    license: String,
    url: String,
    sha256: String,
}

pub(crate) const CELLAR_WINE: &str = "cellar-wine-11.0-cx26";

/// Both app variants pin the exact archive built and tested in the release job.
pub fn open_source_wine_spec() -> GraphicsComponentSpec {
    GraphicsComponentSpec {
        id: CELLAR_WINE.into(),
        name: "Cellar Wine 11.0 (WineCX 26.3.0)".into(),
        version: "26.3.0".into(),
        license: "LGPL-2.1-or-later".into(),
        url: format!(
            "https://github.com/dotcom07/PortCellar/releases/download/v{}/{CELLAR_WINE}.tar.xz",
            env!("CARGO_PKG_VERSION")
        ),
        sha256: option_env!("PORTCELLAR_RUNTIME_SHA256")
            .unwrap_or_default()
            .into(),
        max_bytes: 512 * 1024 * 1024,
    }
}

/// Official open-source graphics layer catalog (LGPL DXMT + zlib DXVK-macOS builtin).
pub fn graphics_component_catalog() -> Vec<GraphicsComponentSpec> {
    vec![
        GraphicsComponentSpec {
            id: "dxvk".into(),
            name: "DXVK-macOS (builtin)".into(),
            version: "v1.10.3-20230507-repack".into(),
            license: "zlib".into(),
            url: "https://github.com/Gcenx/DXVK-macOS/releases/download/v1.10.3-20230507-repack/dxvk-macOS-async-v1.10.3-20230507-repack-builtin.tar.gz".into(),
            sha256: "810b1e5caf8ce975b784fae866a130ad23fa0ea233b0e5609cbc4a45f3ef6f00".into(),
            max_bytes: 32 * 1024 * 1024,
        },
        GraphicsComponentSpec {
            id: "dxmt".into(),
            name: "DXMT (Direct3D 11 on Metal)".into(),
            version: "v0.81".into(),
            license: "LGPL-2.1-or-later".into(),
            url: "https://github.com/3Shain/dxmt/releases/download/v0.81/dxmt-v0.81.tar.gz".into(),
            sha256: "476e59eccd974c3dc74510ea8a9d8d923684414ff1a67c3c76d919cc05eccbe3".into(),
            max_bytes: 64 * 1024 * 1024,
        },
    ]
}

/// Resolve `PortCellar.app/Contents/SharedSupport/Runtime` when invoked from
/// inside an `.app` bundle (or via `PORTCELLAR_APP_RUNTIME_ROOT`). Read-only.
pub fn app_bundled_runtime_root() -> Option<PathBuf> {
    if let Some(explicit) =
        std::env::var_os("PORTCELLAR_APP_RUNTIME_ROOT").filter(|v| !v.is_empty())
    {
        let path = PathBuf::from(explicit);
        if path.is_dir() {
            return path.canonicalize().ok();
        }
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let contents = exe.parent()?.parent()?;
    if contents.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let shared = contents.join("SharedSupport/Runtime");
    shared
        .is_dir()
        .then(|| shared.canonicalize().ok())
        .flatten()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeBundle {
    pub id: String,
    pub root: PathBuf,
    pub wine: PathBuf,
    pub wineserver: PathBuf,
    pub supports_msync: bool,
    #[serde(default)]
    pub supports_dxmt_macdrv: bool,
    pub dxmt_root: Option<PathBuf>,
    pub dxvk_root: Option<PathBuf>,
    pub moltenvk: Option<PathBuf>,
    pub has_vkd3d: bool,
    pub gstreamer_plugins: Option<PathBuf>,
    #[serde(default)]
    pub has_sdl2: bool,
    #[serde(default)]
    pub has_mono: bool,
    #[serde(default)]
    pub has_gecko: bool,
    pub source_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalD3dMetalBinding {
    pub path: PathBuf,
    pub framework_sha256: String,
    pub libd3dshared_sha256: String,
    pub dll_sha256: BTreeMap<String, String>,
    /// `CFBundleShortVersionString` of the supplied `D3DMetal.framework`, when readable.
    #[serde(default)]
    pub version: Option<String>,
    /// True when both `D3DMetal.framework` and `libd3dshared.dylib` pass `codesign -R="anchor apple"`.
    #[serde(default)]
    pub apple_signed: bool,
    /// True when Apple's MetalFX NGX bridge (`nvngx-on-metalfx.dll` / `nvngx.dll`) is present.
    #[serde(default)]
    pub has_metalfx_bridge: bool,
}

/// A D3DMetal major release PortCellar knows about. Apple ships it inside the
/// Game Porting Toolkit (GPTK) download; the major version tracks the GPTK major.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct D3dMetalRelease {
    pub major: u32,
    pub gptk: &'static str,
    /// Lowest macOS major release accepted for binding.
    pub min_macos: u32,
    /// True only after a recorded in-game rendering observation with this release on
    /// the Cellar runtime. Unverified releases may be selected per game but are never
    /// chosen by `Auto`.
    pub rendering_verified: bool,
    pub note: &'static str,
}

/// Every D3DMetal build talks to Wine through the CrossOver-derived `apple_gptk`
/// hook (`CX_APPLEGPTK_LIBD3DSHARED_PATH`), so each release is an ABI pairing with the
/// Cellar Wine build that must be re-verified rather than assumed.
pub const D3DMETAL_RELEASES: &[D3dMetalRelease] = &[
    D3dMetalRelease {
        major: 1,
        gptk: "1.x",
        min_macos: 14,
        rendering_verified: false,
        note: "Legacy; not rendering-verified on the Cellar runtime.",
    },
    D3dMetalRelease {
        major: 2,
        gptk: "2.x",
        min_macos: 14,
        rendering_verified: false,
        note: "Not rendering-verified on the Cellar runtime.",
    },
    D3dMetalRelease {
        major: 3,
        gptk: "3.x",
        min_macos: 14,
        rendering_verified: false,
        note: "Not rendering-verified on the Cellar runtime.",
    },
    D3dMetalRelease {
        major: 4,
        gptk: "4.x (beta)",
        min_macos: 15,
        rendering_verified: false,
        note:
            "Apple's GPTK 4.0 beta 4 README requires macOS 15 or later; not rendering-verified on the Cellar runtime.",
    },
];

/// Look up the known release for a bound D3DMetal version string such as `3.0`.
pub fn d3dmetal_release(version: Option<&str>) -> Option<&'static D3dMetalRelease> {
    let major: u32 = version?.split('.').next()?.trim().parse().ok()?;
    D3DMETAL_RELEASES.iter().find(|r| r.major == major)
}

/// Host macOS major version, or `None` off macOS.
pub fn host_macos_major() -> Option<u32> {
    let out = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    String::from_utf8(out.stdout)
        .ok()?
        .trim()
        .split('.')
        .next()?
        .parse()
        .ok()
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LocalLinksRecord {
    #[serde(default)]
    d3dmetal: Option<LocalD3dMetalBinding>,
    /// The binding replaced by the last bind/unlink, kept for rollback.
    #[serde(default)]
    d3dmetal_previous: Option<LocalD3dMetalBinding>,
}

#[derive(Debug, Default, Deserialize)]
struct BundleManifest {
    #[serde(default)]
    supports_msync: bool,
    #[serde(default)]
    supports_dxmt_macdrv: bool,
    #[serde(default)]
    source_note: Option<String>,
}

/// Discover installed Cellar runtime bundles under `PORTCELLAR_RUNTIME_ROOT`,
/// `PortCellar.app/Contents/SharedSupport/Runtime/`, and `<CELLAR_ROOT>/runtimes/`.
/// Read-only.
pub fn discover_runtime_bundles(cellar: &CellarSpace) -> Vec<RuntimeBundle> {
    let mut bundles: Vec<RuntimeBundle> = Vec::new();
    if let Some(explicit) = std::env::var_os("PORTCELLAR_RUNTIME_ROOT").filter(|v| !v.is_empty()) {
        if let Some(bundle) = inspect_runtime_bundle(&PathBuf::from(explicit)) {
            bundles.push(bundle);
        }
    }
    let explicit_count = bundles.len();
    let mut push_unique = |bundle: RuntimeBundle| {
        if !bundles.iter().any(|b| b.root == bundle.root) {
            bundles.push(bundle);
        }
    };
    if let Some(app_rt) = app_bundled_runtime_root() {
        if let Some(bundle) = inspect_runtime_bundle(&app_rt) {
            push_unique(bundle);
        }
        scan_bundle_dir(&app_rt, &mut push_unique);
    }
    scan_bundle_dir(&cellar.runtimes_dir(), &mut push_unique);
    bundles[explicit_count..].sort_by_key(|b| b.id != CELLAR_WINE);
    bundles
}

fn scan_bundle_dir(dir: &Path, push: &mut impl FnMut(RuntimeBundle)) {
    if let Ok(entries) = fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        paths.sort();
        for path in paths {
            if let Some(bundle) = inspect_runtime_bundle(&path) {
                push(bundle);
            }
        }
    }
}

/// Discover open-source graphics layers (`dxmt`, `dxvk`) from environment overrides,
/// discovered runtime bundles, `PortCellar.app/Contents/SharedSupport/Runtime/`, and
/// `<CELLAR_ROOT>/runtimes/`. Read-only.
pub fn discover_graphics_layers(cellar: &CellarSpace) -> GraphicsLayers {
    let app_bundled_runtime = app_bundled_runtime_root();
    let bundles = discover_runtime_bundles(cellar);

    let dxmt_root = discover_layer(
        "PORTCELLAR_DXMT_ROOT",
        bundles.iter().find_map(|b| b.dxmt_root.clone()),
        app_bundled_runtime.as_deref(),
        &cellar.runtimes_dir(),
        "dxmt",
        has_dxmt_payload,
    );
    let dxvk_root = discover_layer(
        "PORTCELLAR_DXVK_ROOT",
        bundles.iter().find_map(|b| b.dxvk_root.clone()),
        app_bundled_runtime.as_deref(),
        &cellar.runtimes_dir(),
        "dxvk",
        has_dxvk_payload,
    );

    GraphicsLayers {
        dxmt_root,
        dxvk_root,
        app_bundled_runtime,
    }
}

fn discover_layer(
    env_var: &str,
    from_bundle: Option<PathBuf>,
    app_rt: Option<&Path>,
    cellar_runtimes: &Path,
    name: &str,
    valid: fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os(env_var).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(explicit);
        if path.is_dir() && valid(&path) {
            return path.canonicalize().ok();
        }
    }
    if let Some(path) = from_bundle {
        if path.is_dir() && valid(&path) {
            return Some(path);
        }
    }
    if let Some(rt) = app_rt {
        for rel in [format!("lib/{name}"), name.to_owned()] {
            let candidate = rt.join(rel);
            if candidate.is_dir() && valid(&candidate) {
                return candidate.canonicalize().ok();
            }
        }
    }
    let standalone = cellar_runtimes.join(name);
    if standalone.is_dir() && valid(&standalone) {
        return standalone.canonicalize().ok();
    }
    None
}

/// Download (over HTTPS), SHA-256-verify, and install the self-contained open-source
/// macOS Wine runtime (Wine + MoltenVK + GStreamer + SDL2 + Mono + Gecko) under
/// `<CELLAR_ROOT>/runtimes/<id>/`. Read-only when `dry_run` is true.
pub fn setup_open_source_wine(
    cellar: &CellarSpace,
    dry_run: bool,
) -> Result<GraphicsInstallResult> {
    let spec = open_source_wine_spec();
    setup_open_source_wine_with(cellar, &spec, dry_run, download_https_archive)
}

/// Download, SHA-256-verify, and install both the open-source Wine runtime bundle
/// and the open-source graphics layers (`dxvk` + `dxmt`) in one turnkey operation.
pub fn setup_complete_runtime(
    cellar: &CellarSpace,
    dry_run: bool,
) -> Result<Vec<GraphicsInstallResult>> {
    Ok(vec![setup_open_source_wine(cellar, dry_run)?])
}

/// Check whether a Lite-installed open-source WineCX runtime has a newer
/// verified archive pinned in this build. Always returns `false` when the app
/// bundle itself supplies the runtime (All-in-One) or when no digest is pinned.
pub fn runtime_update_available(cellar: &CellarSpace) -> bool {
    if app_bundled_runtime_root()
        .is_some_and(|root| inspect_runtime_bundle(&root.join(CELLAR_WINE)).is_some())
    {
        return false;
    }
    runtime_update_available_for(cellar, &open_source_wine_spec())
}

fn runtime_update_available_for(cellar: &CellarSpace, spec: &GraphicsComponentSpec) -> bool {
    if super::managed_files::digest(&spec.sha256).is_err() {
        return false;
    }
    let dest = cellar.runtimes_dir().join(&spec.id);
    read_record::<InstalledComponentReceipt>(&dest.join("component.toml"))
        .ok()
        .is_some_and(|r| r.id == spec.id && r.sha256 != spec.sha256)
}

fn setup_open_source_wine_with(
    cellar: &CellarSpace,
    spec: &GraphicsComponentSpec,
    dry_run: bool,
    fetch: impl Fn(&str, u64, &Path) -> Result<()>,
) -> Result<GraphicsInstallResult> {
    let dest = cellar.runtimes_dir().join(&spec.id);
    let receipt_path = dest.join("component.toml");
    let existing_receipt = read_record::<InstalledComponentReceipt>(&receipt_path).ok();
    let already_installed = existing_receipt.as_ref().is_some_and(|r| {
        r.id == spec.id && r.sha256 == spec.sha256 && inspect_runtime_bundle(&dest).is_some()
    });

    if already_installed {
        return Ok(GraphicsInstallResult {
            id: spec.id.clone(),
            version: spec.version.clone(),
            license: spec.license.clone(),
            destination: dest,
            sha256: spec.sha256.clone(),
            status: "already-installed".into(),
        });
    }

    let upgradeable = existing_receipt
        .as_ref()
        .is_some_and(|r| r.id == spec.id && r.sha256 != spec.sha256);

    if dry_run {
        return Ok(GraphicsInstallResult {
            id: spec.id.clone(),
            version: spec.version.clone(),
            license: spec.license.clone(),
            destination: dest,
            sha256: spec.sha256.clone(),
            status: if upgradeable {
                "upgrade-planned".into()
            } else {
                "planned".into()
            },
        });
    }

    super::managed_files::digest(&spec.sha256)
        .map_err(|_| invalid("No verified runtime digest was embedded in this build."))?;
    if dest.try_exists()? && !upgradeable {
        return Err(invalid(
            "A different runtime already exists. It was left intact.",
        ));
    }
    let runtimes_dir = cellar.runtimes_dir();
    fs::create_dir_all(&runtimes_dir)?;
    let stage_dir = runtimes_dir.join(format!(".{}-stage-{}", spec.id, std::process::id()));
    if stage_dir.exists() {
        fs::remove_dir_all(&stage_dir)?;
    }
    fs::create_dir_all(&stage_dir)?;

    let archive = stage_dir.join(format!("{}.tar.xz", spec.id));
    let install_result = (|| -> Result<PathBuf> {
        fetch(&spec.url, spec.max_bytes, &archive)?;
        let actual = sha256(&archive)?;
        if actual != spec.sha256 {
            return Err(invalid(format!(
                "{} archive SHA-256 mismatch: expected {}, got {}",
                spec.id, spec.sha256, actual
            )));
        }
        let extract_dir = stage_dir.join("extracted");
        fs::create_dir_all(&extract_dir)?;
        let status = Command::new("/usr/bin/tar")
            .args(["-xJf"])
            .arg(&archive)
            .arg("-C")
            .arg(&extract_dir)
            .status()?;
        if !status.success() {
            return Err(invalid(format!(
                "failed to extract {} archive (tar exited {})",
                spec.id, status
            )));
        }
        let wine_root = extract_dir.join(CELLAR_WINE);
        if wine_root.symlink_metadata()?.file_type().is_symlink() {
            return Err(invalid("Invalid WineCX archive root"));
        }
        // Refuse any proprietary Apple D3DMetal or CrossOver compatdb payload.
        if wine_root.join("lib64/apple_gptk").exists()
            || wine_root
                .join("lib/wine/x86_64-unix/cxcompatdb.so")
                .exists()
        {
            return Err(invalid(
                "refusing to install archive containing proprietary D3DMetal or cxcompatdb",
            ));
        }
        let bundle =
            inspect_runtime_bundle(&wine_root).ok_or_else(|| invalid("Invalid WineCX runtime"))?;
        if bundle.id != CELLAR_WINE
            || !bundle.supports_msync
            || !bundle.supports_dxmt_macdrv
            || bundle.dxmt_root.is_none()
            || bundle.dxvk_root.is_none()
        {
            return Err(invalid(
                "The runtime did not pass the WineCX release checks.",
            ));
        }
        write_record(
            &wine_root.join("component.toml"),
            &InstalledComponentReceipt {
                id: spec.id.clone(),
                version: spec.version.clone(),
                license: spec.license.clone(),
                url: spec.url.clone(),
                sha256: spec.sha256.clone(),
            },
        )?;
        if upgradeable && dest.try_exists()? {
            let backup = stage_dir.join("previous");
            fs::rename(&dest, &backup)?;
            if let Err(err) = fs::rename(&wine_root, &dest) {
                let _ = fs::rename(&backup, &dest);
                return Err(err.into());
            }
        } else {
            fs::rename(&wine_root, &dest)?;
        }
        Ok(dest.clone())
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    let destination = install_result?;
    Ok(GraphicsInstallResult {
        id: spec.id.clone(),
        version: spec.version.clone(),
        license: spec.license.clone(),
        destination,
        sha256: spec.sha256.clone(),
        status: if upgradeable {
            "upgraded".into()
        } else {
            "installed".into()
        },
    })
}

/// Download (over HTTPS), SHA-256-verify, and install pinned open-source graphics
/// layers (`dxvk`, `dxmt`, or `all`) under `<CELLAR_ROOT>/runtimes/<id>/`.
/// When `dry_run` is true, no network calls or filesystem writes occur.
pub fn setup_open_source_graphics(
    cellar: &CellarSpace,
    component: &str,
    dry_run: bool,
) -> Result<Vec<GraphicsInstallResult>> {
    let specs = select_graphics_specs(component)?;
    setup_open_source_graphics_with(cellar, &specs, dry_run, download_https_archive)
}

fn select_graphics_specs(component: &str) -> Result<Vec<GraphicsComponentSpec>> {
    let all = graphics_component_catalog();
    match component {
        "all" => Ok(all),
        "dxvk" | "dxmt" => Ok(all.into_iter().filter(|s| s.id == component).collect()),
        other => Err(invalid(format!(
            "unsupported graphics component '{other}'; expected 'dxvk', 'dxmt', or 'all'"
        ))),
    }
}

fn setup_open_source_graphics_with(
    cellar: &CellarSpace,
    specs: &[GraphicsComponentSpec],
    dry_run: bool,
    fetch: impl Fn(&str, u64, &Path) -> Result<()>,
) -> Result<Vec<GraphicsInstallResult>> {
    let mut results = Vec::new();
    for spec in specs {
        let dest = cellar.runtimes_dir().join(&spec.id);
        let receipt_path = dest.join("component.toml");
        let already_installed = read_record::<InstalledComponentReceipt>(&receipt_path)
            .ok()
            .is_some_and(|r| {
                r.sha256 == spec.sha256
                    && ((spec.id == "dxmt" && has_dxmt_payload(&dest))
                        || (spec.id == "dxvk" && has_dxvk_payload(&dest)))
            });

        if already_installed {
            results.push(GraphicsInstallResult {
                id: spec.id.clone(),
                version: spec.version.clone(),
                license: spec.license.clone(),
                destination: dest,
                sha256: spec.sha256.clone(),
                status: "already-installed".into(),
            });
            continue;
        }

        if dry_run {
            results.push(GraphicsInstallResult {
                id: spec.id.clone(),
                version: spec.version.clone(),
                license: spec.license.clone(),
                destination: dest,
                sha256: spec.sha256.clone(),
                status: "planned".into(),
            });
            continue;
        }

        let runtimes_dir = cellar.runtimes_dir();
        fs::create_dir_all(&runtimes_dir)?;
        let stage_dir = runtimes_dir.join(format!(".{}-stage-{}", spec.id, std::process::id()));
        if stage_dir.exists() {
            fs::remove_dir_all(&stage_dir)?;
        }
        fs::create_dir_all(&stage_dir)?;

        let archive = stage_dir.join(format!("{}.tar.gz", spec.id));
        let install_result = (|| -> Result<PathBuf> {
            fetch(&spec.url, spec.max_bytes, &archive)?;
            let actual = sha256(&archive)?;
            if actual != spec.sha256 {
                return Err(invalid(format!(
                    "{} archive SHA-256 mismatch: expected {}, got {}",
                    spec.id, spec.sha256, actual
                )));
            }
            let extract_dir = stage_dir.join("extracted");
            fs::create_dir_all(&extract_dir)?;
            let status = Command::new("/usr/bin/tar")
                .args(["-xzf"])
                .arg(&archive)
                .arg("-C")
                .arg(&extract_dir)
                .status()?;
            if !status.success() {
                return Err(invalid(format!(
                    "failed to extract {} archive (tar exited {})",
                    spec.id, status
                )));
            }
            let payload_root = unwrap_single_root_dir(&extract_dir)?;
            let valid = match spec.id.as_str() {
                "dxmt" => has_dxmt_payload(&payload_root),
                "dxvk" => has_dxvk_payload(&payload_root),
                _ => false,
            };
            if !valid {
                return Err(invalid(format!(
                    "extracted {} archive did not contain expected DLL layout",
                    spec.id
                )));
            }
            write_record(
                &payload_root.join("component.toml"),
                &InstalledComponentReceipt {
                    id: spec.id.clone(),
                    version: spec.version.clone(),
                    license: spec.license.clone(),
                    url: spec.url.clone(),
                    sha256: spec.sha256.clone(),
                },
            )?;
            if dest.exists() {
                fs::remove_dir_all(&dest)?;
            }
            fs::rename(&payload_root, &dest)?;
            Ok(dest.clone())
        })();

        let _ = fs::remove_dir_all(&stage_dir);
        let destination = install_result?;
        results.push(GraphicsInstallResult {
            id: spec.id.clone(),
            version: spec.version.clone(),
            license: spec.license.clone(),
            destination,
            sha256: spec.sha256.clone(),
            status: "installed".into(),
        });
    }
    Ok(results)
}

fn unwrap_single_root_dir(dir: &Path) -> Result<PathBuf> {
    let entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.starts_with('.'))
        })
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        Ok(entries[0].clone())
    } else {
        Ok(dir.to_path_buf())
    }
}

fn download_https_archive(url: &str, max_bytes: u64, output: &Path) -> Result<()> {
    let status = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--proto",
            "=https",
            "--location",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "600",
            "--speed-limit",
            "10240",
            "--speed-time",
            "60",
        ])
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg("--output")
        .arg(output)
        .arg(url)
        .env_clear()
        .status()?;
    if !status.success() {
        return Err(invalid(format!(
            "could not download open-source graphics archive from {url}"
        )));
    }
    Ok(())
}

/// Inspect a single runtime bundle directory without executing any binary inside it.
pub fn inspect_runtime_bundle(root: &Path) -> Option<RuntimeBundle> {
    let root = root.canonicalize().ok()?;
    if !root.is_dir() {
        return None;
    }
    let wine = ["bin/wine", "bin/wine64"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_file())?;
    let wineserver = wine.parent()?.join("wineserver");
    if !wineserver.is_file() {
        return None;
    }
    let manifest: BundleManifest = read_record(&root.join("runtime.toml")).unwrap_or_default();
    let supports_msync = manifest.supports_msync;
    let dxmt_root = ["lib/dxmt", "dxmt"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_dir() && has_dxmt_payload(p));
    let dxvk_root = ["lib/dxvk", "dxvk"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_dir() && has_dxvk_payload(p));
    let moltenvk = ["lib64/libMoltenVK.dylib", "lib/libMoltenVK.dylib"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_file());
    let has_vkd3d = [
        "lib/wine/x86_64-windows/libvkd3d-1.dll",
        "lib/libvkd3d.dylib",
        "lib64/libvkd3d.dylib",
    ]
    .iter()
    .map(|rel| root.join(rel))
    .any(|p| p.is_file());
    let gstreamer_plugins = [
        "lib64/gstreamer-1.0",
        "lib/gstreamer-1.0",
        "lib/GStreamer.framework",
    ]
    .iter()
    .map(|rel| root.join(rel))
    .find(|p| p.is_dir());
    let has_sdl2 = [
        "lib/libSDL2-2.0.0.dylib",
        "lib64/libSDL2-2.0.0.dylib",
        "lib/libSDL2.dylib",
    ]
    .iter()
    .map(|rel| root.join(rel))
    .any(|p| p.is_file());
    let has_mono = root.join("share/wine/mono").is_dir();
    let has_gecko = root.join("share/wine/gecko").is_dir();
    let supports_dxmt_macdrv = manifest.supports_dxmt_macdrv;
    let id = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("runtime")
        .to_owned();
    Some(RuntimeBundle {
        id,
        root,
        wine,
        wineserver,
        supports_msync,
        supports_dxmt_macdrv,
        dxmt_root,
        dxvk_root,
        moltenvk,
        has_vkd3d,
        gstreamer_plugins,
        has_sdl2,
        has_mono,
        has_gecko,
        source_note: manifest.source_note,
    })
}

pub(crate) fn has_dxmt_payload(dir: &Path) -> bool {
    let layout_short = dir.join("x64/d3d11.dll").is_file() && dir.join("x32/d3d11.dll").is_file();
    let layout_wine = dir.join("x86_64-windows/d3d11.dll").is_file()
        && dir.join("i386-windows/d3d11.dll").is_file();
    layout_short || layout_wine
}

pub(crate) fn has_dxvk_payload(dir: &Path) -> bool {
    let layout_short = dir.join("x64/d3d11.dll").is_file() && dir.join("x32/d3d11.dll").is_file();
    let layout_wine = dir.join("x86_64-windows/d3d11.dll").is_file()
        && dir.join("i386-windows/d3d11.dll").is_file();
    layout_short || layout_wine
}

/// Import a user-downloaded Apple GPTK `.dmg` (including nested GPTK 4.x disk images)
/// or `redist/lib` directory into `<cellar>/d3dmetal/<version>/` and link it.
pub fn import_local_d3dmetal(cellar: &CellarSpace, source: &Path) -> Result<LocalD3dMetalBinding> {
    let canonical = source
        .canonicalize()
        .map_err(|_| invalid("D3DMetal source path was not found"))?;
    let mut mounts: Vec<DmgMount> = Vec::new();
    let lib_dir = resolve_d3dmetal_source(&canonical, &mut mounts)?;
    let validated = validate_local_d3dmetal(&lib_dir)?;
    ensure_d3dmetal_apple_signature(&validated)?;
    ensure_d3dmetal_macos_supported(validated.version.as_deref())?;

    let d3dmetal_root = cellar.root().join("d3dmetal");
    if let Ok(canon_root) = d3dmetal_root.canonicalize() {
        if validated.path.starts_with(&canon_root) {
            let _ = prepare_d3dmetal_metalfx_bridge(&validated.path, None);
            return bind_local_d3dmetal(cellar, &validated.path);
        }
    }

    fs::create_dir_all(&d3dmetal_root)?;
    let folder_name = sanitize_version_dir(validated.version.as_deref());
    let dest = confined(&d3dmetal_root, &folder_name)?;
    if dest.is_dir() {
        if let Ok(existing) = validate_local_d3dmetal(&dest) {
            if existing.framework_sha256 == validated.framework_sha256
                && existing.libd3dshared_sha256 == validated.libd3dshared_sha256
                && existing.dll_sha256 == validated.dll_sha256
            {
                let _ = prepare_d3dmetal_metalfx_bridge(&dest, None);
                return bind_local_d3dmetal(cellar, &dest);
            }
        }
    }

    let stage = d3dmetal_root.join(format!(".import-{folder_name}-{}", std::process::id()));
    if stage.exists() {
        fs::remove_dir_all(&stage)?;
    }
    let status = Command::new("/usr/bin/ditto")
        .arg(&validated.path)
        .arg(&stage)
        .status()?;
    if !status.success() {
        let _ = fs::remove_dir_all(&stage);
        return Err(invalid("could not copy D3DMetal files into Cellar"));
    }
    let _ = prepare_d3dmetal_metalfx_bridge(&stage, None);
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    fs::rename(&stage, &dest)?;
    bind_local_d3dmetal(cellar, &dest)
}

struct DmgMount {
    mountpoint: PathBuf,
}

impl DmgMount {
    fn attach_readonly(dmg: &Path) -> Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mountpoint =
            std::env::temp_dir().join(format!("portcellar-gptk-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&mountpoint)?;
        let out = Command::new("/usr/bin/hdiutil")
            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
            .arg(&mountpoint)
            .arg(dmg)
            .output()?;
        if !out.status.success() {
            let _ = fs::remove_dir(&mountpoint);
            return Err(invalid(format!(
                "could not mount disk image {}",
                dmg.display()
            )));
        }
        Ok(Self { mountpoint })
    }
}

impl Drop for DmgMount {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet"])
            .arg(&self.mountpoint)
            .status();
        let _ = fs::remove_dir(&self.mountpoint);
    }
}

fn resolve_d3dmetal_source(source: &Path, mounts: &mut Vec<DmgMount>) -> Result<PathBuf> {
    if source.is_file() {
        let is_dmg = source
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dmg"));
        if !is_dmg {
            return Err(invalid(
                "D3DMetal source must be a Game Porting Toolkit .dmg file or redist/lib folder",
            ));
        }
        let outer = DmgMount::attach_readonly(source)?;
        let outer_root = outer.mountpoint.clone();
        mounts.push(outer);
        return resolve_mounted_gptk_dir(&outer_root, mounts);
    }
    if source.is_dir() {
        return resolve_mounted_gptk_dir(source, mounts);
    }
    Err(invalid(
        "D3DMetal source path is neither a file nor a directory",
    ))
}

fn resolve_mounted_gptk_dir(dir: &Path, mounts: &mut Vec<DmgMount>) -> Result<PathBuf> {
    let redist_lib = dir.join("redist/lib");
    if redist_lib.is_dir() {
        return Ok(redist_lib);
    }
    if dir.join("external").is_dir() || dir.join("D3DMetal.framework").is_dir() {
        return Ok(dir.to_path_buf());
    }
    if mounts.len() < 2 {
        if let Ok(entries) = fs::read_dir(dir) {
            let mut nested: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("dmg"))
                })
                .collect();
            nested.sort();
            for dmg in nested {
                let inner = DmgMount::attach_readonly(&dmg)?;
                let inner_root = inner.mountpoint.clone();
                mounts.push(inner);
                if inner_root.join("redist/lib").is_dir() {
                    return Ok(inner_root.join("redist/lib"));
                }
            }
        }
    }
    Err(invalid(
        "could not find redist/lib (D3DMetal.framework) inside the selected DMG or folder",
    ))
}

fn sanitize_version_dir(version: Option<&str>) -> String {
    let cleaned: String = version
        .unwrap_or("local")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(32)
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "local".into()
    } else {
        cleaned
    }
}

fn ensure_d3dmetal_macos_supported(version: Option<&str>) -> Result<()> {
    if let (Some(release), Some(host)) = (d3dmetal_release(version), host_macos_major()) {
        if host < release.min_macos {
            return Err(invalid(format!(
                "D3DMetal {} requires macOS {} or later; this Mac runs macOS {host}",
                release.gptk, release.min_macos
            )));
        }
    }
    Ok(())
}

/// Validate and record a user-supplied local Apple D3DMetal/GPTK directory.
/// PortCellar never downloads, bundles, or redistributes Apple's D3DMetal binaries.
/// The previous binding is kept for [`rollback_local_d3dmetal`].
pub fn bind_local_d3dmetal(cellar: &CellarSpace, path: &Path) -> Result<LocalD3dMetalBinding> {
    let binding = validate_local_d3dmetal(path)?;
    ensure_d3dmetal_macos_supported(binding.version.as_deref())?;
    let mut record = read_links(cellar)?;
    if record.d3dmetal.as_ref() != Some(&binding) {
        record.d3dmetal_previous = record.d3dmetal.take();
    }
    record.d3dmetal = Some(binding.clone());
    write_links(cellar, &record)?;
    Ok(binding)
}

pub fn read_local_d3dmetal(cellar: &CellarSpace) -> Option<LocalD3dMetalBinding> {
    read_links(cellar).ok()?.d3dmetal
}

pub fn read_previous_d3dmetal(cellar: &CellarSpace) -> Option<LocalD3dMetalBinding> {
    read_links(cellar).ok()?.d3dmetal_previous
}

/// Remove the current link (Apple's files are left untouched); it becomes the rollback target.
pub fn unbind_local_d3dmetal(cellar: &CellarSpace) -> Result<Option<LocalD3dMetalBinding>> {
    let mut record = read_links(cellar)?;
    let Some(current) = record.d3dmetal.take() else {
        return Ok(None);
    };
    record.d3dmetal_previous = Some(current.clone());
    write_links(cellar, &record)?;
    Ok(Some(current))
}

/// Swap back to the previous link after re-checking its files are byte-identical.
pub fn rollback_local_d3dmetal(cellar: &CellarSpace) -> Result<LocalD3dMetalBinding> {
    let mut record = read_links(cellar)?;
    let previous = record
        .d3dmetal_previous
        .take()
        .ok_or_else(|| invalid("no previous D3DMetal link to roll back to"))?;
    if validate_local_d3dmetal(&previous.path)? != previous {
        return Err(invalid(
            "previous D3DMetal files changed or moved; link the directory again instead",
        ));
    }
    record.d3dmetal_previous = record.d3dmetal.take();
    record.d3dmetal = Some(previous.clone());
    write_links(cellar, &record)?;
    Ok(previous)
}

/// Read-only scan for user-downloaded GPTK D3DMetal directories: copies under
/// `<cellar>/d3dmetal/*`, a mounted GPTK disk image (`/Volumes/*/redist/lib`) and
/// Homebrew `game-porting-toolkit` prefixes. Only directories that validate are returned.
pub fn detect_local_d3dmetal(cellar: &CellarSpace) -> Vec<LocalD3dMetalBinding> {
    let children = |dir: PathBuf| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|it| it.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    let mut candidates = children(cellar.root().join("d3dmetal"));
    candidates.extend(
        children(PathBuf::from("/Volumes"))
            .into_iter()
            .map(|v| v.join("redist/lib")),
    );
    candidates.push(PathBuf::from(
        "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/lib",
    ));
    candidates.push(PathBuf::from("/opt/homebrew/opt/game-porting-toolkit/lib"));
    candidates.push(PathBuf::from("/usr/local/opt/game-porting-toolkit/lib"));
    let mut found: Vec<LocalD3dMetalBinding> = candidates
        .iter()
        .filter(|p| p.join("external").is_dir() || p.join("D3DMetal.framework").is_dir())
        .filter_map(|p| validate_local_d3dmetal(p).ok())
        .collect();
    found.dedup_by(|a, b| a.path == b.path);
    found
}

fn read_links(cellar: &CellarSpace) -> Result<LocalLinksRecord> {
    let path = cellar.runtimes_dir().join(LOCAL_LINKS_FILE);
    if path.is_file() {
        read_record(&path)
    } else {
        Ok(LocalLinksRecord::default())
    }
}

/// Replace the links record atomically (`write_record` refuses existing files).
fn write_links(cellar: &CellarSpace, record: &LocalLinksRecord) -> Result<()> {
    fs::create_dir_all(cellar.runtimes_dir())?;
    let target = cellar.runtimes_dir().join(LOCAL_LINKS_FILE);
    let tmp = cellar
        .runtimes_dir()
        .join(format!(".{LOCAL_LINKS_FILE}.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    write_record(&tmp, record)?;
    fs::rename(&tmp, &target)?;
    Ok(())
}

/// Validate a local D3DMetal directory (GPTK `lib/` layout: `external/D3DMetal.framework`,
/// `external/libd3dshared.dylib`, and `wine/x86_64-windows/{d3d11,d3d12,dxgi}.dll`).
pub fn validate_local_d3dmetal(path: &Path) -> Result<LocalD3dMetalBinding> {
    let root = path
        .canonicalize()
        .map_err(|_| invalid("D3DMetal directory was not found"))?;
    if !root.is_dir() {
        return Err(invalid("D3DMetal path must be a directory"));
    }
    let framework_bin = [
        "external/D3DMetal.framework/Versions/A/D3DMetal",
        "D3DMetal.framework/Versions/A/D3DMetal",
    ]
    .iter()
    .map(|rel| root.join(rel))
    .find(|p| p.is_file())
    .ok_or_else(|| invalid("D3DMetal.framework binary not found in supplied directory"))?;
    let libd3dshared = ["external/libd3dshared.dylib", "libd3dshared.dylib"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_file())
        .ok_or_else(|| invalid("libd3dshared.dylib not found in supplied directory"))?;

    let mut dll_sha256 = BTreeMap::new();
    for dll in D3DMETAL_DLLS {
        let rel = format!("wine/x86_64-windows/{dll}");
        let file = confined(&root, &rel)?;
        if !file.is_file() {
            return Err(invalid(format!("D3DMetal missing {rel}")));
        }
        dll_sha256.insert(rel, sha256(&file)?);
    }
    let plist = framework_bin.with_file_name("Resources/Info.plist");
    let version = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let framework_bundle = ["external/D3DMetal.framework", "D3DMetal.framework"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_dir());
    let apple_signed = framework_bundle
        .as_deref()
        .is_some_and(verify_apple_codesign)
        && verify_apple_codesign(&libd3dshared);
    let has_metalfx_bridge = root
        .join("wine/x86_64-windows/nvngx-on-metalfx.dll")
        .is_file()
        || root.join("wine/x86_64-windows/nvngx.dll").is_file();
    Ok(LocalD3dMetalBinding {
        path: root,
        framework_sha256: sha256(&framework_bin)?,
        libd3dshared_sha256: sha256(&libd3dshared)?,
        dll_sha256,
        version,
        apple_signed,
        has_metalfx_bridge,
    })
}

/// Load the Metal guard next to this executable into a D3DMetal game. Apple's driver crashes on an
/// empty entry in a resource list on concurrent compute encoders; the guard leaves such entries out.
pub(crate) fn insert_metal_guard(environment: &mut BTreeMap<String, String>) {
    metal_guard_beside(std::env::current_exe().ok().as_deref(), environment);
}

fn metal_guard_beside(exe: Option<&Path>, environment: &mut BTreeMap<String, String>) {
    let guard = exe
        .and_then(Path::parent)
        .map(|dir| dir.join("libportcellar-metal-guard.dylib"));
    if let Some(guard) = guard.filter(|path| path.is_file()) {
        if let Some(path) = guard.to_str().filter(|path| !path.contains(':')) {
            environment.insert("DYLD_INSERT_LIBRARIES".into(), path.into());
        }
    }
}

/// Prepare Apple's D3DMetal MetalFX-on-DLSS bridge (`nvngx.dll` + `nvngx.so`)
/// inside `<d3dmetal_root>/wine/` and optionally mirror `nvngx.dll` into a
/// Wine prefix's `drive_c/windows/system32/` so NVIDIA's NGX loader finds it.
/// Returns `Ok(true)` when the MetalFX bridge is ready.
pub fn prepare_d3dmetal_metalfx_bridge(
    d3dmetal_root: &Path,
    prefix: Option<&Path>,
) -> Result<bool> {
    let win_dir = d3dmetal_root.join("wine/x86_64-windows");
    let unix_dir = d3dmetal_root.join("wine/x86_64-unix");
    let metalfx_dll = win_dir.join("nvngx-on-metalfx.dll");
    let nvngx_dll = win_dir.join("nvngx.dll");

    if metalfx_dll.is_file() {
        let needs_copy =
            !nvngx_dll.is_file() || sha256(&metalfx_dll).ok() != sha256(&nvngx_dll).ok();
        if needs_copy {
            let tmp = win_dir.join(format!(".nvngx.dll.{}", std::process::id()));
            fs::copy(&metalfx_dll, &tmp)?;
            fs::rename(&tmp, &nvngx_dll)?;
        }
    }
    if !nvngx_dll.is_file() {
        return Ok(false);
    }

    #[cfg(unix)]
    if unix_dir.is_dir() && d3dmetal_root.join("external/libd3dshared.dylib").is_file() {
        let nvngx_so = unix_dir.join("nvngx.so");
        let expected_target = PathBuf::from("../../external/libd3dshared.dylib");
        let matches = fs::read_link(&nvngx_so)
            .ok()
            .is_some_and(|t| t == expected_target);
        if !matches {
            let _ = fs::remove_file(&nvngx_so);
            std::os::unix::fs::symlink(&expected_target, &nvngx_so)?;
        }
    }

    if let Some(prefix_dir) = prefix {
        let sys32 = prefix_dir.join("drive_c/windows/system32");
        if sys32.is_dir() {
            let dst = sys32.join("nvngx.dll");
            let needs_copy = !dst.is_file() || sha256(&nvngx_dll).ok() != sha256(&dst).ok();
            if needs_copy {
                let tmp = sys32.join(format!(".nvngx.dll.{}", std::process::id()));
                fs::copy(&nvngx_dll, &tmp)?;
                fs::rename(&tmp, &dst)?;
            }
        }
    }
    Ok(true)
}

fn verify_apple_codesign(path: &Path) -> bool {
    Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R=anchor apple"])
        .arg(path)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn is_macho_binary(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    if f.read_exact(&mut magic).is_err() {
        return false;
    }
    matches!(
        magic,
        [0xcf, 0xfa, 0xed, 0xfe]
            | [0xca, 0xfe, 0xba, 0xbe]
            | [0xce, 0xfa, 0xed, 0xfe]
            | [0xfe, 0xed, 0xfa, 0xcf]
    )
}

fn ensure_d3dmetal_apple_signature(binding: &LocalD3dMetalBinding) -> Result<()> {
    let lib = ["external/libd3dshared.dylib", "libd3dshared.dylib"]
        .iter()
        .map(|rel| binding.path.join(rel))
        .find(|p| p.is_file());
    if lib.as_deref().is_some_and(is_macho_binary) && !binding.apple_signed {
        return Err(invalid(
            "D3DMetal binaries failed Apple signature verification (codesign -R=\"anchor apple\")",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the locally verified release archive"]
    fn installs_verified_winecx_archive() {
        let root = PathBuf::from(std::env::var_os("PORTCELLAR_TEST_ROOT").unwrap());
        let archive = PathBuf::from(std::env::var_os("PORTCELLAR_RUNTIME_ARCHIVE").unwrap());
        let cellar = CellarSpace::at(&root);
        let spec = open_source_wine_spec();
        let result = setup_open_source_wine_with(&cellar, &spec, false, |_, limit, out| {
            assert!(fs::metadata(&archive)?.len() <= limit);
            fs::copy(&archive, out)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(result.status, "installed");
        assert_eq!(
            setup_open_source_wine(&cellar, false).unwrap().status,
            "already-installed"
        );
        let rt = inspect_runtime_bundle(&result.destination).unwrap();
        assert!(rt.has_gecko && rt.has_mono && rt.has_sdl2 && rt.gstreamer_plugins.is_some());
    }

    #[test]
    fn rejects_wrong_winecx_hash_before_extraction() {
        let root = std::env::temp_dir().join(format!("pc-invalid-{}", std::process::id()));
        let cellar = CellarSpace::at(&root);
        let mut spec = open_source_wine_spec();
        spec.sha256 = "0".repeat(64);
        let err = setup_open_source_wine_with(&cellar, &spec, false, |_, _, out| {
            fs::write(out, b"invalid archive")?;
            Ok(())
        })
        .unwrap_err();
        assert!(err.to_string().contains("SHA-256 mismatch"));
        assert!(!cellar.runtimes_dir().join(CELLAR_WINE).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovers_runtime_bundle_and_validates_local_d3dmetal() {
        let tmp = std::env::temp_dir().join(format!("pc-bundle-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar = CellarSpace::at(&tmp);
        let rt = cellar.runtimes_dir().join("cellar-wine-test");
        fs::create_dir_all(rt.join("bin")).unwrap();
        fs::create_dir_all(rt.join("lib/dxmt/x86_64-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxmt/i386-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxvk/x86_64-windows")).unwrap();
        fs::create_dir_all(rt.join("lib/dxvk/i386-windows")).unwrap();
        fs::create_dir_all(rt.join("lib64/gstreamer-1.0")).unwrap();
        fs::write(rt.join("bin/wine"), b"wine-stub").unwrap();
        fs::write(rt.join("bin/wineserver"), b"binary WINEMSYNC support").unwrap();
        fs::write(rt.join("lib/dxmt/x86_64-windows/d3d11.dll"), b"dxmt64").unwrap();
        fs::write(rt.join("lib/dxmt/i386-windows/d3d11.dll"), b"dxmt32").unwrap();
        fs::write(rt.join("lib/dxvk/x86_64-windows/d3d11.dll"), b"dxvk64").unwrap();
        fs::write(rt.join("lib/dxvk/i386-windows/d3d11.dll"), b"dxvk32").unwrap();
        fs::write(rt.join("lib64/libMoltenVK.dylib"), b"mvk").unwrap();

        let bundles = discover_runtime_bundles(&cellar);
        assert_eq!(bundles.len(), 1);
        assert!(!bundles[0].supports_msync);
        assert!(!bundles[0].supports_dxmt_macdrv);
        fs::write(
            rt.join("runtime.toml"),
            "supports_msync = true\nsupports_dxmt_macdrv = true\n",
        )
        .unwrap();
        let verified = inspect_runtime_bundle(&rt).unwrap();
        assert!(verified.supports_msync && verified.supports_dxmt_macdrv);
        assert!(bundles[0].dxmt_root.is_some());
        assert!(bundles[0].dxvk_root.is_some());
        assert!(bundles[0].moltenvk.is_some());
        assert!(bundles[0].gstreamer_plugins.is_some());

        let gptk = tmp.join("local-gptk");
        fs::create_dir_all(gptk.join("external/D3DMetal.framework/Versions/A")).unwrap();
        fs::create_dir_all(gptk.join("wine/x86_64-windows")).unwrap();
        fs::write(
            gptk.join("external/D3DMetal.framework/Versions/A/D3DMetal"),
            b"fw",
        )
        .unwrap();
        fs::write(gptk.join("external/libd3dshared.dylib"), b"shared").unwrap();
        for dll in D3DMETAL_DLLS {
            fs::write(gptk.join("wine/x86_64-windows").join(dll), dll.as_bytes()).unwrap();
        }
        let bound = bind_local_d3dmetal(&cellar, &gptk).unwrap();
        assert_eq!(read_local_d3dmetal(&cellar), Some(bound.clone()));

        // Version change, rollback, unlink and rollback-after-unlink.
        let gptk2 = tmp.join("local-gptk-2");
        fs::create_dir_all(gptk2.join("external/D3DMetal.framework/Versions/A/Resources")).unwrap();
        fs::create_dir_all(gptk2.join("wine/x86_64-windows")).unwrap();
        fs::write(
            gptk2.join("external/D3DMetal.framework/Versions/A/D3DMetal"),
            b"fw2",
        )
        .unwrap();
        fs::write(
            gptk2.join("external/D3DMetal.framework/Versions/A/Resources/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>3.0</string></dict></plist>"#,
        )
        .unwrap();
        fs::write(gptk2.join("external/libd3dshared.dylib"), b"shared2").unwrap();
        for dll in D3DMETAL_DLLS {
            fs::write(gptk2.join("wine/x86_64-windows").join(dll), b"v2").unwrap();
        }
        let second = bind_local_d3dmetal(&cellar, &gptk2).unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!(second.version.as_deref(), Some("3.0"));
            assert!(
                !d3dmetal_release(second.version.as_deref())
                    .unwrap()
                    .rendering_verified
            );
        }
        assert_eq!(read_previous_d3dmetal(&cellar), Some(bound.clone()));
        assert_eq!(rollback_local_d3dmetal(&cellar).unwrap(), bound);
        assert_eq!(read_previous_d3dmetal(&cellar), Some(second.clone()));
        assert_eq!(unbind_local_d3dmetal(&cellar).unwrap(), Some(bound.clone()));
        assert_eq!(read_local_d3dmetal(&cellar), None);
        assert_eq!(rollback_local_d3dmetal(&cellar).unwrap(), bound);

        // Rollback refuses a previous link whose files changed.
        bind_local_d3dmetal(&cellar, &gptk2).unwrap();
        fs::write(gptk.join("wine/x86_64-windows/d3d11.dll"), b"tampered").unwrap();
        assert!(rollback_local_d3dmetal(&cellar).is_err());

        let detected = detect_local_d3dmetal(&CellarSpace::at(tmp.join("no-cellar")));
        assert!(detected.iter().all(|b| !b.path.starts_with(&tmp)));
        fs::create_dir_all(tmp.join("det/d3dmetal")).unwrap();
        fs::rename(&gptk2, tmp.join("det/d3dmetal/3.0")).unwrap();
        let detected = detect_local_d3dmetal(&CellarSpace::at(tmp.join("det")));
        assert!(detected.iter().any(|b| b.path.ends_with("d3dmetal/3.0")));

        // Importing a GPTK folder containing redist/lib copies into <cellar>/d3dmetal/<version> and binds it.
        let import_src = tmp.join("gptk-mount/redist/lib");
        fs::create_dir_all(import_src.join("external/D3DMetal.framework/Versions/A/Resources"))
            .unwrap();
        fs::create_dir_all(import_src.join("wine/x86_64-windows")).unwrap();
        fs::write(
            import_src.join("external/D3DMetal.framework/Versions/A/D3DMetal"),
            b"fw4",
        )
        .unwrap();
        fs::write(
            import_src.join("external/D3DMetal.framework/Versions/A/Resources/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>4.0b4</string></dict></plist>"#,
        )
        .unwrap();
        fs::write(import_src.join("external/libd3dshared.dylib"), b"shared4").unwrap();
        for dll in D3DMETAL_DLLS {
            fs::write(import_src.join("wine/x86_64-windows").join(dll), b"v4").unwrap();
        }
        let imported = import_local_d3dmetal(&cellar, &tmp.join("gptk-mount")).unwrap();
        assert!(imported.path.ends_with("d3dmetal/4.0b4"));
        assert_eq!(read_local_d3dmetal(&cellar), Some(imported.clone()));
        assert_eq!(
            import_local_d3dmetal(&cellar, &tmp.join("gptk-mount")).unwrap(),
            imported
        );
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn prefers_winecx_default_and_falls_back_when_absent() {
        let tmp = std::env::temp_dir().join(format!("pc-default-sel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar = CellarSpace::at(&tmp);
        let make = |id: &str| {
            let root = cellar.runtimes_dir().join(id);
            fs::create_dir_all(root.join("bin")).unwrap();
            fs::write(root.join("bin/wine"), b"wine").unwrap();
            fs::write(root.join("bin/wineserver"), b"WINEMSYNC").unwrap();
            root
        };
        let _alpha1 = make("wine-staging-11.23");
        // Without WineCX installed, fallback selects wine-staging-11.23.
        let found_fallback = discover_runtime_bundles(&cellar);
        assert_eq!(
            found_fallback.first().map(|b| b.id.as_str()),
            Some("wine-staging-11.23")
        );
        // Once WineCX is present, discovery orders cellar-wine-11.0-cx26 first.
        let _alpha2 = make(CELLAR_WINE);
        let found_default = discover_runtime_bundles(&cellar);
        assert_eq!(
            found_default.first().map(|b| b.id.as_str()),
            Some(CELLAR_WINE)
        );
        assert!(found_default.iter().any(|b| b.id == "wine-staging-11.23"));
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn discovers_standalone_graphics_layers_and_installs_verified_archive() {
        let tmp = std::env::temp_dir().join(format!("pc-gfx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar = CellarSpace::at(&tmp.join("cellar"));

        // Dry-run must not create any directories.
        let planned = setup_open_source_graphics(&cellar, "all", true).unwrap();
        assert_eq!(planned.len(), 2);
        assert!(planned.iter().all(|r| r.status == "planned"));
        assert!(!cellar.runtimes_dir().exists());

        // Build a synthetic tar.gz archive matching DXVK builtin layout.
        let src = tmp.join("src-archive/dxvk-test");
        fs::create_dir_all(src.join("x86_64-windows")).unwrap();
        fs::create_dir_all(src.join("i386-windows")).unwrap();
        fs::write(src.join("x86_64-windows/d3d11.dll"), b"dxvk64").unwrap();
        fs::write(src.join("x86_64-windows/d3d10core.dll"), b"dxvk10").unwrap();
        fs::write(src.join("i386-windows/d3d11.dll"), b"dxvk32").unwrap();
        let archive = tmp.join("dxvk-test.tar.gz");
        let status = Command::new("/usr/bin/tar")
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(tmp.join("src-archive"))
            .arg("dxvk-test")
            .status()
            .unwrap();
        assert!(status.success());
        let digest = sha256(&archive).unwrap();

        let spec = GraphicsComponentSpec {
            id: "dxvk".into(),
            name: "Synthetic DXVK".into(),
            version: "test".into(),
            license: "zlib".into(),
            url: "https://example.invalid/dxvk.tar.gz".into(),
            sha256: digest.clone(),
            max_bytes: 1024 * 1024,
        };
        let installed =
            setup_open_source_graphics_with(&cellar, &[spec.clone()], false, |_, _, out| {
                fs::copy(&archive, out)?;
                Ok(())
            })
            .unwrap();
        assert_eq!(installed[0].status, "installed");
        let layers = discover_graphics_layers(&cellar);
        assert!(layers.dxvk_root.is_some());

        // Second run is idempotent and skips re-downloading.
        let second = setup_open_source_graphics_with(&cellar, &[spec], false, |_, _, _| {
            panic!("should not re-download verified component")
        })
        .unwrap();
        assert_eq!(second[0].status, "already-installed");

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn winecx_runtime_upgrades_outdated_receipt_atomically_and_preserves_unmanaged_dir() {
        let tmp = std::env::temp_dir().join(format!("pc-rt-upgrade-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar = CellarSpace::at(&tmp.join("cellar"));

        let build_archive = |name: &str, marker: &[u8]| -> (PathBuf, String) {
            let stage = tmp.join(format!("src-{name}/{CELLAR_WINE}"));
            fs::create_dir_all(stage.join("bin")).unwrap();
            fs::create_dir_all(stage.join("lib/dxmt/x86_64-windows")).unwrap();
            fs::create_dir_all(stage.join("lib/dxmt/i386-windows")).unwrap();
            fs::create_dir_all(stage.join("lib/dxvk/x86_64-windows")).unwrap();
            fs::create_dir_all(stage.join("lib/dxvk/i386-windows")).unwrap();
            fs::write(stage.join("bin/wine"), marker).unwrap();
            fs::write(stage.join("bin/wineserver"), b"WINEMSYNC").unwrap();
            fs::write(stage.join("lib/dxmt/x86_64-windows/d3d11.dll"), b"dxmt64").unwrap();
            fs::write(stage.join("lib/dxmt/i386-windows/d3d11.dll"), b"dxmt32").unwrap();
            fs::write(stage.join("lib/dxvk/x86_64-windows/d3d11.dll"), b"dxvk64").unwrap();
            fs::write(stage.join("lib/dxvk/i386-windows/d3d11.dll"), b"dxvk32").unwrap();
            fs::write(
                stage.join("runtime.toml"),
                "supports_msync = true\nsupports_dxmt_macdrv = true\n",
            )
            .unwrap();
            let archive = tmp.join(format!("{name}.tar.xz"));
            let status = Command::new("/usr/bin/tar")
                .args(["-cJf"])
                .arg(&archive)
                .arg("-C")
                .arg(tmp.join(format!("src-{name}")))
                .arg(CELLAR_WINE)
                .status()
                .unwrap();
            assert!(status.success());
            let digest = sha256(&archive).unwrap();
            (archive, digest)
        };

        let (arc1, sha1) = build_archive("v1", b"wine-v1");
        let (arc2, sha2) = build_archive("v2", b"wine-v2");
        let mk_spec = |digest: &str| GraphicsComponentSpec {
            id: CELLAR_WINE.into(),
            name: "Synthetic WineCX".into(),
            version: "26.3.0".into(),
            license: "LGPL-2.1-or-later".into(),
            url: "https://example.invalid/rt.tar.xz".into(),
            sha256: digest.into(),
            max_bytes: 16 * 1024 * 1024,
        };

        let spec1 = mk_spec(&sha1);
        let spec2 = mk_spec(&sha2);

        let first = setup_open_source_wine_with(&cellar, &spec1, false, |_, _, out| {
            fs::copy(&arc1, out)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(first.status, "installed");
        assert!(!runtime_update_available_for(&cellar, &spec1));
        assert!(runtime_update_available_for(&cellar, &spec2));

        let dry = setup_open_source_wine_with(&cellar, &spec2, true, |_, _, _| {
            panic!("dry run must not fetch")
        })
        .unwrap();
        assert_eq!(dry.status, "upgrade-planned");

        let upgraded = setup_open_source_wine_with(&cellar, &spec2, false, |_, _, out| {
            fs::copy(&arc2, out)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(upgraded.status, "upgraded");
        assert_eq!(
            fs::read(cellar.runtimes_dir().join(CELLAR_WINE).join("bin/wine")).unwrap(),
            b"wine-v2"
        );
        assert!(!runtime_update_available_for(&cellar, &spec2));

        // Unmanaged directory without component.toml must still be protected.
        let unmanaged = CellarSpace::at(&tmp.join("unmanaged"));
        fs::create_dir_all(unmanaged.runtimes_dir().join(CELLAR_WINE)).unwrap();
        assert!(!runtime_update_available_for(&unmanaged, &spec2));
        let err = setup_open_source_wine_with(&unmanaged, &spec2, false, |_, _, _| {
            panic!("must refuse before fetching")
        })
        .unwrap_err();
        assert!(err.to_string().contains("different runtime already exists"));

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn prepares_d3dmetal_metalfx_bridge_and_mirrors_to_prefix_system32() {
        let tmp = std::env::temp_dir().join(format!("pc-metalfx-bridge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.join("d3dmetal");
        let prefix = tmp.join("prefix");
        fs::create_dir_all(root.join("external")).unwrap();
        fs::create_dir_all(root.join("wine/x86_64-windows")).unwrap();
        fs::create_dir_all(root.join("wine/x86_64-unix")).unwrap();
        fs::create_dir_all(prefix.join("drive_c/windows/system32")).unwrap();
        fs::write(root.join("external/libd3dshared.dylib"), b"shared").unwrap();
        fs::write(
            root.join("wine/x86_64-windows/nvngx-on-metalfx.dll"),
            b"metalfx-ngx",
        )
        .unwrap();

        let ready = prepare_d3dmetal_metalfx_bridge(&root, Some(&prefix)).unwrap();
        assert!(ready);
        assert_eq!(
            fs::read(root.join("wine/x86_64-windows/nvngx.dll")).unwrap(),
            b"metalfx-ngx"
        );
        assert_eq!(
            fs::read(prefix.join("drive_c/windows/system32/nvngx.dll")).unwrap(),
            b"metalfx-ngx"
        );
        #[cfg(unix)]
        assert_eq!(
            fs::read_link(root.join("wine/x86_64-unix/nvngx.so")).unwrap(),
            PathBuf::from("../../external/libd3dshared.dylib")
        );

        fs::remove_dir_all(&tmp).unwrap();
    }
}

#[cfg(test)]
mod metal_guard_tests {
    use super::*;

    #[test]
    fn metal_guard_is_inserted_only_when_present() {
        let dir = std::env::temp_dir().join(format!("pc-guard-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("portcellar");
        let mut env = BTreeMap::new();
        metal_guard_beside(Some(&exe), &mut env);
        assert!(env.is_empty());
        let guard = dir.join("libportcellar-metal-guard.dylib");
        fs::write(&guard, b"").unwrap();
        metal_guard_beside(Some(&exe), &mut env);
        assert_eq!(env["DYLD_INSERT_LIBRARIES"], guard.to_str().unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
}
