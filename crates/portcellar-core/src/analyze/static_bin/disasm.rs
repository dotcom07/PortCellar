use super::pe_deep::{
    parse_layout, parse_raw_sections, resolve_pdata_function, resolve_rva, PdataFunction,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

const MAX_SCAN_EXEC_BYTES: usize = 64 * 1024 * 1024;
const MAX_DISASM_BYTES: usize = 2048;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsaHazardSummary {
    pub scanned_bytes: usize,
    pub vex_avx_candidates: usize,
    pub evex_avx512_candidates: usize,
    pub cpuid_sites: usize,
    pub xgetbv_sites: usize,
    pub rdtscp_sites: usize,
    pub direct_syscall_sites: usize,
    pub ud2_sites: usize,
    pub isolated_int3_sites: usize,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisasmLine {
    pub va: u64,
    pub rva: u32,
    pub bytes_hex: String,
    pub text: String,
    pub is_target: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisasmResult {
    pub rva: u32,
    pub va: u64,
    pub file_offset: usize,
    pub section: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdata_function: Option<PdataFunction>,
    pub window_start_rva: u32,
    pub window_end_rva: u32,
    pub backend: String,
    pub instructions: Vec<DisasmLine>,
}

pub fn scan_pe_isa_hazards(bytes: &[u8]) -> Option<IsaHazardSummary> {
    let layout = parse_layout(bytes)?;
    let sections = parse_raw_sections(bytes, &layout);
    let mut summary = IsaHazardSummary::default();
    let mut budget = MAX_SCAN_EXEC_BYTES;

    for sec in sections {
        if sec.flags & 0x2000_0000 == 0 || sec.raw_size == 0 {
            continue;
        }
        let start = sec.raw_ptr as usize;
        let len = (sec.raw_size as usize).min(budget);
        let Some(code) = bytes.get(start..start.saturating_add(len)) else {
            continue;
        };
        budget = budget.saturating_sub(code.len());
        summary.scanned_bytes += code.len();
        scan_x86_slice(code, layout.is_pe64, &mut summary);
        if budget == 0 {
            break;
        }
    }

    if summary.evex_avx512_candidates > 0 {
        summary.flags.push("avx512-evex-detected".into());
    }
    if summary.vex_avx_candidates > 64 {
        summary.flags.push("avx-vex-present".into());
    }
    if summary.direct_syscall_sites > 0 && layout.is_pe64 {
        summary.flags.push("direct-syscall-instructions".into());
    }
    if summary.xgetbv_sites > 0 {
        summary.flags.push("xgetbv-runtime-cpu-dispatch".into());
    }
    Some(summary)
}

pub fn scan_pe_file_isa_hazards(path: &Path, bytes: &[u8]) -> Option<IsaHazardSummary> {
    let mut summary = scan_pe_isa_hazards(bytes)?;
    if summary.flags.is_empty() {
        return Some(summary);
    }
    let confirmed_evex =
        summary.evex_avx512_candidates > 0 && verify_instruction_pattern(path, bytes, true, "zmm");
    let confirmed_syscall = summary.direct_syscall_sites > 0
        && verify_instruction_pattern(path, bytes, false, "syscall");
    summary.flags.retain(|f| {
        if f == "avx512-evex-detected" {
            confirmed_evex
        } else if f == "direct-syscall-instructions" {
            confirmed_syscall
        } else {
            true
        }
    });
    Some(summary)
}

fn verify_instruction_pattern(path: &Path, bytes: &[u8], is_evex: bool, needle: &str) -> bool {
    let Some(layout) = parse_layout(bytes) else {
        return false;
    };
    let sections = parse_raw_sections(bytes, &layout);
    let mut checked = 0usize;
    for sec in sections {
        if sec.flags & 0x2000_0000 == 0 || sec.raw_size == 0 {
            continue;
        }
        let start = sec.raw_ptr as usize;
        let len = (sec.raw_size as usize).min(MAX_SCAN_EXEC_BYTES);
        let Some(code) = bytes.get(start..start.saturating_add(len)) else {
            continue;
        };
        let mut i = 0usize;
        while i < code.len() && checked < 6 {
            let hit = if is_evex {
                is_evex_candidate(code, i)
            } else {
                is_direct_syscall_stub(code, i)
            };
            if hit {
                checked += 1;
                let rva = sec.virtual_address.saturating_add(i as u32);
                if let Some(d) = disassemble_pe_rva(path, rva, 32) {
                    if d.backend != "raw-bytes"
                        && d.instructions.iter().any(|ins| {
                            ins.is_target && ins.text.to_ascii_lowercase().contains(needle)
                        })
                    {
                        return true;
                    }
                }
            }
            i += 1;
        }
    }
    false
}

fn is_direct_syscall_stub(code: &[u8], i: usize) -> bool {
    if i + 1 >= code.len() || code[i] != 0x0f || code[i + 1] != 0x05 {
        return false;
    }
    if i + 2 < code.len() && code[i + 2] == 0xc3 {
        return true;
    }
    let back_start = i.saturating_sub(16);
    let win = &code[back_start..i];
    win.windows(3).any(|w| w == [0x4c, 0x8b, 0xd1])
}

fn is_evex_candidate(code: &[u8], i: usize) -> bool {
    if i + 4 >= code.len() || code[i] != 0x62 {
        return false;
    }
    let p0 = code[i + 1];
    let p1 = code[i + 2];
    let p2 = code[i + 3];
    (p0 & 0x0c) == 0 && (p1 & 0x04) != 0 && matches!(p0 & 0x03, 1..=3) && (p2 & 0x60) == 0x40
}

fn scan_x86_slice(code: &[u8], is_pe64: bool, out: &mut IsaHazardSummary) {
    let n = code.len();
    let mut i = 0usize;
    while i < n {
        let b = code[i];
        if b == 0x0f && i + 1 < n {
            let b1 = code[i + 1];
            match b1 {
                0xa2 => out.cpuid_sites += 1,
                0x0b => out.ud2_sites += 1,
                0x05 if is_pe64 && is_direct_syscall_stub(code, i) => {
                    out.direct_syscall_sites += 1;
                }
                0x01 if i + 2 < n => match code[i + 2] {
                    0xd0 => out.xgetbv_sites += 1,
                    0xf9 => out.rdtscp_sites += 1,
                    _ => {}
                },
                _ => {}
            }
        } else if b == 0xcc {
            let prev_cc = i > 0 && code[i - 1] == 0xcc;
            let next_cc = i + 1 < n && code[i + 1] == 0xcc;
            if !prev_cc && !next_cc {
                out.isolated_int3_sites += 1;
            }
        } else if is_pe64 && b == 0xc4 && i + 3 < n {
            let m = code[i + 1] & 0x1f;
            if matches!(m, 1..=3) {
                out.vex_avx_candidates += 1;
            }
        } else if is_pe64 && is_evex_candidate(code, i) {
            out.evex_avx512_candidates += 1;
        }
        i += 1;
    }
}

pub fn disassemble_pe_rva(path: &Path, rva: u32, max_bytes: usize) -> Option<DisasmResult> {
    let bytes = fs::read(path).ok()?;
    let layout = parse_layout(&bytes)?;
    let (file_offset, section) = resolve_rva(&bytes, rva)?;
    let pdata_function = resolve_pdata_function(&bytes, rva);
    let clamped_len = max_bytes.clamp(16, MAX_DISASM_BYTES) as u32;
    let half = clamped_len / 2;

    let (win_start, win_end) = match pdata_function {
        Some(f) if f.end_rva.saturating_sub(f.begin_rva) <= clamped_len => (f.begin_rva, f.end_rva),
        Some(f) => (
            rva.saturating_sub(half).max(f.begin_rva),
            rva.saturating_add(half).min(f.end_rva),
        ),
        None => (rva.saturating_sub(half), rva.saturating_add(half)),
    };

    let va = layout.image_base.saturating_add(rva as u64);
    let start_va = layout.image_base.saturating_add(win_start as u64);
    let stop_va = layout
        .image_base
        .saturating_add(win_end.max(win_start + 1) as u64);

    if let Some((backend, instructions)) = run_objdump_disasm(
        path,
        layout.image_base,
        start_va,
        stop_va,
        rva,
        layout.is_pe64,
    ) {
        if !instructions.is_empty() {
            return Some(DisasmResult {
                rva,
                va,
                file_offset,
                section,
                pdata_function,
                window_start_rva: win_start,
                window_end_rva: win_end,
                backend,
                instructions,
            });
        }
    }

    let raw_start = resolve_rva(&bytes, win_start)
        .map(|(o, _)| o)
        .unwrap_or(file_offset);
    let raw_len = (win_end.saturating_sub(win_start) as usize).min(MAX_DISASM_BYTES);
    let slice = bytes.get(raw_start..raw_start.saturating_add(raw_len).min(bytes.len()))?;
    let mut instructions = Vec::new();
    for (idx, chunk) in slice.chunks(16).enumerate() {
        let cur_rva = win_start.saturating_add((idx * 16) as u32);
        let cur_va = layout.image_base.saturating_add(cur_rva as u64);
        let hex = chunk
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        let is_target = (cur_rva..cur_rva.saturating_add(chunk.len() as u32)).contains(&rva);
        instructions.push(DisasmLine {
            va: cur_va,
            rva: cur_rva,
            bytes_hex: hex,
            text: "raw".into(),
            is_target,
        });
    }

    Some(DisasmResult {
        rva,
        va,
        file_offset,
        section,
        pdata_function,
        window_start_rva: win_start,
        window_end_rva: win_end,
        backend: "raw-bytes".into(),
        instructions,
    })
}

fn run_objdump_disasm(
    path: &Path,
    image_base: u64,
    start_va: u64,
    stop_va: u64,
    target_rva: u32,
    is_pe64: bool,
) -> Option<(String, Vec<DisasmLine>)> {
    let mingw = if is_pe64 {
        "/opt/homebrew/bin/x86_64-w64-mingw32-objdump"
    } else {
        "/opt/homebrew/bin/i686-w64-mingw32-objdump"
    };
    let candidates: &[(&str, &[&str])] = &[
        (
            "/usr/bin/objdump",
            &["-d", "--x86-asm-syntax=intel", "--no-show-raw-insn"],
        ),
        (
            "/opt/homebrew/opt/llvm/bin/llvm-objdump",
            &["-d", "--x86-asm-syntax=intel"],
        ),
        (mingw, &["-d", "-M", "intel"]),
    ];

    for (bin, base_args) in candidates {
        if !Path::new(bin).is_file() {
            continue;
        }
        let mut cmd = Command::new(bin);
        if *bin == "/usr/bin/objdump" {
            cmd.args(["-d", "--x86-asm-syntax=intel"]);
        } else {
            cmd.args(*base_args);
        }
        cmd.arg(format!("--start-address=0x{start_va:x}"))
            .arg(format!("--stop-address=0x{stop_va:x}"))
            .arg(path);
        let Ok(out) = cmd.output() else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let lines = parse_objdump_lines(&stdout, image_base, target_rva);
        if !lines.is_empty() {
            let backend = Path::new(bin)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("objdump")
                .to_string();
            return Some((backend, lines));
        }
    }
    None
}

fn parse_objdump_lines(stdout: &str, image_base: u64, target_rva: u32) -> Vec<DisasmLine> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim_start();
        let Some((addr_part, rest)) = trimmed.split_once(':') else {
            continue;
        };
        if addr_part.is_empty() || !addr_part.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(va) = u64::from_str_radix(addr_part, 16) else {
            continue;
        };
        let Some(rva) = va
            .checked_sub(image_base)
            .and_then(|d| u32::try_from(d).ok())
        else {
            continue;
        };
        let mut parts = rest.trim_start().split('\t');
        let first = parts.next().unwrap_or("").trim();
        let second = parts.collect::<Vec<_>>().join(" ").trim().to_string();
        let (bytes_hex, text) = if second.is_empty() {
            (String::new(), first.to_string())
        } else {
            (first.to_string(), second)
        };
        if text.is_empty() {
            continue;
        }
        let byte_count = bytes_hex
            .split_whitespace()
            .filter(|t| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit()))
            .count()
            .max(1) as u32;
        let is_target = (rva..rva.saturating_add(byte_count)).contains(&target_rva);
        out.push(DisasmLine {
            va,
            rva,
            bytes_hex,
            text,
            is_target,
        });
    }
    out
}
