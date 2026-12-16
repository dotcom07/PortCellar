//! Cellar Recipe: how PortCellar provisions an application's dedicated prefix.
//!
//! A recipe names the vendor installer, the executable to open, and the
//! environment and registry values the prefix needs. Compatibility rules applied
//! at launch live in the application's Cellar Shim (`shim.rs`).

use super::managed_files::{confined, digest, invalid};
use crate::Result;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    pub id: String,
    pub name: String,
    pub installer: Installer,
    pub launch: Launch,
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    #[serde(default)]
    pub registry: Vec<RegistryValue>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Optional preferred open-source graphics backend (`auto-64`, `bundled`, `dxmt`, `dxvk`,
    /// `wined3d`). `bundled` uses DXMT only when the runtime ships it as a Wine builtin.
    #[serde(default)]
    pub graphics_backend: Option<String>,
    /// Stale lock/cache file paths below `drive_c` (using `/`) removed before each start.
    #[serde(default)]
    pub cleanup_paths: Vec<String>,
    /// Declarative files written below `drive_c` before each start (e.g. Vulkan ICD JSON).
    #[serde(default)]
    pub files: Vec<RecipeFile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecipeFile {
    /// Path below `drive_c` using `/`.
    pub path: String,
    pub content: String,
    /// Only write when the parent directory already exists (e.g., after launcher install).
    #[serde(default)]
    pub only_if_parent_exists: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Installer {
    /// The vendor's HTTPS download.
    pub url: String,
    /// File name ending in `.exe` or `.msi`; the extension selects how it runs.
    pub file: String,
    /// Pinned installer digest. Without one, the first download is recorded.
    #[serde(default)]
    pub sha256: Option<String>,
    pub max_bytes: u64,
    #[serde(default)]
    pub args: Vec<String>,
    pub timeout_seconds: u64,
    /// End the Wine session when the installer exits. For installers that start
    /// the application or a background service that never exits on its own.
    #[serde(default)]
    pub stop_on_exit: bool,
    /// Digest the launch executable must have right after installation.
    #[serde(default)]
    pub installed_sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Launch {
    /// Windows path below `C:\`. One `*` may stand for a versioned directory.
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Extra arguments added only when at least one Shim wrapper is active in the prefix.
    #[serde(default)]
    pub args_when_shimmed: Vec<String>,
    /// Exit code with which the application asks to be started again after an update.
    #[serde(default)]
    pub restart_exit_code: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegistryValue {
    pub key: String,
    pub name: String,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    pub data: String,
}

impl Recipe {
    pub fn parse(text: &str) -> Result<Self> {
        let recipe: Self =
            toml::from_str(text).map_err(|error| invalid(format!("invalid recipe: {error}")))?;
        recipe.validate()?;
        Ok(recipe)
    }

    fn validate(&self) -> Result<()> {
        let id_ok = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        let extension = self.installer.extension().unwrap_or("");
        if !id_ok
            || !self.installer.url.starts_with("https://")
            || !matches!(extension, "exe" | "msi")
            || self.installer.max_bytes == 0
            || self.installer.timeout_seconds == 0
            || self.launch.exe.contains('/')
            || !self.launch.exe.to_ascii_lowercase().ends_with(".exe")
        {
            return Err(invalid(format!("invalid recipe {}", self.id)));
        }
        for value in [&self.installer.sha256, &self.installer.installed_sha256]
            .into_iter()
            .flatten()
        {
            digest(value)?;
        }
        let client = self.client_path()?;
        if client.matches('*').count() > 1 {
            return Err(invalid(format!(
                "{} may use one * in its launch path",
                self.id
            )));
        }
        confined(Path::new("/"), &client.replace('*', "x"))?;
        if let Some(backend) = self.graphics_backend.as_deref() {
            if !matches!(backend, "auto-64" | "bundled" | "dxmt" | "dxvk" | "wined3d") {
                return Err(invalid(format!(
                    "{} has unsupported graphics_backend: {backend}",
                    self.id
                )));
            }
        }
        for rel in &self.cleanup_paths {
            if rel.contains('\\') || rel.starts_with('/') || rel.is_empty() {
                return Err(invalid(format!(
                    "{} has invalid cleanup path: {rel}",
                    self.id
                )));
            }
            confined(Path::new("/"), rel)?;
        }
        for file in &self.files {
            if file.path.contains('\\') || file.path.starts_with('/') || file.path.is_empty() {
                return Err(invalid(format!(
                    "{} has invalid recipe file path: {}",
                    self.id, file.path
                )));
            }
            confined(Path::new("/"), &file.path)?;
        }
        for reg in &self.registry {
            if let Some(ty) = &reg.value_type {
                if !matches!(ty.as_str(), "REG_SZ" | "REG_DWORD" | "REG_BINARY") {
                    return Err(invalid(format!(
                        "invalid registry type '{}' in recipe {}",
                        ty, self.id
                    )));
                }
            }
        }
        Ok(())
    }

    /// The launch executable below the installation root; may contain one `*`.
    pub fn client_path(&self) -> Result<String> {
        let relative = self
            .launch
            .exe
            .strip_prefix(r"C:\")
            .ok_or_else(|| invalid(format!("{} must launch from C:", self.id)))?;
        Ok(format!("prefix/drive_c/{}", relative.replace('\\', "/")))
    }

    pub fn exe_name(&self) -> &str {
        self.launch
            .exe
            .rsplit('\\')
            .next()
            .unwrap_or(&self.launch.exe)
    }
}

impl Installer {
    pub fn extension(&self) -> Option<&str> {
        self.file
            .rsplit_once('.')
            .map(|(_, extension)| extension)
            .filter(|extension| matches!(*extension, "exe" | "msi"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_rejects_recipes() {
        let good = r#"
id = "demo"
name = "Demo"
[installer]
url = "https://example.invalid/Setup.msi"
file = "Setup.msi"
max_bytes = 10
timeout_seconds = 5
[launch]
exe = 'C:\Program Files\Demo\Demo.exe'
"#;
        let recipe = Recipe::parse(good).unwrap();
        assert_eq!(
            recipe.client_path().unwrap(),
            "prefix/drive_c/Program Files/Demo/Demo.exe"
        );
        assert_eq!(recipe.exe_name(), "Demo.exe");
        for bad in [
            good.replace("https://", "http://"),
            good.replace("Setup.msi\"\nmax", "Setup.zip\"\nmax"),
            good.replace(r"C:\Program", r"D:\Program"),
            good.replace(r"Files\Demo", r"Files\..\Demo"),
            good.replace("\"demo\"", "\"Demo\""),
        ] {
            assert!(Recipe::parse(&bad).is_err(), "{bad}");
        }
    }
}
