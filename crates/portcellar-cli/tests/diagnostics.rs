#![cfg(unix)]

use std::{fs, process::Command};

#[test]
fn system_diagnostics_do_not_select_a_game_and_legacy_commands_keep_their_prefix() {
    let root = std::env::temp_dir().join(format!("portcellar-diagnostics-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let prefixes = root.join("prefixes");
    let first = prefixes.join("a-client");
    let legacy = prefixes.join("isaac-steam");
    let add_client = |prefix: &std::path::Path| {
        let steam = prefix.join("drive_c/Steam");
        fs::create_dir_all(&steam).unwrap();
        fs::write(steam.join("steam.exe"), b"fixture").unwrap();
    };
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_portcellar"));
        command
            .current_dir(&root)
            .env("HOME", &root)
            .env("PORTCELLAR_STATE_ROOT", &root)
            .env("PORTCELLAR_WINE", "/usr/bin/true")
            .env_remove("PORTCELLAR_WINEPREFIX")
            .env_remove("PORTCELLAR_STEAM_EXE");
        command
    };
    add_client(&first);
    for name in ["doctor", "engines"] {
        let output = command().arg(name).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(first.to_str().unwrap()));
        assert!(!text.to_lowercase().contains("isaac"), "{text}");
        assert!(!text.contains("rungameid/"));
    }

    add_client(&legacy);
    let output = command()
        .args(["analyze", "steam-client"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("PORTCELLAR_WINEPREFIX"));
    assert!(!root.join("analysis").exists());

    let output = command()
        .env("PORTCELLAR_WINEPREFIX", &first)
        .args(["analyze", "steam-client"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = fs::read_to_string(root.join("analysis/steam-client/report.md")).unwrap();
    assert!(report.contains(first.to_str().unwrap()));
    assert!(!report.to_lowercase().contains("isaac"));

    let output = command().args(["isaac", "doctor"]).output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(legacy.to_str().unwrap()));
    assert!(text.contains("Isaac process"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn probe_stays_on_its_original_prefix_when_another_client_appears() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!("portcellar-probe-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let prefix = root.join("prefixes/selected");
    let steam = prefix.join("drive_c/Steam");
    fs::create_dir_all(&steam).unwrap();
    fs::write(steam.join("steam.exe"), b"fixture").unwrap();

    let wine = root.join("wine");
    let server = root.join("wineserver");
    fs::write(
        &wine,
        r#"#!/bin/sh
[ "$1" = "--version" ] && exit 0
other="$PORTCELLAR_STATE_ROOT/prefixes/isaac-steam/drive_c/Steam"
mkdir -p "$other"
touch "$other/steam.exe"
echo "$WINEPREFIX" > "$PORTCELLAR_STATE_ROOT/started"
"#,
    )
    .unwrap();
    fs::write(
        &server,
        r#"#!/bin/sh
[ "$1" = "-k" ] || exit 1
echo "$WINEPREFIX" > "$PORTCELLAR_STATE_ROOT/stopped"
"#,
    )
    .unwrap();
    for file in [&wine, &server] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_portcellar"))
        .args([
            "analyze",
            "steam-client",
            "--probe",
            "--probe-seconds",
            "1",
            "--stop-after",
        ])
        .current_dir(&root)
        .env("HOME", &root)
        .env("PORTCELLAR_STATE_ROOT", &root)
        .env("PORTCELLAR_WINE", &wine)
        .env_remove("PORTCELLAR_WINESERVER")
        .env_remove("PORTCELLAR_WINEPREFIX")
        .env_remove("PORTCELLAR_STEAM_EXE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(root
        .join("prefixes/isaac-steam/drive_c/Steam/steam.exe")
        .exists());
    for marker in ["started", "stopped"] {
        assert_eq!(
            fs::read_to_string(root.join(marker)).unwrap().trim(),
            prefix.to_str().unwrap()
        );
    }
    let report = fs::read_to_string(root.join("analysis/steam-client/report.md")).unwrap();
    assert!(report.contains(prefix.to_str().unwrap()));
    assert!(!report.to_lowercase().contains("isaac"));
    fs::remove_dir_all(root).unwrap();
}
