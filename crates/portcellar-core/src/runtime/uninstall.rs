use super::cellar::{backup_container_saves, CellarSpace};
use super::managed_files::{confined, invalid};
use super::ManagedInstallation;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const APP_BUNDLE_ID: &str = "org.portcellar.PortCellar";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallTarget {
    pub kind: String,
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallOptions {
    pub keep_saves: bool,
    pub remove_app: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_path: Option<PathBuf>,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            keep_saves: true,
            remove_app: false,
            app_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallPlan {
    pub cellar_root: PathBuf,
    pub keep_saves: bool,
    pub targets: Vec<UninstallTarget>,
    pub preserved: Vec<PathBuf>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallReport {
    pub removed: Vec<PathBuf>,
    pub preserved: Vec<PathBuf>,
    pub freed_bytes: u64,
    pub stopped_sessions: usize,
}

pub fn plan_uninstall(cellar: &CellarSpace, options: &UninstallOptions) -> UninstallPlan {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    plan_uninstall_with_home(cellar, home.as_deref(), options)
}

pub fn execute_uninstall(
    cellar: &CellarSpace,
    options: &UninstallOptions,
) -> Result<UninstallReport> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    execute_uninstall_with_home(cellar, home.as_deref(), options)
}

pub(crate) fn plan_uninstall_with_home(
    cellar: &CellarSpace,
    home: Option<&Path>,
    options: &UninstallOptions,
) -> UninstallPlan {
    let mut targets = Vec::new();
    let mut preserved = Vec::new();

    let cellar_subdirs: &[(&str, &str)] = &[
        ("runtimes", "runtimes"),
        ("cache", "cache"),
        ("stores", "stores"),
        ("installations", "installations"),
        ("library", "library"),
        ("d3dmetal", "d3dmetal"),
        ("analysis", "analysis"),
        ("drafts", "drafts"),
        ("local", "local"),
    ];
    for (kind, rel) in cellar_subdirs {
        let p = cellar.root().join(rel);
        if path_exists(&p) {
            targets.push(UninstallTarget {
                kind: (*kind).to_string(),
                bytes: entry_bytes(&p),
                path: p,
            });
        }
    }

    // Linked containers live on other drives. Remove only verified ones, and report the rest.
    for root in cellar.linked_installations() {
        if matches!(ManagedInstallation::discover(&root), Ok(Some(_))) {
            targets.push(UninstallTarget {
                kind: "installations".into(),
                bytes: entry_bytes(&root),
                path: root,
            });
        } else {
            preserved.push(root);
        }
    }

    let saves_dir = cellar.saves_dir();
    if path_exists(&saves_dir) {
        if options.keep_saves {
            preserved.push(saves_dir);
        } else {
            targets.push(UninstallTarget {
                kind: "saves".into(),
                bytes: entry_bytes(&saves_dir),
                path: saves_dir,
            });
        }
    }

    if let Some(home_dir) = home {
        for (kind, rel) in macos_library_paths() {
            let p = home_dir.join(rel);
            if path_exists(&p) {
                targets.push(UninstallTarget {
                    kind: kind.to_string(),
                    bytes: entry_bytes(&p),
                    path: p,
                });
            }
        }
    }

    if options.remove_app {
        for app in candidate_app_bundles(home, options.app_path.as_deref()) {
            if is_portcellar_app_bundle(&app) {
                targets.push(UninstallTarget {
                    kind: "app-bundle".into(),
                    bytes: entry_bytes(&app),
                    path: app,
                });
            }
        }
    }

    let total_bytes = targets.iter().map(|t| t.bytes).sum();
    UninstallPlan {
        cellar_root: cellar.root().to_path_buf(),
        keep_saves: options.keep_saves,
        targets,
        preserved,
        total_bytes,
    }
}

pub(crate) fn execute_uninstall_with_home(
    cellar: &CellarSpace,
    home: Option<&Path>,
    options: &UninstallOptions,
) -> Result<UninstallReport> {
    if let Some(app_path) = &options.app_path {
        if options.remove_app && path_exists(app_path) && !is_portcellar_app_bundle(app_path) {
            return Err(invalid(format!(
                "refusing to remove {}: not a PortCellar app bundle ({APP_BUNDLE_ID})",
                app_path.display()
            )));
        }
    }

    let mut stopped_sessions = 0usize;
    let saves_dir = cellar.saves_dir();
    let mut returned_games = Vec::new();
    let mut containers = cellar.linked_installations();
    for container_parent in [cellar.installations_dir(), cellar.stores_dir()] {
        if let Ok(entries) = fs::read_dir(&container_parent) {
            containers.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
    for root in containers {
        // Links themselves are refused here; their targets are listed above.
        if let Ok(inst) = ManagedInstallation::load(&root) {
            if inst.stop(Duration::from_secs(10)).is_ok() {
                stopped_sessions += 1;
            }
            if options.keep_saves {
                let id = root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("container");
                let _ = backup_container_saves(&root, id, &saves_dir);
            }
        }
        if let Some(game) = ManagedInstallation::return_moved_game(&root)? {
            if game.starts_with(cellar.root()) {
                return Err(invalid(format!(
                    "move {} out of PortCellar's data folder first; it is the only copy of that game",
                    game.display()
                )));
            }
            returned_games.push(game);
        }
    }

    let plan = plan_uninstall_with_home(cellar, home, options);
    let mut removed = Vec::new();
    let mut freed_bytes = 0u64;

    for target in &plan.targets {
        if !path_exists(&target.path) {
            continue;
        }
        remove_path(&target.path)?;
        freed_bytes += target.bytes;
        removed.push(target.path.clone());
    }

    if !options.keep_saves && cellar.root().is_dir() {
        let is_app_support = cellar
            .root()
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "PortCellar" || n == ".portcellar");
        if is_app_support {
            let empty = fs::read_dir(cellar.root())
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if empty {
                let _ = fs::remove_dir(cellar.root());
                removed.push(cellar.root().to_path_buf());
            }
        }
    }

    let mut preserved = plan.preserved;
    preserved.extend(returned_games);
    if options.keep_saves && saves_dir.is_dir() && !preserved.contains(&saves_dir) {
        preserved.push(saves_dir);
    }

    Ok(UninstallReport {
        removed,
        preserved,
        freed_bytes,
        stopped_sessions,
    })
}

fn macos_library_paths() -> &'static [(&'static str, &'static str)] {
    &[
        ("macos-cache", "Library/Caches/org.portcellar.PortCellar"),
        ("macos-cache", "Library/Caches/org.portcellar.wineloader"),
        ("macos-cache", "Library/Caches/PortCellar"),
        (
            "macos-preferences",
            "Library/Preferences/org.portcellar.PortCellar.plist",
        ),
        (
            "macos-preferences",
            "Library/Preferences/org.portcellar.wineloader.plist",
        ),
        (
            "macos-saved-state",
            "Library/Saved Application State/org.portcellar.PortCellar.savedState",
        ),
        (
            "macos-http-storage",
            "Library/HTTPStorages/org.portcellar.PortCellar",
        ),
        ("macos-webkit", "Library/WebKit/org.portcellar.PortCellar"),
        ("macos-logs", "Library/Logs/PortCellar"),
    ]
}

fn candidate_app_bundles(home: Option<&Path>, explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = explicit {
        out.push(p.to_path_buf());
    } else {
        out.push(PathBuf::from("/Applications/PortCellar.app"));
        if let Some(h) = home {
            out.push(h.join("Applications/PortCellar.app"));
        }
    }
    out
}

pub(crate) fn is_portcellar_app_bundle(app: &Path) -> bool {
    let Ok(plist) = confined(app, "Contents/Info.plist") else {
        return false;
    };
    if !plist.is_file() {
        return false;
    }
    Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|id| id.trim() == APP_BUNDLE_ID)
}

fn path_exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn remove_path(p: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() || meta.is_file() {
        fs::remove_file(p)?;
    } else if meta.is_dir() {
        fs::remove_dir_all(p)?;
    }
    Ok(())
}

fn entry_bytes(root: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(root) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_mock_env(tag: &str) -> (PathBuf, CellarSpace, PathBuf) {
        let tmp = std::env::temp_dir().join(format!("pc-uninstall-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let cellar_root = home.join("Library/Application Support/PortCellar");
        let cellar = CellarSpace::at(&cellar_root);
        cellar.ensure_layout().unwrap();
        fs::write(cellar.cache_dir().join("vc.exe"), vec![1u8; 1024]).unwrap();
        fs::write(cellar.runtimes_dir().join("rt.bin"), vec![2u8; 2048]).unwrap();
        fs::write(cellar.saves_dir().join("slot1.sav"), b"save-data").unwrap();
        fs::create_dir_all(home.join("Library/Caches/org.portcellar.PortCellar")).unwrap();
        fs::write(
            home.join("Library/Caches/org.portcellar.PortCellar/cache.db"),
            vec![3u8; 512],
        )
        .unwrap();
        fs::create_dir_all(home.join("Library/Preferences")).unwrap();
        fs::write(
            home.join("Library/Preferences/org.portcellar.PortCellar.plist"),
            b"plist",
        )
        .unwrap();
        fs::create_dir_all(
            home.join("Library/Saved Application State/org.portcellar.PortCellar.savedState"),
        )
        .unwrap();
        (tmp, cellar, home)
    }

    #[test]
    fn uninstall_preserves_saves_when_requested_and_cleans_caches() {
        let (tmp, cellar, home) = make_mock_env("keep-saves");
        let opts = UninstallOptions {
            keep_saves: true,
            remove_app: false,
            app_path: None,
        };
        let plan = plan_uninstall_with_home(&cellar, Some(&home), &opts);
        assert!(plan.total_bytes >= 3584);
        assert!(plan.preserved.contains(&cellar.saves_dir()));
        assert!(cellar.cache_dir().exists());

        let report = execute_uninstall_with_home(&cellar, Some(&home), &opts).unwrap();
        assert!(!cellar.cache_dir().exists());
        assert!(!cellar.runtimes_dir().exists());
        assert!(!home
            .join("Library/Caches/org.portcellar.PortCellar")
            .exists());
        assert!(!home
            .join("Library/Preferences/org.portcellar.PortCellar.plist")
            .exists());
        assert!(cellar.saves_dir().join("slot1.sav").is_file());
        assert!(report.preserved.contains(&cellar.saves_dir()));
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn uninstall_removes_everything_and_refuses_foreign_app_bundle() {
        let (tmp, cellar, home) = make_mock_env("full");
        let foreign_app = tmp.join("Other.app");
        fs::create_dir_all(foreign_app.join("Contents")).unwrap();
        fs::write(
            foreign_app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.example.Other</string></dict></plist>"#,
        )
        .unwrap();
        let bad_opts = UninstallOptions {
            keep_saves: false,
            remove_app: true,
            app_path: Some(foreign_app.clone()),
        };
        assert!(execute_uninstall_with_home(&cellar, Some(&home), &bad_opts).is_err());
        assert!(foreign_app.is_dir());

        let opts = UninstallOptions {
            keep_saves: false,
            remove_app: false,
            app_path: None,
        };
        execute_uninstall_with_home(&cellar, Some(&home), &opts).unwrap();
        assert!(!cellar.root().exists());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
