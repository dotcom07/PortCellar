//! Common Windows runtime dependency provisioner for Cellar containers and launchers.
//!
//! Covers open-source/vendor-official prerequisites required by most modern Windows
//! games and launchers (CJK/core font replacements, Visual C++ Redistributable x86/x64,
//! d3dcompiler_47 without DLL overrides, and optional .NET Desktop Runtime 8).

use super::{
    cellar::CellarSpace,
    managed_files::{confined, invalid, sha256, write_record},
    ManagedInstallation,
};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

#[derive(Debug, Clone, Serialize)]
pub struct DependencyInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub expands_to: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvisionStep {
    pub dependency_id: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub(crate) enum DependencyAction {
    FontReplacements,
    Installer {
        file: &'static str,
        url: &'static str,
        max_bytes: u64,
        args: &'static [&'static str],
    },
    /// Self-extracting archive whose first invocation unpacks into `extract_subdir`
    /// below `drive_c`, followed by running `setup_exe` inside that extracted folder.
    SelfExtractingInstaller {
        file: &'static str,
        url: &'static str,
        max_bytes: u64,
        extract_subdir: &'static str,
        extract_args_prefix: &'static [&'static str],
        target_flag_prefix: &'static str,
        setup_exe: &'static str,
        setup_args: &'static [&'static str],
    },
    SystemDllCopy {
        file: &'static str,
        url: &'static str,
        max_bytes: u64,
        windows_subdir: &'static str,
        target_name: &'static str,
    },
    Meta(&'static [&'static str]),
}

#[derive(Debug, Clone)]
pub(crate) struct DependencySpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub action: DependencyAction,
}

const CATALOG: &[DependencySpec] = &[
    DependencySpec {
        id: "base-fonts",
        name: "Core and CJK macOS Font Replacements",
        description: "Maps common Windows Latin and Korean/Japanese/Chinese font names to macOS system fonts in the Wine registry.",
        action: DependencyAction::FontReplacements,
    },
    DependencySpec {
        id: "vcredist-2013-x86",
        name: "Microsoft Visual C++ 2013 Redistributable (32-bit)",
        description: "Official Microsoft VC++ 2013 (msvcr120/msvcp120) 32-bit runtime installer.",
        action: DependencyAction::Installer {
            file: "vcredist_2013_x86.exe",
            url: "https://aka.ms/highdpimfc2013x86enu",
            max_bytes: 32 * 1024 * 1024,
            args: &["/install", "/quiet", "/norestart"],
        },
    },
    DependencySpec {
        id: "vcredist-2013-x64",
        name: "Microsoft Visual C++ 2013 Redistributable (64-bit)",
        description: "Official Microsoft VC++ 2013 (msvcr120/msvcp120) 64-bit runtime installer.",
        action: DependencyAction::Installer {
            file: "vcredist_2013_x64.exe",
            url: "https://aka.ms/highdpimfc2013x64enu",
            max_bytes: 32 * 1024 * 1024,
            args: &["/install", "/quiet", "/norestart"],
        },
    },
    DependencySpec {
        id: "vcredist-2013",
        name: "Microsoft Visual C++ 2013 Redistributable (x86 + x64)",
        description: "Installs both 32-bit and 64-bit official Microsoft VC++ 2013 runtimes.",
        action: DependencyAction::Meta(&["vcredist-2013-x86", "vcredist-2013-x64"]),
    },
    DependencySpec {
        id: "vcredist-x86",
        name: "Microsoft Visual C++ Redistributable (latest, 32-bit)",
        description: "Official Microsoft VC++ 2015-2022 32-bit runtime installer.",
        action: DependencyAction::Installer {
            file: "vc_redist.x86.exe",
            url: "https://aka.ms/vc14/vc_redist.x86.exe",
            max_bytes: 64 * 1024 * 1024,
            args: &["/install", "/quiet", "/norestart"],
        },
    },
    DependencySpec {
        id: "vcredist-x64",
        name: "Microsoft Visual C++ Redistributable (latest, 64-bit)",
        description: "Official Microsoft VC++ 2015-2022 64-bit runtime installer.",
        action: DependencyAction::Installer {
            file: "vc_redist.x64.exe",
            url: "https://aka.ms/vc14/vc_redist.x64.exe",
            max_bytes: 64 * 1024 * 1024,
            args: &["/install", "/quiet", "/norestart"],
        },
    },
    DependencySpec {
        id: "vcredist-latest",
        name: "Microsoft Visual C++ Redistributable (latest, x86 + x64)",
        description: "Installs both 32-bit and 64-bit official Microsoft VC++ runtimes.",
        action: DependencyAction::Meta(&["vcredist-x86", "vcredist-x64"]),
    },
    DependencySpec {
        id: "vcredist-all",
        name: "Microsoft Visual C++ Redistributables (2013 + 2015-2022, x86 + x64)",
        description: "Installs both VC++ 2013 and VC++ 2015-2022 runtimes (32-bit and 64-bit).",
        action: DependencyAction::Meta(&["vcredist-2013", "vcredist-latest"]),
    },
    DependencySpec {
        id: "directx-june2010",
        name: "Microsoft DirectX End-User Runtimes (June 2010)",
        description: "Official Microsoft DirectX June 2010 redistributable providing legacy d3dx9, d3dx10, d3dx11_43, d3dcompiler_43, and xinput1_3 DLLs.",
        action: DependencyAction::SelfExtractingInstaller {
            file: "directx_Jun2010_redist.exe",
            url: "https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe",
            max_bytes: 128 * 1024 * 1024,
            extract_subdir: "windows/temp/portcellar-dx2010",
            extract_args_prefix: &["/Q"],
            target_flag_prefix: "/T:",
            setup_exe: "DXSETUP.exe",
            setup_args: &["/silent"],
        },
    },
    DependencySpec {
        id: "d3dcompiler-47-x64",
        name: "d3dcompiler_47 (64-bit, no DLL override)",
        description: "Places 64-bit d3dcompiler_47.dll into system32 after removing Wine's stub, without forcing a DLL override.",
        action: DependencyAction::SystemDllCopy {
            file: "d3dcompiler_47_x64.dll",
            url: "https://github.com/mozilla/fxc2/raw/master/dll/d3dcompiler_47.dll",
            max_bytes: 16 * 1024 * 1024,
            windows_subdir: "windows/system32",
            target_name: "d3dcompiler_47.dll",
        },
    },
    DependencySpec {
        id: "d3dcompiler-47-x86",
        name: "d3dcompiler_47 (32-bit, no DLL override)",
        description: "Places 32-bit d3dcompiler_47.dll into syswow64 after removing Wine's stub, without forcing a DLL override.",
        action: DependencyAction::SystemDllCopy {
            file: "d3dcompiler_47_x86.dll",
            url: "https://github.com/mozilla/fxc2/raw/master/dll/d3dcompiler_47_32.dll",
            max_bytes: 16 * 1024 * 1024,
            windows_subdir: "windows/syswow64",
            target_name: "d3dcompiler_47.dll",
        },
    },
    DependencySpec {
        id: "d3dcompiler-47",
        name: "d3dcompiler_47 (x86 + x64)",
        description: "Installs both 32-bit and 64-bit d3dcompiler_47.dll without DLL overrides.",
        action: DependencyAction::Meta(&["d3dcompiler-47-x86", "d3dcompiler-47-x64"]),
    },
    DependencySpec {
        id: "dotnet-desktop-8",
        name: "Microsoft .NET Desktop Runtime 8.0 (x64)",
        description: "Official Microsoft .NET 8 Windows Desktop Runtime for modern tools and games.",
        action: DependencyAction::Installer {
            file: "windowsdesktop-runtime-8.0.19-win-x64.exe",
            url: "https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/8.0.19/windowsdesktop-runtime-8.0.19-win-x64.exe",
            max_bytes: 128 * 1024 * 1024,
            args: &["/install", "/quiet", "/norestart"],
        },
    },
    DependencySpec {
        id: "directx-legacy",
        name: "DirectX Legacy Runtimes + d3dcompiler_47",
        description: "Installs Microsoft DirectX June 2010 runtimes and d3dcompiler_47 (x86 + x64).",
        action: DependencyAction::Meta(&["directx-june2010", "d3dcompiler-47"]),
    },
    DependencySpec {
        id: "game-launcher-base",
        name: "Common Game Launcher Dependencies",
        description: "Installs base-fonts, vcredist-latest, and d3dcompiler-47 into a container.",
        action: DependencyAction::Meta(&["base-fonts", "vcredist-latest", "d3dcompiler-47"]),
    },
    DependencySpec {
        id: "game-common-runtimes",
        name: "Common Windows Game Runtimes (Fonts + VC++ 2013-2022 + DirectX)",
        description: "Installs base-fonts, VC++ 2013 & 2015-2022 (x86/x64), DirectX June 2010, and d3dcompiler_47.",
        action: DependencyAction::Meta(&["base-fonts", "vcredist-all", "directx-legacy"]),
    },
];

/// macOS CJK and Latin font replacement pairs applied by `base-fonts`.
/// Targets either Liberation Fonts bundled in Cellar Wine (`share/wine/fonts/`)
/// or preinstalled macOS system fonts.
pub(crate) const MACOS_FONT_REPLACEMENTS: &[(&str, &str)] = &[
    ("Arial", "Liberation Sans"),
    ("Times New Roman", "Liberation Serif"),
    ("Courier New", "Liberation Mono"),
    ("Calibri", "Liberation Sans"),
    ("Cambria", "Liberation Serif"),
    ("Segoe UI", "Helvetica Neue"),
    ("Consolas", "Menlo"),
    ("Lucida Console", "Menlo"),
    ("Malgun Gothic", "Apple SD Gothic Neo"),
    ("Gulim", "Apple SD Gothic Neo"),
    ("Dotum", "Apple SD Gothic Neo"),
    ("Batang", "AppleMyungjo"),
    ("MS Gothic", "Hiragino Sans"),
    ("MS PGothic", "Hiragino Sans"),
    ("MS UI Gothic", "Hiragino Sans"),
    ("Meiryo", "Hiragino Sans"),
    ("Yu Gothic", "Hiragino Sans"),
    ("SimSun", "Songti SC"),
    ("SimHei", "PingFang SC"),
    ("Microsoft YaHei", "PingFang SC"),
    ("MingLiU", "PingFang TC"),
    ("PMingLiU", "PingFang TC"),
];

pub fn list_dependencies() -> Vec<DependencyInfo> {
    CATALOG
        .iter()
        .map(|spec| DependencyInfo {
            id: spec.id,
            name: spec.name,
            description: spec.description,
            expands_to: match spec.action {
                DependencyAction::Meta(children) => children,
                _ => &[],
            },
        })
        .collect()
}

pub(crate) fn find_dependency(id: &str) -> Option<&'static DependencySpec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

/// Expand composite dependencies in execution order, rejecting unknown IDs.
pub(crate) fn expand_dependencies(ids: &[String]) -> Result<Vec<&'static DependencySpec>> {
    let mut visited = BTreeSet::new();
    let mut expanded = Vec::new();
    fn visit(
        id: &str,
        visited: &mut BTreeSet<&'static str>,
        expanded: &mut Vec<&'static DependencySpec>,
    ) -> Result<()> {
        let spec = find_dependency(id)
            .ok_or_else(|| invalid(format!("unknown runtime dependency: {id}")))?;
        if !visited.insert(spec.id) {
            return Ok(());
        }
        match spec.action {
            DependencyAction::Meta(children) => {
                for child in children {
                    visit(child, visited, expanded)?;
                }
            }
            _ => expanded.push(spec),
        }
        Ok(())
    }
    for id in ids {
        visit(id, &mut visited, &mut expanded)?;
    }
    Ok(expanded)
}

/// Plan or execute runtime dependency provisioning for a managed installation
/// directly from the layered Compatibility DB (`umu-protonfixes` + `winetricks-map`
/// + `macos-overrides`).
///
/// Mapped dependencies (`base-fonts`, `vcredist-latest`, `d3dcompiler-47`,
/// `dotnet-desktop-8`) are handled by PortCellar's native SHA-256-verified
/// provisioner. Unmapped Winetricks verbs are reported as advisories unless
/// `allow_winetricks` is true and a local `winetricks` binary is available.
pub fn provision_compat_dependencies(
    installation: &ManagedInstallation,
    store: &str,
    store_id: &str,
    allow_winetricks: bool,
    dry_run: bool,
) -> Result<Vec<ProvisionStep>> {
    let Some(fix) = super::compat_db::lookup_compat_fix(store, store_id)? else {
        return Ok(Vec::new());
    };
    let mut steps = if fix.dependencies.is_empty() {
        Vec::new()
    } else {
        provision_dependencies(installation, &fix.dependencies, dry_run)?
    };
    if fix.unmapped_verbs.is_empty() {
        return Ok(steps);
    }

    let winetricks_bin = find_local_winetricks();
    for verb in &fix.unmapped_verbs {
        let safe_verb: String = verb
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '='))
            .collect();
        if safe_verb.is_empty() || safe_verb != *verb {
            steps.push(ProvisionStep {
                dependency_id: format!("winetricks:{verb}"),
                status: "skipped-unsafe-verb".into(),
                detail: "Verb contains unsupported characters and was not executed.".into(),
            });
            continue;
        }
        let receipt_rel = format!(".portcellar-deps/winetricks-{safe_verb}.toml");
        let receipt_path = installation.root().join(&receipt_rel);
        if receipt_path.is_file() {
            steps.push(ProvisionStep {
                dependency_id: format!("winetricks:{safe_verb}"),
                status: "already-installed".into(),
                detail: "winetricks receipt present; skipped".into(),
            });
            continue;
        }
        match (&winetricks_bin, allow_winetricks, dry_run) {
            (Some(bin), true, true) => {
                steps.push(ProvisionStep {
                    dependency_id: format!("winetricks:{safe_verb}"),
                    status: "planned-winetricks".into(),
                    detail: format!(
                        "Would run `{} -q {safe_verb}` inside owned prefix",
                        bin.display()
                    ),
                });
            }
            (Some(bin), true, false) => {
                installation.run_winetricks_verb(bin, &safe_verb)?;
                let deps_dir = confined(installation.root(), ".portcellar-deps")?;
                fs::create_dir_all(&deps_dir)?;
                let confined_receipt = confined(installation.root(), &receipt_rel)?;
                write_record(
                    &confined_receipt,
                    &BTreeMap::from([
                        ("verb".to_owned(), safe_verb.clone()),
                        ("runner".to_owned(), bin.display().to_string()),
                    ]),
                )?;
                steps.push(ProvisionStep {
                    dependency_id: format!("winetricks:{safe_verb}"),
                    status: "installed-winetricks".into(),
                    detail: format!("Installed via {}", bin.display()),
                });
            }
            (Some(_), false, _) => {
                steps.push(ProvisionStep {
                    dependency_id: format!("winetricks:{safe_verb}"),
                    status: "winetricks-available".into(),
                    detail: "Local winetricks found; pass --allow-winetricks to install this unmapped verb.".into(),
                });
            }
            (None, _, _) => {
                steps.push(ProvisionStep {
                    dependency_id: format!("winetricks:{safe_verb}"),
                    status: "advisory-only".into(),
                    detail: "No native PortCellar installer or local winetricks binary found for this verb.".into(),
                });
            }
        }
    }
    Ok(steps)
}

fn find_local_winetricks() -> Option<PathBuf> {
    for candidate in ["/opt/homebrew/bin/winetricks", "/usr/local/bin/winetricks"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("winetricks"))
            .find(|p| p.is_file())
    })
}

/// Plan or execute runtime dependency provisioning for a managed installation.
/// When `dry_run` is true, no downloads, prefix mutations, or receipts are written.
pub fn provision_dependencies(
    installation: &ManagedInstallation,
    ids: &[String],
    dry_run: bool,
) -> Result<Vec<ProvisionStep>> {
    let cellar = CellarSpace::open_default();
    provision_dependencies_with_downloader(installation, &cellar, ids, dry_run, download_https)
}

pub(crate) fn provision_dependencies_with_downloader(
    installation: &ManagedInstallation,
    cellar: &CellarSpace,
    ids: &[String],
    dry_run: bool,
    fetch: impl Fn(&str, u64, &Path) -> Result<()>,
) -> Result<Vec<ProvisionStep>> {
    let specs = expand_dependencies(ids)?;
    let mut steps = Vec::new();
    if dry_run {
        for spec in specs {
            let receipt = installation
                .root()
                .join(format!(".portcellar-deps/{}.toml", spec.id));
            let status = if receipt.is_file() {
                "already-installed"
            } else {
                "planned"
            };
            steps.push(ProvisionStep {
                dependency_id: spec.id.to_owned(),
                status: status.to_owned(),
                detail: spec.description.to_owned(),
            });
        }
        return Ok(steps);
    }

    let cache_dir = cellar.cache_dir().join("deps");
    fs::create_dir_all(&cache_dir)?;
    let deps_dir = confined(installation.root(), ".portcellar-deps")?;
    fs::create_dir_all(&deps_dir)?;

    for spec in specs {
        let receipt_path = confined(
            installation.root(),
            &format!(".portcellar-deps/{}.toml", spec.id),
        )?;
        if receipt_path.is_file() {
            steps.push(ProvisionStep {
                dependency_id: spec.id.to_owned(),
                status: "already-installed".to_owned(),
                detail: "receipt present; skipped".to_owned(),
            });
            continue;
        }
        let mut receipt = BTreeMap::from([("id".to_owned(), spec.id.to_owned())]);
        match spec.action {
            DependencyAction::FontReplacements => {
                installation.apply_registry_pairs(
                    "HKCU\\Software\\Wine\\Fonts\\Replacements",
                    MACOS_FONT_REPLACEMENTS,
                    Duration::from_secs(120),
                )?;
                receipt.insert(
                    "entries".to_owned(),
                    MACOS_FONT_REPLACEMENTS.len().to_string(),
                );
            }
            DependencyAction::Installer {
                file,
                url,
                max_bytes,
                args,
            } => {
                let cached = ensure_cached(&cache_dir, file, url, max_bytes, &fetch)?;
                let digest = sha256(&cached)?;
                let os_args: Vec<OsString> = args.iter().map(OsString::from).collect();
                let code = installation.install(&cached, &os_args, Duration::from_secs(1800))?;
                // 0 = success, 3010 = reboot required (standard for VC++ / .NET installers).
                if code != 0 && code != 3010 {
                    return Err(invalid(format!(
                        "dependency {} installer exited with code {code}",
                        spec.id
                    )));
                }
                receipt.insert("file".to_owned(), file.to_owned());
                receipt.insert("sha256".to_owned(), digest);
                receipt.insert("exit_code".to_owned(), code.to_string());
            }
            DependencyAction::SelfExtractingInstaller {
                file,
                url,
                max_bytes,
                extract_subdir,
                extract_args_prefix,
                target_flag_prefix,
                setup_exe,
                setup_args,
            } => {
                let cached = ensure_cached(&cache_dir, file, url, max_bytes, &fetch)?;
                let digest = sha256(&cached)?;
                installation
                    .ensure_prefix_ready(Duration::from_secs(300), &AtomicBool::new(false))?;
                let extract_dir = confined(
                    installation.root(),
                    &format!("prefix/drive_c/{extract_subdir}"),
                )?;
                if extract_dir.exists() {
                    fs::remove_dir_all(&extract_dir)?;
                }
                fs::create_dir_all(&extract_dir)?;
                let win_extract = format!(r"C:\{}", extract_subdir.replace('/', r"\"));
                let mut extract_os_args: Vec<OsString> =
                    extract_args_prefix.iter().map(OsString::from).collect();
                extract_os_args.push(OsString::from(format!("{target_flag_prefix}{win_extract}")));
                let extract_result = (|| -> Result<i32> {
                    let extract_code = installation.install(
                        &cached,
                        &extract_os_args,
                        Duration::from_secs(600),
                    )?;
                    if extract_code != 0 {
                        return Err(invalid(format!(
                            "dependency {} extraction exited with code {extract_code}",
                            spec.id
                        )));
                    }
                    let setup_path = confined(&extract_dir, setup_exe)?;
                    if !setup_path.is_file() {
                        return Err(invalid(format!(
                            "dependency {} did not extract expected installer {setup_exe}",
                            spec.id
                        )));
                    }
                    let setup_os_args: Vec<OsString> =
                        setup_args.iter().map(OsString::from).collect();
                    let code = installation.install(
                        &setup_path,
                        &setup_os_args,
                        Duration::from_secs(1800),
                    )?;
                    if code != 0 && code != 3010 {
                        return Err(invalid(format!(
                            "dependency {} installer exited with code {code}",
                            spec.id
                        )));
                    }
                    Ok(code)
                })();
                let _ = fs::remove_dir_all(&extract_dir);
                let code = extract_result?;
                receipt.insert("file".to_owned(), file.to_owned());
                receipt.insert("sha256".to_owned(), digest);
                receipt.insert("exit_code".to_owned(), code.to_string());
            }
            DependencyAction::SystemDllCopy {
                file,
                url,
                max_bytes,
                windows_subdir,
                target_name,
            } => {
                let cached = ensure_cached(&cache_dir, file, url, max_bytes, &fetch)?;
                let digest = sha256(&cached)?;
                installation
                    .ensure_prefix_ready(Duration::from_secs(300), &AtomicBool::new(false))?;
                let target = confined(
                    installation.root(),
                    &format!("prefix/drive_c/{windows_subdir}/{target_name}"),
                )?;
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                // Remove Wine's fake DLL first; do not set a DLL override.
                if fs::symlink_metadata(&target).is_ok() {
                    fs::remove_file(&target)?;
                }
                fs::copy(&cached, &target)?;
                receipt.insert("file".to_owned(), file.to_owned());
                receipt.insert("sha256".to_owned(), digest);
                receipt.insert(
                    "target".to_owned(),
                    format!("{windows_subdir}/{target_name}"),
                );
            }
            DependencyAction::Meta(_) => unreachable!(),
        }
        write_record(&receipt_path, &receipt)?;
        steps.push(ProvisionStep {
            dependency_id: spec.id.to_owned(),
            status: "installed".to_owned(),
            detail: spec.name.to_owned(),
        });
    }
    Ok(steps)
}

fn ensure_cached(
    cache_dir: &Path,
    file: &str,
    url: &str,
    max_bytes: u64,
    fetch: &impl Fn(&str, u64, &Path) -> Result<()>,
) -> Result<PathBuf> {
    let target = cache_dir.join(file);
    if target.is_file() {
        return Ok(target);
    }
    let tmp = cache_dir.join(format!("{file}.downloading-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    fetch(url, max_bytes, &tmp)?;
    fs::rename(&tmp, &target)?;
    Ok(target)
}

pub(crate) fn download_https(url: &str, max_bytes: u64, output: &Path) -> Result<()> {
    let status = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--proto",
            "=https",
            "--location",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--max-time",
            "1800",
            "--speed-limit",
            "10240",
            "--speed-time",
            "60",
        ])
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg("--output")
        .arg(output)
        .arg(url)
        .env_clear()
        .status()?;
    if !status.success() {
        return Err(invalid(format!("HTTPS download failed for {url}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_composite_dependencies_in_order_and_rejects_unknown() {
        let expanded = expand_dependencies(&["game-launcher-base".into()]).unwrap();
        let ids: Vec<&str> = expanded.iter().map(|s| s.id).collect();
        assert_eq!(
            ids,
            vec![
                "base-fonts",
                "vcredist-x86",
                "vcredist-x64",
                "d3dcompiler-47-x86",
                "d3dcompiler-47-x64",
            ]
        );
        assert!(expand_dependencies(&["does-not-exist".into()]).is_err());

        let common = expand_dependencies(&["game-common-runtimes".into()]).unwrap();
        let common_ids: Vec<&str> = common.iter().map(|s| s.id).collect();
        assert_eq!(
            common_ids,
            vec![
                "base-fonts",
                "vcredist-2013-x86",
                "vcredist-2013-x64",
                "vcredist-x86",
                "vcredist-x64",
                "directx-june2010",
                "d3dcompiler-47-x86",
                "d3dcompiler-47-x64",
            ]
        );
    }
}
