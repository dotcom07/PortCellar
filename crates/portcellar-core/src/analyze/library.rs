use super::pe;
use crate::{
    discover_managed_gog_games, managed_launcher_statuses, parse_key_values, state_root,
    windows_steam_exe_candidates, CellarSpace, GameModuleCatalog, GameProfile, LauncherStatus,
    ManagedInstallation, Result,
};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_RESULTS: usize = 1_000;

#[derive(Debug, Serialize)]
pub struct DiscoveryEntry {
    pub kind: &'static str,
    pub name: String,
    pub detail: String,
    pub path: PathBuf,
    pub module_id: Option<String>,
    pub icon_source: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
pub struct GameDiscovery {
    pub version: u8,
    pub entries: Vec<DiscoveryEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub windows_steam: Vec<PathBuf>,
    pub managed_steam: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub launchers: Vec<LauncherStatus>,
    pub skipped: usize,
    pub truncated: bool,
}

impl GameDiscovery {
    fn empty() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
            windows_steam: Vec::new(),
            managed_steam: false,
            launchers: Vec::new(),
            skipped: 0,
            truncated: false,
        }
    }

    pub fn profiles(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let catalog = GameModuleCatalog::load(&root)?;
        let mut result = Self::empty();
        for module in &catalog.modules {
            let game = &module.descriptor;
            for variant in &game.variants {
                for route in &variant.profiles {
                    let profile = module
                        .profile(&variant.id, &route.id)
                        .expect("validated profile");
                    result.entries.push(DiscoveryEntry {
                        kind: "profile",
                        name: game.name.clone(),
                        detail: format!(
                            "{} / {} · {}",
                            variant.id,
                            route.id,
                            profile.windows_exe()
                        ),
                        path: root.join(&game.id).join(&route.path),
                        module_id: Some(game.id.clone()),
                        icon_source: None,
                    });
                }
            }
        }
        Ok(result)
    }
}

// Keep store clients separate from game manifests. Discovery must never start Wine
// or read login state, even when there are multiple Steam prefixes.
fn discover_steam(result: &mut GameDiscovery) {
    let state = state_root();
    if let Some(path) = crate::managed_steam_client(&state) {
        result.managed_steam = true;
        result.windows_steam.push(path);
    }
    fn client(path: &Path) -> Option<PathBuf> {
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        pe::executable_arch(&mut fs::File::open(path).ok()?).ok()??;
        path.canonicalize().ok()
    }
    if let Some(path) = std::env::var_os("PORTCELLAR_STEAM_EXE") {
        result.windows_steam.extend(client(Path::new(&path)));
        return;
    }
    let mut inspect = |prefix: &Path| {
        let found = windows_steam_exe_candidates(prefix)
            .into_iter()
            .find_map(|path| {
                let mut dir = prefix.to_owned();
                for part in path.parent()?.strip_prefix(prefix).ok()? {
                    dir.push(part);
                    if !fs::symlink_metadata(&dir).ok()?.is_dir() {
                        return None;
                    }
                }
                client(&path)
            });
        result.windows_steam.extend(found);
    };
    if let Some(prefix) = std::env::var_os("PORTCELLAR_WINEPREFIX") {
        inspect(Path::new(&prefix));
        return;
    }
    let prefixes = state.join("prefixes");
    let children = match fs::read_dir(prefixes) {
        Ok(children) => children,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                result.skipped += 1;
            }
            return;
        }
    };
    for (index, child) in children.enumerate() {
        if index == MAX_RESULTS {
            result.truncated = true;
            break;
        }
        match child {
            Ok(item) if item.file_type().is_ok_and(|kind| kind.is_dir()) => inspect(&item.path()),
            Ok(_) => {}
            Err(_) => result.skipped += 1,
        }
    }
}

/// Without a selected folder, inspect managed bindings and Windows store clients.
pub fn discover_games(folder: Option<&Path>) -> Result<GameDiscovery> {
    discover(folder, true)
}

/// The library without containers on other drives. Reading those can wait on a macOS
/// access prompt, so a caller can show this first.
pub fn discover_local_games() -> Result<GameDiscovery> {
    discover(None, false)
}

fn discover(folder: Option<&Path>, linked: bool) -> Result<GameDiscovery> {
    let mut result = GameDiscovery::empty();
    let root = folder
        .map(Path::to_path_buf)
        .unwrap_or_else(|| state_root().join("installations"));
    if folder.is_none() {
        discover_steam(&mut result);
        result.windows_steam.sort();
        result.windows_steam.dedup();
        if let Ok(statuses) = managed_launcher_statuses() {
            result.launchers = statuses;
        }
        let cellar = CellarSpace::at(state_root());
        for steam_game in crate::runtime::discover_managed_steam_games_with_options(&cellar, linked)
        {
            let icon_source = steam_game.icon_exe();
            result.entries.push(DiscoveryEntry {
                kind: "steam",
                name: steam_game.name,
                detail: format!("Steam App ID {}", steam_game.app_id),
                path: steam_game.manifest_path,
                module_id: None,
                icon_source,
            });
        }
        if let Ok(gog_games) = discover_managed_gog_games(&cellar) {
            for gog_game in gog_games {
                result.entries.push(DiscoveryEntry {
                    kind: "gog",
                    name: gog_game.name,
                    detail: format!("GOG Game {}", gog_game.game_id),
                    path: gog_game.info_path,
                    module_id: None,
                    icon_source: gog_game.primary_exe,
                });
            }
        }
        if !root.try_exists()? {
            result
                .entries
                .sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.path.clone()));
            return Ok(result);
        }
    }
    let root = root.canonicalize()?;
    if !root.is_dir() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory).into());
    }
    let mut pending = vec![(root.clone(), 0)];
    if folder.is_none() && linked {
        // Containers stored on other drives; a drive that is not connected hides its games.
        pending.extend(
            CellarSpace::at(state_root())
                .linked_installations()
                .into_iter()
                .filter(|path| path.is_dir())
                .map(|path| (path, 1)),
        );
    }
    let mut remaining = 25_000;
    'scan: while let Some((dir, depth)) = pending.pop() {
        if result.entries.len() >= MAX_RESULTS {
            result.truncated = true;
            break;
        }
        match ManagedInstallation::discover(&dir) {
            Ok(Some(installation)) => {
                result.entries.push(DiscoveryEntry {
                    kind: "managed",
                    name: installation.profile_name,
                    detail: installation.id,
                    path: dir,
                    module_id: Some(installation.module_id),
                    icon_source: installation.staged_exe,
                });
                continue;
            }
            Err(_) => {
                result.skipped += 1;
                continue;
            }
            Ok(None) => {}
        }
        if folder.is_none() && depth > 0 {
            continue;
        }
        let children = match fs::read_dir(&dir) {
            Ok(children) => children,
            Err(err) if dir == root => return Err(err.into()),
            Err(_) => {
                result.skipped += 1;
                continue;
            }
        };
        for child in children {
            if remaining == 0 || result.entries.len() >= MAX_RESULTS {
                result.truncated = true;
                break 'scan;
            }
            remaining -= 1;
            let Ok((path, kind)) = child.and_then(|item| Ok((item.path(), item.file_type()?)))
            else {
                result.skipped += 1;
                continue;
            };
            if kind.is_dir() {
                if depth < 12 {
                    pending.push((path, depth + 1));
                } else {
                    result.truncated = true;
                }
            } else if folder.is_some() && kind.is_file() {
                match inspect_file(&path) {
                    Ok(Some(entry)) => result.entries.push(entry),
                    Ok(None) => {}
                    Err(_) => result.skipped += 1,
                }
            }
        }
    }
    result
        .entries
        .sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.path.clone()));
    Ok(result)
}

fn inspect_file(path: &Path) -> std::io::Result<Option<DiscoveryEntry>> {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    let (kind, name, detail) = match extension.to_str() {
        Some("exe") => {
            let Some(arch) = pe::executable_arch(&mut fs::File::open(path)?)? else {
                return Ok(None);
            };
            ("executable", stem.to_owned(), format!("Windows · {arch}"))
        }
        Some("lnk") => {
            // Shell Link header size and CLSID. Never resolve or invoke its target.
            let mut header = [0; 76];
            fs::File::open(path)?.read_exact(&mut header)?;
            if header[..20]
                != [
                    76, 0, 0, 0, 1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70,
                ]
            {
                return Ok(None);
            }
            (
                "shortcut",
                stem.to_owned(),
                "Windows shortcut · Target unverified".into(),
            )
        }
        Some("acf") => {
            let Some(id) = stem.strip_prefix("appmanifest_") else {
                return Ok(None);
            };
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(None);
            }
            let mut text = String::new();
            fs::File::open(path)?
                .take(262145)
                .read_to_string(&mut text)?;
            if text.len() > 262144 {
                return Ok(None);
            }
            let values = parse_key_values(&text);
            if values.get("appid").map(String::as_str) != Some(id) {
                return Ok(None);
            }
            let name = values
                .get("name")
                .filter(|s| !s.trim().is_empty() && s.len() <= 1024)
                .cloned()
                .unwrap_or_else(|| format!("Steam app {id}"));
            ("steam", name, format!("Steam App ID {id}"))
        }
        _ => return Ok(None),
    };
    Ok(Some(DiscoveryEntry {
        kind,
        name,
        detail,
        path: path.to_path_buf(),
        module_id: None,
        icon_source: (kind == "executable").then(|| path.to_path_buf()),
    }))
}
