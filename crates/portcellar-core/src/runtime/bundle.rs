//! Cellar Runtime Bundle discovery and optional local D3DMetal binding.
//!
//! Runtime bundles hold open-source builds (LGPL Wine/winecx, MIT DXMT, zlib DXVK,
//! Apache-2.0 MoltenVK, LGPL vkd3d, GStreamer, Wine Mono/Gecko) under
//! `<CELLAR_ROOT>/runtimes/<id>/`. Apple's D3DMetal is never redistributed; users may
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
};

const LOCAL_LINKS_FILE: &str = "local-links.toml";
const D3DMETAL_DLLS: [&str; 3] = ["d3d11.dll", "d3d12.dll", "dxgi.dll"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeBundle {
    pub id: String,
    pub root: PathBuf,
    pub wine: PathBuf,
    pub wineserver: PathBuf,
    pub supports_msync: bool,
    pub dxmt_root: Option<PathBuf>,
    pub dxvk_root: Option<PathBuf>,
    pub moltenvk: Option<PathBuf>,
    pub has_vkd3d: bool,
    pub gstreamer_plugins: Option<PathBuf>,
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

/// Discover installed Cellar runtime bundles under `<CELLAR_ROOT>/runtimes/`
/// (plus `PORTCELLAR_RUNTIME_ROOT` when set). Read-only.
pub fn discover_runtime_bundles(cellar: &CellarSpace) -> Vec<RuntimeBundle> {
    let mut bundles = Vec::new();
    if let Some(explicit) = std::env::var_os("PORTCELLAR_RUNTIME_ROOT").filter(|v| !v.is_empty()) {
        if let Some(bundle) = inspect_runtime_bundle(&PathBuf::from(explicit)) {
            bundles.push(bundle);
        }
    }
    let dir = cellar.runtimes_dir();
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        paths.sort();
        for path in paths {
            if let Some(bundle) = inspect_runtime_bundle(&path) {
                if !bundles.iter().any(|b| b.root == bundle.root) {
                    bundles.push(bundle);
                }
            }
        }
    }
    bundles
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
    let has_vkd3d = root
        .join("lib/wine/x86_64-windows/libvkd3d-1.dll")
        .is_file();
    let gstreamer_plugins = ["lib64/gstreamer-1.0", "lib/gstreamer-1.0"]
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_dir());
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
        dxmt_root,
        dxvk_root,
        moltenvk,
        has_vkd3d,
        gstreamer_plugins,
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
}
