use std::{fs, path::Path, process::Command};

fn discover(state: &Path, args: &[&str]) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_portcellar"))
        .args(["game", "discover"])
        .args(args)
        .env("PORTCELLAR_STATE_ROOT", state)
        .env_remove("PORTCELLAR_WINEPREFIX")
        .env_remove("PORTCELLAR_STEAM_EXE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["version"], 1);
    json
}

#[test]
fn discovers_distinct_sources_without_executing_or_writing_state() {
    let root = std::env::temp_dir().join(format!("pc-discovery-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let state = root.join("missing");
    assert_eq!(
        discover(&state, &[])["entries"].as_array().unwrap().len(),
        0
    );
    let folder = root.join("Demo café");
    fs::create_dir(&folder).unwrap();
    fs::write(
        folder.join("appmanifest_123.acf"),
        "\"appid\" \"123\"\n\"name\" \"Test Game\"\n",
    )
    .unwrap();
    fs::write(folder.join("appmanifest_456.acf"), "\"appid\" \"999\"\n").unwrap();
    fs::write(folder.join("fake.exe"), "invalid").unwrap();
    fs::write(folder.join("broken.lnk"), b"invalid").unwrap();
    let mut link = [0u8; 76];
    link[..20].copy_from_slice(&[
        76, 0, 0, 0, 1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70,
    ]);
    fs::write(folder.join("Demo.LNK"), link).unwrap();
    let pe = windows_executable();
    fs::write(folder.join("Launch.EXE"), pe).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, folder.join("loop")).unwrap();
        std::os::unix::fs::symlink(folder.join("Launch.EXE"), root.join("alias.exe")).unwrap();
    }
    let args = ["--root", root.to_str().unwrap()];
    let result = discover(&state, &args);
    assert_eq!(result, discover(&state, &args));
    let rows = result["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (kind, title) in [
        ("steam", "Test Game"),
        ("shortcut", "Demo"),
        ("executable", "Launch"),
    ] {
        assert!(rows
            .iter()
            .any(|row| row["kind"] == kind && row["name"] == title));
    }
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
    let profiles = discover(&state, &["--modules", modules.to_str().unwrap()]);
    let profiles = profiles["entries"].as_array().unwrap();
    assert!(!profiles.is_empty());
    assert!(profiles.iter().all(|row| row["kind"] == "profile"));
    assert!(!state.exists());
    fs::remove_dir_all(root).unwrap();
}

fn windows_executable() -> [u8; 512] {
    let mut pe = [0u8; 512];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 128;
    pe[128..134].copy_from_slice(b"PE\0\0\x4c\x01");
    pe[148] = 224;
    pe[150] = 2;
    pe[152..154].copy_from_slice(&[11, 1]);
    pe
}

#[test]
fn windows_steam_is_separate_from_games_and_needs_no_managed_installation() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("pc-stores-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    assert!(discover(&root, &[])["windows_steam"].is_null());
    let client = root.join("prefixes/test/drive_c/Program Files (x86)/Steam/Steam.exe");
    fs::create_dir_all(client.parent().unwrap()).unwrap();
    fs::write(&client, "invalid").unwrap();
    assert!(discover(&root, &[])["windows_steam"].is_null());
    fs::write(&client, windows_executable()).unwrap();
    let second = root.join("prefixes/other/drive_c/Steam/steam.exe");
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    fs::write(&second, windows_executable()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("prefixes/test"), root.join("prefixes/link")).unwrap();
    let result = discover(&root, &[]);
    assert_eq!(result["entries"], serde_json::json!([]));
    assert_eq!(result["windows_steam"], serde_json::json!([second, client]));
    assert!(discover(&root, &["--root", root.to_str().unwrap()])["windows_steam"].is_null());
    assert!(!root.join("installations").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn skip_linked_leaves_containers_on_other_drives_unread() {
    let root = std::env::temp_dir().join(format!("pc-linked-{}", std::process::id()));
    let game = root.join("drive/PortCellar/game");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(".portcellar-installation.toml"), "bad").unwrap();
    let state = root.join("state");
    fs::create_dir_all(state.join("installations")).unwrap();
    std::os::unix::fs::symlink(&game, state.join("installations/game")).unwrap();
    assert_eq!(discover(&state, &[])["skipped"], 1);
    assert_eq!(discover(&state, &["--skip-linked"])["skipped"], 0);
    fs::remove_dir_all(root).unwrap();
}
