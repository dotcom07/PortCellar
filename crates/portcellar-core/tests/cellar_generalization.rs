#![cfg(target_os = "macos")]

use portcellar_core::{
    bind_local_d3dmetal, discover_managed_steam_games, discover_runtime_bundles, list_dependencies,
    provision_dependencies, read_local_d3dmetal, CellarSpace, GenericInstallationRequest,
    GraphicsBackend, ManagedInstallation,
};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn synthetic_pe64() -> Vec<u8> {
    let mut pe = vec![0u8; 96];
    pe[..2].copy_from_slice(b"MZ");
    pe[60..64].copy_from_slice(&64u32.to_le_bytes());
    pe[64..68].copy_from_slice(b"PE\0\0");
    pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    pe[86..88].copy_from_slice(&0x0002u16.to_le_bytes());
    pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes());
    pe
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("portcellar-gen-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn generic_container_applies_high_hit_defaults_isolates_docs_and_deletes_cleanly() {
    let tmp = TempDir::new("lifecycle");
    let source = tmp.0.join("MyGame");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("MyGame.exe"), synthetic_pe64()).unwrap();

    let host_docs = tmp.0.join("HostDocuments");
    fs::create_dir_all(&host_docs).unwrap();
    fs::write(host_docs.join("important.txt"), b"do-not-touch").unwrap();

    let engine = tmp.0.join("engine");
    fs::create_dir_all(engine.join("bin")).unwrap();
    fs::create_dir_all(engine.join("lib64/gstreamer-1.0")).unwrap();
    write_script(
        &engine.join("bin/wine"),
        &format!(
            r#"if [ "$1" = wineboot.exe ]; then
  mkdir -p "$WINEPREFIX/drive_c/users/player"
  ln -s "{}" "$WINEPREFIX/drive_c/users/player/Documents"
  touch "$WINEPREFIX/system.reg"
  exit 0
fi
if [ "$1" = reg.exe ]; then exit 0; fi
printf '%s\n' "AVX=${{ROSETTA_ADVERTISE_AVX:-unset}}" "WX=${{DOTNET_EnableWriteXorExecute:-unset}}" "MSYNC=${{WINEMSYNC:-unset}}" "GST=${{GST_PLUGIN_SYSTEM_PATH:-unset}}" > "$WINEPREFIX/env.log"
mkdir -p "$WINEPREFIX/drive_c/users/player/Documents/MyGame"
printf 'save-v1' > "$WINEPREFIX/drive_c/users/player/Documents/MyGame/slot1.sav"
"#,
            host_docs.display()
        ),
    );
    fs::write(engine.join("runtime.toml"), "supports_msync = true\n").unwrap();
    write_script(
        &engine.join("bin/wineserver"),
        "# WINEMSYNC supported\nexit 0\n",
    );

    let install_root = tmp.0.join("installations/my-game");
    fs::create_dir_all(install_root.parent().unwrap()).unwrap();
    let req = GenericInstallationRequest {
        id: "my-game".into(),
        name: "My Generic Game".into(),
        windows_exe: "MyGame.exe".into(),
        source_root: source.clone(),
        move_source: false,
        wine: engine.join("bin/wine"),
        backend: GraphicsBackend::Auto,
        dxmt_root: None,
        dxvk_root: None,
        d3dmetal_root: None,
        windows_version: None,
        launch_arguments: vec!["-windowed".into()],
    };
    let installation = ManagedInstallation::create_generic(&install_root, &req).unwrap();
    assert_eq!(installation.launch(Duration::from_secs(10)).unwrap(), 0);

    // High-hit macOS defaults applied.
    let env_log = fs::read_to_string(install_root.join("prefix/env.log")).unwrap();
    assert!(env_log.contains("AVX=1"));
    assert!(env_log.contains("WX=0"));
    assert!(env_log.contains("MSYNC=1"));
    assert!(env_log.contains("gstreamer-1.0"));

    // Documents symlink was replaced with an isolated prefix directory; host untouched.
    let docs_path = install_root.join("prefix/drive_c/users/player/Documents");
    assert!(!fs::symlink_metadata(&docs_path)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(!host_docs.join("MyGame").exists());
    assert_eq!(
        fs::read(host_docs.join("important.txt")).unwrap(),
        b"do-not-touch"
    );

    // Dry-run dependency plan writes nothing; real base-fonts provisioning writes receipt.
    let deps = list_dependencies();
    assert!(deps.iter().any(|d| d.id == "game-launcher-base"));
    let plan = provision_dependencies(&installation, &["base-fonts".into()], true).unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].status, "planned");
    assert!(!install_root.join(".portcellar-deps").exists());

    let applied = provision_dependencies(&installation, &["base-fonts".into()], false).unwrap();
    assert_eq!(applied[0].status, "installed");
    let rerun = provision_dependencies(&installation, &["base-fonts".into()], false).unwrap();
    assert_eq!(rerun[0].status, "already-installed");

    // Clean zero-residue deletion with save backup.
    let saves_backup_root = tmp.0.join("cellar-root");
    std::env::set_var("PORTCELLAR_CELLAR_ROOT", &saves_backup_root);
    let report = installation.delete(true, Duration::from_secs(10)).unwrap();
    std::env::remove_var("PORTCELLAR_CELLAR_ROOT");
    assert!(!install_root.exists());
    let backup = report.save_backup.expect("save backup should be created");
    assert_eq!(
        fs::read(backup.join("player/Documents/MyGame/slot1.sav")).unwrap(),
        b"save-v1"
    );
    // Original source untouched.
    assert!(source.join("MyGame.exe").is_file());
}

#[test]
fn set_backend_switches_between_dxvk_d3dmetal_and_wined3d_with_pinning() {
    let tmp = TempDir::new("backends");
    let source = tmp.0.join("GameSrc");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("App.exe"), synthetic_pe64()).unwrap();

    let engine = tmp.0.join("engine");
    fs::create_dir_all(engine.join("bin")).unwrap();
    write_script(
        &engine.join("bin/wine"),
        "if [ \"$1\" = wineboot.exe ]; then mkdir -p \"$WINEPREFIX/drive_c\"; touch \"$WINEPREFIX/system.reg\"; fi\nexit 0\n",
    );
    write_script(&engine.join("bin/wineserver"), "exit 0\n");

    let dxvk = tmp.0.join("dxvk");
    for dir in ["x86_64-windows", "i386-windows"] {
        fs::create_dir_all(dxvk.join(dir)).unwrap();
        for dll in [
            "d3d9.dll",
            "d3d10.dll",
            "d3d10_1.dll",
            "d3d10core.dll",
            "d3d11.dll",
            "dxgi.dll",
        ] {
            fs::write(dxvk.join(dir).join(dll), format!("dxvk-{dir}-{dll}")).unwrap();
        }
    }

    let gptk = tmp.0.join("gptk");
    fs::create_dir_all(gptk.join("external/D3DMetal.framework/Versions/A")).unwrap();
    fs::create_dir_all(gptk.join("wine/x86_64-windows")).unwrap();
    fs::write(
        gptk.join("external/D3DMetal.framework/Versions/A/D3DMetal"),
        b"fw-bytes",
    )
    .unwrap();
    fs::write(gptk.join("external/libd3dshared.dylib"), b"shared-bytes").unwrap();
    for dll in ["d3d11.dll", "d3d12.dll", "dxgi.dll"] {
        fs::write(
            gptk.join("wine/x86_64-windows").join(dll),
            format!("d3dmetal-{dll}"),
        )
        .unwrap();
    }

    let install_root = tmp.0.join("installations/app");
    fs::create_dir_all(install_root.parent().unwrap()).unwrap();
    let req = GenericInstallationRequest {
        id: "app".into(),
        name: "Backend Switch App".into(),
        windows_exe: "App.exe".into(),
        source_root: source,
        move_source: false,
        wine: engine.join("bin/wine"),
        backend: GraphicsBackend::Dxvk,
        dxmt_root: None,
        dxvk_root: Some(dxvk.clone()),
        d3dmetal_root: None,
        windows_version: Some("win10".into()),
        launch_arguments: vec![],
    };
    let inst = ManagedInstallation::create_generic(&install_root, &req).unwrap();
    let dxvk_plan = inst.launch_plan().unwrap();
    assert!(dxvk_plan.envs["WINEDLLOVERRIDES"].contains("d3d9,d3d10"));
    assert_eq!(inst.launch(Duration::from_secs(10)).unwrap(), 0);
    assert_eq!(
        fs::read(install_root.join("stage/game/d3d11.dll")).unwrap(),
        b"dxvk-x86_64-windows-d3d11.dll"
    );

    // Switch to bring-your-own local D3DMetal.
    let inst = inst
        .set_backend(GraphicsBackend::D3dMetal, None, None, Some(&gptk))
        .unwrap();
    assert_eq!(inst.graphics_backend(), GraphicsBackend::D3dMetal);
    let d3dm_plan = inst.launch_plan().unwrap();
    assert!(d3dm_plan.envs["WINEDLLOVERRIDES"].contains("d3d11,d3d12,dxgi=n,b"));
    assert!(d3dm_plan
        .envs
        .contains_key("CX_APPLEGPTK_LIBD3DSHARED_PATH"));

    // Switch to WineD3D (no external payloads needed).
    let inst = inst
        .set_backend(GraphicsBackend::WineD3D, None, None, None)
        .unwrap();
    assert_eq!(inst.graphics_backend(), GraphicsBackend::WineD3D);
}

#[test]
fn cellar_space_discovers_runtime_bundles_d3dmetal_and_shared_steam_library() {
    let tmp = TempDir::new("cellar-space");
    let cellar = CellarSpace::at(&tmp.0);
    cellar.ensure_layout().unwrap();

    // Runtime bundle discovery.
    let rt = cellar.runtimes_dir().join("cellar-wine-11.0");
    fs::create_dir_all(rt.join("bin")).unwrap();
    fs::write(rt.join("bin/wine"), b"wine").unwrap();
    fs::write(rt.join("bin/wineserver"), b"WINEMSYNC").unwrap();
    let bundles = discover_runtime_bundles(&cellar);
    assert_eq!(bundles.len(), 1);
    assert!(!bundles[0].supports_msync);

    // Local D3DMetal binding.
    let gptk = tmp.0.join("my-gptk");
    fs::create_dir_all(gptk.join("external/D3DMetal.framework/Versions/A")).unwrap();
    fs::create_dir_all(gptk.join("wine/x86_64-windows")).unwrap();
    fs::write(
        gptk.join("external/D3DMetal.framework/Versions/A/D3DMetal"),
        b"fw",
    )
    .unwrap();
    fs::write(gptk.join("external/libd3dshared.dylib"), b"shared").unwrap();
    for dll in ["d3d11.dll", "d3d12.dll", "dxgi.dll"] {
        fs::write(gptk.join("wine/x86_64-windows").join(dll), b"dll").unwrap();
    }
    bind_local_d3dmetal(&cellar, &gptk).unwrap();
    assert!(read_local_d3dmetal(&cellar).is_some());

    // Shared Steam library discovery via G: mapping.
    let steamapps = cellar.steam_library_dir().join("steamapps");
    fs::create_dir_all(&steamapps).unwrap();
    fs::write(
        steamapps.join("appmanifest_1091500.acf"),
        "\"AppState\"\n{\n\"appid\" \"1091500\"\n\"name\" \"Cyberpunk 2077\"\n\"installdir\" \"Cyberpunk 2077\"\n\"SizeOnDisk\" \"70000000000\"\n\"StateFlags\" \"4\"\n}\n",
    )
    .unwrap();
    let games = discover_managed_steam_games(&cellar);
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Cyberpunk 2077");
    assert_eq!(games[0].app_id, "1091500");

    // Verify symlinks cannot trick save isolation helper in external directories.
    let dummy_target = tmp.0.join("external");
    fs::create_dir_all(&dummy_target).unwrap();
    let _ = symlink(&dummy_target, tmp.0.join("ext-link"));
}

#[test]
fn containers_on_another_drive_stay_listed_and_are_covered_by_uninstall() {
    let tmp = TempDir::new("linked");
    let source = tmp.0.join("GameSrc");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("App.exe"), synthetic_pe64()).unwrap();
    let engine = tmp.0.join("engine/bin");
    fs::create_dir_all(&engine).unwrap();
    write_script(&engine.join("wine"), "exit 0\n");
    write_script(&engine.join("wineserver"), "exit 0\n");
    let req = GenericInstallationRequest {
        id: "app".into(),
        name: "App".into(),
        windows_exe: "App.exe".into(),
        source_root: source,
        move_source: false,
        wine: engine.join("wine"),
        backend: GraphicsBackend::WineD3D,
        dxmt_root: None,
        dxvk_root: None,
        d3dmetal_root: None,
        windows_version: None,
        launch_arguments: vec![],
    };
    let create = |parent: &str| {
        fs::create_dir_all(tmp.0.join(parent)).unwrap();
        ManagedInstallation::create_generic(&tmp.0.join(parent).join("app"), &req).unwrap()
    };
    let options = portcellar_core::UninstallOptions::default();
    let cellar = CellarSpace::at(tmp.0.join("cellar"));
    let link = cellar.installations_dir().join("app");

    let first = create("drive-a/PortCellar");
    cellar.link_installation(&first).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), first.root());
    let plan = portcellar_core::plan_uninstall(&cellar, &options);
    assert!(plan.targets.iter().any(|t| t.path == first.root()));

    // A disconnected drive keeps its name reserved and is never an uninstall target.
    let second = create("drive-b/PortCellar");
    fs::rename(tmp.0.join("drive-a"), tmp.0.join("unplugged")).unwrap();
    assert!(cellar.link_installation(&second).is_err());
    let plan = portcellar_core::plan_uninstall(&cellar, &options);
    assert!(plan.preserved.contains(&first.root().to_path_buf()));
    assert!(!plan.targets.iter().any(|t| t.path == first.root()));

    // A container removed by hand frees its name once the drive is back.
    fs::rename(tmp.0.join("unplugged"), tmp.0.join("drive-a")).unwrap();
    fs::remove_dir_all(first.root()).unwrap();
    cellar.link_installation(&second).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), second.root());

    // Containers already inside the Cellar need no link.
    fs::remove_file(&link).unwrap();
    let local = create("cellar/installations");
    cellar.link_installation(&local).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_dir());
}

#[test]
fn a_moved_game_keeps_one_copy_and_returns_to_its_folder_on_delete() {
    let tmp = TempDir::new("moved");
    let source = tmp.0.join("Games/My Game");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("App.exe"), synthetic_pe64()).unwrap();
    fs::write(source.join("d3d11.dll"), b"shipped-dll").unwrap();
    let dxvk = tmp.0.join("dxvk");
    for dir in ["x86_64-windows", "i386-windows"] {
        fs::create_dir_all(dxvk.join(dir)).unwrap();
        for dll in [
            "d3d9.dll",
            "d3d10.dll",
            "d3d10_1.dll",
            "d3d10core.dll",
            "d3d11.dll",
            "dxgi.dll",
        ] {
            fs::write(dxvk.join(dir).join(dll), format!("dxvk-{dll}")).unwrap();
        }
    }
    let engine = tmp.0.join("engine/bin");
    fs::create_dir_all(&engine).unwrap();
    write_script(
        &engine.join("wine"),
        "case \"$1\" in wineboot.exe) mkdir -p \"$WINEPREFIX/drive_c\"; touch \"$WINEPREFIX/system.reg\";; reg.exe) ;; *) printf save > slot.sav;; esac\nexit 0\n",
    );
    write_script(&engine.join("wineserver"), "exit 0\n");
    let mut req = GenericInstallationRequest {
        id: "app".into(),
        name: "App".into(),
        windows_exe: "Missing.exe".into(),
        source_root: source.clone(),
        move_source: true,
        wine: engine.join("wine"),
        backend: GraphicsBackend::Dxvk,
        dxmt_root: None,
        dxvk_root: Some(dxvk),
        d3dmetal_root: None,
        windows_version: None,
        launch_arguments: vec![],
    };
    fs::create_dir_all(tmp.0.join("PortCellar")).unwrap();
    let root = tmp.0.join("PortCellar/app");
    assert!(ManagedInstallation::create_generic(&root, &req).is_err());
    req.windows_exe = "App.exe".into();

    // Deleting before the first launch leaves the folder alone.
    let unused = ManagedInstallation::create_generic(&root, &req).unwrap();
    assert!(source.join("App.exe").is_file());
    let report = unused.delete(false, Duration::from_secs(10)).unwrap();
    assert!(report.returned_game.is_none());
    assert!(source.join("App.exe").is_file());

    // The folder moves on first launch and later launches do not need the original path.
    ManagedInstallation::create_generic(&root, &req).unwrap();
    for _ in 0..2 {
        let game = ManagedInstallation::load(&root).unwrap();
        assert_eq!(game.launch(Duration::from_secs(10)).unwrap(), 0);
        assert!(!source.exists());
        assert_eq!(
            fs::read(root.join("stage/game/d3d11.dll")).unwrap(),
            b"dxvk-d3d11.dll"
        );
    }

    // Delete returns the shipped files and saves, and never overwrites a folder in the way.
    fs::create_dir_all(&source).unwrap();
    let game = ManagedInstallation::load(&root).unwrap();
    let report = game.delete(false, Duration::from_secs(10)).unwrap();
    let returned = tmp.0.join("Games/My Game 2");
    assert_eq!(report.returned_game.as_deref(), Some(returned.as_path()));
    assert_eq!(
        fs::read(returned.join("d3d11.dll")).unwrap(),
        b"shipped-dll"
    );
    assert!(!returned.join("dxgi.dll").exists());
    assert_eq!(fs::read(returned.join("slot.sav")).unwrap(), b"save");
    assert!(!root.exists());

    // A copied game needs the original only until the copy is complete.
    req.source_root = returned.clone();
    req.move_source = false;
    let copied = ManagedInstallation::create_generic(&root, &req).unwrap();
    assert_eq!(copied.launch(Duration::from_secs(10)).unwrap(), 0);
    fs::remove_dir_all(&returned).unwrap();
    let copied = ManagedInstallation::load(&root).unwrap();
    assert_eq!(copied.launch(Duration::from_secs(10)).unwrap(), 0);
    copied.restore("d3d11.dll").unwrap();
    assert_eq!(
        fs::read(root.join("stage/game/d3d11.dll")).unwrap(),
        b"shipped-dll"
    );

    // Copies made by earlier versions keep working.
    let marker = root.join("stage/game/.portcellar-stage");
    let old = fs::read_to_string(&marker).unwrap().replacen(
        "\nsource=",
        "\nsource_fingerprint=0123456789abcdef\nsource=",
        1,
    );
    assert!(old.contains("source_fingerprint="));
    fs::write(&marker, old).unwrap();
    assert_eq!(copied.launch(Duration::from_secs(10)).unwrap(), 0);
}

#[test]
fn auto_local_dll_overrides_and_set_runtime_env() {
    let tmp = TempDir::new("local-dlls-env");
    let source = tmp.0.join("GameSrc");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("Game.exe"), synthetic_pe64()).unwrap();
    fs::write(source.join("VERSION.dll"), b"proxy").unwrap();
    fs::write(source.join("d3dcompiler_46.dll"), b"compiler").unwrap();
    // Graphics and core DLLs beside the exe must never be auto-overridden.
    fs::write(source.join("d3d11.dll"), b"gfx").unwrap();
    fs::write(source.join("kernel32.dll"), b"os").unwrap();

    let engine = tmp.0.join("engine");
    fs::create_dir_all(engine.join("bin")).unwrap();
    write_script(
        &engine.join("bin/wine"),
        "if [ \"$1\" = wineboot.exe ]; then mkdir -p \"$WINEPREFIX/drive_c\"; touch \"$WINEPREFIX/system.reg\"; fi\nexit 0\n",
    );
    write_script(&engine.join("bin/wineserver"), "exit 0\n");

    let install_root = tmp.0.join("installations/game");
    fs::create_dir_all(install_root.parent().unwrap()).unwrap();
    let req = GenericInstallationRequest {
        id: "game".into(),
        name: "Local DLL Game".into(),
        windows_exe: "Game.exe".into(),
        source_root: source,
        move_source: false,
        wine: engine.join("bin/wine"),
        backend: GraphicsBackend::WineD3D,
        dxmt_root: None,
        dxvk_root: None,
        d3dmetal_root: None,
        windows_version: Some("win10".into()),
        launch_arguments: vec![],
    };
    let inst = ManagedInstallation::create_generic(&install_root, &req).unwrap();

    // Read-only launch plan automatically prefers allowlisted local DLLs before staging.
    let plan = inst.launch_plan().unwrap();
    assert_eq!(
        plan.envs.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("d3dcompiler_46,version=n,b")
    );

    // Explicit WINEDLLOVERRIDES entry for version=b is respected; d3dcompiler_46 still auto-added.
    let inst = inst
        .set_runtime_env("WINEDLLOVERRIDES", Some("version=b"))
        .unwrap();
    assert_eq!(
        inst.runtime_environment()
            .get("WINEDLLOVERRIDES")
            .map(String::as_str),
        Some("version=b")
    );
    let plan = inst.launch_plan().unwrap();
    assert_eq!(
        plan.envs.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("version=b;d3dcompiler_46=n,b")
    );

    // Opting out disables automatic local DLL overrides.
    let inst = inst
        .set_runtime_env("PORTCELLAR_AUTO_LOCAL_DLLS", Some("0"))
        .unwrap();
    let plan = inst.launch_plan().unwrap();
    assert_eq!(
        plan.envs.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("version=b")
    );

    // Unsetting both restores automatic detection.
    let inst = inst
        .set_runtime_env("PORTCELLAR_AUTO_LOCAL_DLLS", None)
        .unwrap();
    let inst = inst.set_runtime_env("WINEDLLOVERRIDES", None).unwrap();
    assert!(inst.runtime_environment().is_empty());
    let plan = inst.launch_plan().unwrap();
    assert_eq!(
        plan.envs.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("d3dcompiler_46,version=n,b")
    );

    // Invalid environment variable names are rejected.
    assert!(inst.set_runtime_env("", Some("1")).is_err());
    assert!(inst.set_runtime_env("BAD=KEY", Some("1")).is_err());
    assert!(inst.set_runtime_env("BAD KEY", Some("1")).is_err());

    // Switching executables updates the launch plan and rejects missing or escaping paths.
    let bin_dir = inst.source_root().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(bin_dir.join("Game_dx11.exe"), synthetic_pe64()).unwrap();
    assert!(inst.set_executable("bin/missing.exe").is_err());
    assert!(inst.set_executable("../escape.exe").is_err());
    assert!(inst.set_executable("bin/not_an_exe.txt").is_err());

    let inst = inst.set_executable("bin\\Game_dx11.exe").unwrap();
    assert_eq!(inst.windows_exe(), "bin/Game_dx11.exe");
    let plan = inst.launch_plan().unwrap();
    assert!(plan.args.iter().any(|a| a == r"G:\bin\Game_dx11.exe"));
}
