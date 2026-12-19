//! Cellar Space: unified storage layout, virtual Windows drive mapping,
//! user-profile isolation, save backup, and post-install game detection.

use super::managed_files::{confined, invalid, sha256, write_record};
use super::ManagedInstallation;
use crate::{analyze::pe, state_root, GraphicsBackend, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Unified logical volume for PortCellar runtimes, libraries, stores, saves, and containers.
#[derive(Debug, Clone)]
pub struct CellarSpace {
    root: PathBuf,
}

impl CellarSpace {
    pub fn default_root() -> PathBuf {
        std::env::var_os("PORTCELLAR_CELLAR_ROOT")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(state_root)
    }

    pub fn open_default() -> Self {
        Self {
            root: Self::default_root(),
        }
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn runtimes_dir(&self) -> PathBuf {
        self.root.join("runtimes")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn saves_dir(&self) -> PathBuf {
        self.root.join("saves")
    }

    pub fn library_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    pub fn steam_library_dir(&self) -> PathBuf {
        self.library_dir().join("steam")
    }

    pub fn gog_library_dir(&self) -> PathBuf {
        self.library_dir().join("gog")
    }

    pub fn standalone_library_dir(&self) -> PathBuf {
        self.library_dir().join("standalone")
    }

    pub fn stores_dir(&self) -> PathBuf {
        self.root.join("stores")
    }

    pub fn installations_dir(&self) -> PathBuf {
        self.root.join("installations")
    }

    /// List a container stored elsewhere (such as another drive) in this Cellar by linking
    /// to it from `installations/`. Containers already stored there need no link.
    pub fn link_installation(&self, installation: &ManagedInstallation) -> Result<()> {
        let dir = self.installations_dir();
        fs::create_dir_all(&dir)?;
        let root = installation.root();
        if root.parent() == Some(dir.canonicalize()?.as_path()) {
            return Ok(());
        }
        let link = dir.join(installation.id());
        // A container removed by hand leaves its link behind. A disconnected drive looks different:
        // the folder that held the container is missing too.
        if fs::read_link(&link)
            .is_ok_and(|old| !old.exists() && old.parent().is_some_and(Path::exists))
        {
            fs::remove_file(&link)?;
        }
        match fs::symlink_metadata(&link) {
            Ok(_) if fs::read_link(&link).is_ok_and(|target| target == root) => Ok(()),
            Ok(_) => Err(invalid(format!(
                "another game already uses the name {}; choose a different name",
                installation.id()
            ))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(std::os::unix::fs::symlink(root, &link)?)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn unlink_installation(&self, id: &str, root: &Path) -> Result<()> {
        let link = self.installations_dir().join(id);
        if fs::read_link(&link).is_ok_and(|target| target == root) {
            fs::remove_file(link)?;
        }
        Ok(())
    }

    /// Targets of the links in `installations/`, including those on drives that are not connected.
    pub(crate) fn linked_installations(&self) -> Vec<PathBuf> {
        let mut targets: Vec<_> = fs::read_dir(self.installations_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| fs::read_link(entry.path()).ok())
            .collect();
        targets.sort();
        targets
    }

    /// Ensure the top-level Cellar directories exist on disk.
    pub fn ensure_layout(&self) -> Result<()> {
        for dir in [
            self.runtimes_dir(),
            self.cache_dir(),
            self.saves_dir(),
            self.steam_library_dir(),
            self.gog_library_dir(),
            self.standalone_library_dir(),
            self.stores_dir(),
            self.installations_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Wine creates symlinks inside `drive_c/users/<user>/` pointing at host macOS folders
/// (`~/Documents`, `~/Desktop`, etc.). Replace any external symlink with a real directory
/// inside the prefix so Windows apps never pollute macOS user folders or iCloud Drive,
/// and container deletion leaves zero residue.
pub(crate) fn isolate_user_profile_dirs(prefix: &Path) -> Result<usize> {
    let users_dir = prefix.join("drive_c/users");
    if !users_dir.is_dir() {
        return Ok(0);
    }
    let canonical_prefix = prefix.canonicalize()?;
    let isolated_names = [
        "Desktop",
        "Documents",
        "Downloads",
        "Favorites",
        "Links",
        "Music",
        "My Documents",
        "Pictures",
        "Saved Games",
        "Videos",
    ];
    let mut replaced = 0;
    for entry in fs::read_dir(&users_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let user_root = entry.path();
        for name in isolated_names {
            let folder = user_root.join(name);
            match fs::symlink_metadata(&folder) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    let target = fs::read_link(&folder)?;
                    let resolved = if target.is_absolute() {
                        target
                    } else {
                        user_root.join(target)
                    };
                    let inside = resolved
                        .canonicalize()
                        .ok()
                        .is_some_and(|p| p.starts_with(&canonical_prefix));
                    if !inside {
                        fs::remove_file(&folder)?;
                        fs::create_dir_all(&folder)?;
                        replaced += 1;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(replaced)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveBackupManifest {
    pub container_id: String,
    pub timestamp_unix: u64,
    pub files: BTreeMap<String, String>,
}

/// Copy user-data/save directories out of an owned container before deletion.
/// Returns `Ok(None)` if no regular user save files were present.
pub(crate) fn backup_container_saves(
    container_root: &Path,
    container_id: &str,
    saves_root: &Path,
) -> Result<Option<PathBuf>> {
    let users_dir = container_root.join("prefix/drive_c/users");
    if !users_dir.is_dir() {
        return Ok(None);
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut candidates: Vec<(PathBuf, PathBuf)> = Vec::new();
    let save_subdirs = [
        "Documents",
        "My Documents",
        "Saved Games",
        "AppData/LocalLow",
        "AppData/Roaming",
        "AppData/Local",
    ];
    for entry in fs::read_dir(&users_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let user_name = entry.file_name();
        let user_path = entry.path();
        for sub in save_subdirs {
            let src = user_path.join(sub);
            if fs::symlink_metadata(&src).is_ok_and(|m| m.is_dir()) {
                collect_regular_files(&src, &PathBuf::from(&user_name).join(sub), &mut candidates)?;
            }
        }
    }
    if candidates.is_empty() {
        return Ok(None);
    }
    fs::create_dir_all(saves_root)?;
    let mut backup_dir = saves_root.join(format!("{container_id}-{timestamp}"));
    let mut suffix = 1u32;
    while backup_dir.exists() {
        backup_dir = saves_root.join(format!("{container_id}-{timestamp}-{suffix}"));
        suffix += 1;
    }
    fs::create_dir_all(&backup_dir)?;
    let mut files = BTreeMap::new();
    for (src, rel) in candidates {
        let dest = backup_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&src, &dest)?;
        let key = rel.to_string_lossy().replace('\\', "/");
        files.insert(key, sha256(&dest)?);
    }
    let manifest = SaveBackupManifest {
        container_id: container_id.to_owned(),
        timestamp_unix: timestamp,
        files,
    };
    write_record(&backup_dir.join("manifest.toml"), &manifest)?;
    Ok(Some(backup_dir))
}

fn collect_regular_files(
    dir: &Path,
    prefix: &Path,
    out: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<()> {
    let mut stack = vec![(dir.to_path_buf(), prefix.to_path_buf())];
    while let Some((current, rel)) = stack.pop() {
        for entry in fs::read_dir(&current)? {
            let entry = entry?;
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            // Skip noisy browser/shader caches inside AppData.
            if matches!(
                name_str.as_ref(),
                "Cache" | "Code Cache" | "GPUCache" | "ShaderCache" | "Temp" | "Microsoft"
            ) {
                continue;
            }
            let next_rel = rel.join(&name);
            if meta.is_dir() {
                stack.push((entry.path(), next_rel));
            } else if meta.is_file() {
                out.push((entry.path(), next_rel));
            }
        }
    }
    Ok(())
}

/// Parsed metadata from a DRM-free or GOG Galaxy `goggame-<id>.info` JSON file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GogGameInfo {
    pub game_id: String,
    pub name: String,
    pub info_path: PathBuf,
    pub install_dir: PathBuf,
    pub primary_exe: Option<PathBuf>,
    pub arguments: Vec<String>,
}

#[derive(Debug, Default)]
struct RawGogInfo {
    game_id: Option<String>,
    name: Option<String>,
    play_tasks: Vec<RawGogPlayTask>,
}

#[derive(Debug, Default)]
struct RawGogPlayTask {
    is_primary: bool,
    path: Option<String>,
    arguments: Option<String>,
    kind: Option<String>,
}

/// Read-only scan for `goggame-*.info` metadata files under `root`.
pub fn discover_gog_games(root: &Path) -> Result<Vec<GogGameInfo>> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 6 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with("goggame-") || !name.ends_with(".info") {
                continue;
            }
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            if let Ok(info) = parse_gog_game_info(&path) {
                found.push(info);
            }
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(found)
}

pub fn parse_gog_game_info(path: &Path) -> Result<GogGameInfo> {
    let text = fs::read_to_string(path)?;
    let raw = parse_raw_gog_json(&text)
        .ok_or_else(|| invalid(format!("invalid GOG metadata {}", path.display())))?;
    let install_dir = path
        .parent()
        .ok_or_else(|| invalid("GOG info file has no parent"))?
        .to_path_buf();
    let game_id = raw.game_id.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("goggame-"))
            .unwrap_or("unknown")
            .to_owned()
    });
    let name = raw
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("GOG Game {game_id}"));
    let task = raw
        .play_tasks
        .iter()
        .find(|t| t.is_primary && t.kind.as_deref().unwrap_or("FileTask") == "FileTask")
        .or_else(|| {
            raw.play_tasks
                .iter()
                .find(|t| t.kind.as_deref().unwrap_or("FileTask") == "FileTask")
        });
    let (primary_exe, arguments) = if let Some(task) = task {
        let exe = task.path.as_deref().and_then(|rel| {
            let normalized = rel.replace('\\', "/");
            confined(&install_dir, &normalized)
                .ok()
                .filter(|p| p.is_file())
        });
        let args = task
            .arguments
            .as_deref()
            .map(|s| s.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default();
        (exe, args)
    } else {
        (None, Vec::new())
    };
    Ok(GogGameInfo {
        game_id,
        name,
        info_path: path.to_path_buf(),
        install_dir,
        primary_exe,
        arguments,
    })
}

/// Minimal dependency-free JSON subset parser for GOG `goggame-*.info` files.
fn parse_raw_gog_json(input: &str) -> Option<RawGogInfo> {
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    skip_ws(bytes, &mut pos);
    if bytes.get(pos) != Some(&b'{') {
        return None;
    }
    pos += 1;
    let mut info = RawGogInfo::default();
    loop {
        skip_ws(bytes, &mut pos);
        if bytes.get(pos) == Some(&b'}') {
            return Some(info);
        }
        let key = parse_json_string(bytes, &mut pos)?;
        skip_ws(bytes, &mut pos);
        if bytes.get(pos) != Some(&b':') {
            return None;
        }
        pos += 1;
        skip_ws(bytes, &mut pos);
        match key.as_str() {
            "gameId" => info.game_id = parse_json_string(bytes, &mut pos),
            "name" => info.name = parse_json_string(bytes, &mut pos),
            "playTasks" => info.play_tasks = parse_play_tasks(bytes, &mut pos)?,
            _ => skip_json_value(bytes, &mut pos)?,
        }
        skip_ws(bytes, &mut pos);
        match bytes.get(pos) {
            Some(&b',') => pos += 1,
            Some(&b'}') => return Some(info),
            _ => return None,
        }
    }
}

fn parse_play_tasks(bytes: &[u8], pos: &mut usize) -> Option<Vec<RawGogPlayTask>> {
    if bytes.get(*pos) != Some(&b'[') {
        return None;
    }
    *pos += 1;
    let mut tasks = Vec::new();
    loop {
        skip_ws(bytes, pos);
        if bytes.get(*pos) == Some(&b']') {
            *pos += 1;
            return Some(tasks);
        }
        if bytes.get(*pos) != Some(&b'{') {
            return None;
        }
        *pos += 1;
        let mut task = RawGogPlayTask::default();
        loop {
            skip_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b'}') {
                *pos += 1;
                break;
            }
            let key = parse_json_string(bytes, pos)?;
            skip_ws(bytes, pos);
            if bytes.get(*pos) != Some(&b':') {
                return None;
            }
            *pos += 1;
            skip_ws(bytes, pos);
            match key.as_str() {
                "isPrimary" => task.is_primary = parse_json_bool(bytes, pos)?,
                "path" => task.path = parse_json_string(bytes, pos),
                "arguments" => task.arguments = parse_json_string(bytes, pos),
                "type" => task.kind = parse_json_string(bytes, pos),
                _ => skip_json_value(bytes, pos)?,
            }
            skip_ws(bytes, pos);
            match bytes.get(*pos) {
                Some(&b',') => *pos += 1,
                Some(&b'}') => {
                    *pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        tasks.push(task);
        skip_ws(bytes, pos);
        match bytes.get(*pos) {
            Some(&b',') => *pos += 1,
            Some(&b']') => {
                *pos += 1;
                return Some(tasks);
            }
            _ => return None,
        }
    }
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while matches!(bytes.get(*pos), Some(b' ' | b'\n' | b'\r' | b'\t')) {
        *pos += 1;
    }
}

fn parse_json_string(bytes: &[u8], pos: &mut usize) -> Option<String> {
    if bytes.get(*pos) != Some(&b'"') {
        return None;
    }
    *pos += 1;
    let mut out = String::new();
    while *pos < bytes.len() {
        let ch = bytes[*pos];
        *pos += 1;
        match ch {
            b'"' => return Some(out),
            b'\\' => {
                let esc = *bytes.get(*pos)?;
                *pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(bytes.get(*pos..*pos + 4)?).ok()?;
                        *pos += 4;
                        if let Ok(code) = u32::from_str_radix(hex, 16) {
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                        }
                    }
                    other => out.push(other as char),
                }
            }
            _ => {
                let start = *pos - 1;
                let s = std::str::from_utf8(&bytes[start..]).ok()?;
                let c = s.chars().next()?;
                out.push(c);
                *pos = start + c.len_utf8();
            }
        }
    }
    None
}

fn parse_json_bool(bytes: &[u8], pos: &mut usize) -> Option<bool> {
    if bytes[*pos..].starts_with(b"true") {
        *pos += 4;
        Some(true)
    } else if bytes[*pos..].starts_with(b"false") {
        *pos += 5;
        Some(false)
    } else {
        None
    }
}

fn skip_json_value(bytes: &[u8], pos: &mut usize) -> Option<()> {
    skip_ws(bytes, pos);
    match *bytes.get(*pos)? {
        b'"' => {
            parse_json_string(bytes, pos)?;
            Some(())
        }
        b'{' => {
            *pos += 1;
            loop {
                skip_ws(bytes, pos);
                if bytes.get(*pos) == Some(&b'}') {
                    *pos += 1;
                    return Some(());
                }
                parse_json_string(bytes, pos)?;
                skip_ws(bytes, pos);
                if bytes.get(*pos) != Some(&b':') {
                    return None;
                }
                *pos += 1;
                skip_json_value(bytes, pos)?;
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(&b',') => *pos += 1,
                    Some(&b'}') => {
                        *pos += 1;
                        return Some(());
                    }
                    _ => return None,
                }
            }
        }
        b'[' => {
            *pos += 1;
            loop {
                skip_ws(bytes, pos);
                if bytes.get(*pos) == Some(&b']') {
                    *pos += 1;
                    return Some(());
                }
                skip_json_value(bytes, pos)?;
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(&b',') => *pos += 1,
                    Some(&b']') => {
                        *pos += 1;
                        return Some(());
                    }
                    _ => return None,
                }
            }
        }
        _ => {
            while *pos < bytes.len()
                && !matches!(
                    bytes[*pos],
                    b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t'
                )
            {
                *pos += 1;
            }
            Some(())
        }
    }
}

/// Name parts of executables that come with a game but are not the game.
pub(crate) const SUPPORT_EXECUTABLES: [&str; 11] = [
    "unins",
    "uninstall",
    "setup",
    "vcredist",
    "dxsetup",
    "crash",
    "report",
    "redist",
    "helper",
    "updater",
    "cef",
];

/// Candidate executable detected after running a Windows installer inside a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedExecutable {
    pub relative_path: String,
    pub arch: String,
    pub recommended_backend: GraphicsBackend,
    pub score: i32,
}

/// Snapshot relative paths of all `.exe` files under `root` before running an installer.
pub fn snapshot_executables(root: &Path) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if !root.is_dir() {
        return set;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                if let Ok(rel) = path.strip_prefix(root) {
                    set.insert(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    set
}

/// Diff installed executables after an installer run and rank likely main game executables first.
pub fn detect_new_executables(root: &Path, before: &BTreeSet<String>) -> Vec<DetectedExecutable> {
    let after = snapshot_executables(root);
    let gog_primary: BTreeSet<String> = discover_gog_games(root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|g| {
            g.primary_exe
                .and_then(|p| p.strip_prefix(root).ok().map(Path::to_path_buf))
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        })
        .collect();

    let mut results = Vec::new();
    for rel in after.difference(before) {
        let lower = rel.to_ascii_lowercase();
        if lower.starts_with("windows/")
            || lower.starts_with("portcellar/")
            || lower.contains("/temp/")
        {
            continue;
        }
        let full = root.join(rel);
        let Ok(mut file) = fs::File::open(&full) else {
            continue;
        };
        let Ok(Some(arch)) = pe::executable_arch(&mut file) else {
            continue;
        };
        let file_name = Path::new(&lower)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let mut score = 0i32;
        if gog_primary.contains(rel) {
            score += 100;
        }
        if lower.starts_with("program files/")
            || lower.starts_with("program files (x86)/")
            || lower.starts_with("gog games/")
        {
            score += 20;
        }
        for bad in SUPPORT_EXECUTABLES {
            if file_name.contains(bad) {
                score -= 50;
            }
        }
        let recommended_backend = recommend_graphics_backend(&full);
        if recommended_backend != GraphicsBackend::Auto {
            score += 15;
        }
        results.push(DetectedExecutable {
            relative_path: rel.clone(),
            arch: arch.to_owned(),
            recommended_backend,
            score,
        });
    }
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });
    results
}

/// Recommend a graphics backend by inspecting the PE executable's imported DLLs.
pub fn recommend_graphics_backend(exe: &Path) -> GraphicsBackend {
    let Some(summary) = pe::summarize_pe(exe) else {
        return GraphicsBackend::Auto;
    };
    let has = |prefix: &str| {
        summary
            .import_dlls
            .iter()
            .any(|dll| dll.starts_with(prefix))
    };
    if has("d3d12") {
        GraphicsBackend::D3dMetal
    } else if has("d3d11") || has("d3d10") || has("dxgi") {
        // dxgi alone means Direct3D 10+ loaded at run time (Unreal Engine), even beside opengl32.
        GraphicsBackend::Dxmt
    } else if has("d3d9") {
        GraphicsBackend::Dxvk
    } else if has("ddraw") || has("opengl32") {
        GraphicsBackend::WineD3D
    } else {
        GraphicsBackend::Auto
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn isolates_external_user_profile_symlinks_without_touching_host() {
        let tmp = std::env::temp_dir().join(format!("pc-cellar-iso-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let host_docs = tmp.join("host-docs");
        let prefix = tmp.join("prefix");
        let user = prefix.join("drive_c/users/tester");
        fs::create_dir_all(&host_docs).unwrap();
        fs::write(host_docs.join("keep.txt"), b"host").unwrap();
        fs::create_dir_all(&user).unwrap();
        symlink(&host_docs, user.join("Documents")).unwrap();
        fs::create_dir_all(user.join("Saved Games")).unwrap();

        let replaced = isolate_user_profile_dirs(&prefix).unwrap();
        assert_eq!(replaced, 1);
        assert!(!fs::symlink_metadata(user.join("Documents"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(user.join("Documents").is_dir());
        assert_eq!(fs::read(host_docs.join("keep.txt")).unwrap(), b"host");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn parses_gog_game_info_and_ranks_primary_executable() {
        let tmp = std::env::temp_dir().join(format!("pc-cellar-gog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let game_dir = tmp.join("GOG Games/Example");
        fs::create_dir_all(&game_dir).unwrap();
        let mut pe = vec![0u8; 96];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[86..88].copy_from_slice(&0x0002u16.to_le_bytes()); // IMAGE_FILE_EXECUTABLE_IMAGE
        pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes()); // PE32+ magic
        fs::write(game_dir.join("Example.exe"), &pe).unwrap();
        fs::write(game_dir.join("unins000.exe"), &pe).unwrap();
        fs::write(
            game_dir.join("goggame-12345.info"),
            r#"{"gameId":"12345","name":"Example RPG","playTasks":[{"isPrimary":true,"path":"Example.exe","arguments":"-windowed","type":"FileTask"}]}"#,
        )
        .unwrap();

        let games = discover_gog_games(&tmp).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].name, "Example RPG");
        assert_eq!(games[0].game_id, "12345");
        assert_eq!(games[0].arguments, vec!["-windowed"]);

        let detected = detect_new_executables(&tmp, &BTreeSet::new());
        assert_eq!(detected[0].relative_path, "GOG Games/Example/Example.exe");
        assert!(detected[0].score > detected[1].score);
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn backs_up_container_saves_and_skips_caches() {
        let tmp = std::env::temp_dir().join(format!("pc-cellar-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let container = tmp.join("game-a");
        let docs = container.join("prefix/drive_c/users/tester/Documents/MyGame");
        let cache = container.join("prefix/drive_c/users/tester/AppData/Local/Cache");
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::write(docs.join("slot1.sav"), b"progress").unwrap();
        fs::write(cache.join("junk.bin"), b"cache").unwrap();

        let backup = backup_container_saves(&container, "game-a", &tmp.join("saves"))
            .unwrap()
            .expect("backup created");
        assert!(backup.join("manifest.toml").is_file());
        assert_eq!(
            fs::read(backup.join("tester/Documents/MyGame/slot1.sav")).unwrap(),
            b"progress"
        );
        assert!(!backup.join("tester/AppData/Local/Cache/junk.bin").exists());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
