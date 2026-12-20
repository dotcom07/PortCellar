//! Read-only Steam and GOG library integration for Cellar Space.
//!
//! Discovers installed Windows Steam games (`appmanifest_*.acf` and `libraryfolders.vdf`)
//! and GOG games (`goggame-*.info`) without starting Wine or reading credentials/tokens.

use super::cellar::{discover_gog_games, CellarSpace, GogGameInfo, SUPPORT_EXECUTABLES};
use super::managed_files::{invalid, read_record, write_record};
use crate::{parse_key_values, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const STEAM_LIBRARIES_FILE: &str = "steam-libraries.toml";
/// Preferred drive letters for user-mounted external Steam library drives.
/// Avoids C: (drive_c), D: (Wine removable/DMG auto-mount), G: (Cellar shared drive),
/// L: (logs), R: (runtime share), S: (saves), and Z: (host root).
const STEAM_LIBRARY_DRIVE_POOL: &[char] = &[
    'e', 'f', 'h', 'i', 'j', 'k', 'm', 'n', 'o', 'p', 'q', 't', 'u', 'v', 'w', 'x', 'y',
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryDrive {
    /// Uppercase Windows drive letter (e.g. `"E"`).
    pub drive: String,
    /// Host directory mapped to `<drive>:\` inside the Steam Wine prefix.
    pub path: PathBuf,
    /// Whether `path` currently exists on disk (false when an external SSD is unplugged).
    pub mounted: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamLibrariesRecord {
    #[serde(default)]
    libraries: Vec<SteamLibraryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamLibraryEntry {
    drive: String,
    path: PathBuf,
}

fn steam_libraries_path(cellar: &CellarSpace) -> PathBuf {
    cellar.stores_dir().join(STEAM_LIBRARIES_FILE)
}

fn read_steam_libraries_record(cellar: &CellarSpace) -> SteamLibrariesRecord {
    read_record(&steam_libraries_path(cellar)).unwrap_or_default()
}

fn write_steam_libraries_record(cellar: &CellarSpace, record: &SteamLibrariesRecord) -> Result<()> {
    let path = steam_libraries_path(cellar);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("toml.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    write_record(&tmp, record)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn steam_dosdevices_dir(cellar: &CellarSpace) -> PathBuf {
    cellar.stores_dir().join("steam/prefix/dosdevices")
}

fn validate_steam_drive_letter(letter: char) -> Result<char> {
    let lower = letter.to_ascii_lowercase();
    if !STEAM_LIBRARY_DRIVE_POOL.contains(&lower) {
        return Err(invalid(format!(
            "drive letter '{letter}' is reserved or unsupported; choose one of E, F, H-K, M-Q, T-Y"
        )));
    }
    Ok(lower)
}

/// List configured external/custom Steam library drives (read-only).
pub fn list_steam_libraries(cellar: &CellarSpace) -> Vec<SteamLibraryDrive> {
    read_steam_libraries_record(cellar)
        .libraries
        .into_iter()
        .map(|entry| SteamLibraryDrive {
            drive: entry.drive.to_ascii_uppercase(),
            mounted: entry.path.is_dir(),
            path: entry.path,
        })
        .collect()
}

/// Map a local or external-SSD directory to a dedicated Windows drive letter in Steam's
/// Wine prefix via `dosdevices/<letter>:`. Creates `<path>/steamapps` if absent so Steam
/// and PortCellar can discover games there immediately.
pub fn add_steam_library(
    cellar: &CellarSpace,
    path: &Path,
    preferred_drive: Option<char>,
) -> Result<SteamLibraryDrive> {
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        return Err(invalid("Steam library path must be an existing directory"));
    }
    let canonical = path.canonicalize()?;
    if canonical == Path::new("/") {
        return Err(invalid(
            "cannot mount the host root directory as a Steam library",
        ));
    }
    let mut record = read_steam_libraries_record(cellar);
    if let Some(existing) = record.libraries.iter().find(|e| e.path == canonical) {
        let _ = sync_steam_library_symlinks(cellar);
        return Ok(SteamLibraryDrive {
            drive: existing.drive.to_ascii_uppercase(),
            path: existing.path.clone(),
            mounted: existing.path.is_dir(),
        });
    }
    let used: BTreeSet<char> = record
        .libraries
        .iter()
        .filter_map(|e| e.drive.chars().next().map(|c| c.to_ascii_lowercase()))
        .collect();
    let dosdevices = steam_dosdevices_dir(cellar);
    let chosen = if let Some(requested) = preferred_drive {
        let lower = validate_steam_drive_letter(requested)?;
        if used.contains(&lower) {
            return Err(invalid(format!(
                "drive {} is already assigned to another Steam library",
                lower.to_ascii_uppercase()
            )));
        }
        let link = dosdevices.join(format!("{lower}:"));
        if fs::symlink_metadata(&link).is_ok()
            && fs::read_link(&link).ok().as_deref() != Some(canonical.as_path())
        {
            return Err(invalid(format!(
                "drive {} is already in use in the Steam Wine prefix",
                lower.to_ascii_uppercase()
            )));
        }
        lower
    } else {
        STEAM_LIBRARY_DRIVE_POOL
            .iter()
            .copied()
            .find(|&letter| {
                !used.contains(&letter)
                    && fs::symlink_metadata(dosdevices.join(format!("{letter}:"))).is_err()
            })
            .ok_or_else(|| invalid("no free Windows drive letters left for Steam libraries"))?
    };

    // Ensure `steamapps/` exists so Steam accepts the folder and discovery can scan it.
    fs::create_dir_all(canonical.join("steamapps"))?;

    let entry = SteamLibraryEntry {
        drive: chosen.to_string(),
        path: canonical.clone(),
    };
    record.libraries.push(entry);
    record.libraries.sort_by(|a, b| a.drive.cmp(&b.drive));
    write_steam_libraries_record(cellar, &record)?;
    sync_steam_library_symlinks(cellar)?;

    Ok(SteamLibraryDrive {
        drive: chosen.to_ascii_uppercase().to_string(),
        path: canonical,
        mounted: true,
    })
}

/// Unlink a Steam library drive by drive letter (e.g. `"E"` or `"E:"`) or host path.
/// Removes only the Wine `dosdevices` symlink and PortCellar config entry; never deletes games.
pub fn remove_steam_library(
    cellar: &CellarSpace,
    drive_or_path: &str,
) -> Result<SteamLibraryDrive> {
    let query = drive_or_path.trim();
    if query.is_empty() {
        return Err(invalid("specify a drive letter or path to remove"));
    }
    let drive_query = query.trim_end_matches(':');
    let canonical_query = Path::new(query).canonicalize().ok();
    let mut record = read_steam_libraries_record(cellar);
    let idx = record
        .libraries
        .iter()
        .position(|e| {
            (drive_query.len() == 1 && e.drive.eq_ignore_ascii_case(drive_query))
                || e.path == Path::new(query)
                || canonical_query.as_deref() == Some(e.path.as_path())
        })
        .ok_or_else(|| invalid(format!("no Steam library drive matched '{query}'")))?;
    let removed = record.libraries.remove(idx);
    write_steam_libraries_record(cellar, &record)?;

    let link =
        steam_dosdevices_dir(cellar).join(format!("{}:", removed.drive.to_ascii_lowercase()));
    if let Ok(meta) = fs::symlink_metadata(&link) {
        if meta.file_type().is_symlink()
            && fs::read_link(&link).ok().as_deref() == Some(removed.path.as_path())
        {
            let _ = fs::remove_file(&link);
        }
    }

    Ok(SteamLibraryDrive {
        drive: removed.drive.to_ascii_uppercase(),
        mounted: removed.path.is_dir(),
        path: removed.path,
    })
}

/// Ensure every currently-mounted configured Steam library has its `dosdevices/<letter>:` symlink.
/// Unplugged external drives are skipped without error.
#[cfg(unix)]
pub(crate) fn sync_steam_library_symlinks(cellar: &CellarSpace) -> Result<Vec<(String, PathBuf)>> {
    let record = read_steam_libraries_record(cellar);
    let dosdevices = steam_dosdevices_dir(cellar);
    let mut mounted = Vec::new();
    for entry in record.libraries {
        let Some(letter) = entry.drive.chars().next().map(|c| c.to_ascii_lowercase()) else {
            continue;
        };
        if validate_steam_drive_letter(letter).is_err() || !entry.path.is_dir() {
            continue;
        }
        if dosdevices.is_dir() {
            let link = dosdevices.join(format!("{letter}:"));
            match fs::symlink_metadata(&link) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    if fs::read_link(&link).ok().as_deref() != Some(entry.path.as_path()) {
                        fs::remove_file(&link)?;
                        std::os::unix::fs::symlink(&entry.path, &link)?;
                    }
                }
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    std::os::unix::fs::symlink(&entry.path, &link)?;
                }
                Err(error) => return Err(error.into()),
            }
        }
        mounted.push((letter.to_string(), entry.path));
    }
    Ok(mounted)
}

#[cfg(not(unix))]
pub(crate) fn sync_steam_library_symlinks(_cellar: &CellarSpace) -> Result<Vec<(String, PathBuf)>> {
    Ok(Vec::new())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamInstalledGame {
    pub app_id: String,
    pub name: String,
    pub install_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub size_on_disk: u64,
    pub ready: bool,
}

/// Discover installed Steam games inside PortCellar's managed Steam store, shared
/// Cellar Steam library (`<CELLAR_ROOT>/library/steam/`), and any mounted external
/// Steam library drives (`dosdevices/<letter>:` / `steam-libraries.toml`). Completely read-only.
pub fn discover_managed_steam_games(cellar: &CellarSpace) -> Vec<SteamInstalledGame> {
    discover_managed_steam_games_with_options(cellar, true)
}

pub(crate) fn discover_managed_steam_games_with_options(
    cellar: &CellarSpace,
    include_external: bool,
) -> Vec<SteamInstalledGame> {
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

    let mut push_library_root = |host: PathBuf| {
        if !include_external && !host.starts_with(cellar.root()) {
            return;
        }
        for candidate in [host.join("steamapps"), host.join("SteamLibrary/steamapps")] {
            if candidate.is_dir() && !steamapps_dirs.contains(&candidate) {
                steamapps_dirs.push(candidate);
            }
        }
    };

    // Parse any additional library roots referenced in `libraryfolders.vdf` (resolving
    // every Windows drive letter through the Steam prefix's `dosdevices/<letter>:` symlink).
    for vdf in [
        store_steam.join("config/libraryfolders.vdf"),
        store_steam.join("steamapps/libraryfolders.vdf"),
    ] {
        if vdf.is_file() {
            for win_path in parse_steam_library_paths(&vdf) {
                if let Some(host) = resolve_steam_library_host_path(cellar, &win_path) {
                    push_library_root(host);
                }
            }
        }
    }

    // Also include configured external Steam library drives directly when mounted.
    if include_external {
        for drive in list_steam_libraries(cellar) {
            if drive.mounted {
                push_library_root(drive.path);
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
    let normalized = win_path.trim().replace('\\', "/");
    let bytes = normalized.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let letter = (bytes[0] as char).to_ascii_lowercase();
    let rest = normalized[2..].trim_start_matches('/');
    // Reject traversal components inside untrusted VDF paths.
    let mut safe_rest = PathBuf::new();
    for component in Path::new(rest).components() {
        match component {
            Component::Normal(part) => safe_rest.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }

    // 1. Generalized symlink resolution through the Steam Wine prefix's `dosdevices/<letter>:`.
    let dosdevices = steam_dosdevices_dir(cellar);
    let link = dosdevices.join(format!("{letter}:"));
    let base = if let Ok(target) = fs::read_link(&link) {
        if target.is_absolute() {
            target
        } else {
            dosdevices.join(target)
        }
    } else if let Some(entry) = read_steam_libraries_record(cellar)
        .libraries
        .into_iter()
        .find(|e| e.drive.eq_ignore_ascii_case(&letter.to_string()))
    {
        entry.path
    } else {
        match letter {
            'g' => cellar.steam_library_dir(),
            'c' => cellar.stores_dir().join("steam/prefix/drive_c"),
            _ => return None,
        }
    };

    Some(if safe_rest.as_os_str().is_empty() {
        base
    } else {
        base.join(safe_rest)
    })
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

    #[test]
    fn external_steam_library_mounts_symlink_resolves_vdf_and_unlinks_without_deleting_games() {
        let tmp = std::env::temp_dir().join(format!("pc-ext-steam-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cellar_root = tmp.join("cellar");
        let ext_ssd = tmp.join("external-ssd/SteamLibrary");
        let cellar = CellarSpace::at(&cellar_root);

        let dosdevices = cellar.stores_dir().join("steam/prefix/dosdevices");
        let steam_cfg = cellar
            .stores_dir()
            .join("steam/prefix/drive_c/Steam/config");
        fs::create_dir_all(&dosdevices).unwrap();
        fs::create_dir_all(&steam_cfg).unwrap();
        fs::create_dir_all(&ext_ssd).unwrap();

        // Adding the external directory assigns drive E: and creates the symlink + steamapps/.
        let added = add_steam_library(&cellar, &ext_ssd, None).unwrap();
        assert_eq!(added.drive, "E");
        assert!(added.mounted);
        assert!(ext_ssd.join("steamapps").is_dir());
        assert_eq!(
            fs::read_link(dosdevices.join("e:")).unwrap(),
            ext_ssd.canonicalize().unwrap()
        );

        // Steam writes E:\ into libraryfolders.vdf and installs a game on the external SSD.
        fs::write(
            steam_cfg.join("libraryfolders.vdf"),
            "\"libraryfolders\"\n{\n  \"1\" { \"path\" \"E:\\\\\" }\n}\n",
        )
        .unwrap();
        fs::write(
            ext_ssd.join("steamapps/appmanifest_1086940.acf"),
            "\"AppState\"\n{\n\"appid\" \"1086940\"\n\"name\" \"Baldur's Gate 3\"\n\"installdir\" \"Baldurs Gate 3\"\n\"SizeOnDisk\" \"150000000000\"\n\"StateFlags\" \"4\"\n}\n",
        )
        .unwrap();

        // Full discovery finds the game on E:\; `--skip-linked` skips external drives.
        let full = discover_managed_steam_games(&cellar);
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].app_id, "1086940");
        assert_eq!(full[0].name, "Baldur's Gate 3");
        let local_only = discover_managed_steam_games_with_options(&cellar, false);
        assert!(local_only.is_empty());

        // Traversal inside untrusted VDF paths is rejected.
        assert_eq!(
            resolve_steam_library_host_path(&cellar, r"E:\..\..\etc"),
            None
        );

        // Removing the drive unlinks the symlink without deleting the external SSD files.
        let removed = remove_steam_library(&cellar, "E:").unwrap();
        assert_eq!(removed.drive, "E");
        assert!(list_steam_libraries(&cellar).is_empty());
        assert!(fs::symlink_metadata(dosdevices.join("e:")).is_err());
        assert!(ext_ssd.join("steamapps/appmanifest_1086940.acf").is_file());

        fs::remove_dir_all(&tmp).unwrap();
    }
}
