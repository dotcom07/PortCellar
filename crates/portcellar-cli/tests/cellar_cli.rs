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
        &["compat", "stats", "--json"][..],
        &["compat", "lookup", "--steam", "292030", "--json"][..],
        &["compat", "search", "witcher", "--json"][..],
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
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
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

    // Compatibility-driven provisioning dry-run maps umu-protonfixes verbs without mutating state.
    let compat_prov = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "provision-compat",
            "--root",
            inst_root.to_str().unwrap(),
            "--steam",
            "10220",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(compat_prov.status.success());
    assert!(String::from_utf8_lossy(&compat_prov.stdout).contains("base-fonts"));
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

    // Setting and unsetting per-installation environment and DLL overrides.
    let status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-env",
            "--root",
            inst_root.to_str().unwrap(),
            "--key",
            "PORTCELLAR_TEST_FLAG",
            "--value",
            "1",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-dll-overrides",
            "--root",
            inst_root.to_str().unwrap(),
            "--value",
            "dinput8=n,b",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let plan_out = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "plan",
            "--root",
            inst_root.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(plan_out.status.success());
    let plan_text = String::from_utf8_lossy(&plan_out.stdout);
    assert!(plan_text.contains("PORTCELLAR_TEST_FLAG=1"));
    assert!(plan_text.contains("WINEDLLOVERRIDES='dinput8=n,b'"));

    // Reject conflicting --value and --unset.
    let conflict = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-dll-overrides",
            "--root",
            inst_root.to_str().unwrap(),
            "--value",
            "dinput8=n,b",
            "--unset",
        ])
        .status()
        .unwrap();
    assert!(!conflict.success());

    let unset_status = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-dll-overrides",
            "--root",
            inst_root.to_str().unwrap(),
            "--unset",
        ])
        .status()
        .unwrap();
    assert!(unset_status.success());

    let unset_env = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-env",
            "--root",
            inst_root.to_str().unwrap(),
            "--key",
            "PORTCELLAR_TEST_FLAG",
            "--unset",
        ])
        .status()
        .unwrap();
    assert!(unset_env.success());

    // Switching executables and reading installation info as JSON.
    fs::create_dir_all(source.join("bin")).unwrap();
    fs::write(source.join("bin/AltGame.exe"), b"MZ").unwrap();
    let set_exe = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "set-exe",
            "--root",
            inst_root.to_str().unwrap(),
            "--exe",
            "bin/AltGame.exe",
        ])
        .status()
        .unwrap();
    assert!(set_exe.success());

    let info_out = Command::new(cli_bin())
        .args([
            "game",
            "installation",
            "info",
            "--root",
            inst_root.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(info_out.status.success());
    let info_json: serde_json::Value = serde_json::from_slice(&info_out.stdout).unwrap();
    assert_eq!(info_json["windows_exe"], "bin/AltGame.exe");
    assert_eq!(info_json["id"], "my-app");

    // External Steam library drive add/list/remove round-trip.
    let ext_lib = tmp.0.join("ext-steam");
    fs::create_dir_all(&ext_lib).unwrap();
    let add_lib = Command::new(cli_bin())
        .args(["steam", "add-library", "--path", ext_lib.to_str().unwrap()])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .status()
        .unwrap();
    assert!(add_lib.success());

    let list_lib = Command::new(cli_bin())
        .args(["steam", "libraries", "--json"])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .output()
        .unwrap();
    assert!(list_lib.status.success());
    let drives: serde_json::Value = serde_json::from_slice(&list_lib.stdout).unwrap();
    assert_eq!(drives.as_array().unwrap().len(), 1);
    assert_eq!(drives[0]["drive"], "E");
    assert_eq!(drives[0]["mounted"], true);

    let rm_lib = Command::new(cli_bin())
        .args(["steam", "remove-library", "--drive", "E"])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .status()
        .unwrap();
    assert!(rm_lib.success());
    assert!(ext_lib.join("steamapps").is_dir());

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

#[test]
fn runtime_setup_graphics_dry_run_and_app_bundled_discovery() {
    let tmp = TempDir::new("rt-gfx");

    // Dry-run outputs valid JSON plan without creating cellar/runtimes.
    let full_plan = Command::new(cli_bin())
        .args(["runtime", "setup", "--dry-run", "--json"])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .output()
        .unwrap();
    assert!(full_plan.status.success());
    let full_items: serde_json::Value = serde_json::from_slice(&full_plan.stdout).unwrap();
    assert_eq!(full_items.as_array().unwrap().len(), 1);
    assert_eq!(full_items[0]["id"], "cellar-wine-11.0-cx26");
    assert!(!tmp.0.join("runtimes").exists());

    let plan = Command::new(cli_bin())
        .args(["runtime", "setup-graphics", "--dry-run", "--json"])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .output()
        .unwrap();
    assert!(plan.status.success());
    let items: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert!(!tmp.0.join("runtimes").exists());

    // App-bundled Contents/SharedSupport/Runtime layout is discovered automatically.
    let app_rt = tmp.0.join("PortCellar.app/Contents/SharedSupport/Runtime");
    fs::create_dir_all(app_rt.join("dxvk/x86_64-windows")).unwrap();
    fs::create_dir_all(app_rt.join("dxvk/i386-windows")).unwrap();
    fs::write(app_rt.join("dxvk/x86_64-windows/d3d11.dll"), b"stub").unwrap();
    fs::write(app_rt.join("dxvk/i386-windows/d3d11.dll"), b"stub").unwrap();

    let list = Command::new(cli_bin())
        .args(["runtime", "list", "--json"])
        .env("PORTCELLAR_CELLAR_ROOT", &tmp.0)
        .env("PORTCELLAR_APP_RUNTIME_ROOT", &app_rt)
        .output()
        .unwrap();
    assert!(list.status.success());
    let body: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert!(body["graphics"]["dxvk_root"].as_str().is_some());
    assert!(body["graphics"]["app_bundled_runtime"].as_str().is_some());
}

#[test]
fn ubisoft_recipe_embedded_json_file_parses_strictly() {
    let recipe_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components/ubisoft-connect/recipe.toml");
    let raw = fs::read_to_string(&recipe_path).unwrap();
    let (_, after_open) = raw
        .split_once("content = \"\"\"\n")
        .expect("triple-quoted JSON content in ubisoft recipe");
    let (body, _) = after_open
        .split_once("\n\"\"\"")
        .expect("closing triple quotes in ubisoft recipe");
    // Unescape TOML basic-string backslash escapes (`\\` -> `\`) to verify emitted JSON.
    let emitted = body.replace("\\\\", "\\");
    let parsed: serde_json::Value = serde_json::from_str(&emitted)
        .unwrap_or_else(|e| panic!("invalid JSON in ubisoft recipe: {e}\nemitted={emitted:?}"));
    assert_eq!(parsed["file_format_version"], "1.0.0");
    assert_eq!(parsed["ICD"]["library_path"], ".\\vk_swiftshader.dll");
}
