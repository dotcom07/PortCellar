//! Read-only Steam and GOG library integration for Cellar Space.
//!
//! Discovers installed Windows Steam games (`appmanifest_*.acf` and `libraryfolders.vdf`)
//! and GOG games (`goggame-*.info`) without starting Wine or reading credentials/tokens.

use super::cellar::{discover_gog_games, CellarSpace, GogGameInfo, SUPPORT_EXECUTABLES};
use crate::{parse_key_values, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamInstalledGame {
    pub app_id: String,
    pub name: String,
    pub install_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub size_on_disk: u64,
    pub ready: bool,
}

/// Discover installed Steam games inside PortCellar's managed Steam store and shared
/// Cellar Steam library (`<CELLAR_ROOT>/library/steam/`). Completely read-only.
pub fn discover_managed_steam_games(cellar: &CellarSpace) -> Vec<SteamInstalledGame> {
    let mut steamapps_dirs = Vec::new();
    let store_steam = cellar.stores_dir().join("steam/prefix/drive_c/Steam");
    let store_steamapps = store_steam.join("steamapps");
    if store_steamapps.is_dir() {
        steamapps_dirs.push(store_steamapps);
    }
    let shared_steamapps = cellar.steam_library_dir().join("steamapps");
    if shared_steamapps.is_dir() {
        steamapps_dirs.push(shared_steamapps);
    }

    // Parse any additional library roots referenced in `libraryfolders.vdf`.
    for vdf in [
        store_steam.join("config/libraryfolders.vdf"),
        store_steam.join("steamapps/libraryfolders.vdf"),
    ] {
        if vdf.is_file() {
            for win_path in parse_steam_library_paths(&vdf) {
                if let Some(host) = resolve_steam_library_host_path(cellar, &win_path) {
                    let apps = host.join("steamapps");
                    if apps.is_dir() && !steamapps_dirs.contains(&apps) {
                        steamapps_dirs.push(apps);
                    }
                }
            }
        }
    }

    let mut seen_ids = BTreeSet::new();
    let mut games = Vec::new();
    for dir in steamapps_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(game) = parse_steam_manifest(&path, &dir) {
                // Skip Steamworks Common Redistributables (228980) from player game list.
                if game.app_id == "228980" {
                    continue;
                }
                if seen_ids.insert(game.app_id.clone()) {
                    games.push(game);
                }
            }
        }
    }
    games.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.app_id.cmp(&b.app_id))
    });
    games
}

fn parse_steam_manifest(path: &Path, steamapps: &Path) -> Option<SteamInstalledGame> {
    let name = path.file_name()?.to_str()?;
    let id = name.strip_prefix("appmanifest_")?.strip_suffix(".acf")?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(262_145)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > 262_144 {
        return None;
    }
    let values = parse_key_values(&text);
    if values.get("appid").map(String::as_str) != Some(id) {
        return None;
    }
    let title = values
        .get("name")
        .filter(|s| !s.trim().is_empty() && s.len() <= 1024)
        .cloned()
        .unwrap_or_else(|| format!("Steam app {id}"));
    let installdir_name = values.get("installdir").cloned().unwrap_or_default();
    let install_dir = if installdir_name.is_empty() {
        steamapps.join("common")
    } else {
        steamapps.join("common").join(installdir_name)
    };
    let size_on_disk = values
        .get("SizeOnDisk")
        .or_else(|| values.get("sizeondisk"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    // Steam StateFlags bit 4 = FullyInstalled.
    let state_flags = values
        .get("StateFlags")
        .or_else(|| values.get("stateflags"))
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    Some(SteamInstalledGame {
        app_id: id.to_owned(),
        name: title,
        install_dir,
        manifest_path: path.to_path_buf(),
        size_on_disk,
        ready: (state_flags & 4) != 0,
    })
}

impl SteamInstalledGame {
    /// The executable whose icon stands for the game. Steam manifests do not name one, so take
    /// the largest in the outermost folder that has any, leaving out installers and reporters.
    pub(crate) fn icon_exe(&self) -> Option<PathBuf> {
        let mut level = vec![self.install_dir.clone()];
        for _ in 0..4 {
            let mut folders = Vec::new();
            let mut best: Option<(u64, PathBuf)> = None;
            // shortcut: reads at most 200 folders a level, raise it if a game lists no icon.
            for entry in level
                .iter()
                .take(200)
                .filter_map(|dir| fs::read_dir(dir).ok())
                .flat_map(|entries| entries.flatten())
            {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if meta.is_file()
                    && name.ends_with(".exe")
                    && !SUPPORT_EXECUTABLES.iter().any(|part| name.contains(part))
                {
                    best = best.max(Some((meta.len(), path)));
                }
            }
            if let Some((_, path)) = best {
                return Some(path);
            }
            level = folders;
        }
        None
    }
}

/// Extract Windows library paths (`"path" "..."`) from Steam's `libraryfolders.vdf`.
pub(crate) fn parse_steam_library_paths(vdf: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(vdf) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let tokens: Vec<&str> = trimmed.split('"').collect();
        if tokens.len() >= 4 && tokens[1].eq_ignore_ascii_case("path") {
            let value = tokens[3].replace("\\\\", "\\");
            if !value.is_empty() {
                paths.push(value);
            }
        }
    }
    paths
}

fn resolve_steam_library_host_path(cellar: &CellarSpace, win_path: &str) -> Option<PathBuf> {
    let normalized = win_path.replace('\\', "/");
    if let Some(rest) = normalized
        .strip_prefix("G:/")
        .or_else(|| normalized.strip_prefix("g:/"))
    {
        let base = cellar.steam_library_dir();
        return Some(if rest.is_empty() {
            base
        } else {
            base.join(rest)
        });
    }
    if normalized.eq_ignore_ascii_case("G:") {
        return Some(cellar.steam_library_dir());
    }
    if let Some(rest) = normalized
        .strip_prefix("C:/")
        .or_else(|| normalized.strip_prefix("c:/"))
    {
        return Some(cellar.stores_dir().join("steam/prefix/drive_c").join(rest));
    }
    None
}

/// Discover installed GOG games under both `<CELLAR_ROOT>/library/gog/` and
/// the managed GOG Galaxy store prefix. Completely read-only.
pub fn discover_managed_gog_games(cellar: &CellarSpace) -> Result<Vec<GogGameInfo>> {
    let mut games = discover_gog_games(&cellar.gog_library_dir())?;
    let galaxy_games = cellar
        .stores_dir()
        .join("gog-galaxy/prefix/drive_c/Program Files (x86)/GOG Galaxy/Games");
    for g in discover_gog_games(&galaxy_games)? {
        if !games.iter().any(|existing| existing.game_id == g.game_id) {
            games.push(g);
        }
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_steam_games_from_shared_g_library_and_store_prefix() {
        let tmp = std::env::temp_dir().join(format!("pc-store-lib-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar = CellarSpace::at(&tmp);
        let store_apps = cellar
            .stores_dir()
            .join("steam/prefix/drive_c/Steam/steamapps");
        let shared_apps = cellar.steam_library_dir().join("steamapps");
        fs::create_dir_all(&store_apps).unwrap();
        fs::create_dir_all(&shared_apps).unwrap();
        fs::write(
            store_apps.join("appmanifest_250900.acf"),
            "\"AppState\"\n{\n\"appid\" \"250900\"\n\"name\" \"The Binding of Isaac: Rebirth\"\n\"installdir\" \"The Binding of Isaac Rebirth\"\n\"SizeOnDisk\" \"512000\"\n\"StateFlags\" \"4\"\n}\n",
        )
        .unwrap();
        fs::write(
            shared_apps.join("appmanifest_228980.acf"),
            "\"AppState\"\n{\n\"appid\" \"228980\"\n\"name\" \"Steamworks Common Redistributables\"\n\"StateFlags\" \"4\"\n}\n",
        )
        .unwrap();
        fs::write(
            shared_apps.join("appmanifest_413150.acf"),
            "\"AppState\"\n{\n\"appid\" \"413150\"\n\"name\" \"Stardew Valley\"\n\"installdir\" \"Stardew Valley\"\n\"SizeOnDisk\" \"700000\"\n\"StateFlags\" \"4\"\n}\n",
        )
        .unwrap();

        let games = discover_managed_steam_games(&cellar);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].name, "Stardew Valley");
        assert_eq!(games[0].app_id, "413150");
        assert!(games[0].ready);
        assert_eq!(games[1].name, "The Binding of Isaac: Rebirth");
        assert_eq!(games[1].app_id, "250900");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn steam_icon_comes_from_the_outermost_game_executable() {
        let tmp = std::env::temp_dir().join(format!("pc-steam-icon-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("Game/Binaries")).unwrap();
        let game = SteamInstalledGame {
            app_id: "1".into(),
            name: "Example".into(),
            install_dir: tmp.clone(),
            manifest_path: tmp.join("appmanifest_1.acf"),
            size_on_disk: 0,
            ready: true,
        };
        fs::write(tmp.join("UnityCrashHandler64.exe"), [0; 90]).unwrap();
        assert_eq!(game.icon_exe(), None);
        let nested = tmp.join("Game/Binaries/Example-Shipping.exe");
        fs::write(&nested, [0; 80]).unwrap();
        assert_eq!(game.icon_exe(), Some(nested));
        fs::write(tmp.join("tool.exe"), [0; 10]).unwrap();
        fs::write(tmp.join("Example.EXE"), [0; 20]).unwrap();
        assert_eq!(game.icon_exe(), Some(tmp.join("Example.EXE")));
        fs::remove_dir_all(&tmp).unwrap();
    }
}
