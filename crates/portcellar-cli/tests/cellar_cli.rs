#![cfg(target_os = "macos")]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_portcellar")
}

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("portcellar-cli-{label}-{}", std::process::id()));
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
fn read_only_catalog_launcher_runtime_and_deps_commands_output_valid_json() {
    let tmp = TempDir::new("readonly");
    for args in [
        &["deps", "list", "--json"][..],
        &["launcher", "status", "--json"][..],
        &["runtime", "list", "--json"][..],
        &["steam", "games", "--json"][..],
        &["gog", "inspect", "--json"][..],
    ] {
        let out = Command::new(cli_bin())
            .args(args)
            .env("PORTCELLAR_STATE_ROOT", &tmp.0)
            .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "command {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let _: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    }
    // Read-only queries must not create directories.
    assert!(!tmp.0.join("stores").exists());
    assert!(!tmp.0.join("runtimes").exists());
}

#[test]
fn cli_generic_create_provision_set_backend_and_clean_delete() {
    let tmp = TempDir::new("generic");
    let source = tmp.0.join("MyApp");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("App.exe"), b"MZstub").unwrap();
    let engine = tmp.0.join("engine/bin");
    fs::create_dir_all(&engine).unwrap();
    write_script(
        &engine.join("wine"),
        "if [ \"$1\" = wineboot.exe ]; then mkdir -p \"$WINEPREFIX/drive_c\"; touch \"$WINEPREFIX/system.reg\"; fi\nexit 0\n",
    );
    write_script(&engine.join("wineserver"), "exit 0\n");

    let inst_root = tmp.0.join("installations/my-app");
    fs::create_dir_all(inst_root.parent().unwrap()).unwrap();

    let status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "create-generic",
            "--root",
            inst_root.to_str().unwrap(),
            "--id",
            "my-app",
            "--name",
            "My App",
            "--exe",
            "App.exe",
            "--source-root",
            source.to_str().unwrap(),
            "--wine",
            engine.join("wine").to_str().unwrap(),
            "--backend",
            "auto",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    // Provision dry-run succeeds without creating prefix or receipts.
    let status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "provision",
            "--root",
            inst_root.to_str().unwrap(),
            "--dep",
            "game-launcher-base",
            "--dry-run",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!inst_root.join(".portcellar-deps").exists());

    // Switching backend to WineD3D succeeds.
    let status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-backend",
            "--root",
            inst_root.to_str().unwrap(),
            "--backend",
            "wined3d",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    // Delete requires --confirm.
    let no_confirm = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "delete",
            "--root",
            inst_root.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(!no_confirm.success());
    assert!(inst_root.exists());

    // Delete with --confirm removes installation cleanly.
    let confirmed = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "delete",
            "--root",
            inst_root.to_str().unwrap(),
            "--backup-saves",
            "--confirm",
        ])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .status()
        .unwrap();
    assert!(confirmed.success());
    assert!(!inst_root.exists());
    assert!(source.join("App.exe").is_file());
}
