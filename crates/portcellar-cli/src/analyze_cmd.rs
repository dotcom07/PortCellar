use portcellar_core::{
    analyze_binary_file, analyze_game_directory, default_matrix_cells, disassemble_pe_rva,
    parse_minidump_file, parse_wine_trace_file, run_backend_matrix, run_traced_installation,
    state_root, synthesize_porting_plan, write_module_scaffold, GraphicsBackend, PortCellarError,
    Result, TraceRunOptions,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn dispatch(cmd: &str, args: &[String]) -> Result<()> {
    match cmd {
        "pe" => cmd_pe(args),
        "dir" => cmd_dir(args),
        "disasm" => cmd_disasm(args),
        "crash" => cmd_crash(args),
        "dump" => cmd_dump(args),
        "trace" => cmd_trace(args),
        "matrix" => cmd_matrix(args),
        other => Err(PortCellarError::Message(format!(
            "unknown analyze subcommand: {other}"
        ))),
    }
}

fn cmd_pe(args: &[String]) -> Result<()> {
    let mut file: Option<PathBuf> = None;
    let mut rva: Option<u32> = None;
    let mut disasm_bytes = 128usize;
    let mut strings = false;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--file" => {
                i += 1;
                file = Some(PathBuf::from(req(args, i, "--file")?));
            }
            "--rva" => {
                i += 1;
                rva = Some(parse_hex_u32(req(args, i, "--rva")?)?);
            }
            "--disasm-bytes" => {
                i += 1;
                disasm_bytes = req(args, i, "--disasm-bytes")?
                    .parse()
                    .map_err(|_| msg("invalid --disasm-bytes"))?;
            }
            "--strings" => strings = true,
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let path = file.ok_or_else(|| msg("analyze pe requires --file PATH"))?;
    let node = analyze_binary_file(&path, strings)
        .ok_or_else(|| msg(format!("unreadable PE binary: {}", path.display())))?;
    let disasm = rva.and_then(|addr| disassemble_pe_rva(&path, addr, disasm_bytes));

    if json {
        let payload = serde_json::json!({
            "binary": node,
            "disasm": disasm,
        });
        print_json(&payload)?;
    } else {
        println!(
            "{}\t{}\t{}\tsubsystem={}\timports={}\tdelay_imports={}\tpdata={}",
            node.relative_path,
            node.pe.pe_format,
            node.pe.arch.as_deref().unwrap_or("unknown"),
            node.pe.subsystem.as_deref().unwrap_or("unknown"),
            node.pe.imports.len(),
            node.pe.delay_imports.len(),
            node.pe.pdata_function_count,
        );
        if !node.pe.detected_layers.is_empty() {
            println!("layers: {}", node.pe.detected_layers.join(", "));
        }
        if !node.pe.api_hazards.is_empty() {
            let codes: Vec<&str> = node
                .pe
                .api_hazards
                .iter()
                .map(|h| h.code.as_str())
                .collect();
            println!("hazards: {}", codes.join(", "));
        }
        if let Some(isa) = &node.isa_hazards {
            if !isa.flags.is_empty() {
                println!("isa_flags: {}", isa.flags.join(", "));
            }
        }
        if let Some(d) = disasm {
            print_disasm(&d);
        }
    }
    Ok(())
}

fn cmd_dir(args: &[String]) -> Result<()> {
    let mut path: Option<PathBuf> = None;
    let mut exe: Option<String> = None;
    let mut app_id: Option<String> = None;
    let mut scaffold_dir: Option<PathBuf> = None;
    let mut mod_id: Option<String> = None;
    let mut mod_name: Option<String> = None;
    let mut strings = false;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--path" => {
                i += 1;
                path = Some(PathBuf::from(req(args, i, "--path")?));
            }
            "--exe" => {
                i += 1;
                exe = Some(req(args, i, "--exe")?.to_string());
            }
            "--app-id" => {
                i += 1;
                app_id = Some(req(args, i, "--app-id")?.to_string());
            }
            "--scaffold-module" => {
                i += 1;
                scaffold_dir = Some(PathBuf::from(req(args, i, "--scaffold-module")?));
            }
            "--id" => {
                i += 1;
                mod_id = Some(req(args, i, "--id")?.to_string());
            }
            "--name" => {
                i += 1;
                mod_name = Some(req(args, i, "--name")?.to_string());
            }
            "--strings" => strings = true,
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let dir = path.ok_or_else(|| msg("analyze dir requires --path DIR"))?;
    let report = analyze_game_directory(&dir, exe.as_deref(), strings)
        .ok_or_else(|| msg(format!("could not analyze directory: {}", dir.display())))?;
    let synth = synthesize_porting_plan(&report, None, app_id.as_deref());
    let scaffolded = match scaffold_dir.as_deref() {
        Some(target) => Some(write_module_scaffold(
            target,
            mod_id.as_deref(),
            mod_name.as_deref(),
            &report,
            &synth,
        )?),
        None => None,
    };

    if json {
        let payload = serde_json::json!({
            "static": report,
            "synthesis": synth,
            "scaffolded_files": scaffolded,
        });
        print_json(&payload)?;
    } else {
        println!(
            "root={}\texe={}\tengines={}\tapis={}\tbackend={:?}\tdeps={}",
            report.root.display(),
            report
                .primary_exe
                .as_ref()
                .map(|n| n.relative_path.as_str())
                .unwrap_or("none"),
            report.engines.join(","),
            report.graphics_apis.join(","),
            synth.recommended_backend,
            synth.dependencies.join(","),
        );
        if !synth.blockers.is_empty() {
            println!("blockers: {}", synth.blockers.join(", "));
        }
        if let Some(files) = scaffolded {
            for f in files {
                println!("scaffolded: {}", f.display());
            }
        }
    }
    Ok(())
}

fn cmd_disasm(args: &[String]) -> Result<()> {
    let mut file: Option<PathBuf> = None;
    let mut rva: Option<u32> = None;
    let mut bytes = 128usize;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--file" => {
                i += 1;
                file = Some(PathBuf::from(req(args, i, "--file")?));
            }
            "--rva" => {
                i += 1;
                rva = Some(parse_hex_u32(req(args, i, "--rva")?)?);
            }
            "--bytes" => {
                i += 1;
                bytes = req(args, i, "--bytes")?
                    .parse()
                    .map_err(|_| msg("invalid --bytes"))?;
            }
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let path = file.ok_or_else(|| msg("analyze disasm requires --file PATH"))?;
    let target = rva.ok_or_else(|| msg("analyze disasm requires --rva HEX"))?;
    let res = disassemble_pe_rva(&path, target, bytes).ok_or_else(|| {
        msg(format!(
            "could not resolve RVA 0x{target:x} in {}",
            path.display()
        ))
    })?;
    if json {
        print_json(&serde_json::json!(&res))?;
    } else {
        print_disasm(&res);
    }
    Ok(())
}

fn cmd_crash(args: &[String]) -> Result<()> {
    let mut log: Option<PathBuf> = None;
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => {
                i += 1;
                log = Some(PathBuf::from(req(args, i, "--log")?));
            }
            "--game-dir" => {
                i += 1;
                search_dirs.push(PathBuf::from(req(args, i, "--game-dir")?));
            }
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let path = log.ok_or_else(|| msg("analyze crash requires --log PATH"))?;
    let report = parse_wine_trace_file(&path, &search_dirs)?;
    if json {
        print_json(&serde_json::json!(&report))?;
    } else {
        println!(
            "lines={}\tmissing_dlls={}\texceptions={}\thot_loops={}\tsignals={}",
            report.total_lines,
            report.missing_dlls.len(),
            report.exceptions.len(),
            report.hot_loops.len(),
            report.signals.join(","),
        );
    }
    Ok(())
}

fn cmd_dump(args: &[String]) -> Result<()> {
    let mut file: Option<PathBuf> = None;
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--file" => {
                i += 1;
                file = Some(PathBuf::from(req(args, i, "--file")?));
            }
            "--game-dir" => {
                i += 1;
                search_dirs.push(PathBuf::from(req(args, i, "--game-dir")?));
            }
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let path = file.ok_or_else(|| msg("analyze dump requires --file PATH"))?;
    let report = parse_minidump_file(&path, &search_dirs)?;
    if json {
        print_json(&serde_json::json!(&report))?;
    } else {
        println!(
            "arch={}\tos={}\tthreads={}\tmodules={}",
            report.arch.as_deref().unwrap_or("unknown"),
            report.os_version.as_deref().unwrap_or("unknown"),
            report.thread_count,
            report.modules.len(),
        );
        if let Some(exc) = &report.exception {
            println!(
                "exception={} ({})\tmodule={}\trva={}",
                exc.code,
                exc.code_name,
                exc.module.as_deref().unwrap_or("unknown"),
                exc.rva
                    .map(|v| format!("0x{v:x}"))
                    .unwrap_or_else(|| "none".into()),
            );
        }
    }
    Ok(())
}

fn cmd_trace(args: &[String]) -> Result<()> {
    let mut root: Option<PathBuf> = None;
    let mut channels = TraceRunOptions::default().channels;
    let mut timeout_seconds = 25u64;
    let mut capture_window = false;
    let mut confirm = false;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = Some(PathBuf::from(req(args, i, "--root")?));
            }
            "--channels" => {
                i += 1;
                channels = req(args, i, "--channels")?.to_string();
            }
            "--timeout-seconds" => {
                i += 1;
                timeout_seconds = req(args, i, "--timeout-seconds")?
                    .parse()
                    .map_err(|_| msg("invalid --timeout-seconds"))?;
            }
            "--capture-window" => capture_window = true,
            "--confirm" => confirm = true,
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let inst_root = root.ok_or_else(|| msg("analyze trace requires --root DIR"))?;
    if !confirm {
        let plan = serde_json::json!({
            "mode": "dry-run",
            "installation_root": inst_root,
            "channels": channels,
            "timeout_seconds": timeout_seconds,
            "capture_window": capture_window,
        });
        if json {
            print_json(&plan)?;
        } else {
            println!("dry-run: pass --confirm to execute traced run");
        }
        return Ok(());
    }
    let opts = TraceRunOptions {
        channels,
        timeout_seconds,
        capture_window,
        extra_env: BTreeMap::new(),
        backend: None,
    };
    let artifact_dir = state_root().join("local/logs");
    let res = run_traced_installation(&inst_root, "single", &opts, &artifact_dir)?;
    if json {
        print_json(&serde_json::json!(&res))?;
    } else {
        println!(
            "exit={:?}\ttimed_out={}\tduration_ms={}\tscore={}\tlog={}",
            res.exit_code,
            res.timed_out,
            res.duration_ms,
            res.score,
            res.trace_log.display(),
        );
    }
    Ok(())
}

fn cmd_matrix(args: &[String]) -> Result<()> {
    let mut root: Option<PathBuf> = None;
    let mut backends = vec![
        GraphicsBackend::Dxmt,
        GraphicsBackend::Dxvk,
        GraphicsBackend::WineD3D,
    ];
    let mut timeout_seconds = 20u64;
    let mut capture_window = false;
    let mut confirm = false;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = Some(PathBuf::from(req(args, i, "--root")?));
            }
            "--backends" => {
                i += 1;
                backends = parse_backends(req(args, i, "--backends")?)?;
            }
            "--timeout-seconds" => {
                i += 1;
                timeout_seconds = req(args, i, "--timeout-seconds")?
                    .parse()
                    .map_err(|_| msg("invalid --timeout-seconds"))?;
            }
            "--capture-window" => capture_window = true,
            "--confirm" => confirm = true,
            "--json" => json = true,
            other => return Err(msg(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    let inst_root = root.ok_or_else(|| msg("analyze matrix requires --root DIR"))?;
    let cells = default_matrix_cells(&backends);
    if !confirm {
        let plan = serde_json::json!({
            "mode": "dry-run",
            "installation_root": inst_root,
            "cells": cells,
            "timeout_seconds": timeout_seconds,
            "capture_window": capture_window,
        });
        if json {
            print_json(&plan)?;
        } else {
            println!(
                "dry-run: {} matrix cells planned; pass --confirm to execute",
                cells.len()
            );
        }
        return Ok(());
    }
    let artifact_dir = state_root().join("local/logs/matrix");
    let report = run_backend_matrix(
        &inst_root,
        &cells,
        timeout_seconds,
        capture_window,
        &artifact_dir,
    )?;
    if json {
        print_json(&serde_json::json!(&report))?;
    } else {
        for cell in &report.cells {
            println!(
                "{}\tbackend={}\tscore={}\texit={:?}\texceptions={}\tmissing={}",
                cell.label,
                cell.backend,
                cell.score,
                cell.exit_code,
                cell.trace.exceptions.len(),
                cell.trace.missing_dlls.len(),
            );
        }
        if let Some(best) = &report.best_label {
            println!("best: {best}");
        }
    }
    Ok(())
}

fn parse_backends(csv: &str) -> Result<Vec<GraphicsBackend>> {
    let mut out = Vec::new();
    for tok in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let b = match tok.to_ascii_lowercase().as_str() {
            "auto" => GraphicsBackend::Auto,
            "dxmt" => GraphicsBackend::Dxmt,
            "dxvk" => GraphicsBackend::Dxvk,
            "vkd3d" => GraphicsBackend::Vkd3d,
            "d3dmetal" => GraphicsBackend::D3dMetal,
            "wined3d" => GraphicsBackend::WineD3D,
            other => return Err(msg(format!("unknown backend: {other}"))),
        };
        out.push(b);
    }
    if out.is_empty() {
        return Err(msg("--backends cannot be empty"));
    }
    Ok(out)
}

fn parse_hex_u32(raw: &str) -> Result<u32> {
    let clean = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(clean, 16).map_err(|_| msg(format!("invalid hex RVA: {raw}")))
}

fn print_disasm(d: &portcellar_core::DisasmResult) {
    println!(
        "section={}\tva=0x{:x}\trva=0x{:x}\toffset=0x{:x}\tbackend={}",
        d.section, d.va, d.rva, d.file_offset, d.backend
    );
    if let Some(f) = &d.pdata_function {
        println!(
            "pdata_function=0x{:x}..0x{:x} (unwind=0x{:x})",
            f.begin_rva, f.end_rva, f.unwind_rva
        );
    }
    for ins in &d.instructions {
        let mark = if ins.is_target { "=>" } else { "  " };
        println!(
            "{mark} 0x{:08x}  {:24} {}",
            ins.rva, ins.bytes_hex, ins.text
        );
    }
}

fn print_json(val: &serde_json::Value) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(val).map_err(|e| msg(e.to_string()))?
    );
    Ok(())
}

fn req<'a>(args: &'a [String], i: usize, flag: &str) -> Result<&'a str> {
    args.get(i)
        .map(String::as_str)
        .ok_or_else(|| msg(format!("{flag} requires a value")))
}

fn msg(s: impl Into<String>) -> PortCellarError {
    PortCellarError::Message(s.into())
}
