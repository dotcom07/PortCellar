use portcellar_core::{
    analyze_game_directory, parse_minidump_bytes, parse_pe_bytes, parse_wine_trace_text,
    resolve_pdata_function, resolve_rva, scan_bytes_strings, scan_pe_isa_hazards,
    synthesize_porting_plan, write_module_scaffold, GameModuleCatalog, GraphicsBackend,
};
use std::fs;

fn build_synthetic_pe64() -> Vec<u8> {
    let mut buf = vec![0u8; 0x3000];
    buf[0..2].copy_from_slice(b"MZ");
    let pe_off = 0x100usize;
    buf[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());

    // Valid Rich header at 0x80..0xb0
    let prod_id: u16 = 0x0104;
    let build: u16 = 30729;
    let count: u32 = 5;
    let dans_off = 0x80usize;
    let mut key = dans_off as u32;
    for (i, &b) in buf[..dans_off].iter().enumerate() {
        if (0x3c..0x40).contains(&i) {
            continue;
        }
        key = key.wrapping_add((b as u32).rotate_left((i as u32) & 31));
    }
    let comp_id = ((prod_id as u32) << 16) | (build as u32);
    key = key.wrapping_add(comp_id.rotate_left(count & 31));
    buf[0x80..0x84].copy_from_slice(&(u32::from_le_bytes(*b"DanS") ^ key).to_le_bytes());
    buf[0x84..0x88].copy_from_slice(&key.to_le_bytes());
    buf[0x88..0x8c].copy_from_slice(&key.to_le_bytes());
    buf[0x8c..0x90].copy_from_slice(&key.to_le_bytes());
    buf[0x90..0x94].copy_from_slice(&(comp_id ^ key).to_le_bytes());
    buf[0x94..0x98].copy_from_slice(&(count ^ key).to_le_bytes());
    buf[0x98..0x9c].copy_from_slice(b"Rich");
    buf[0x9c..0xa0].copy_from_slice(&key.to_le_bytes());

    // PE header
    buf[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    buf[pe_off + 4..pe_off + 6].copy_from_slice(&0x8664u16.to_le_bytes());
    buf[pe_off + 6..pe_off + 8].copy_from_slice(&2u16.to_le_bytes()); // 2 sections
    buf[pe_off + 20..pe_off + 22].copy_from_slice(&240u16.to_le_bytes()); // optional size
    buf[pe_off + 22..pe_off + 24].copy_from_slice(&0x0022u16.to_le_bytes()); // EXEC | LAA

    let opt = pe_off + 24;
    buf[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes()); // PE32+
    buf[opt + 2] = 14;
    buf[opt + 3] = 38;
    buf[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // entry point
    buf[opt + 24..opt + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes()); // image base
    buf[opt + 68..opt + 70].copy_from_slice(&2u16.to_le_bytes()); // GUI
    buf[opt + 70..opt + 72].copy_from_slice(&0x0160u16.to_le_bytes()); // ASLR | HIGH_ENTROPY | NX
    buf[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());

    // Data dirs: [1]=Import @ RVA 0x2000, [3]=Exception(.pdata) @ RVA 0x2400, [13]=DelayImport @ RVA 0x2200
    let dd = opt + 112;
    buf[dd + 8..dd + 12].copy_from_slice(&0x2000u32.to_le_bytes());
    buf[dd + 12..dd + 16].copy_from_slice(&40u32.to_le_bytes());
    buf[dd + 24..dd + 28].copy_from_slice(&0x2400u32.to_le_bytes());
    buf[dd + 28..dd + 32].copy_from_slice(&12u32.to_le_bytes());
    buf[dd + 13 * 8..dd + 13 * 8 + 4].copy_from_slice(&0x2200u32.to_le_bytes());
    buf[dd + 13 * 8 + 4..dd + 13 * 8 + 8].copy_from_slice(&64u32.to_le_bytes());

    // Section 0: .text (RVA 0x1000, raw 0x1000, size 0x1000, RXW)
    let sec0 = opt + 240;
    buf[sec0..sec0 + 5].copy_from_slice(b".text");
    buf[sec0 + 8..sec0 + 12].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec0 + 12..sec0 + 16].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec0 + 16..sec0 + 20].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec0 + 20..sec0 + 24].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec0 + 36..sec0 + 40].copy_from_slice(&0xe000_0020u32.to_le_bytes()); // R+W+X

    // Section 1: .rdata (RVA 0x2000, raw 0x2000, size 0x1000, R)
    let sec1 = sec0 + 40;
    buf[sec1..sec1 + 6].copy_from_slice(b".rdata");
    buf[sec1 + 8..sec1 + 12].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec1 + 12..sec1 + 16].copy_from_slice(&0x2000u32.to_le_bytes());
    buf[sec1 + 16..sec1 + 20].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[sec1 + 20..sec1 + 24].copy_from_slice(&0x2000u32.to_le_bytes());
    buf[sec1 + 36..sec1 + 40].copy_from_slice(&0x4000_0040u32.to_le_bytes());

    // Code instructions in .text: CPUID, XGETBV, UD2, Win64 SYSCALL stub, isolated INT3, EVEX vaddps zmm0, zmm0, zmm0
    let code = &mut buf[0x1000..0x1030];
    code[0..2].copy_from_slice(&[0x0f, 0xa2]); // cpuid
    code[2..5].copy_from_slice(&[0x0f, 0x01, 0xd0]); // xgetbv
    code[5..7].copy_from_slice(&[0x0f, 0x0b]); // ud2
    code[7..10].copy_from_slice(&[0x4c, 0x8b, 0xd1]); // mov r10, rcx
    code[10..13].copy_from_slice(&[0x0f, 0x05, 0xc3]); // syscall; ret
    code[13] = 0x90;
    code[14] = 0xcc; // isolated int3
    code[15] = 0x90;
    code[16..22].copy_from_slice(&[0x62, 0xf1, 0x7c, 0x48, 0x58, 0xc0]); // vaddps zmm0, zmm0, zmm0

    // Normal import descriptor @ 0x2000: kernel32.dll -> VirtualProtect
    buf[0x2000..0x2004].copy_from_slice(&0x2080u32.to_le_bytes()); // OFT
    buf[0x200c..0x2010].copy_from_slice(&0x2050u32.to_le_bytes()); // Name
    buf[0x2050..0x205d].copy_from_slice(b"KERNEL32.dll\0");
    buf[0x2080..0x2088].copy_from_slice(&0x20a0u64.to_le_bytes());
    buf[0x20a2..0x20b1].copy_from_slice(b"VirtualProtect\0");

    // Delay-load import descriptor @ 0x2200: d3d12.dll -> D3D12CreateDevice
    buf[0x2200..0x2204].copy_from_slice(&1u32.to_le_bytes()); // RVA-based
    buf[0x2204..0x2208].copy_from_slice(&0x2250u32.to_le_bytes()); // Name RVA
    buf[0x2210..0x2214].copy_from_slice(&0x2280u32.to_le_bytes()); // INT RVA
    buf[0x2250..0x225a].copy_from_slice(b"d3d12.dll\0");
    buf[0x2280..0x2288].copy_from_slice(&0x22a0u64.to_le_bytes());
    buf[0x22a2..0x22b4].copy_from_slice(b"D3D12CreateDevice\0");

    // .pdata entry @ 0x2400: function [0x1000..0x1040), unwind 0x2500
    buf[0x2400..0x2404].copy_from_slice(&0x1000u32.to_le_bytes());
    buf[0x2404..0x2408].copy_from_slice(&0x1040u32.to_le_bytes());
    buf[0x2408..0x240c].copy_from_slice(&0x2500u32.to_le_bytes());

    // Strings in .rdata
    let s = b"-dx12\0d3dcompiler_47.dll\0SOFTWARE\\ExampleGame\\Config\0ps_6_0\0UnrealEngine\0";
    buf[0x2600..0x2600 + s.len()].copy_from_slice(s);

    buf
}

#[test]
fn deep_pe_rich_pdata_isa_and_strings_parse_cleanly() {
    let pe = build_synthetic_pe64();
    let report = parse_pe_bytes(&pe).expect("parse synthetic PE64");
    assert_eq!(report.pe_format, "PE32+");
    assert_eq!(report.arch.as_deref(), Some("x86_64"));
    assert_eq!(report.pdata_function_count, 1);

    let rich = report.rich_header.expect("rich header");
    assert!(rich.checksum_valid);
    assert_eq!(rich.entries.len(), 1);
    assert!(rich.entries[0].tool.starts_with("VS2015-2022"));

    assert_eq!(report.imports.len(), 1);
    assert_eq!(report.imports[0].dll, "kernel32.dll");
    assert_eq!(report.imports[0].functions, vec!["VirtualProtect"]);

    assert_eq!(report.delay_imports.len(), 1);
    assert_eq!(report.delay_imports[0].dll, "d3d12.dll");
    assert_eq!(report.delay_imports[0].functions, vec!["D3D12CreateDevice"]);
    assert!(report.detected_layers.contains(&"d3d12".to_string()));
    assert!(report.api_hazards.iter().any(|h| h.code == "rwx-section"));
    assert!(report
        .api_hazards
        .iter()
        .any(|h| h.code == "writecopy-or-protected-memory"));

    let (off, sec) = resolve_rva(&pe, 0x1005).expect("resolve rva");
    assert_eq!(off, 0x1005);
    assert_eq!(sec, ".text");

    let func = resolve_pdata_function(&pe, 0x1010).expect("pdata function");
    assert_eq!(func.begin_rva, 0x1000);
    assert_eq!(func.end_rva, 0x1040);

    let isa = scan_pe_isa_hazards(&pe).expect("isa scan");
    assert_eq!(isa.cpuid_sites, 1);
    assert_eq!(isa.xgetbv_sites, 1);
    assert_eq!(isa.ud2_sites, 1);
    assert_eq!(isa.direct_syscall_sites, 1);
    assert_eq!(isa.isolated_int3_sites, 1);
    assert_eq!(isa.evex_avx512_candidates, 1);
    assert!(isa.flags.contains(&"avx512-evex-detected".to_string()));
    assert!(isa
        .flags
        .contains(&"direct-syscall-instructions".to_string()));

    let strs = scan_bytes_strings(&pe);
    assert!(strs.cli_flags.contains(&"-dx12".to_string()));
    assert!(strs
        .dynamic_dlls
        .contains(&"d3dcompiler_47.dll".to_string()));
    assert!(strs.shader_targets.contains(&"ps_6_0".to_string()));
    assert!(strs.engine_markers.contains(&"unreal-engine".to_string()));
}

#[test]
fn directory_graph_synthesis_and_module_scaffold_validate_with_catalog() {
    let tmp = std::env::temp_dir().join(format!("pc-analyze-dir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let game_dir = tmp.join("SampleGame");
    fs::create_dir_all(&game_dir).unwrap();
    fs::write(game_dir.join("Game.exe"), build_synthetic_pe64()).unwrap();
    fs::write(game_dir.join("libcef.dll"), b"not-a-pe").unwrap();
    fs::write(game_dir.join("WebHelper.exe"), b"stub").unwrap();
    fs::write(game_dir.join("steam_appid.txt"), b"123456\n").unwrap();

    let report = analyze_game_directory(&game_dir, None, true).expect("analyze dir");
    assert_eq!(report.steam_app_id.as_deref(), Some("123456"));
    assert_eq!(
        report
            .primary_exe
            .as_ref()
            .map(|n| n.relative_path.as_str()),
        Some("Game.exe")
    );
    assert!(report.graphics_apis.contains(&"d3d12".to_string()));
    assert!(report.engines.contains(&"cef-chromium".to_string()));
    assert!(report
        .helper_executables
        .contains(&"WebHelper.exe".to_string()));

    let synth = synthesize_porting_plan(&report, None, None);
    assert!(synth.dependencies.contains(&"vcredist-latest".to_string()));
    assert!(synth.dependencies.contains(&"base-fonts".to_string()));
    assert_eq!(
        synth.env.get("WINE_SIMULATE_WRITECOPY").map(String::as_str),
        Some("1")
    );
    assert!(synth
        .shim_candidates
        .iter()
        .any(|s| s.relative_exe == "WebHelper.exe"));
    assert!(synth.blockers.iter().any(|b| b.contains("avx512")));

    let modules_root = tmp.join("modules");
    let mod_dir = modules_root.join("sample-game");
    let created = write_module_scaffold(
        &mod_dir,
        Some("sample-game"),
        Some("Sample Game"),
        &report,
        &synth,
    )
    .unwrap();
    assert_eq!(created.len(), 2);
    let catalog = GameModuleCatalog::load(&modules_root).expect("scaffold validates");
    assert!(catalog
        .profile("sample-game", "windows", "default")
        .is_some());
    assert!(matches!(
        synth.recommended_backend,
        GraphicsBackend::Vkd3d
            | GraphicsBackend::D3dMetal
            | GraphicsBackend::Dxmt
            | GraphicsBackend::Auto
    ));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn wine_trace_parser_detects_missing_dll_rva_exception_child_and_hot_loop() {
    let mut log = String::from(
        "0024:trace:loaddll:build_module Loaded L\"C:\\\\app\\\\libcef.dll\" at 0000000010000000: native\n\
         0024:err:module:import_dll Library d3dx9_43.dll (which is needed by L\"C:\\\\app\\\\game.exe\") not found\n\
         0024:trace:seh:dispatch_exception code=80000003 flags=0 address=0x10001234\n\
         0024:trace:process:CreateProcessInternalW L\"C:\\\\app\\\\SocialClubHelper.exe --type=gpu\"\n",
    );
    for _ in 0..60 {
        log.push_str("0024:fixme:ntdll:NtQueryDirectoryObject stub loop\n");
    }
    let trace = parse_wine_trace_text(&log, &[]);
    assert_eq!(trace.missing_dlls.len(), 1);
    assert_eq!(trace.missing_dlls[0].dll, "d3dx9_43.dll");
    assert_eq!(trace.exceptions.len(), 1);
    assert_eq!(trace.exceptions[0].module.as_deref(), Some("libcef.dll"));
    assert_eq!(trace.exceptions[0].rva, Some(0x1234));
    assert_eq!(trace.child_processes.len(), 1);
    assert_eq!(trace.child_processes[0].exe, "SocialClubHelper.exe");
    assert_eq!(trace.hot_loops.len(), 1);
    assert!(trace.signals.contains(&"hot-loop-detected".to_string()));
    assert!(trace.signals.contains(&"breakpoint-int3-trap".to_string()));
    assert!(trace.signals.contains(&"missing-dll".to_string()));
}

#[test]
fn minidump_parser_resolves_fault_module_and_rva() {
    let mut dmp = vec![0u8; 0x400];
    dmp[0..4].copy_from_slice(b"MDMP");
    dmp[8..12].copy_from_slice(&3u32.to_le_bytes()); // 3 streams
    dmp[12..16].copy_from_slice(&0x20u32.to_le_bytes()); // dir_rva

    // Stream 0: SystemInfo (7) @ 0x80
    dmp[0x20..0x24].copy_from_slice(&7u32.to_le_bytes());
    dmp[0x24..0x28].copy_from_slice(&56u32.to_le_bytes());
    dmp[0x28..0x2c].copy_from_slice(&0x80u32.to_le_bytes());
    dmp[0x80..0x82].copy_from_slice(&9u16.to_le_bytes()); // x86_64
    dmp[0x88..0x8c].copy_from_slice(&10u32.to_le_bytes());
    dmp[0x8c..0x90].copy_from_slice(&0u32.to_le_bytes());
    dmp[0x90..0x94].copy_from_slice(&19045u32.to_le_bytes());

    // Stream 1: ModuleList (4) @ 0x100
    dmp[0x2c..0x30].copy_from_slice(&4u32.to_le_bytes());
    dmp[0x30..0x34].copy_from_slice(&112u32.to_le_bytes());
    dmp[0x34..0x38].copy_from_slice(&0x100u32.to_le_bytes());
    dmp[0x100..0x104].copy_from_slice(&1u32.to_le_bytes());
    dmp[0x104..0x10c].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
    dmp[0x10c..0x110].copy_from_slice(&0x0020_0000u32.to_le_bytes());
    dmp[0x118..0x11c].copy_from_slice(&0x200u32.to_le_bytes()); // name RVA

    // UTF-16LE name @ 0x200
    let name: Vec<u16> = r"C:\Games\Test\Game.exe".encode_utf16().collect();
    dmp[0x200..0x204].copy_from_slice(&((name.len() * 2) as u32).to_le_bytes());
    for (idx, u) in name.iter().enumerate() {
        dmp[0x204 + idx * 2..0x206 + idx * 2].copy_from_slice(&u.to_le_bytes());
    }

    // Stream 2: Exception (6) @ 0x300
    dmp[0x38..0x3c].copy_from_slice(&6u32.to_le_bytes());
    dmp[0x3c..0x40].copy_from_slice(&40u32.to_le_bytes());
    dmp[0x40..0x44].copy_from_slice(&0x300u32.to_le_bytes());
    dmp[0x300..0x304].copy_from_slice(&42u32.to_le_bytes()); // tid
    dmp[0x308..0x30c].copy_from_slice(&0xc000_0005u32.to_le_bytes()); // AV
    dmp[0x318..0x320].copy_from_slice(&0x1_4000_1234u64.to_le_bytes()); // addr

    let parsed = parse_minidump_bytes(&dmp, &[]).expect("parse mdmp");
    assert_eq!(parsed.arch.as_deref(), Some("x86_64"));
    assert_eq!(parsed.os_version.as_deref(), Some("10.0.19045"));
    assert_eq!(parsed.modules.len(), 1);
    assert_eq!(parsed.modules[0].name, "Game.exe");
    let exc = parsed.exception.expect("exception");
    assert_eq!(exc.code, "0xc0000005");
    assert_eq!(exc.code_name, "STATUS_ACCESS_VIOLATION");
    assert_eq!(exc.module.as_deref(), Some("Game.exe"));
    assert_eq!(exc.rva, Some(0x1234));
}
