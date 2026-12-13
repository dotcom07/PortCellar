use crate::analyze::static_bin::disasm::{disassemble_pe_rva, DisasmResult};
use crate::{PortCellarError, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;
const HOT_LOOP_THRESHOLD: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingDll {
    pub dll: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedDll {
    pub name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_addr: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WineException {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tid: Option<String>,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault_addr: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rva: Option<u32>,
    pub line: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disasm: Option<DisasmResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildProcessEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tid: Option<String>,
    pub exe: String,
    pub command_line: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelCount {
    pub signature: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotLoop {
    pub signature: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WineTraceReport {
    pub total_lines: usize,
    pub missing_dlls: Vec<MissingDll>,
    pub loaded_dlls: Vec<LoadedDll>,
    pub exceptions: Vec<WineException>,
    pub child_processes: Vec<ChildProcessEvent>,
    pub winediag_messages: Vec<String>,
    pub graphics_errors: Vec<String>,
    pub file_access_failures: Vec<String>,
    pub registry_failures: Vec<String>,
    pub top_errors: Vec<ChannelCount>,
    pub hot_loops: Vec<HotLoop>,
    pub signals: Vec<String>,
}

pub fn parse_wine_trace_file(path: &Path, search_dirs: &[PathBuf]) -> Result<WineTraceReport> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_LOG_BYTES {
        return Err(PortCellarError::Message(
            "Wine trace file exceeds 64 MiB limit".into(),
        ));
    }
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(parse_wine_trace_text(&text, search_dirs))
}

pub fn parse_wine_trace_text(text: &str, search_dirs: &[PathBuf]) -> WineTraceReport {
    let mut report = WineTraceReport::default();
    let mut missing_seen = BTreeSet::new();
    let mut loaded_map: BTreeMap<String, LoadedDll> = BTreeMap::new();
    let mut modules_by_base: Vec<(u64, String)> = Vec::new();
    let mut diag_set = BTreeSet::new();
    let mut gfx_set = BTreeSet::new();
    let mut file_set = BTreeSet::new();
    let mut reg_set = BTreeSet::new();
    let mut freq: BTreeMap<String, usize> = BTreeMap::new();
    let mut child_seen = BTreeSet::new();
    let mut signals = BTreeSet::new();

    for raw_line in text.lines() {
        report.total_lines += 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let tid = extract_tid(line);

        if let Some((dll, needed_by)) = parse_missing_dll_line(line) {
            if missing_seen.insert((dll.clone(), needed_by.clone())) {
                report.missing_dlls.push(MissingDll { dll, needed_by });
            }
            signals.insert("missing-dll".into());
        }

        if let Some(loaded) = parse_loaddll_line(line) {
            if let Some(base) = loaded.base_addr {
                modules_by_base.push((base, loaded.name.clone()));
            }
            loaded_map.insert(loaded.name.to_ascii_lowercase(), loaded);
        }

        if let Some(mut exc) = parse_exception_line(line, tid.clone()) {
            match exc.code.to_ascii_lowercase().as_str() {
                "c0000005" | "0xc0000005" => {
                    signals.insert("access-violation".into());
                }
                "80000003" | "0x80000003" => {
                    signals.insert("breakpoint-int3-trap".into());
                }
                "c000001d" | "0xc000001d" => {
                    signals.insert("illegal-instruction".into());
                }
                "c0000135" | "0xc0000135" => {
                    signals.insert("missing-dll".into());
                }
                _ => {}
            }
            if exc.module.is_none() {
                if let Some(addr) = exc.fault_addr {
                    if let Some((mod_name, rva)) = resolve_addr_to_module(addr, &modules_by_base) {
                        exc.module = Some(mod_name);
                        exc.rva = Some(rva);
                    }
                }
            }
            if report.exceptions.len() < 32 {
                report.exceptions.push(exc);
            }
        }

        if let Some(child) = parse_child_process_line(line, tid.clone()) {
            if child_seen.insert((child.exe.clone(), child.command_line.clone()))
                && report.child_processes.len() < 64
            {
                report.child_processes.push(child);
            }
        }

        if line.contains(":winediag:") {
            if diag_set.len() < 32 {
                diag_set.insert(line.to_string());
            }
        }

        let lower = line.to_ascii_lowercase();
        if (lower.contains("err:d3d")
            || lower.contains("err:dxgi")
            || lower.contains("err:vulkan")
            || lower.contains("err:wined3d")
            || lower.contains("dxmt:")
            || lower.contains("dxvk:")
            || lower.contains("vkd3d")
            || lower.contains("mvk-error")
            || lower.contains("failed to create") && lower.contains("device"))
            && gfx_set.len() < 48
        {
            gfx_set.insert(line.to_string());
            if lower.contains("err:") || lower.contains("mvk-error") || lower.contains("failed") {
                signals.insert("vulkan-or-d3d-init-failed".into());
            }
        }

        if lower.contains("err:mfplat")
            || lower.contains("err:quartz")
            || lower.contains("gstreamer") && lower.contains("err")
        {
            signals.insert("media-codec-missing".into());
        }

        if lower.contains("gpu process")
            && (lower.contains("crash") || lower.contains("exited") || lower.contains("fatal"))
        {
            signals.insert("cef-gpu-error".into());
        }

        if (lower.contains("status_object_name_not_found")
            || lower.contains("status_access_denied"))
            && file_set.len() < 48
        {
            file_set.insert(line.to_string());
            if lower.contains("status_access_denied") {
                signals.insert("acl-denied".into());
            }
        }

        if lower.contains(":reg:")
            && (lower.contains("err:") || lower.contains("not found"))
            && reg_set.len() < 48
        {
            reg_set.insert(line.to_string());
        }

        if let Some(sig) = normalize_channel_signature(line) {
            *freq.entry(sig).or_insert(0) += 1;
        }
    }

    for exc in &mut report.exceptions {
        if let (Some(mod_name), Some(rva)) = (exc.module.as_deref(), exc.rva) {
            if let Some(bin_path) = locate_module_binary(mod_name, search_dirs) {
                exc.disasm = disassemble_pe_rva(&bin_path, rva, 128);
            }
        }
    }

    report.loaded_dlls = loaded_map.into_values().collect();
    report.winediag_messages = diag_set.into_iter().collect();
    report.graphics_errors = gfx_set.into_iter().collect();
    report.file_access_failures = file_set.into_iter().collect();
    report.registry_failures = reg_set.into_iter().collect();

    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (sig, count) in ranked.iter().take(20) {
        report.top_errors.push(ChannelCount {
            signature: sig.clone(),
            count: *count,
        });
        if *count >= HOT_LOOP_THRESHOLD {
            report.hot_loops.push(HotLoop {
                signature: sig.clone(),
                count: *count,
            });
            signals.insert("hot-loop-detected".into());
        }
    }
    report.signals = signals.into_iter().collect();
    report
}

fn extract_tid(line: &str) -> Option<String> {
    let prefix = line.split(':').next()?;
    if prefix.len() == 4 && prefix.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(prefix.to_string())
    } else {
        None
    }
}

fn parse_missing_dll_line(line: &str) -> Option<(String, Option<String>)> {
    let marker = "import_dll Library ";
    let idx = line.find(marker)?;
    let rest = &line[idx + marker.len()..];
    let dll = rest.split_whitespace().next()?.trim().to_string();
    let needed_by = rest.find("needed by L\"").and_then(|pos| {
        let after = &rest[pos + 12..];
        let end = after.find('"')?;
        Some(after[..end].replace("\\\\", "\\"))
    });
    Some((dll, needed_by))
}

fn parse_loaddll_line(line: &str) -> Option<LoadedDll> {
    let marker = "Loaded L\"";
    let idx = line.find(marker)?;
    let after = &line[idx + marker.len()..];
    let end = after.find('"')?;
    let path = after[..end].replace("\\\\", "\\");
    let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
    let tail = &after[end + 1..];
    let base_addr = tail.find(" at ").and_then(|p| {
        let tok = tail[p + 4..]
            .split(|c: char| !c.is_ascii_hexdigit())
            .next()?;
        u64::from_str_radix(tok, 16).ok()
    });
    let kind = if tail.contains(": builtin") {
        "builtin"
    } else if tail.contains(": native") {
        "native"
    } else {
        "unknown"
    }
    .to_string();
    Some(LoadedDll {
        name,
        kind,
        base_addr,
    })
}

fn parse_exception_line(line: &str, tid: Option<String>) -> Option<WineException> {
    if let Some(pos) = line.find("exception code=") {
        let rest = &line[pos + 15..];
        let code = rest
            .split_whitespace()
            .next()?
            .trim_matches(',')
            .to_string();
        let fault_addr = rest.find("address=").and_then(|p| {
            let tok = rest[p + 8..]
                .split_whitespace()
                .next()?
                .trim_start_matches("0x")
                .trim_end_matches(',');
            u64::from_str_radix(tok, 16).ok()
        });
        return Some(WineException {
            tid,
            code,
            fault_addr,
            module: None,
            rva: None,
            line: line.to_string(),
            disasm: None,
        });
    }
    if line.contains("Unhandled exception:")
        || line.contains("page fault")
        || line.contains("breakpoint") && line.contains("0x")
    {
        let code = if line.contains("page fault") {
            "c0000005".to_string()
        } else if line.contains("breakpoint") {
            "80000003".to_string()
        } else if line.contains("illegal instruction") {
            "c000001d".to_string()
        } else {
            extract_hex_token_after(line, "0x").unwrap_or_else(|| "unknown".into())
        };
        let (module, rva) = parse_module_plus_rva(line);
        let fault_addr = line.find("at 0x").and_then(|p| {
            let tok = line[p + 5..]
                .split(|c: char| !c.is_ascii_hexdigit())
                .next()?;
            u64::from_str_radix(tok, 16).ok()
        });
        return Some(WineException {
            tid,
            code,
            fault_addr,
            module,
            rva,
            line: line.to_string(),
            disasm: None,
        });
    }
    None
}

fn extract_hex_token_after(line: &str, needle: &str) -> Option<String> {
    let pos = line.find(needle)?;
    let tok = line[pos + needle.len()..]
        .split(|c: char| !c.is_ascii_hexdigit())
        .next()?;
    (!tok.is_empty()).then(|| tok.to_string())
}

fn parse_module_plus_rva(line: &str) -> (Option<String>, Option<u32>) {
    for tok in line.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '[' | ']'));
        if let Some((m, off)) = clean.split_once("+0x") {
            let ml = m.to_ascii_lowercase();
            if ml.ends_with(".dll") || ml.ends_with(".exe") {
                if let Ok(rva) = u32::from_str_radix(off, 16) {
                    return (Some(m.to_string()), Some(rva));
                }
            }
        }
    }
    (None, None)
}

fn resolve_addr_to_module(addr: u64, modules: &[(u64, String)]) -> Option<(String, u32)> {
    let mut best: Option<(u64, &str)> = None;
    for (base, name) in modules {
        if *base <= addr && addr - *base < 0x1000_0000 {
            if best.is_none_or(|(b, _)| *base > b) {
                best = Some((*base, name.as_str()));
            }
        }
    }
    let (base, name) = best?;
    u32::try_from(addr - base)
        .ok()
        .map(|rva| (name.to_string(), rva))
}

fn parse_child_process_line(line: &str, tid: Option<String>) -> Option<ChildProcessEvent> {
    if !(line.contains("CreateProcess") || line.contains("trace:process:")) {
        return None;
    }
    let quote_pos = line.find("L\"")?;
    let after = &line[quote_pos + 2..];
    let end = after.find('"')?;
    let cmd = after[..end].replace("\\\\", "\\");
    let exe_tok = cmd
        .split_whitespace()
        .next()
        .unwrap_or(&cmd)
        .trim_matches('"');
    let exe = exe_tok.rsplit('\\').next().unwrap_or(exe_tok).to_string();
    if !exe.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    Some(ChildProcessEvent {
        tid,
        exe,
        command_line: cmd,
    })
}

fn normalize_channel_signature(line: &str) -> Option<String> {
    let mut parts = line.splitn(4, ':');
    let tid = parts.next()?;
    if tid.len() != 4 || !tid.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let kind = parts.next()?;
    if !matches!(kind, "err" | "fixme" | "warn") {
        return None;
    }
    let channel = parts.next()?;
    let msg = parts.next()?.trim();
    let func = msg.split_whitespace().next().unwrap_or("");
    Some(format!("{kind}:{channel}:{func}"))
}

pub(crate) fn locate_module_binary(module_name: &str, search_dirs: &[PathBuf]) -> Option<PathBuf> {
    let target = module_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(module_name)
        .to_ascii_lowercase();
    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut stack = vec![(dir.clone(), 0usize)];
        while let Some((cur, depth)) = stack.pop() {
            if depth > 4 {
                continue;
            }
            let Ok(entries) = fs::read_dir(&cur) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    stack.push((p, depth + 1));
                } else if meta.is_file()
                    && entry.file_name().to_string_lossy().to_ascii_lowercase() == target
                {
                    return Some(p);
                }
            }
        }
    }
    None
}
