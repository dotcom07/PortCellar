//! Declarative Wine patch queue loader and SHA-256 integrity verifier.
//!
//! Reads `[[patches]]` entries from `runtimes/cellar-runtime/manifest.toml` so
//! Wine patches can be added, gated behind `PORTCELLAR_WINE_FIX_*` environment
//! variables, verified in CI, and cleanly retired on upstream upgrades without
//! forking the entire Wine tree.

use super::managed_files::{confined, digest, invalid, sha256};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PatchTier {
    Core,
    OptIn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WinePatchEntry {
    pub id: String,
    pub path: String,
    pub sha256: String,
    pub subsystem: String,
    pub tier: PatchTier,
    pub target_base: String,
    #[serde(default)]
    pub env_gate: Option<String>,
    pub retire_when: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WinePatchManifest {
    pub format_version: String,
    pub id: String,
    #[serde(default)]
    pub patches: Vec<WinePatchEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchVerification {
    pub id: String,
    pub path: PathBuf,
    pub subsystem: String,
    pub tier: PatchTier,
    pub target_base: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_gate: Option<String>,
    pub sha256_ok: bool,
    pub expected_sha256: String,
    pub actual_sha256: String,
}

#[derive(Debug, Deserialize)]
struct RawRuntimeManifest {
    format_version: String,
    id: String,
    #[serde(default)]
    patches: Vec<WinePatchEntry>,
}

/// Load and validate the `[[patches]]` section from a Cellar Runtime manifest.
pub fn load_wine_patch_manifest(manifest_path: &Path) -> Result<WinePatchManifest> {
    let text = fs::read_to_string(manifest_path)?;
    let raw: RawRuntimeManifest =
        toml::from_str(&text).map_err(|err| invalid(format!("invalid runtime manifest: {err}")))?;
    if raw.format_version != "cellar-runtime-manifest-v1" {
        return Err(invalid(format!(
            "unsupported runtime manifest format_version: {}",
            raw.format_version
        )));
    }
    let mut ids = BTreeSet::new();
    for entry in &raw.patches {
        validate_patch_entry(entry)?;
        if !ids.insert(entry.id.as_str()) {
            return Err(invalid(format!("duplicate patch id: {}", entry.id)));
        }
    }
    Ok(WinePatchManifest {
        format_version: raw.format_version,
        id: raw.id,
        patches: raw.patches,
    })
}

fn validate_patch_entry(entry: &WinePatchEntry) -> Result<()> {
    let slug_ok = !entry.id.is_empty()
        && entry
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !slug_ok {
        return Err(invalid(format!("invalid patch id: {}", entry.id)));
    }
    if !entry.path.ends_with(".patch") || entry.path.contains('\\') || entry.path.starts_with('/') {
        return Err(invalid(format!(
            "patch {} path must be a relative .patch file",
            entry.id
        )));
    }
    confined(Path::new("/"), &entry.path)?;
    digest(&entry.sha256)?;
    if !matches!(
        entry.subsystem.as_str(),
        "graphics"
            | "windowing"
            | "process"
            | "sync"
            | "audio"
            | "network"
            | "ntdll"
            | "mshtml"
            | "media"
            | "input"
    ) {
        return Err(invalid(format!(
            "patch {} uses unknown subsystem: {}",
            entry.id, entry.subsystem
        )));
    }
    if let Some(gate) = entry.env_gate.as_deref() {
        let valid_gate = gate.starts_with("PORTCELLAR_WINE_FIX_")
            && gate.len() > "PORTCELLAR_WINE_FIX_".len()
            && gate
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if !valid_gate {
            return Err(invalid(format!(
                "patch {} env_gate must match PORTCELLAR_WINE_FIX_[A-Z0-9_]+: {gate}",
                entry.id
            )));
        }
    }
    if entry.target_base.trim().is_empty()
        || entry.retire_when.trim().is_empty()
        || entry.reason.trim().is_empty()
    {
        return Err(invalid(format!(
            "patch {} requires non-empty target_base, retire_when, and reason",
            entry.id
        )));
    }
    Ok(())
}

/// Verify that every declared patch exists under `repo_root` and matches its pinned SHA-256.
pub fn verify_wine_patches(
    repo_root: &Path,
    manifest_path: &Path,
    tier_filter: Option<PatchTier>,
) -> Result<Vec<PatchVerification>> {
    let manifest = load_wine_patch_manifest(manifest_path)?;
    let canonical_root = repo_root.canonicalize()?;
    let mut results = Vec::new();
    for entry in manifest.patches {
        if tier_filter.is_some_and(|want| entry.tier != want) {
            continue;
        }
        let resolved = confined(&canonical_root, &entry.path)?;
        if !resolved.is_file() {
            return Err(invalid(format!(
                "declared patch {} is missing at {}",
                entry.id,
                resolved.display()
            )));
        }
        let actual = sha256(&resolved)?;
        let ok = actual == entry.sha256;
        if !ok {
            return Err(invalid(format!(
                "patch {} SHA-256 mismatch: expected {}, got {}",
                entry.id, entry.sha256, actual
            )));
        }
        results.push(PatchVerification {
            id: entry.id,
            path: resolved,
            subsystem: entry.subsystem,
            tier: entry.tier,
            target_base: entry.target_base,
            env_gate: entry.env_gate,
            sha256_ok: ok,
            expected_sha256: entry.sha256,
            actual_sha256: actual,
        });
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_valid_patch_manifest_and_rejects_bad_gate_or_hash() {
        let tmp = std::env::temp_dir().join(format!("pc-patches-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("runtimes/wine/patches/sync")).unwrap();
        let patch_path = tmp.join("runtimes/wine/patches/sync/demo.patch");
        fs::write(&patch_path, b"diff --git a/a b/a\n").unwrap();
        let good_hash = sha256(&patch_path).unwrap();

        let manifest = tmp.join("manifest.toml");
        fs::write(
            &manifest,
            format!(
                r#"
format_version = "cellar-runtime-manifest-v1"
id = "test-runtime"

[[patches]]
id = "demo-sync"
path = "runtimes/wine/patches/sync/demo.patch"
sha256 = "{good_hash}"
subsystem = "sync"
tier = "core"
target_base = "wine-11.0"
env_gate = "PORTCELLAR_WINE_FIX_DEMO_SYNC"
retire_when = "upstream wine >= 12.0"
reason = "Test patch entry"
"#
            ),
        )
        .unwrap();

        let verified = verify_wine_patches(&tmp, &manifest, Some(PatchTier::Core)).unwrap();
        assert_eq!(verified.len(), 1);
        assert!(verified[0].sha256_ok);

        // Corrupt patch file -> SHA-256 mismatch must fail.
        fs::write(&patch_path, b"tampered").unwrap();
        assert!(verify_wine_patches(&tmp, &manifest, None).is_err());

        // Invalid env_gate prefix must fail validation.
        fs::write(
            &manifest,
            format!(
                r#"
format_version = "cellar-runtime-manifest-v1"
id = "test-runtime"

[[patches]]
id = "bad-gate"
path = "runtimes/wine/patches/sync/demo.patch"
sha256 = "{good_hash}"
subsystem = "sync"
tier = "core"
target_base = "wine-11.0"
env_gate = "UNSAFE_VAR"
retire_when = "never"
reason = "invalid gate"
"#
            ),
        )
        .unwrap();
        assert!(load_wine_patch_manifest(&manifest).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
