use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Some Unreal shipping executables are close to 500 MiB.
pub(crate) const MAX_PE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_IMPORT_MODULES: usize = 512;
const MAX_IMPORTS_PER_MODULE: usize = 4096;
const MAX_EXPORT_SAMPLE: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeepPeReport {
    pub arch: Option<String>,
    pub pe_format: String,
    pub subsystem: Option<String>,
    pub image_base: u64,
    pub entry_point_rva: u32,
    pub linker_version: String,
    pub os_version: String,
    pub subsystem_version: String,
    pub timestamp: u32,
    pub characteristics: PeCharacteristics,
    pub sections: Vec<SectionInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rich_header: Option<RichHeader>,
    pub imports: Vec<ImportModule>,
    pub delay_imports: Vec<ImportModule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exports: Option<ExportSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls: Option<TlsSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clr: Option<ClrSummary>,
    pub debug: Vec<DebugEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ManifestSummary>,
    pub version_info: BTreeMap<String, String>,
    pub pdata_function_count: usize,
    pub detected_layers: Vec<String>,
    pub api_hazards: Vec<ApiHazard>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeCharacteristics {
    pub large_address_aware: bool,
    pub is_dll: bool,
    pub aslr: bool,
    pub high_entropy_va: bool,
    pub nx_compat: bool,
    pub control_flow_guard: bool,
    pub no_seh: bool,
    pub authenticode_signed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_ptr: u32,
    pub raw_size: u32,
    pub entropy: f32,
    pub executable: bool,
    pub writable: bool,
    pub readable: bool,
    pub rwx: bool,
    pub packed_suspect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichHeader {
    pub xor_key: u32,
    pub checksum_valid: bool,
    pub entries: Vec<RichEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichEntry {
    pub prod_id: u16,
    pub build: u16,
    pub count: u32,
    pub tool: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportModule {
    pub dll: String,
    pub functions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSummary {
    pub dll_name: Option<String>,
    pub count: u32,
    pub sample: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlsSummary {
    pub callback_count: usize,
    pub callback_vas: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClrSummary {
    pub major_runtime_version: u16,
    pub minor_runtime_version: u16,
    pub il_only: bool,
    pub requires_32bit: bool,
    pub strong_name_signed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugEntry {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdb_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_execution_level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi_aware: Option<String>,
    pub long_path_aware: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiHazard {
    pub code: String,
    pub severity: String,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdataFunction {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_rva: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RawSection {
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_ptr: u32,
    pub raw_size: u32,
    pub flags: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ParsedPeLayout {
    pub pe_offset: usize,
    pub is_pe64: bool,
    pub image_base: u64,
    pub data_dir_offset: usize,
    pub data_dir_count: usize,
    pub section_offset: usize,
    pub section_count: usize,
}

pub fn parse_pe_file(path: &Path) -> Option<DeepPeReport> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_PE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    parse_pe_bytes(&bytes)
}

pub fn parse_pe_bytes(bytes: &[u8]) -> Option<DeepPeReport> {
    let layout = parse_layout(bytes)?;
    let machine = read_u16(bytes, layout.pe_offset + 4)?;
    let timestamp = read_u32(bytes, layout.pe_offset + 8)?;
    let coff_chars = read_u16(bytes, layout.pe_offset + 22)?;
    let opt = layout.pe_offset + 24;
    let linker_major = *bytes.get(opt + 2)?;
    let linker_minor = *bytes.get(opt + 3)?;
    let entry_point_rva = read_u32(bytes, opt + 16)?;
    let os_major = read_u16(bytes, opt + 40)?;
    let os_minor = read_u16(bytes, opt + 42)?;
    let sub_major = read_u16(bytes, opt + 48)?;
    let sub_minor = read_u16(bytes, opt + 50)?;
    let subsystem = subsystem_name(read_u16(bytes, opt + 68)?).map(str::to_string);
    let dll_chars = read_u16(bytes, opt + 70)?;

    let raw_sections = parse_raw_sections(bytes, &layout);
    let sections = parse_sections(bytes, &layout);

    let security_dir = data_directory(bytes, &layout, 4);
    let characteristics = PeCharacteristics {
        large_address_aware: coff_chars & 0x0020 != 0,
        is_dll: coff_chars & 0x2000 != 0,
        aslr: dll_chars & 0x0040 != 0,
        high_entropy_va: dll_chars & 0x0020 != 0,
        nx_compat: dll_chars & 0x0100 != 0,
        control_flow_guard: dll_chars & 0x4000 != 0,
        no_seh: dll_chars & 0x0400 != 0,
        authenticode_signed: security_dir.is_some_and(|(rva, size)| rva != 0 && size != 0),
    };

    let rich_header = parse_rich_header(bytes, layout.pe_offset);
    let imports = data_directory(bytes, &layout, 1)
        .filter(|(rva, _)| *rva != 0)
        .map(|(rva, _)| parse_imports(bytes, rva, &raw_sections, layout.is_pe64))
        .unwrap_or_default();
    let delay_imports = data_directory(bytes, &layout, 13)
        .filter(|(rva, _)| *rva != 0)
        .map(|(rva, _)| {
            parse_delay_imports(bytes, rva, &raw_sections, layout.is_pe64, layout.image_base)
        })
        .unwrap_or_default();
    let exports = data_directory(bytes, &layout, 0)
        .filter(|(rva, _)| *rva != 0)
        .and_then(|(rva, _)| parse_exports(bytes, rva, &raw_sections));
    let tls = data_directory(bytes, &layout, 9)
        .filter(|(rva, _)| *rva != 0)
        .and_then(|(rva, _)| {
            parse_tls(bytes, rva, &raw_sections, layout.is_pe64, layout.image_base)
        });
    let clr = data_directory(bytes, &layout, 14)
        .filter(|(rva, _)| *rva != 0)
        .and_then(|(rva, _)| parse_clr(bytes, rva, &raw_sections));
    let debug = data_directory(bytes, &layout, 6)
        .filter(|(rva, size)| *rva != 0 && *size != 0)
        .map(|(rva, size)| parse_debug(bytes, rva, size, &raw_sections))
        .unwrap_or_default();
    let (manifest, version_info) = data_directory(bytes, &layout, 2)
        .filter(|(rva, _)| *rva != 0)
        .map(|(rva, _)| parse_resources(bytes, rva, &raw_sections))
        .unwrap_or_default();
    let pdata_function_count = if layout.is_pe64 {
        data_directory(bytes, &layout, 3)
            .filter(|(rva, size)| *rva != 0 && *size >= 12)
            .map(|(_, size)| (size / 12) as usize)
            .unwrap_or(0)
    } else {
        0
    };

    let all_dlls: Vec<String> = imports
        .iter()
        .chain(delay_imports.iter())
        .map(|m| m.dll.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let detected_layers = classify_layers(&all_dlls, clr.is_some());
    let api_hazards = classify_api_hazards(
        &imports,
        &delay_imports,
        &sections,
        &tls,
        &characteristics,
        layout.is_pe64,
    );

    Some(DeepPeReport {
        arch: machine_name(machine).map(str::to_string),
        pe_format: if layout.is_pe64 {
            "PE32+".into()
        } else {
            "PE32".into()
        },
        subsystem,
        image_base: layout.image_base,
        entry_point_rva,
        linker_version: format!("{linker_major}.{linker_minor}"),
        os_version: format!("{os_major}.{os_minor}"),
        subsystem_version: format!("{sub_major}.{sub_minor}"),
        timestamp,
        characteristics,
        sections,
        rich_header,
        imports,
        delay_imports,
        exports,
        tls,
        clr,
        debug,
        manifest,
        version_info,
        pdata_function_count,
        detected_layers,
        api_hazards,
    })
}

pub(crate) fn parse_layout(bytes: &[u8]) -> Option<ParsedPeLayout> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let pe_offset = read_u32(bytes, 0x3c)? as usize;
    if pe_offset.checked_add(24)? > bytes.len() || &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return None;
    }
    let section_count = read_u16(bytes, pe_offset + 6)? as usize;
    let optional_size = read_u16(bytes, pe_offset + 20)? as usize;
    let opt = pe_offset + 24;
    let section_offset = opt.checked_add(optional_size)?;
    let magic = read_u16(bytes, opt)?;
    let (is_pe64, image_base, data_dir_offset, count_offset) = match magic {
        0x10b => (false, read_u32(bytes, opt + 28)? as u64, opt + 96, opt + 92),
        0x20b => (true, read_u64(bytes, opt + 24)?, opt + 112, opt + 108),
        _ => return None,
    };
    let max_dirs = section_offset.saturating_sub(data_dir_offset) / 8;
    let raw_count = read_u32(bytes, count_offset)? as usize;
    let data_dir_count = if raw_count == 0 {
        max_dirs
    } else {
        raw_count.min(max_dirs)
    }
    .min(16);
    Some(ParsedPeLayout {
        pe_offset,
        is_pe64,
        image_base,
        data_dir_offset,
        data_dir_count,
        section_offset,
        section_count,
    })
}

pub(crate) fn parse_raw_sections(bytes: &[u8], layout: &ParsedPeLayout) -> Vec<RawSection> {
    let mut out = Vec::with_capacity(layout.section_count.min(128));
    for i in 0..layout.section_count.min(128) {
        let off = layout.section_offset + i * 40;
        if off + 40 > bytes.len() {
            break;
        }
        out.push(RawSection {
            virtual_size: read_u32(bytes, off + 8).unwrap_or(0),
            virtual_address: read_u32(bytes, off + 12).unwrap_or(0),
            raw_size: read_u32(bytes, off + 16).unwrap_or(0),
            raw_ptr: read_u32(bytes, off + 20).unwrap_or(0),
            flags: read_u32(bytes, off + 36).unwrap_or(0),
        });
    }
    out
}

pub(crate) fn rva_to_offset(rva: u32, sections: &[RawSection]) -> Option<usize> {
    sections.iter().find_map(|s| {
        let span = s.virtual_size.max(s.raw_size);
        let end = s.virtual_address.checked_add(span)?;
        if (s.virtual_address..end).contains(&rva) {
            let delta = rva - s.virtual_address;
            if delta < s.raw_size {
                return s.raw_ptr.checked_add(delta).map(|v| v as usize);
            }
        }
        None
    })
}

pub fn resolve_rva(bytes: &[u8], rva: u32) -> Option<(usize, String)> {
    let layout = parse_layout(bytes)?;
    let sections = parse_sections(bytes, &layout);
    for s in sections {
        let span = s.virtual_size.max(s.raw_size);
        let end = s.virtual_address.checked_add(span)?;
        if (s.virtual_address..end).contains(&rva) {
            let delta = rva - s.virtual_address;
            if delta < s.raw_size {
                return Some(((s.raw_ptr + delta) as usize, s.name));
            }
        }
    }
    None
}

pub fn resolve_pdata_function(bytes: &[u8], rva: u32) -> Option<PdataFunction> {
    let layout = parse_layout(bytes)?;
    if !layout.is_pe64 {
        return None;
    }
    let sections = parse_raw_sections(bytes, &layout);
    let (dir_rva, dir_size) = data_directory(bytes, &layout, 3)?;
    if dir_rva == 0 || dir_size < 12 {
        return None;
    }
    let start = rva_to_offset(dir_rva, &sections)?;
    let count = ((dir_size as usize) / 12).min((bytes.len().saturating_sub(start)) / 12);
    let mut lo = 0usize;
    let mut hi = count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let off = start + mid * 12;
        let begin = read_u32(bytes, off)?;
        let end = read_u32(bytes, off + 4)?;
        if rva < begin {
            hi = mid;
        } else if rva >= end {
            lo = mid + 1;
        } else {
            let unwind = read_u32(bytes, off + 8)?;
            return Some(PdataFunction {
                begin_rva: begin,
                end_rva: end,
                unwind_rva: unwind,
            });
        }
    }
    None
}

fn data_directory(bytes: &[u8], layout: &ParsedPeLayout, index: usize) -> Option<(u32, u32)> {
    if index >= layout.data_dir_count {
        return None;
    }
    let off = layout.data_dir_offset + index * 8;
    Some((read_u32(bytes, off)?, read_u32(bytes, off + 4)?))
}

fn parse_sections(bytes: &[u8], layout: &ParsedPeLayout) -> Vec<SectionInfo> {
    let mut out = Vec::with_capacity(layout.section_count.min(128));
    for i in 0..layout.section_count.min(128) {
        let off = layout.section_offset + i * 40;
        if off + 40 > bytes.len() {
            break;
        }
        let name_bytes = &bytes[off..off + 8];
        let name_end = name_bytes.iter().position(|b| *b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&name_bytes[..name_end]).into_owned();
        let virtual_size = read_u32(bytes, off + 8).unwrap_or(0);
        let virtual_address = read_u32(bytes, off + 12).unwrap_or(0);
        let raw_size = read_u32(bytes, off + 16).unwrap_or(0);
        let raw_ptr = read_u32(bytes, off + 20).unwrap_or(0);
        let flags = read_u32(bytes, off + 36).unwrap_or(0);
        let slice = bytes
            .get(raw_ptr as usize..(raw_ptr as usize).saturating_add(raw_size as usize))
            .unwrap_or(&[]);
        let entropy = shannon_entropy(slice);
        let executable = flags & 0x2000_0000 != 0;
        let readable = flags & 0x4000_0000 != 0;
        let writable = flags & 0x8000_0000 != 0;
        let rwx = executable && writable;
        let packed_suspect =
            (executable && entropy >= 7.1) || (raw_size == 0 && virtual_size >= 65536);
        out.push(SectionInfo {
            name,
            virtual_address,
            virtual_size,
            raw_ptr,
            raw_size,
            entropy: (entropy * 100.0).round() / 100.0,
            executable,
            writable,
            readable,
            rwx,
            packed_suspect,
        });
    }
    out
}

pub(crate) fn shannon_entropy(data: &[u8]) -> f32 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    let mut ent = 0.0f64;
    for &c in &counts {
        if c > 0 {
            let p = (c as f64) / len;
            ent -= p * p.log2();
        }
    }
    ent as f32
}

fn parse_rich_header(bytes: &[u8], pe_offset: usize) -> Option<RichHeader> {
    if pe_offset <= 0x80 || pe_offset > bytes.len() {
        return None;
    }
    let stub = &bytes[0x80..pe_offset];
    let rich_rel = stub.windows(4).position(|w| w == b"Rich")?;
    let rich_pos = 0x80 + rich_rel;
    let xor_key = read_u32(bytes, rich_pos + 4)?;
    let dans_sig = u32::from_le_bytes(*b"DanS") ^ xor_key;
    let mut dans_pos = None;
    let mut pos = 0x80usize;
    while pos + 4 <= rich_pos {
        if read_u32(bytes, pos) == Some(dans_sig) {
            dans_pos = Some(pos);
            break;
        }
        pos += 4;
    }
    let dans = dans_pos?;
    let mut entries = Vec::new();
    let mut cur = dans + 16;
    while cur + 8 <= rich_pos {
        let comp_id = read_u32(bytes, cur)? ^ xor_key;
        let count = read_u32(bytes, cur + 4)? ^ xor_key;
        let build = (comp_id & 0xffff) as u16;
        let prod_id = (comp_id >> 16) as u16;
        if prod_id != 0 || build != 0 || count != 0 {
            entries.push(RichEntry {
                prod_id,
                build,
                count,
                tool: rich_tool_name(prod_id, build),
            });
        }
        cur += 8;
    }
    let mut checksum = dans as u32;
    for (i, &b) in bytes[..dans].iter().enumerate() {
        if (0x3c..0x40).contains(&i) {
            continue;
        }
        checksum = checksum.wrapping_add((b as u32).rotate_left((i as u32) & 31));
    }
    for e in &entries {
        let comp_id = ((e.prod_id as u32) << 16) | (e.build as u32);
        checksum = checksum.wrapping_add(comp_id.rotate_left(e.count & 31));
    }
    Some(RichHeader {
        xor_key,
        checksum_valid: checksum == xor_key,
        entries,
    })
}

fn rich_tool_name(prod_id: u16, build: u16) -> String {
    let base = match prod_id {
        0x0001 => "Import0",
        0x0004 => "Linker",
        0x0006 => "Cvtres",
        0x000a => "Export",
        0x000b => "Implib",
        0x0093..=0x0096 => "VS2008",
        0x00aa..=0x00b0 => "VS2010",
        0x00c9..=0x00d0 => "VS2012",
        0x00da..=0x00e2 => "VS2013",
        0x00ff..=0x0109 => "VS2015-2022",
        _ => "Tool",
    };
    format!("{base} (id=0x{prod_id:04x}, build={build})")
}

fn parse_imports(
    bytes: &[u8],
    dir_rva: u32,
    sections: &[RawSection],
    is_pe64: bool,
) -> Vec<ImportModule> {
    let Some(mut off) = rva_to_offset(dir_rva, sections) else {
        return Vec::new();
    };
    let mut modules = Vec::new();
    for _ in 0..MAX_IMPORT_MODULES {
        if off + 20 > bytes.len() {
            break;
        }
        let oft = read_u32(bytes, off).unwrap_or(0);
        let ts = read_u32(bytes, off + 4).unwrap_or(0);
        let fwd = read_u32(bytes, off + 8).unwrap_or(0);
        let name_rva = read_u32(bytes, off + 12).unwrap_or(0);
        let ft = read_u32(bytes, off + 16).unwrap_or(0);
        if oft == 0 && ts == 0 && fwd == 0 && name_rva == 0 && ft == 0 {
            break;
        }
        if let Some(name_off) = rva_to_offset(name_rva, sections) {
            if let Some(dll) = read_c_string(bytes, name_off) {
                let thunk_rva = if oft != 0 { oft } else { ft };
                let functions = parse_thunk_table(bytes, thunk_rva, sections, is_pe64);
                modules.push(ImportModule {
                    dll: dll.to_ascii_lowercase(),
                    functions,
                });
            }
        }
        off += 20;
    }
    modules.sort_by(|a, b| a.dll.cmp(&b.dll));
    modules
}

fn parse_delay_imports(
    bytes: &[u8],
    dir_rva: u32,
    sections: &[RawSection],
    is_pe64: bool,
    image_base: u64,
) -> Vec<ImportModule> {
    let Some(mut off) = rva_to_offset(dir_rva, sections) else {
        return Vec::new();
    };
    let mut modules = Vec::new();
    for _ in 0..MAX_IMPORT_MODULES {
        if off + 32 > bytes.len() {
            break;
        }
        let attrs = read_u32(bytes, off).unwrap_or(0);
        let name_raw = read_u32(bytes, off + 4).unwrap_or(0);
        let int_raw = read_u32(bytes, off + 16).unwrap_or(0);
        if attrs == 0 && name_raw == 0 && int_raw == 0 {
            break;
        }
        let is_rva = attrs & 1 != 0;
        let to_rva = |val: u32| -> Option<u32> {
            if is_rva {
                Some(val)
            } else {
                (val as u64)
                    .checked_sub(image_base)
                    .and_then(|d| u32::try_from(d).ok())
            }
        };
        if let Some(name_rva) = to_rva(name_raw) {
            if let Some(name_off) = rva_to_offset(name_rva, sections) {
                if let Some(dll) = read_c_string(bytes, name_off) {
                    let functions = to_rva(int_raw)
                        .map(|rva| parse_thunk_table(bytes, rva, sections, is_pe64))
                        .unwrap_or_default();
                    modules.push(ImportModule {
                        dll: dll.to_ascii_lowercase(),
                        functions,
                    });
                }
            }
        }
        off += 32;
    }
    modules.sort_by(|a, b| a.dll.cmp(&b.dll));
    modules
}

fn parse_thunk_table(
    bytes: &[u8],
    thunk_rva: u32,
    sections: &[RawSection],
    is_pe64: bool,
) -> Vec<String> {
    let Some(mut off) = rva_to_offset(thunk_rva, sections) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let step = if is_pe64 { 8 } else { 4 };
    for _ in 0..MAX_IMPORTS_PER_MODULE {
        if off + step > bytes.len() {
            break;
        }
        let val = if is_pe64 {
            read_u64(bytes, off).unwrap_or(0)
        } else {
            read_u32(bytes, off).unwrap_or(0) as u64
        };
        if val == 0 {
            break;
        }
        let is_ordinal = if is_pe64 {
            val & (1u64 << 63) != 0
        } else {
            val & (1u64 << 31) != 0
        };
        if is_ordinal {
            out.push(format!("#{}", val & 0xffff));
        } else if let Ok(rva) = u32::try_from(val & 0x7fff_ffff) {
            if let Some(hint_off) = rva_to_offset(rva, sections) {
                if let Some(name) = read_c_string(bytes, hint_off + 2) {
                    out.push(name);
                }
            }
        }
        off += step;
    }
    out
}

fn parse_exports(bytes: &[u8], dir_rva: u32, sections: &[RawSection]) -> Option<ExportSummary> {
    let off = rva_to_offset(dir_rva, sections)?;
    if off + 40 > bytes.len() {
        return None;
    }
    let name_rva = read_u32(bytes, off + 12)?;
    let num_funcs = read_u32(bytes, off + 20)?;
    let num_names = read_u32(bytes, off + 24)?;
    let names_rva = read_u32(bytes, off + 32)?;
    let dll_name = rva_to_offset(name_rva, sections).and_then(|o| read_c_string(bytes, o));
    let mut sample = Vec::new();
    if let Some(names_off) = rva_to_offset(names_rva, sections) {
        let take = (num_names as usize).min(MAX_EXPORT_SAMPLE);
        for i in 0..take {
            let Some(sym_rva) = read_u32(bytes, names_off + i * 4) else {
                break;
            };
            if let Some(sym_off) = rva_to_offset(sym_rva, sections) {
                if let Some(name) = read_c_string(bytes, sym_off) {
                    sample.push(name);
                }
            }
        }
    }
    Some(ExportSummary {
        dll_name,
        count: num_funcs.max(num_names),
        sample,
    })
}

fn parse_tls(
    bytes: &[u8],
    dir_rva: u32,
    sections: &[RawSection],
    is_pe64: bool,
    image_base: u64,
) -> Option<TlsSummary> {
    let off = rva_to_offset(dir_rva, sections)?;
    let cb_va = if is_pe64 {
        read_u64(bytes, off + 24)?
    } else {
        read_u32(bytes, off + 12)? as u64
    };
    let mut callback_vas = Vec::new();
    if let Some(cb_rva) = cb_va
        .checked_sub(image_base)
        .and_then(|d| u32::try_from(d).ok())
    {
        if let Some(mut cb_off) = rva_to_offset(cb_rva, sections) {
            let step = if is_pe64 { 8 } else { 4 };
            for _ in 0..64 {
                let va = if is_pe64 {
                    read_u64(bytes, cb_off).unwrap_or(0)
                } else {
                    read_u32(bytes, cb_off).unwrap_or(0) as u64
                };
                if va == 0 {
                    break;
                }
                callback_vas.push(va);
                cb_off += step;
            }
        }
    }
    Some(TlsSummary {
        callback_count: callback_vas.len(),
        callback_vas,
    })
}

fn parse_clr(bytes: &[u8], dir_rva: u32, sections: &[RawSection]) -> Option<ClrSummary> {
    let off = rva_to_offset(dir_rva, sections)?;
    if off + 72 > bytes.len() {
        return None;
    }
    let major = read_u16(bytes, off + 4)?;
    let minor = read_u16(bytes, off + 6)?;
    let meta_rva = read_u32(bytes, off + 8)?;
    let flags = read_u32(bytes, off + 16)?;
    let metadata_version = rva_to_offset(meta_rva, sections).and_then(|mo| {
        if bytes.get(mo..mo + 4) != Some(b"BSJB") {
            return None;
        }
        let ver_len = read_u32(bytes, mo + 12)? as usize;
        let ver_slice = bytes.get(mo + 16..mo + 16 + ver_len.min(64))?;
        let end = ver_slice
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(ver_slice.len());
        std::str::from_utf8(&ver_slice[..end])
            .ok()
            .map(str::to_string)
    });
    Some(ClrSummary {
        major_runtime_version: major,
        minor_runtime_version: minor,
        il_only: flags & 0x0001 != 0,
        requires_32bit: flags & 0x0002 != 0,
        strong_name_signed: flags & 0x0008 != 0,
        metadata_version,
    })
}

fn parse_debug(
    bytes: &[u8],
    dir_rva: u32,
    dir_size: u32,
    sections: &[RawSection],
) -> Vec<DebugEntry> {
    let Some(start) = rva_to_offset(dir_rva, sections) else {
        return Vec::new();
    };
    let count = ((dir_size as usize) / 28).min(16);
    let mut out = Vec::new();
    for i in 0..count {
        let off = start + i * 28;
        if off + 28 > bytes.len() {
            break;
        }
        let dtype = read_u32(bytes, off + 12).unwrap_or(0);
        let raw_size = read_u32(bytes, off + 16).unwrap_or(0) as usize;
        let raw_ptr = read_u32(bytes, off + 24).unwrap_or(0) as usize;
        let kind = match dtype {
            2 => "codeview",
            4 => "misc",
            12 => "pogo",
            16 => "repro",
            20 => "exdllcharacteristics",
            _ => "other",
        }
        .to_string();
        let mut pdb_path = None;
        let mut guid = None;
        let mut age = None;
        if dtype == 2 && raw_size >= 24 && raw_ptr + raw_size <= bytes.len() {
            let cv = &bytes[raw_ptr..raw_ptr + raw_size];
            if &cv[0..4] == b"RSDS" {
                let d1 = read_u32(cv, 4).unwrap_or(0);
                let d2 = read_u16(cv, 8).unwrap_or(0);
                let d3 = read_u16(cv, 10).unwrap_or(0);
                guid = Some(format!(
                    "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                    cv[12], cv[13], cv[14], cv[15], cv[16], cv[17], cv[18], cv[19]
                ));
                age = read_u32(cv, 20);
                pdb_path = read_c_string(cv, 24);
            }
        }
        out.push(DebugEntry {
            kind,
            pdb_path,
            guid,
            age,
        });
    }
    out
}

fn parse_resources(
    bytes: &[u8],
    dir_rva: u32,
    sections: &[RawSection],
) -> (Option<ManifestSummary>, BTreeMap<String, String>) {
    let Some(res_base) = rva_to_offset(dir_rva, sections) else {
        return (None, BTreeMap::new());
    };
    let manifest = first_resource_data(bytes, res_base, 24, sections)
        .and_then(|slice| std::str::from_utf8(slice).ok())
        .map(parse_manifest_xml);
    let version = first_resource_data(bytes, res_base, 16, sections)
        .map(extract_version_strings)
        .unwrap_or_default();
    (manifest, version)
}

fn first_resource_data<'a>(
    bytes: &'a [u8],
    res_base: usize,
    target_type: u32,
    sections: &[RawSection],
) -> Option<&'a [u8]> {
    let type_dir = find_rsrc_entry(bytes, res_base, res_base, Some(target_type))?;
    let name_dir = find_rsrc_entry(bytes, res_base, type_dir, None)?;
    let data_entry = find_rsrc_data_entry(bytes, res_base, name_dir)?;
    let data_rva = read_u32(bytes, data_entry)?;
    let data_size = read_u32(bytes, data_entry + 4)? as usize;
    let data_off = rva_to_offset(data_rva, sections)?;
    bytes.get(data_off..data_off.checked_add(data_size.min(512 * 1024))?)
}

fn find_rsrc_entry(
    bytes: &[u8],
    res_base: usize,
    dir_off: usize,
    match_id: Option<u32>,
) -> Option<usize> {
    let named = read_u16(bytes, dir_off + 12)? as usize;
    let id_count = read_u16(bytes, dir_off + 14)? as usize;
    let total = (named + id_count).min(256);
    for i in 0..total {
        let e = dir_off + 16 + i * 8;
        let id = read_u32(bytes, e)?;
        let val = read_u32(bytes, e + 4)?;
        if val & 0x8000_0000 == 0 {
            continue;
        }
        if match_id.is_none_or(|want| id == want) {
            return res_base.checked_add((val & 0x7fff_ffff) as usize);
        }
    }
    None
}

fn find_rsrc_data_entry(bytes: &[u8], res_base: usize, dir_off: usize) -> Option<usize> {
    let named = read_u16(bytes, dir_off + 12)? as usize;
    let id_count = read_u16(bytes, dir_off + 14)? as usize;
    let total = (named + id_count).min(256);
    for i in 0..total {
        let e = dir_off + 16 + i * 8;
        let val = read_u32(bytes, e + 4)?;
        if val & 0x8000_0000 == 0 {
            return res_base.checked_add(val as usize);
        }
    }
    None
}

fn parse_manifest_xml(xml: &str) -> ManifestSummary {
    let requested_execution_level = extract_xml_attr(xml, "requestedExecutionLevel", "level");
    let dpi_aware =
        extract_xml_tag(xml, "dpiAwareness").or_else(|| extract_xml_tag(xml, "dpiAware"));
    let long_path_aware =
        extract_xml_tag(xml, "longPathAware").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    ManifestSummary {
        requested_execution_level,
        dpi_aware,
        long_path_aware,
    }
}

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let start = xml.find(tag)?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    let elem = &rest[..end];
    let pat = format!("{attr}=");
    let pos = elem.find(&pat)? + pat.len();
    let after = elem[pos..].trim_start();
    let quote = after.bytes().next()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let val = &after[1..];
    let close = val.find(quote as char)?;
    Some(val[..close].to_string())
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)?;
    let after_open = &xml[start + open.len()..];
    let gt = after_open.find('>')?;
    let body = &after_open[gt + 1..];
    let close = body.find("</")?;
    let text = body[..close].trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn extract_version_strings(data: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let keys = [
        "CompanyName",
        "FileDescription",
        "FileVersion",
        "InternalName",
        "OriginalFilename",
        "ProductName",
        "ProductVersion",
    ];
    for key in keys {
        let mut needle = Vec::with_capacity((key.len() + 1) * 2);
        for b in key.bytes() {
            needle.push(b);
            needle.push(0);
        }
        needle.push(0);
        needle.push(0);
        if let Some(pos) = data
            .windows(needle.len())
            .position(|w| w == needle.as_slice())
        {
            let mut val_off = pos + needle.len();
            while val_off < data.len() && val_off % 4 != 0 {
                val_off += 1;
            }
            if let Some(val) = read_utf16le_z(data, val_off, 128) {
                if !val.trim().is_empty() {
                    out.insert(key.to_string(), val.trim().to_string());
                }
            }
        }
    }
    out
}

fn read_utf16le_z(bytes: &[u8], offset: usize, max_chars: usize) -> Option<String> {
    let mut units = Vec::new();
    let mut pos = offset;
    for _ in 0..max_chars {
        let unit = read_u16(bytes, pos)?;
        if unit == 0 {
            break;
        }
        units.push(unit);
        pos += 2;
    }
    String::from_utf16(&units).ok()
}

fn classify_layers(dlls: &[String], has_clr: bool) -> Vec<String> {
    let mut layers = Vec::new();
    let has = |needle: &str| dlls.iter().any(|dll| dll.contains(needle));
    if has("steam_api") {
        layers.push("steamworks".into());
    }
    if has("d3d12") {
        layers.push("d3d12".into());
    }
    if has("d3d11") || has("dxgi") || has("d3d10") {
        layers.push("d3d11/dxgi".into());
    }
    if has("d3d9") || has("d3dx9") {
        layers.push("d3d9".into());
    }
    if has("ddraw") || has("d3d8") {
        layers.push("d3d8/ddraw".into());
    }
    if has("opengl32") {
        layers.push("opengl".into());
    }
    if has("vulkan-1") {
        layers.push("vulkan".into());
    }
    if has("xinput") || has("dinput") {
        layers.push("controller/input".into());
    }
    if has("xaudio")
        || has("dsound")
        || has("mmdevapi")
        || has("winmm")
        || has("openal")
        || has("fmod")
        || has("wwise")
    {
        layers.push("audio".into());
    }
    if has("mfplat")
        || has("mfreadwrite")
        || has("wmvcore")
        || has("quartz")
        || has("bink")
        || has("theora")
        || has("avcodec")
    {
        layers.push("media-codec".into());
    }
    if has("vcruntime") || has("msvcp") || has("msvcr") {
        layers.push("vc-runtime".into());
    }
    if has("mscoree") || has_clr {
        layers.push(".net-runtime".into());
    }
    if has("libcef") || has("webview2") || has("node.dll") || has("electron") {
        layers.push("embedded-chromium".into());
    }
    if has("easyanticheat") || has("battleye") || has("beclient") || has("x3.xem") {
        layers.push("anti-cheat-risk".into());
    }
    layers.sort();
    layers.dedup();
    layers
}

fn classify_api_hazards(
    imports: &[ImportModule],
    delay_imports: &[ImportModule],
    sections: &[SectionInfo],
    tls: &Option<TlsSummary>,
    chars: &PeCharacteristics,
    is_pe64: bool,
) -> Vec<ApiHazard> {
    let mut hazards = Vec::new();
    let all_mods: Vec<&ImportModule> = imports.iter().chain(delay_imports.iter()).collect();
    let find_funcs = |needles: &[&str]| -> Vec<String> {
        let mut hits = BTreeSet::new();
        for m in &all_mods {
            for f in &m.functions {
                let fl = f.to_ascii_lowercase();
                if needles.iter().any(|n| fl == *n || fl.starts_with(n)) {
                    hits.insert(format!("{}!{}", m.dll, f));
                }
            }
        }
        hits.into_iter().collect()
    };

    let rwx_secs: Vec<String> = sections
        .iter()
        .filter(|s| s.rwx)
        .map(|s| s.name.clone())
        .collect();
    if !rwx_secs.is_empty() {
        hazards.push(ApiHazard {
            code: "rwx-section".into(),
            severity: "medium".into(),
            evidence: rwx_secs,
        });
    }

    let packed_secs: Vec<String> = sections
        .iter()
        .filter(|s| s.packed_suspect)
        .map(|s| format!("{}(entropy={:.2})", s.name, s.entropy))
        .collect();
    if !packed_secs.is_empty() {
        hazards.push(ApiHazard {
            code: "packed-or-encrypted-section".into(),
            severity: "high".into(),
            evidence: packed_secs,
        });
    }

    let vprot = find_funcs(&["virtualprotect", "ntprotectvirtualmemory"]);
    let has_cef = all_mods
        .iter()
        .any(|m| m.dll.contains("libcef") || m.dll.contains("chrome_elf"));
    if has_cef || (!vprot.is_empty() && !sections.iter().all(|s| !s.rwx)) {
        let mut ev = vprot;
        if has_cef {
            ev.push("libcef/chrome_elf".into());
        }
        hazards.push(ApiHazard {
            code: "writecopy-or-protected-memory".into(),
            severity: "medium".into(),
            evidence: ev,
        });
    }

    let acl = find_funcs(&["setnamedsecurityinfo", "setsecurityinfo"]);
    if !acl.is_empty() {
        hazards.push(ApiHazard {
            code: "acl-mutation".into(),
            severity: "low".into(),
            evidence: acl,
        });
    }

    let svc = find_funcs(&["createservice", "startservice", "deviceiocontrol"]);
    if !svc.is_empty() {
        hazards.push(ApiHazard {
            code: "service-or-driver-ioctl".into(),
            severity: "high".into(),
            evidence: svc,
        });
    }

    let antidebug = find_funcs(&[
        "isdebuggerpresent",
        "checkremotedebuggerpresent",
        "ntqueryinformationprocess",
        "ntsetinformationthread",
    ]);
    if !antidebug.is_empty() {
        hazards.push(ApiHazard {
            code: "anti-debug-or-process-probe".into(),
            severity: "low".into(),
            evidence: antidebug,
        });
    }

    let mf = find_funcs(&["mfstartup", "mfcreatesourcereader"]);
    if !mf.is_empty() {
        hazards.push(ApiHazard {
            code: "media-foundation-playback".into(),
            severity: "low".into(),
            evidence: mf,
        });
    }

    if let Some(t) = tls {
        if t.callback_count > 0 {
            hazards.push(ApiHazard {
                code: "tls-callbacks".into(),
                severity: "low".into(),
                evidence: t.callback_vas.iter().map(|v| format!("0x{v:x}")).collect(),
            });
        }
    }

    if !is_pe64 && !chars.large_address_aware && !chars.is_dll {
        hazards.push(ApiHazard {
            code: "no-laa-flag".into(),
            severity: "info".into(),
            evidence: vec!["PE32 IMAGE_FILE_LARGE_ADDRESS_AWARE=false".into()],
        });
    }

    hazards
}

pub(crate) fn read_c_string(bytes: &[u8], offset: usize) -> Option<String> {
    let slice = bytes.get(offset..)?;
    let end = slice.iter().position(|b| *b == 0)?;
    std::str::from_utf8(&slice[..end]).ok().map(str::to_string)
}

pub(crate) fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let b = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

pub(crate) fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let b = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let b = bytes.get(offset..offset + 8)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn machine_name(machine: u16) -> Option<&'static str> {
    match machine {
        0x014c => Some("x86"),
        0x8664 => Some("x86_64"),
        0xaa64 => Some("arm64"),
        _ => None,
    }
}

fn subsystem_name(subsystem: u16) -> Option<&'static str> {
    match subsystem {
        1 => Some("native"),
        2 => Some("windows-gui"),
        3 => Some("windows-console"),
        _ => None,
    }
}
