use super::trace::locate_module_binary;
use crate::analyze::static_bin::disasm::{disassemble_pe_rva, DisasmResult};
use crate::analyze::static_bin::pe_deep::{read_u16, read_u32, read_u64};
use crate::{PortCellarError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DMP_BYTES: u64 = 128 * 1024 * 1024;
const STREAM_THREAD_LIST: u32 = 3;
const STREAM_MODULE_LIST: u32 = 4;
const STREAM_EXCEPTION: u32 = 6;
const STREAM_SYSTEM_INFO: u32 = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinidumpModule {
    pub name: String,
    pub base_addr: u64,
    pub size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinidumpException {
    pub thread_id: u32,
    pub code: String,
    pub code_name: String,
    pub address: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rva: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disasm: Option<DisasmResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinidumpReport {
    pub stream_count: u32,
    pub timestamp: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    pub thread_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exception: Option<MinidumpException>,
    pub modules: Vec<MinidumpModule>,
}

pub fn parse_minidump_file(path: &Path, search_dirs: &[PathBuf]) -> Result<MinidumpReport> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_DMP_BYTES {
        return Err(PortCellarError::Message(
            "Minidump exceeds 128 MiB limit".into(),
        ));
    }
    let bytes = fs::read(path)?;
    parse_minidump_bytes(&bytes, search_dirs)
        .ok_or_else(|| PortCellarError::Message("Invalid Windows MDMP minidump header".into()))
}

pub fn parse_minidump_bytes(bytes: &[u8], search_dirs: &[PathBuf]) -> Option<MinidumpReport> {
    if bytes.len() < 32 || &bytes[0..4] != b"MDMP" {
        return None;
    }
    let stream_count = read_u32(bytes, 8)?;
    let dir_rva = read_u32(bytes, 12)? as usize;
    let timestamp = read_u32(bytes, 20)?;

    let mut arch = None;
    let mut os_version = None;
    let mut thread_count = 0u32;
    let mut modules = Vec::new();
    let mut raw_exc: Option<(u32, u32, u64)> = None;

    for i in 0..(stream_count as usize).min(64) {
        let off = dir_rva.checked_add(i * 12)?;
        if off + 12 > bytes.len() {
            break;
        }
        let stype = read_u32(bytes, off)?;
        let size = read_u32(bytes, off + 4)? as usize;
        let rva = read_u32(bytes, off + 8)? as usize;
        if rva.checked_add(size)? > bytes.len() {
            continue;
        }
        match stype {
            STREAM_THREAD_LIST if size >= 4 => {
                thread_count = read_u32(bytes, rva).unwrap_or(0);
            }
            STREAM_MODULE_LIST if size >= 4 => {
                modules = parse_module_list(bytes, rva);
            }
            STREAM_EXCEPTION if size >= 32 => {
                let tid = read_u32(bytes, rva).unwrap_or(0);
                let code = read_u32(bytes, rva + 8).unwrap_or(0);
                let addr = read_u64(bytes, rva + 24).unwrap_or(0);
                raw_exc = Some((tid, code, addr));
            }
            STREAM_SYSTEM_INFO if size >= 20 => {
                let proc_arch = read_u16(bytes, rva).unwrap_or(0xffff);
                arch = Some(
                    match proc_arch {
                        0 => "x86",
                        9 => "x86_64",
                        12 => "arm64",
                        _ => "unknown",
                    }
                    .to_string(),
                );
                let maj = read_u32(bytes, rva + 8).unwrap_or(0);
                let min = read_u32(bytes, rva + 12).unwrap_or(0);
                let build = read_u32(bytes, rva + 16).unwrap_or(0);
                os_version = Some(format!("{maj}.{min}.{build}"));
            }
            _ => {}
        }
    }

    let exception = raw_exc.map(|(thread_id, code_val, address)| {
        let matched = modules.iter().find(|m| {
            address >= m.base_addr && address < m.base_addr.saturating_add(m.size as u64)
        });
        let module = matched.map(|m| m.name.clone());
        let rva = matched.and_then(|m| u32::try_from(address - m.base_addr).ok());
        let disasm = match (module.as_deref(), rva) {
            (Some(mod_name), Some(off)) => locate_module_binary(mod_name, search_dirs)
                .and_then(|p| disassemble_pe_rva(&p, off, 128)),
            _ => None,
        };
        MinidumpException {
            thread_id,
            code: format!("0x{code_val:08x}"),
            code_name: ntstatus_name(code_val).to_string(),
            address,
            module,
            rva,
            disasm,
        }
    });

    Some(MinidumpReport {
        stream_count,
        timestamp,
        arch,
        os_version,
        thread_count,
        exception,
        modules,
    })
}

fn parse_module_list(bytes: &[u8], list_rva: usize) -> Vec<MinidumpModule> {
    let count = read_u32(bytes, list_rva).unwrap_or(0).min(512) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = list_rva + 4 + i * 108;
        if off + 108 > bytes.len() {
            break;
        }
        let base_addr = read_u64(bytes, off).unwrap_or(0);
        let size = read_u32(bytes, off + 8).unwrap_or(0);
        let name_rva = read_u32(bytes, off + 20).unwrap_or(0) as usize;
        let name = read_mdmp_string(bytes, name_rva).unwrap_or_else(|| "unknown".into());
        let short = name.rsplit(['\\', '/']).next().unwrap_or(&name).to_string();
        out.push(MinidumpModule {
            name: short,
            base_addr,
            size,
        });
    }
    out
}

fn read_mdmp_string(bytes: &[u8], rva: usize) -> Option<String> {
    let byte_len = read_u32(bytes, rva)? as usize;
    let start = rva.checked_add(4)?;
    let slice = bytes.get(start..start.checked_add(byte_len.min(1024))?)?;
    let mut units = Vec::with_capacity(slice.len() / 2);
    for chunk in slice.chunks_exact(2) {
        units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    String::from_utf16(&units).ok()
}

fn ntstatus_name(code: u32) -> &'static str {
    match code {
        0xc000_0005 => "STATUS_ACCESS_VIOLATION",
        0xc000_001d => "STATUS_ILLEGAL_INSTRUCTION",
        0xc000_0094 => "STATUS_INTEGER_DIVIDE_BY_ZERO",
        0xc000_00fd => "STATUS_STACK_OVERFLOW",
        0xc000_0135 => "STATUS_DLL_NOT_FOUND",
        0xc000_0409 => "STATUS_STACK_BUFFER_OVERRUN",
        0x8000_0003 => "STATUS_BREAKPOINT",
        0x8000_0004 => "STATUS_SINGLE_STEP",
        0xe06d_7363 => "MSVC_CPP_EXCEPTION",
        0xe043_4352 => "CLR_DOTNET_EXCEPTION",
        _ => "UNKNOWN_EXCEPTION",
    }
}
