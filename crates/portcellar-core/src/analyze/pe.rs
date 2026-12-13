use std::fs;
use std::path::Path;

const PE_READ_SIZE_CEILING: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeSummary {
    pub machine: Option<String>,
    pub subsystem: Option<String>,
    pub import_dlls: Vec<String>,
    pub detected_layers: Vec<String>,
}

pub(crate) fn summarize_pe(path: &Path) -> Option<PeSummary> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > PE_READ_SIZE_CEILING {
        return None;
    }

    summarize_pe_bytes(&fs::read(path).ok()?)
}

pub(crate) fn summarize_pe_bytes(bytes: &[u8]) -> Option<PeSummary> {
    let deep = super::static_bin::pe_deep::parse_pe_bytes(bytes)?;
    let mut import_dlls: Vec<String> = deep
        .imports
        .into_iter()
        .chain(deep.delay_imports)
        .map(|m| m.dll)
        .collect();
    import_dlls.sort();
    import_dlls.dedup();
    let detected_layers = detected_layers(&import_dlls);
    Some(PeSummary {
        machine: deep.arch,
        subsystem: deep.subsystem,
        import_dlls,
        detected_layers,
    })
}

fn detected_layers(import_dlls: &[String]) -> Vec<String> {
    let mut layers = Vec::new();
    let has = |needle: &str| import_dlls.iter().any(|dll| dll.contains(needle));

    if has("steam_api") {
        layers.push("steamworks".to_string());
    }
    if has("d3d12") {
        layers.push("d3d12".to_string());
    }
    if has("d3d11") || has("dxgi") {
        layers.push("d3d11/dxgi".to_string());
    }
    if has("d3d9") {
        layers.push("d3d9".to_string());
    }
    if has("opengl32") {
        layers.push("opengl".to_string());
    }
    if has("vulkan-1") {
        layers.push("vulkan".to_string());
    }
    if has("xinput") || has("dinput") {
        layers.push("controller/input".to_string());
    }
    if has("xaudio") || has("dsound") || has("mmdevapi") || has("winmm") || has("openal") {
        layers.push("audio".to_string());
    }
    if has("mfplat")
        || has("mfreadwrite")
        || has("wmvcore")
        || has("quartz")
        || has("bink")
        || has("theora")
        || has("avcodec")
    {
        layers.push("media-codec".to_string());
    }
    if has("vcruntime") || has("msvcp") {
        layers.push("vc-runtime".to_string());
    }
    if has("mscoree") {
        layers.push(".net-runtime".to_string());
    }
    if has("easyanticheat") || has("battleye") {
        layers.push("anti-cheat-risk".to_string());
    }

    layers.sort();
    layers.dedup();
    layers
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let bytes = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn machine_name(machine: u16) -> Option<&'static str> {
    match machine {
        0x014c => Some("x86"),
        0x8664 => Some("x86_64"),
        0xaa64 => Some("arm64"),
        _ => None,
    }
}

pub(crate) fn executable_arch(file: &mut fs::File) -> std::io::Result<Option<&'static str>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(None);
    }
    let offset = u32::from_le_bytes(dos[60..].try_into().unwrap());
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut coff = [0; 26];
    file.read_exact(&mut coff)?;
    let flags = u16::from_le_bytes([coff[22], coff[23]]);
    if &coff[..4] != b"PE\0\0"
        || flags & 0x2002 != 2
        || !matches!(read_u16(&coff, 24), Some(0x10b | 0x20b))
    {
        return Ok(None);
    }
    Ok(machine_name(u16::from_le_bytes([coff[4], coff[5]])))
}
