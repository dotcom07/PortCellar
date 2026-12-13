use super::bundle::CELLAR_WINE;
use super::cellar::CellarSpace;
use super::managed_files::{invalid, sha256};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_BUNDLE_ID: &str = "org.portcellar.PortCellar";
const APP_NAME: &str = "PortCellar.app";
const RELEASES_API_URL: &str =
    "https://api.github.com/repos/dotcom07/PortCellar/releases?per_page=10";
const MAX_CHECKSUMS_BYTES: u64 = 1024 * 1024;
const MAX_APP_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateOptions {
    pub include_prereleases: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_path: Option<PathBuf>,
    pub force: bool,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        Self {
            include_prereleases: env!("CARGO_PKG_VERSION").contains('-'),
            variant: None,
            app_path: None,
            force: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheck {
    pub current_version: String,
    pub latest_tag: String,
    pub latest_version: String,
    pub update_available: bool,
    pub prerelease: bool,
    pub variant: String,
    pub asset_name: String,
    pub download_url: String,
    pub checksums_url: String,
    pub release_url: String,
    pub release_notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_path: Option<PathBuf>,
    pub in_place_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedUpdate {
    pub check: UpdateCheck,
    pub stage_dir: PathBuf,
    pub staged_app: PathBuf,
    pub target_app: PathBuf,
    pub archive_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReport {
    pub previous_version: String,
    pub updated_version: String,
    pub tag: String,
    pub variant: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_app: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_sha256: Option<String>,
    pub status: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

pub fn check_for_updates(options: &UpdateOptions) -> Result<UpdateCheck> {
    let url = std::env::var("PORTCELLAR_RELEASES_API_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| RELEASES_API_URL.to_string());
    if !url.starts_with("https://") {
        return Err(invalid("release API URL must use HTTPS"));
    }
    let json = fetch_https_text(&url)?;
    select_latest_release_from_json(&json, env!("CARGO_PKG_VERSION"), options)
}

pub fn stage_update(cellar: &CellarSpace, options: &UpdateOptions) -> Result<StagedUpdate> {
    let check = check_for_updates(options)?;
    if !check.update_available && !options.force {
        return Err(invalid(format!(
            "PortCellar {} is already up to date (latest: {})",
            check.current_version, check.latest_tag
        )));
    }
    let target_app = resolve_target_app_for_install(&check)?;
    if !check.download_url.starts_with("https://") || !check.checksums_url.starts_with("https://") {
        return Err(invalid("release download URLs must use HTTPS"));
    }

    let updates_dir = cellar.cache_dir().join("updates");
    fs::create_dir_all(&updates_dir)?;
    let safe_tag: String = check
        .latest_tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stage_dir = updates_dir.join(format!("{safe_tag}-{}", std::process::id()));
    if stage_dir.exists() {
        fs::remove_dir_all(&stage_dir)?;
    }
    fs::create_dir_all(&stage_dir)?;

    let staged = (|| -> Result<StagedUpdate> {
        let sums_path = stage_dir.join("SHA256SUMS.txt");
        download_https_file(&check.checksums_url, MAX_CHECKSUMS_BYTES, &sums_path)?;
        let sums_text = fs::read_to_string(&sums_path)?;
        let expected_sha =
            parse_sha256sums_entry(&sums_text, &check.asset_name).ok_or_else(|| {
                invalid(format!(
                    "{} is not listed in release SHA256SUMS.txt",
                    check.asset_name
                ))
            })?;

        let archive_path = stage_dir.join(&check.asset_name);
        download_https_file(&check.download_url, MAX_APP_ARCHIVE_BYTES, &archive_path)?;
        let actual_sha = sha256(&archive_path)?;
        if actual_sha != expected_sha {
            return Err(invalid(format!(
                "{} checksum mismatch: expected {expected_sha}, got {actual_sha}",
                check.asset_name
            )));
        }

        let unpacked_dir = stage_dir.join("unpacked");
        fs::create_dir_all(&unpacked_dir)?;
        let ditto_status = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&archive_path)
            .arg(&unpacked_dir)
            .status()?;
        if !ditto_status.success() {
            return Err(invalid(format!(
                "failed to unpack {} (ditto exited {ditto_status})",
                check.asset_name
            )));
        }

        let staged_app = unpacked_dir.join(APP_NAME);
        verify_app_bundle(&staged_app, Some(&check.latest_version))?;
        let _ = fs::remove_file(&archive_path);

        Ok(StagedUpdate {
            check,
            stage_dir: stage_dir.clone(),
            staged_app,
            target_app,
            archive_sha256: actual_sha,
        })
    })();

    if staged.is_err() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    staged
}

pub fn apply_staged_update(staged: &StagedUpdate, check_running: bool) -> Result<UpdateReport> {
    verify_app_bundle(&staged.staged_app, Some(&staged.check.latest_version))?;
    if staged.target_app.exists() {
        if !is_portcellar_bundle(&staged.target_app) {
            return Err(invalid(format!(
                "{} exists and is not a PortCellar app bundle ({APP_BUNDLE_ID})",
                staged.target_app.display()
            )));
        }
        if check_running && is_app_running(&staged.target_app) {
            return Err(invalid(
                "PortCellar is currently running; quit it before updating",
            ));
        }
    }

    let parent = staged
        .target_app
        .parent()
        .ok_or_else(|| invalid("invalid target app path"))?;
    fs::create_dir_all(parent)?;

    let backup = staged.stage_dir.join("previous.app");
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }
    let had_previous = staged.target_app.exists();
    if had_previous {
        fs::rename(&staged.target_app, &backup)?;
    }

    let install_ok = (|| -> Result<()> {
        let status = Command::new("/usr/bin/ditto")
            .arg(&staged.staged_app)
            .arg(&staged.target_app)
            .status()?;
        if !status.success() {
            return Err(invalid(format!(
                "failed to copy updated {APP_NAME} (ditto exited {status})"
            )));
        }
        verify_codesign(&staged.target_app)?;
        Ok(())
    })();

    if let Err(err) = install_ok {
        let _ = fs::remove_dir_all(&staged.target_app);
        if had_previous && backup.exists() {
            let _ = fs::rename(&backup, &staged.target_app);
        }
        return Err(err);
    }

    let _ = fs::remove_dir_all(&staged.stage_dir);
    Ok(UpdateReport {
        previous_version: staged.check.current_version.clone(),
        updated_version: staged.check.latest_version.clone(),
        tag: staged.check.latest_tag.clone(),
        variant: staged.check.variant.clone(),
        target_app: Some(staged.target_app.clone()),
        archive_sha256: Some(staged.archive_sha256.clone()),
        status: "updated".into(),
    })
}

pub fn execute_update(cellar: &CellarSpace, options: &UpdateOptions) -> Result<UpdateReport> {
    let check = check_for_updates(options)?;
    if !check.update_available && !options.force {
        return Ok(UpdateReport {
            previous_version: check.current_version.clone(),
            updated_version: check.current_version,
            tag: check.latest_tag,
            variant: check.variant,
            target_app: check.app_path,
            archive_sha256: None,
            status: "up-to-date".into(),
        });
    }
    let staged = stage_update(cellar, options)?;
    apply_staged_update(&staged, true)
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa = parse_semver(a);
    let pb = parse_semver(b);
    match (pa, pb) {
        (Some(va), Some(vb)) => va.cmp(&vb),
        _ => a.trim_start_matches('v').cmp(b.trim_start_matches('v')),
    }
}

pub fn parse_sha256sums_entry(contents: &str, filename: &str) -> Option<String> {
    for line in contents.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == filename && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<PreId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Num(u64),
    Alpha(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreId::Num(a), PreId::Num(b)) => a.cmp(b),
            (PreId::Alpha(a), PreId::Alpha(b)) => a.cmp(b),
            (PreId::Num(_), PreId::Alpha(_)) => Ordering::Less,
            (PreId::Alpha(_), PreId::Num(_)) => Ordering::Greater,
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(
                || match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => self.prerelease.cmp(&other.prerelease),
                },
            )
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches('v');
    let without_build = trimmed.split('+').next()?;
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    let patch = nums.next()?.parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    let prerelease = match pre {
        Some(p) if !p.is_empty() => p
            .split('.')
            .map(|part| match part.parse::<u64>() {
                Ok(n) => PreId::Num(n),
                Err(_) => PreId::Alpha(part.to_string()),
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(SemVer {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn select_latest_release_from_json(
    json: &str,
    current_version: &str,
    options: &UpdateOptions,
) -> Result<UpdateCheck> {
    let releases: Vec<GitHubRelease> = serde_json::from_str(json)
        .map_err(|e| invalid(format!("failed to parse GitHub releases response: {e}")))?;

    let (app_path, variant, in_place_supported) =
        detect_app_bundle_and_variant(options.app_path.as_deref(), options.variant.as_deref())?;

    let mut candidates: Vec<(&GitHubRelease, String, String, String)> = Vec::new();
    for rel in &releases {
        if rel.draft {
            continue;
        }
        if rel.prerelease && !options.include_prereleases {
            continue;
        }
        if parse_semver(&rel.tag_name).is_none() {
            continue;
        }
        let expected_asset = format!("PortCellar-{}-macos-{variant}.zip", rel.tag_name);
        let download_url = rel
            .assets
            .iter()
            .find(|a| a.name == expected_asset)
            .map(|a| a.browser_download_url.clone());
        let checksums_url = rel
            .assets
            .iter()
            .find(|a| a.name == "SHA256SUMS.txt")
            .map(|a| a.browser_download_url.clone());
        if let (Some(dl), Some(sums)) = (download_url, checksums_url) {
            candidates.push((rel, expected_asset, dl, sums));
        }
    }

    candidates.sort_by(|a, b| compare_versions(&b.0.tag_name, &a.0.tag_name));
    let (best, asset_name, download_url, checksums_url) =
        candidates.into_iter().next().ok_or_else(|| {
            invalid(format!(
                "no compatible PortCellar release found for variant '{variant}'"
            ))
        })?;

    let latest_version = best.tag_name.trim_start_matches('v').to_string();
    let update_available = compare_versions(&latest_version, current_version) == Ordering::Greater;

    Ok(UpdateCheck {
        current_version: current_version.to_string(),
        latest_tag: best.tag_name.clone(),
        latest_version,
        update_available,
        prerelease: best.prerelease,
        variant,
        asset_name,
        download_url,
        checksums_url,
        release_url: best.html_url.clone(),
        release_notes: best.body.clone().unwrap_or_default(),
        app_path,
        in_place_supported,
    })
}

fn detect_app_bundle_and_variant(
    explicit_app: Option<&Path>,
    explicit_variant: Option<&str>,
) -> Result<(Option<PathBuf>, String, bool)> {
    let detected_app = if let Some(path) = explicit_app {
        Some(path.to_path_buf())
    } else {
        detect_installed_app_bundle()
    };

    let variant = match explicit_variant {
        Some("all-in-one") => "all-in-one".to_string(),
        Some("lite") => "lite".to_string(),
        Some(other) => {
            return Err(invalid(format!(
                "unsupported update variant '{other}'; expected 'all-in-one' or 'lite'"
            )));
        }
        None => match &detected_app {
            Some(app)
                if app
                    .join("Contents/SharedSupport/Runtime")
                    .join(CELLAR_WINE)
                    .is_dir() =>
            {
                "all-in-one".to_string()
            }
            Some(app) if app.exists() => "lite".to_string(),
            _ => "all-in-one".to_string(),
        },
    };

    let in_place_supported = detected_app.as_ref().is_some_and(|app| {
        is_portcellar_bundle(app)
            && (explicit_app.is_some() || !is_source_checkout_bundle(app))
            && is_parent_writable(app)
    });

    Ok((detected_app, variant, in_place_supported))
}

fn resolve_target_app_for_install(check: &UpdateCheck) -> Result<PathBuf> {
    if let Some(app) = &check.app_path {
        if !check.in_place_supported {
            return Err(invalid(format!(
                "in-place update is not supported for {} (run script/install.sh or pass --app-path)",
                app.display()
            )));
        }
        return Ok(app.clone());
    }
    Err(invalid(
        "could not locate an installed PortCellar.app bundle; pass --app-path or run script/install.sh",
    ))
}

fn detect_installed_app_bundle() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            if anc.extension().and_then(|e| e.to_str()) == Some("app") && is_portcellar_bundle(anc)
            {
                return Some(anc.to_path_buf());
            }
        }
    }
    let system_app = PathBuf::from("/Applications").join(APP_NAME);
    if is_portcellar_bundle(&system_app) {
        return Some(system_app);
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let user_app = home.join("Applications").join(APP_NAME);
        if is_portcellar_bundle(&user_app) {
            return Some(user_app);
        }
    }
    None
}

fn is_source_checkout_bundle(app: &Path) -> bool {
    app.ancestors()
        .skip(1)
        .take(3)
        .any(|dir| dir.join("Cargo.toml").is_file() && dir.join("script/install.sh").is_file())
}

fn is_parent_writable(app: &Path) -> bool {
    let Some(parent) = app.parent() else {
        return false;
    };
    let probe = parent.join(format!(".portcellar-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn read_plist_string(plist: &Path, key: &str) -> Option<String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(plist)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn is_portcellar_bundle(app: &Path) -> bool {
    let plist = app.join("Contents/Info.plist");
    plist.is_file()
        && read_plist_string(&plist, "CFBundleIdentifier").as_deref() == Some(APP_BUNDLE_ID)
}

fn verify_app_bundle(app: &Path, expected_version: Option<&str>) -> Result<()> {
    if !app.is_dir() {
        return Err(invalid(format!("{} not found in archive", APP_NAME)));
    }
    let plist = app.join("Contents/Info.plist");
    let id = read_plist_string(&plist, "CFBundleIdentifier");
    if id.as_deref() != Some(APP_BUNDLE_ID) {
        return Err(invalid(format!(
            "unexpected bundle identifier in {}: {:?}",
            app.display(),
            id
        )));
    }
    if let Some(expected) = expected_version {
        let actual = read_plist_string(&plist, "CFBundleShortVersionString");
        if actual.as_deref() != Some(expected) {
            return Err(invalid(format!(
                "version mismatch in {}: expected {expected}, got {:?}",
                app.display(),
                actual
            )));
        }
    }
    verify_codesign(app)
}

fn verify_codesign(app: &Path) -> Result<()> {
    let status = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .status()?;
    if !status.success() {
        return Err(invalid(format!(
            "{} failed code signature verification (codesign exited {status})",
            app.display()
        )));
    }
    Ok(())
}

fn is_app_running(app: &Path) -> bool {
    let pattern = format!("{}/Contents/MacOS/", app.display());
    Command::new("/usr/bin/pgrep")
        .args(["-f", &pattern])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn fetch_https_text(url: &str) -> Result<String> {
    let ua = format!("PortCellar/{}", env!("CARGO_PKG_VERSION"));
    let output = Command::new("/usr/bin/curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {ua}"),
            url,
        ])
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(invalid(format!(
            "failed to query releases from {url}: {stderr}"
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|e| invalid(format!("invalid UTF-8 in release metadata: {e}")))
}

fn download_https_file(url: &str, max_bytes: u64, dest: &Path) -> Result<()> {
    let ua = format!("PortCellar/{}", env!("CARGO_PKG_VERSION"));
    let max_size = max_bytes.to_string();
    let output = Command::new("/usr/bin/curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--retry",
            "2",
            "--max-filesize",
            &max_size,
            "-H",
            &format!("User-Agent: {ua}"),
            "--output",
        ])
        .arg(dest)
        .arg(url)
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(invalid(format!("download failed for {url}: {stderr}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_handles_prereleases_and_numeric_identifiers() {
        assert_eq!(
            compare_versions("v0.1.0-alpha.2", "0.1.0-alpha.3"),
            Ordering::Less
        );
        assert_eq!(
            compare_versions("v0.1.0-alpha.3", "v0.1.0-alpha.10"),
            Ordering::Less
        );
        assert_eq!(
            compare_versions("v0.1.0-alpha.10", "v0.1.0-beta.1"),
            Ordering::Less
        );
        assert_eq!(compare_versions("v0.1.0-rc.1", "v0.1.0"), Ordering::Less);
        assert_eq!(compare_versions("v0.1.0", "0.1.0"), Ordering::Equal);
        assert_eq!(compare_versions("v0.2.0", "v0.1.9"), Ordering::Greater);
    }

    #[test]
    fn parses_sha256sums_with_and_without_binary_star() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let sums = format!(
            "{h1}  PortCellar-v0.1.0-alpha.3-macos-lite.zip\n{h2} *PortCellar-v0.1.0-alpha.3-macos-all-in-one.zip\n"
        );
        assert_eq!(
            parse_sha256sums_entry(&sums, "PortCellar-v0.1.0-alpha.3-macos-lite.zip"),
            Some(h1)
        );
        assert_eq!(
            parse_sha256sums_entry(&sums, "PortCellar-v0.1.0-alpha.3-macos-all-in-one.zip"),
            Some(h2)
        );
        assert_eq!(parse_sha256sums_entry(&sums, "missing.zip"), None);
    }

    #[test]
    fn selects_highest_compatible_release_and_skips_drafts() {
        let json = r#"[
          {
            "tag_name": "v0.1.0-alpha.5",
            "draft": true,
            "prerelease": true,
            "html_url": "https://github.com/dotcom07/PortCellar/releases/tag/v0.1.0-alpha.5",
            "body": "Draft",
            "assets": [
              {"name": "PortCellar-v0.1.0-alpha.5-macos-lite.zip", "browser_download_url": "https://example.invalid/a5.zip"},
              {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.invalid/sums5.txt"}
            ]
          },
          {
            "tag_name": "v0.1.0-alpha.4",
            "draft": false,
            "prerelease": true,
            "html_url": "https://github.com/dotcom07/PortCellar/releases/tag/v0.1.0-alpha.4",
            "body": "Notes 4",
            "assets": [
              {"name": "PortCellar-v0.1.0-alpha.4-macos-lite.zip", "browser_download_url": "https://example.invalid/a4-lite.zip"},
              {"name": "PortCellar-v0.1.0-alpha.4-macos-all-in-one.zip", "browser_download_url": "https://example.invalid/a4-aio.zip"},
              {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.invalid/sums4.txt"}
            ]
          },
          {
            "tag_name": "v0.1.0-alpha.3",
            "draft": false,
            "prerelease": true,
            "html_url": "https://github.com/dotcom07/PortCellar/releases/tag/v0.1.0-alpha.3",
            "body": "Notes 3",
            "assets": [
              {"name": "PortCellar-v0.1.0-alpha.3-macos-lite.zip", "browser_download_url": "https://example.invalid/a3-lite.zip"},
              {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.invalid/sums3.txt"}
            ]
          }
        ]"#;

        let opts = UpdateOptions {
            include_prereleases: true,
            variant: Some("lite".into()),
            app_path: None,
            force: false,
        };
        let check = select_latest_release_from_json(json, "0.1.0-alpha.3", &opts).unwrap();
        assert_eq!(check.latest_tag, "v0.1.0-alpha.4");
        assert_eq!(check.latest_version, "0.1.0-alpha.4");
        assert!(check.update_available);
        assert_eq!(check.asset_name, "PortCellar-v0.1.0-alpha.4-macos-lite.zip");

        let up_to_date = select_latest_release_from_json(json, "0.1.0-alpha.4", &opts).unwrap();
        assert!(!up_to_date.update_available);
    }

    #[test]
    fn detects_variant_from_app_bundle_layout() {
        let tmp = std::env::temp_dir().join(format!("pc-upd-var-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let app = tmp.join(APP_NAME);
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>{APP_BUNDLE_ID}</string>
  <key>CFBundleShortVersionString</key><string>0.1.0-alpha.3</string>
</dict></plist>"#
            ),
        )
        .unwrap();

        let (found, variant, supported) = detect_app_bundle_and_variant(Some(&app), None).unwrap();
        assert_eq!(found, Some(app.clone()));
        assert_eq!(variant, "lite");
        assert!(supported);

        fs::create_dir_all(app.join("Contents/SharedSupport/Runtime").join(CELLAR_WINE)).unwrap();
        let (_, aio_variant, _) = detect_app_bundle_and_variant(Some(&app), None).unwrap();
        assert_eq!(aio_variant, "all-in-one");

        fs::remove_dir_all(&tmp).unwrap();
    }
}
