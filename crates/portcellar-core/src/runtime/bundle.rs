//! Cellar Runtime Bundle discovery, open-source graphics layer provisioning,
//! and optional local D3DMetal binding.
//!
//! Runtime bundles hold open-source builds (LGPL Wine/winecx, MIT DXMT, zlib DXVK,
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

/// Official open-source self-contained Wine runtime spec (LGPL Wine Staging +
/// Apache-2.0 MoltenVK + GStreamer + SDL2 + Wine Mono + Wine Gecko; zero Apple D3DMetal).
pub fn open_source_wine_spec() -> GraphicsComponentSpec {
    GraphicsComponentSpec {
        id: "wine-staging-11.23".into(),
        name: "Wine Staging 11.23 (MoltenVK + GStreamer + SDL2 + Mono + Gecko)".into(),
        version: "11.23".into(),
        license: "LGPL-2.1-or-later".into(),
        url: "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.23/wine-staging-11.23-macos-x64.tar.xz".into(),
        sha256: "a0ed1eb91bdb90e255c62c4ad60521ac4b7b88bbb8759775c61d8921ef5eed63".into(),
        max_bytes: 350 * 1024 * 1024,
    }
}

/// Official open-source graphics layer catalog (MIT DXMT + zlib DXVK-macOS builtin).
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
            license: "MIT".into(),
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
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LocalLinksRecord {
    #[serde(default)]
    d3dmetal: Option<LocalD3dMetalBinding>,
}

#[derive(Debug, Default, Deserialize)]
struct BundleManifest {
    #[serde(default)]
    supports_msync: Option<bool>,
    #[serde(default)]
    source_note: Option<String>,
}

/// Discover installed Cellar runtime bundles under `PORTCELLAR_RUNTIME_ROOT`,
/// `PortCellar.app/Contents/SharedSupport/Runtime/`, and `<CELLAR_ROOT>/runtimes/`.
/// Read-only.
pub fn discover_runtime_bundles(cellar: &CellarSpace) -> Vec<RuntimeBundle> {
    let mut bundles = Vec::new();
    let mut push_unique = |bundle: RuntimeBundle| {
        if !bundles
            .iter()
            .any(|b: &RuntimeBundle| b.root == bundle.root)
        {
            bundles.push(bundle);
        }
    };
    if let Some(explicit) = std::env::var_os("PORTCELLAR_RUNTIME_ROOT").filter(|v| !v.is_empty()) {
        if let Some(bundle) = inspect_runtime_bundle(&PathBuf::from(explicit)) {
            push_unique(bundle);
        }
    }
    if let Some(app_rt) = app_bundled_runtime_root() {
        if let Some(bundle) = inspect_runtime_bundle(&app_rt) {
            push_unique(bundle);
        }
        scan_bundle_dir(&app_rt, &mut push_unique);
    }
    scan_bundle_dir(&cellar.runtimes_dir(), &mut push_unique);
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
    let mut results = vec![setup_open_source_wine(cellar, dry_run)?];
    results.extend(setup_open_source_graphics(cellar, "all", dry_run)?);
    Ok(results)
}

fn setup_open_source_wine_with(
    cellar: &CellarSpace,
    spec: &GraphicsComponentSpec,
    dry_run: bool,
    fetch: impl Fn(&str, u64, &Path) -> Result<()>,
) -> Result<GraphicsInstallResult> {
    let dest = cellar.runtimes_dir().join(&spec.id);
    let receipt_path = dest.join("component.toml");
    let already_installed = read_record::<InstalledComponentReceipt>(&receipt_path)
        .ok()
        .is_some_and(|r| r.sha256 == spec.sha256 && inspect_runtime_bundle(&dest).is_some());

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

    if dry_run {
        return Ok(GraphicsInstallResult {
            id: spec.id.clone(),
            version: spec.version.clone(),
            license: spec.license.clone(),
            destination: dest,
            sha256: spec.sha256.clone(),
            status: "planned".into(),
        });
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
        let wine_root = locate_extracted_wine_root(&extract_dir).ok_or_else(|| {
            invalid(format!(
                "extracted {} archive did not contain bin/wine and bin/wineserver",
                spec.id
            ))
        })?;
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
        let supports_msync = binary_contains_ascii(&wine_root.join("bin/wineserver"), b"WINEMSYNC");
        let runtime_toml = format!(
            "id = \"{}\"\nsupports_msync = {}\nsource_note = \"Verified open-source {} ({}) installed by PortCellar\"\n",
            spec.id, supports_msync, spec.name, spec.license
        );
        fs::write(wine_root.join("runtime.toml"), runtime_toml)?;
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
        if dest.exists() {
            fs::remove_dir_all(&dest)?;
        }
        fs::rename(&wine_root, &dest)?;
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
        status: "installed".into(),
    })
}

fn locate_extracted_wine_root(dir: &Path) -> Option<PathBuf> {
    let has_bins = |p: &Path| {
        (p.join("bin/wine").is_file() || p.join("bin/wine64").is_file())
            && p.join("bin/wineserver").is_file()
    };
    if has_bins(dir) {
        return Some(dir.to_path_buf());
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            if has_bins(&p) {
                return Some(p);
            }
            let app_wine = p.join("Contents/Resources/wine");
            if has_bins(&app_wine) {
                return Some(app_wine);
            }
        }
    }
    None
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
    let supports_msync = manifest
        .supports_msync
        .unwrap_or_else(|| binary_contains_ascii(&wineserver, b"WINEMSYNC"));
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
    let supports_dxmt_macdrv = root.join("lib/dxmt/x86_64-unix/winemetal.so").is_file()
        || root.join("lib/wine/x86_64-unix/winemetal.so").is_file()
        || binary_contains_ascii(
            &root.join("lib/wine/x86_64-unix/winemac.so"),
            b"macdrv_functions",
        );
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

/// Validate and record a user-supplied local Apple D3DMetal/GPTK directory.
/// PortCellar never downloads, bundles, or redistributes Apple's D3DMetal binaries.
pub fn bind_local_d3dmetal(cellar: &CellarSpace, path: &Path) -> Result<LocalD3dMetalBinding> {
    let binding = validate_local_d3dmetal(path)?;
    fs::create_dir_all(cellar.runtimes_dir())?;
    let links_path = cellar.runtimes_dir().join(LOCAL_LINKS_FILE);
    let mut record: LocalLinksRecord = if links_path.is_file() {
        read_record(&links_path)?
    } else {
        LocalLinksRecord::default()
    };
    record.d3dmetal = Some(binding.clone());
    write_record(&links_path, &record)?;
    Ok(binding)
}

pub fn read_local_d3dmetal(cellar: &CellarSpace) -> Option<LocalD3dMetalBinding> {
    let links_path = cellar.runtimes_dir().join(LOCAL_LINKS_FILE);
    let record: LocalLinksRecord = read_record(&links_path).ok()?;
    record.d3dmetal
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
    Ok(LocalD3dMetalBinding {
        path: root,
        framework_sha256: sha256(&framework_bin)?,
        libd3dshared_sha256: sha256(&libd3dshared)?,
        dll_sha256,
    })
}

pub(crate) fn binary_contains_ascii(path: &Path, needle: &[u8]) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if needle.is_empty() || bytes.len() < needle.len() {
        return false;
    }
    bytes.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(bundles[0].supports_msync);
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
        assert_eq!(read_local_d3dmetal(&cellar), Some(bound));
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
}
