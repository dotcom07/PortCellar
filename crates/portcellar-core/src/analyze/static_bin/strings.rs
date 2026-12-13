use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const MAX_STRING_SCAN_BYTES: usize = 64 * 1024 * 1024;
const MAX_PER_BUCKET: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedStrings {
    pub cli_flags: Vec<String>,
    pub dynamic_dlls: Vec<String>,
    pub registry_keys: Vec<String>,
    pub shader_targets: Vec<String>,
    pub engine_markers: Vec<String>,
    pub path_hints: Vec<String>,
}

pub fn scan_file_strings(path: &Path) -> Option<ExtractedStrings> {
    let bytes = fs::read(path).ok()?;
    Some(scan_bytes_strings(&bytes))
}

pub fn scan_bytes_strings(bytes: &[u8]) -> ExtractedStrings {
    let slice = &bytes[..bytes.len().min(MAX_STRING_SCAN_BYTES)];
    let mut b = Buckets::default();

    let mut i = 0usize;
    while i < slice.len() {
        if is_printable_ascii(slice[i]) {
            let start = i;
            while i < slice.len() && is_printable_ascii(slice[i]) && i - start < 256 {
                i += 1;
            }
            if i - start >= 4 {
                if let Ok(s) = std::str::from_utf8(&slice[start..i]) {
                    classify_string(s, &mut b);
                }
            }
        } else {
            i += 1;
        }
    }

    let mut j = 0usize;
    let mut utf16_buf = String::with_capacity(128);
    while j + 1 < slice.len() {
        if is_printable_ascii(slice[j]) && slice[j + 1] == 0 {
            utf16_buf.clear();
            while j + 1 < slice.len()
                && is_printable_ascii(slice[j])
                && slice[j + 1] == 0
                && utf16_buf.len() < 256
            {
                utf16_buf.push(slice[j] as char);
                j += 2;
            }
            if utf16_buf.len() >= 4 {
                classify_string(&utf16_buf, &mut b);
            }
        } else {
            j += 1;
        }
    }

    ExtractedStrings {
        cli_flags: b.cli_flags.into_iter().take(MAX_PER_BUCKET).collect(),
        dynamic_dlls: b.dynamic_dlls.into_iter().take(MAX_PER_BUCKET).collect(),
        registry_keys: b.registry_keys.into_iter().take(MAX_PER_BUCKET).collect(),
        shader_targets: b.shader_targets.into_iter().take(MAX_PER_BUCKET).collect(),
        engine_markers: b.engine_markers.into_iter().take(MAX_PER_BUCKET).collect(),
        path_hints: b.path_hints.into_iter().take(MAX_PER_BUCKET).collect(),
    }
}

#[derive(Default)]
struct Buckets {
    cli_flags: BTreeSet<String>,
    dynamic_dlls: BTreeSet<String>,
    registry_keys: BTreeSet<String>,
    shader_targets: BTreeSet<String>,
    engine_markers: BTreeSet<String>,
    path_hints: BTreeSet<String>,
}

fn is_printable_ascii(b: u8) -> bool {
    (0x20..=0x7e).contains(&b)
}

fn classify_string(raw: &str, out: &mut Buckets) {
    let s = raw.trim();
    if s.len() < 4 || s.len() > 220 {
        return;
    }
    let lower = s.to_ascii_lowercase();

    for flag in [
        "-dx11",
        "-dx12",
        "-d3d11",
        "-d3d12",
        "-d3d9",
        "-vulkan",
        "-opengl",
        "-force-d3d11",
        "-force-d3d12",
        "-force-vulkan",
        "-force-glcore",
        "-force-opengl",
        "-windowed",
        "-popupwindow",
        "-nohmd",
        "--in-process-gpu",
        "--disable-gpu",
        "--no-sandbox",
        "--use-gl=",
        "--use-angle=",
        "--disable-gpu-sandbox",
    ] {
        if lower == flag || (flag.ends_with('=') && lower.starts_with(flag)) {
            out.cli_flags.insert(s.to_string());
        }
    }

    if lower.ends_with(".dll") && !lower.contains(' ') && !lower.contains('/') && lower.len() <= 64
    {
        let base = lower.rsplit('\\').next().unwrap_or(&lower);
        if is_interesting_dll(base) {
            out.dynamic_dlls.insert(base.to_string());
        }
    }

    if (lower.starts_with("software\\")
        || lower.starts_with("hkey_local_machine\\")
        || lower.starts_with("hkey_current_user\\")
        || lower.starts_with("system\\currentcontrolset\\"))
        && s.len() <= 140
    {
        out.registry_keys.insert(s.to_string());
    }

    for target in [
        "vs_3_0", "ps_3_0", "vs_4_0", "ps_4_0", "vs_5_0", "ps_5_0", "cs_5_0", "vs_6_0", "ps_6_0",
        "cs_6_0", "vs_6_6", "ps_6_6", "lib_6_3",
    ] {
        if lower == target {
            out.shader_targets.insert(target.to_string());
        }
    }

    for (needle, label) in [
        ("unityplayer", "unity"),
        ("unityengine", "unity"),
        ("il2cpp", "unity-il2cpp"),
        ("unrealengine", "unreal-engine"),
        ("ue4game", "unreal-engine-4"),
        ("ue5", "unreal-engine-5"),
        ("godot engine", "godot"),
        ("cef_initialize", "cef"),
        ("electron/", "electron"),
        ("webview2loader", "webview2"),
        ("gamemaker", "gamemaker"),
        ("rpgmv", "rpgmaker"),
        ("renpy", "renpy"),
        ("cryengine", "cryengine"),
        ("frostbite", "frostbite"),
        ("fna3d", "fna"),
        ("monogame", "monogame"),
        ("denuvo", "denuvo"),
        ("easyanticheat", "easy-anti-cheat"),
        ("battleye", "battleye"),
        ("vmprotect", "vmprotect"),
        ("themida", "themida"),
        ("xigncode", "xigncode"),
        ("gameguard", "nprotect-gameguard"),
        ("vgk.sys", "vanguard"),
        ("steamstub", "steamstub"),
    ] {
        if lower.contains(needle) {
            out.engine_markers.insert(label.to_string());
        }
    }

    for hint in [
        "%appdata%",
        "%localappdata%",
        "%userprofile%",
        "saved games",
        "my games",
        "appdata\\locallow",
    ] {
        if lower.contains(hint) && s.len() <= 140 {
            out.path_hints.insert(s.to_string());
        }
    }
}

fn is_interesting_dll(dll: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "d3d",
        "dxgi",
        "dxcompiler",
        "vulkan",
        "opengl",
        "ddraw",
        "xinput",
        "xaudio",
        "xact",
        "openal",
        "fmod",
        "wwise",
        "bink",
        "mf",
        "wmvcore",
        "quartz",
        "avcodec",
        "libcef",
        "chrome_elf",
        "webview2",
        "nvapi",
        "nvngx",
        "amd_ags",
        "steam_api",
        "eossdk",
        "galaxy",
        "vcruntime",
        "msvcp",
        "msvcr",
        "mscoree",
        "coreclr",
        "mono",
        "unity",
        "gameassembly",
        "physx",
        "easyanticheat",
        "beclient",
    ];
    PREFIXES.iter().any(|p| dll.starts_with(p))
}
