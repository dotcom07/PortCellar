use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn make_bundle(root: &Path, id: &str) -> PathBuf {
    let dir = root.join(id);
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/wine"), b"#!/bin/sh\nexit 0\n").unwrap();
    fs::write(dir.join("bin/wineserver"), b"#!/bin/sh\nexit 0\n").unwrap();
    dir
}

fn runtime_ids(cellar: &Path, runtime_root: Option<&Path>) -> Vec<String> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_portcellar"));
    cmd.args(["runtime", "list", "--json"])
        .env("PORTCELLAR_CELLAR_ROOT", cellar)
        .env("PORTCELLAR_STATE_ROOT", cellar)
        .env_remove("PORTCELLAR_RUNTIME_ROOT")
        .env_remove("PORTCELLAR_WINE");
    if let Some(explicit) = runtime_root {
        cmd.env("PORTCELLAR_RUNTIME_ROOT", explicit);
    }
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "runtime list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let payload: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    payload["bundles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn runtime_root_override_precedes_winecx_and_legacy_fallback() {
    let tmp = std::env::temp_dir().join(format!("pc-cli-rt-sel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let cellar = tmp.join("cellar");
    let runtimes = cellar.join("runtimes");
    let explicit = make_bundle(&tmp, "custom-override-wine");

    make_bundle(&runtimes, "wine-staging-11.23");
    assert_eq!(runtime_ids(&cellar, None), vec!["wine-staging-11.23"]);

    make_bundle(&runtimes, "cellar-wine-11.0-cx26");
    assert_eq!(
        runtime_ids(&cellar, None),
        vec!["cellar-wine-11.0-cx26", "wine-staging-11.23"]
    );

    assert_eq!(
        runtime_ids(&cellar, Some(&explicit)),
        vec![
            "custom-override-wine",
            "cellar-wine-11.0-cx26",
            "wine-staging-11.23"
        ]
    );

    fs::remove_dir_all(&tmp).unwrap();
}
