use super::disasm::{scan_pe_file_isa_hazards, IsaHazardSummary};
use super::pe_deep::{parse_pe_bytes, DeepPeReport};
use super::strings::{scan_bytes_strings, ExtractedStrings};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DLLS_ANALYZED: usize = 48;
const MAX_SCAN_DEPTH: usize = 5;
const MAX_FILE_READ: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinaryNode {
    pub relative_path: String,
    pub size: u64,
    pub pe: DeepPeReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isa_hazards: Option<IsaHazardSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strings: Option<ExtractedStrings>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticGameReport {
    pub root: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_exe: Option<BinaryNode>,
    pub analyzed_dlls: Vec<BinaryNode>,
    pub all_executables: Vec<String>,
    pub all_bundled_dlls: Vec<String>,
    pub engines: Vec<String>,
    pub drm_and_anticheat: Vec<String>,
    pub store_sdks: Vec<String>,
    pub graphics_apis: Vec<String>,
    pub missing_non_system_dlls: Vec<String>,
    pub aggregated_layers: Vec<String>,
    pub aggregated_hazards: Vec<String>,
    pub helper_executables: Vec<String>,
    pub cli_flags: Vec<String>,
    pub shader_targets: Vec<String>,
    pub path_hints: Vec<String>,
}

pub fn analyze_binary_file(path: &Path, include_strings: bool) -> Option<BinaryNode> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_READ {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let pe = parse_pe_bytes(&bytes)?;
    let isa_hazards = scan_pe_file_isa_hazards(path, &bytes);
    let strings = include_strings.then(|| scan_bytes_strings(&bytes));
    let rel = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("binary")
        .to_string();
    Some(BinaryNode {
        relative_path: rel,
        size: meta.len(),
        pe,
        isa_hazards,
        strings,
    })
}

pub fn analyze_game_directory(
    root: &Path,
    explicit_exe: Option<&str>,
    include_strings: bool,
) -> Option<StaticGameReport> {
    let canonical = fs::canonicalize(root).ok()?;
    if !canonical.is_dir() {
        return None;
    }

    let mut exes = Vec::new();
    let mut dlls = Vec::new();
    let mut markers = BTreeSet::new();
    collect_files(
        &canonical,
        &canonical,
        0,
        &mut exes,
        &mut dlls,
        &mut markers,
    );
    exes.sort();
    dlls.sort();

    let steam_app_id = read_steam_appid(&canonical);
    let selected_rel = select_primary_exe(&canonical, &exes, explicit_exe);
    let primary_exe = selected_rel.as_deref().and_then(|rel| {
        let mut node = analyze_binary_file(&canonical.join(rel), include_strings)?;
        node.relative_path = rel.to_string();
        Some(node)
    });

    let prioritized_dlls = prioritize_dlls(&dlls);
    let mut analyzed_dlls = Vec::new();
    for rel in prioritized_dlls.into_iter().take(MAX_DLLS_ANALYZED) {
        if let Some(mut node) = analyze_binary_file(&canonical.join(&rel), include_strings) {
            node.relative_path = rel;
            analyzed_dlls.push(node);
        }
    }

    let bundled_basenames: BTreeSet<String> = dlls
        .iter()
        .filter_map(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut missing = BTreeSet::new();
    let mut layers = BTreeSet::new();
    let mut hazards = BTreeSet::new();
    let mut graphics = BTreeSet::new();
    let mut engines = markers.clone();
    let mut drm = BTreeSet::new();
    let mut stores = BTreeSet::new();
    let mut cli_flags = BTreeSet::new();
    let mut shader_targets = BTreeSet::new();
    let mut path_hints = BTreeSet::new();

    for node in primary_exe.iter().chain(analyzed_dlls.iter()) {
        for layer in &node.pe.detected_layers {
            layers.insert(layer.clone());
        }
        for hz in &node.pe.api_hazards {
            hazards.insert(hz.code.clone());
        }
        if let Some(isa) = &node.isa_hazards {
            for f in &isa.flags {
                hazards.insert(f.clone());
            }
        }
        for dbg in &node.pe.debug {
            if let Some(pdb) = &dbg.pdb_path {
                classify_marker_text(pdb, &mut engines, &mut drm, &mut stores);
            }
        }
        for imp in node.pe.imports.iter().chain(node.pe.delay_imports.iter()) {
            let dll = imp.dll.as_str();
            classify_dll_name(dll, &mut graphics, &mut engines, &mut drm, &mut stores);
            if !bundled_basenames.contains(dll) && !is_windows_system_dll(dll) {
                missing.insert(dll.to_string());
            }
        }
        if let Some(st) = &node.strings {
            for f in &st.cli_flags {
                cli_flags.insert(f.clone());
            }
            for t in &st.shader_targets {
                shader_targets.insert(t.clone());
            }
            for h in &st.path_hints {
                path_hints.insert(h.clone());
            }
            for d in &st.dynamic_dlls {
                classify_dll_name(d, &mut graphics, &mut engines, &mut drm, &mut stores);
            }
            for m in &st.engine_markers {
                classify_marker_text(m, &mut engines, &mut drm, &mut stores);
            }
        }
        if node.pe.clr.is_some() {
            engines.insert("dotnet-managed".into());
        }
    }

    for dll_rel in &dlls {
        let lower = dll_rel.to_ascii_lowercase();
        let base = Path::new(&lower)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&lower);
        classify_dll_name(base, &mut graphics, &mut engines, &mut drm, &mut stores);
        classify_marker_text(&lower, &mut engines, &mut drm, &mut stores);
    }

    let helper_executables: Vec<String> = exes
        .iter()
        .filter(|rel| Some(rel.as_str()) != selected_rel.as_deref())
        .filter(|rel| {
            let lower = rel.to_ascii_lowercase();
            lower.contains("helper")
                || lower.contains("cef")
                || lower.contains("web")
                || lower.contains("launcher")
                || lower.contains("socialclub")
                || lower.contains("crash")
        })
        .cloned()
        .collect();

    Some(StaticGameReport {
        root: canonical,
        steam_app_id,
        primary_exe,
        analyzed_dlls,
        all_executables: exes,
        all_bundled_dlls: dlls,
        engines: engines.into_iter().collect(),
        drm_and_anticheat: drm.into_iter().collect(),
        store_sdks: stores.into_iter().collect(),
        graphics_apis: graphics.into_iter().collect(),
        missing_non_system_dlls: missing.into_iter().collect(),
        aggregated_layers: layers.into_iter().collect(),
        aggregated_hazards: hazards.into_iter().collect(),
        helper_executables,
        cli_flags: cli_flags.into_iter().collect(),
        shader_targets: shader_targets.into_iter().collect(),
        path_hints: path_hints.into_iter().collect(),
    })
}

fn collect_files(
    root: &Path,
    dir: &Path,
    depth: usize,
    exes: &mut Vec<String>,
    dlls: &mut Vec<String>,
    markers: &mut BTreeSet<String>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if meta.is_dir() {
            if name == "easyanticheat" || name == "easyanticheat_eos" {
                markers.insert("easy-anti-cheat".into());
            } else if name == "battleye" {
                markers.insert("battleye".into());
            } else if name == "monobleedingedge" {
                markers.insert("unity-mono".into());
            } else if name == "il2cpp_data" {
                markers.insert("unity-il2cpp".into());
            } else if name == "engine" && path.join("Binaries").is_dir() {
                markers.insert("unreal-engine".into());
            }
            collect_files(root, &path, depth + 1, exes, dlls, markers);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if name.ends_with(".exe") {
            exes.push(rel_str);
        } else if name.ends_with(".dll") {
            dlls.push(rel_str);
        } else if name.ends_with(".pck") {
            markers.insert("godot".into());
        } else if name == "globalgamemanagers" || name == "unityplayer.dll" {
            markers.insert("unity".into());
        } else if name == "data.win" {
            markers.insert("gamemaker".into());
        } else if name == "nw.pak" || name == "package.json" {
            if path.parent().is_some_and(|p| p.join("www").is_dir()) {
                markers.insert("rpgmaker".into());
            }
        }
    }
}

fn select_primary_exe(root: &Path, exes: &[String], explicit: Option<&str>) -> Option<String> {
    if let Some(exp) = explicit {
        let norm = exp.replace('\\', "/");
        if let Some(found) = exes.iter().find(|e| e.eq_ignore_ascii_case(&norm)) {
            return Some(found.clone());
        }
        if root.join(&norm).is_file() {
            return Some(norm);
        }
        return None;
    }
    let mut scored: Vec<(i32, &String)> = exes
        .iter()
        .map(|rel| {
            let lower = rel.to_ascii_lowercase();
            let depth = rel.matches('/').count() as i32;
            let mut score = 50 - depth * 10;
            for bad in [
                "unins",
                "crash",
                "report",
                "redist",
                "vcredist",
                "dxsetup",
                "setup",
                "helper",
                "updater",
                "easyanticheat",
                "battleye",
                "beservice",
                "unitycrashhandler",
                "ue4prereq",
                "ueprereq",
            ] {
                if lower.contains(bad) {
                    score -= 60;
                }
            }
            if lower.contains("win64-shipping") {
                score += 40;
            }
            if let Ok(m) = fs::metadata(root.join(rel)) {
                if m.len() >= 1_000_000 {
                    score += 15;
                }
            }
            (score, rel)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.first().map(|(_, r)| (*r).clone())
}

fn prioritize_dlls(dlls: &[String]) -> Vec<String> {
    let mut scored: Vec<(i32, &String)> = dlls
        .iter()
        .map(|rel| {
            let lower = rel.to_ascii_lowercase();
            let base = Path::new(&lower)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&lower);
            let mut score = 0;
            for high in [
                "unityplayer",
                "gameassembly",
                "libcef",
                "electron",
                "webview2",
                "d3d",
                "dxgi",
                "vulkan",
                "render",
                "engine",
                "steam_api",
                "eossdk",
                "galaxy",
                "mono",
                "coreclr",
                "bink",
                "fmod",
                "wwise",
                "openal",
                "physx",
                "easyanticheat",
                "battleye",
            ] {
                if base.contains(high) {
                    score += 50;
                }
            }
            if !rel.contains('/') {
                score += 10;
            }
            (score, rel)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut seen = BTreeMap::new();
    let mut out = Vec::new();
    for (_, rel) in scored {
        if seen.insert(rel.to_ascii_lowercase(), ()).is_none() {
            out.push(rel.clone());
        }
    }
    out
}

fn read_steam_appid(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join("steam_appid.txt")).ok()?;
    let id = text.lines().next()?.trim();
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

fn classify_dll_name(
    dll: &str,
    graphics: &mut BTreeSet<String>,
    engines: &mut BTreeSet<String>,
    drm: &mut BTreeSet<String>,
    stores: &mut BTreeSet<String>,
) {
    if dll.starts_with("d3d12") {
        graphics.insert("d3d12".into());
    } else if dll.starts_with("d3d11") || dll.starts_with("dxgi") || dll.starts_with("d3d10") {
        graphics.insert("d3d11".into());
    } else if dll.starts_with("d3d9") || dll.starts_with("d3dx9") {
        graphics.insert("d3d9".into());
    } else if dll.starts_with("ddraw") || dll.starts_with("d3d8") {
        graphics.insert("d3d8-ddraw".into());
    } else if dll.starts_with("vulkan-1") {
        graphics.insert("vulkan".into());
    } else if dll.starts_with("opengl32") {
        graphics.insert("opengl".into());
    }

    if dll == "unityplayer.dll" {
        engines.insert("unity".into());
    } else if dll == "gameassembly.dll" {
        engines.insert("unity-il2cpp".into());
    } else if dll.starts_with("mono-2.0") || dll == "mono.dll" {
        engines.insert("unity-mono".into());
    } else if dll == "libcef.dll" || dll == "chrome_elf.dll" {
        engines.insert("cef-chromium".into());
    } else if dll.starts_with("webview2loader") {
        engines.insert("webview2".into());
    } else if dll == "fna3d.dll" {
        engines.insert("fna".into());
    } else if dll == "coreclr.dll" {
        engines.insert("dotnet-core".into());
    }

    if dll.starts_with("steam_api") {
        stores.insert("steamworks".into());
    } else if dll.starts_with("eossdk") {
        stores.insert("epic-online-services".into());
    } else if dll.starts_with("galaxy") {
        stores.insert("gog-galaxy".into());
    }

    if dll.contains("easyanticheat") {
        drm.insert("easy-anti-cheat".into());
    } else if dll.contains("battleye") || dll.contains("beclient") {
        drm.insert("battleye".into());
    } else if dll.contains("xigncode") || dll == "x3.xem" {
        drm.insert("xigncode".into());
    }
}

fn classify_marker_text(
    text: &str,
    engines: &mut BTreeSet<String>,
    drm: &mut BTreeSet<String>,
    stores: &mut BTreeSet<String>,
) {
    let lower = text.to_ascii_lowercase();
    for (needle, label) in [
        ("unrealengine", "unreal-engine"),
        ("unreal-engine", "unreal-engine"),
        ("ue4", "unreal-engine-4"),
        ("ue5", "unreal-engine-5"),
        ("unity-il2cpp", "unity-il2cpp"),
        ("il2cpp", "unity-il2cpp"),
        ("unity", "unity"),
        ("godot", "godot"),
        ("cef", "cef-chromium"),
        ("electron", "electron"),
        ("webview2", "webview2"),
        ("gamemaker", "gamemaker"),
        ("rpgmaker", "rpgmaker"),
        ("renpy", "renpy"),
        ("cryengine", "cryengine"),
        ("frostbite", "frostbite"),
        ("fna", "fna"),
        ("monogame", "monogame"),
    ] {
        if lower.contains(needle) {
            engines.insert(label.into());
        }
    }
    for (needle, label) in [
        ("denuvo", "denuvo"),
        ("easy-anti-cheat", "easy-anti-cheat"),
        ("easyanticheat", "easy-anti-cheat"),
        ("battleye", "battleye"),
        ("vanguard", "vanguard"),
        ("xigncode", "xigncode"),
        ("nprotect", "nprotect-gameguard"),
        ("vmprotect", "vmprotect"),
        ("themida", "themida"),
        ("steamstub", "steamstub"),
    ] {
        if lower.contains(needle) {
            drm.insert(label.into());
        }
    }
    if lower.contains("steam_api") {
        stores.insert("steamworks".into());
    }
    if lower.contains("eossdk") {
        stores.insert("epic-online-services".into());
    }
}

pub(crate) fn is_windows_system_dll(dll: &str) -> bool {
    let d = dll.to_ascii_lowercase();
    if d.starts_with("api-ms-win-") || d.starts_with("ext-ms-win-") {
        return true;
    }
    matches!(
        d.as_str(),
        "kernel32.dll"
            | "kernelbase.dll"
            | "ntdll.dll"
            | "user32.dll"
            | "gdi32.dll"
            | "gdiplus.dll"
            | "advapi32.dll"
            | "shell32.dll"
            | "ole32.dll"
            | "oleaut32.dll"
            | "comctl32.dll"
            | "comdlg32.dll"
            | "shlwapi.dll"
            | "shcore.dll"
            | "ws2_32.dll"
            | "wsock32.dll"
            | "winhttp.dll"
            | "wininet.dll"
            | "iphlpapi.dll"
            | "dnsapi.dll"
            | "crypt32.dll"
            | "bcrypt.dll"
            | "ncrypt.dll"
            | "secur32.dll"
            | "sspicli.dll"
            | "rpcrt4.dll"
            | "winmm.dll"
            | "imm32.dll"
            | "version.dll"
            | "psapi.dll"
            | "dbghelp.dll"
            | "setupapi.dll"
            | "cfgmgr32.dll"
            | "hid.dll"
            | "dwmapi.dll"
            | "uxtheme.dll"
            | "usp10.dll"
            | "dwrite.dll"
            | "d2d1.dll"
            | "d3d9.dll"
            | "d3d10.dll"
            | "d3d10core.dll"
            | "d3d11.dll"
            | "d3d12.dll"
            | "d3d12core.dll"
            | "dxgi.dll"
            | "ddraw.dll"
            | "dinput8.dll"
            | "dsound.dll"
            | "opengl32.dll"
            | "glu32.dll"
            | "vulkan-1.dll"
            | "mmdevapi.dll"
            | "avrt.dll"
            | "mf.dll"
            | "mfplat.dll"
            | "mfreadwrite.dll"
            | "propsys.dll"
            | "windowscodecs.dll"
            | "wtsapi32.dll"
            | "userenv.dll"
            | "netapi32.dll"
            | "wintrust.dll"
            | "msvcrt.dll"
            | "ucrtbase.dll"
            | "imagehlp.dll"
            | "msimg32.dll"
            | "powrprof.dll"
            | "winspool.drv"
            | "oledlg.dll"
            | "urlmon.dll"
            | "mpr.dll"
            | "cabinet.dll"
            | "msi.dll"
            | "credui.dll"
            | "cryptui.dll"
            | "combase.dll"
            | "dxva2.dll"
            | "evr.dll"
            | "quartz.dll"
            | "wmvcore.dll"
            | "xinput1_4.dll"
            | "xinput9_1_0.dll"
            | "xaudio2_9.dll"
            | "mscoree.dll"
    )
}
