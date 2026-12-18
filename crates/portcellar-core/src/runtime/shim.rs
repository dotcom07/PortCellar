//! Cellar Shim: per-application compatibility rules applied at launch.
//!
//! A Shim Rule names an executable inside a managed prefix and the arguments
//! to append to it. The Shim Engine compiles a small wrapper for the rule,
//! keeps the vendor binary beside it as `<name>_real.exe`, and installs the
//! wrapper under the original name. Launchers replace their own files when they
//! update, so the engine runs before every start.

use super::managed_files::{self, confined, invalid, sha256, sha256_bytes};
use super::steam_cef::{compile_steamwebhelper_wrapper, contains_bytes};
use crate::Result;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

const WRAPPER_SOURCE: &str = include_str!("../../assets/shim-wrapper.c");
const MARKER: &[u8] = b"portcellar-shim-v2 ";
/// Markers of earlier PortCellar web helper and v1 shim wrappers that this engine upgrades.
const EARLIER_MARKERS: [&[u8]; 3] = [
    b"portcellar-shim-v1 ",
    b"portcellar-steamwebhelper-wrapper-cx13322-v1",
    b"portcellar-steamwebhelper-wrapper-v",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShimDatabase {
    #[serde(default, rename = "rule")]
    pub rules: Vec<ShimRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShimRule {
    pub id: String,
    /// Path below `drive_c` using `/`. One component may contain a single `*`.
    pub exe: String,
    #[serde(default)]
    pub append: Vec<String>,
    /// Leave the command line and environment unchanged when it contains this text.
    #[serde(default)]
    pub unless: Option<String>,
    /// Per-process environment variables applied before starting the wrapped executable.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Per-process DLL overrides prepended to `WINEDLLOVERRIDES`.
    #[serde(default)]
    pub dll_overrides: BTreeMap<String, String>,
    /// Optional per-process graphics backend selector (`dxmt`, `dxvk`, `d3dmetal`, `wined3d`).
    #[serde(default)]
    pub graphics_backend: Option<String>,
    /// Optional Steam App ID associated with this rule.
    #[serde(default)]
    pub steam_app_id: Option<String>,
    /// Why the rule exists and what evidence supports it.
    #[allow(dead_code)]
    pub reason: String,
}

impl ShimDatabase {
    pub fn parse(text: &str) -> Result<Self> {
        let database: Self = toml::from_str(text)
            .map_err(|error| invalid(format!("invalid shim rules: {error}")))?;
        for rule in &database.rules {
            rule.validate()?;
        }
        Ok(database)
    }
}

impl ShimRule {
    fn validate(&self) -> Result<()> {
        let safe = |value: &str| {
            !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.:=,/+".contains(c))
        };
        let safe_env_val = |value: &str| {
            value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.:=,/+; ".contains(c))
        };
        let has_action = !self.append.is_empty()
            || !self.env.is_empty()
            || !self.dll_overrides.is_empty()
            || self.graphics_backend.is_some();
        let backend_ok = self
            .graphics_backend
            .as_deref()
            .is_none_or(|b| matches!(b, "dxmt" | "dxvk" | "d3dmetal" | "wined3d" | "vkd3d"));
        let steam_id_ok = self
            .steam_app_id
            .as_deref()
            .is_none_or(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
        let env_ok = self
            .env
            .iter()
            .all(|(k, v)| safe(k) && !k.contains('=') && safe_env_val(v));
        let overrides_ok = self.dll_overrides.iter().all(|(k, v)| {
            safe(k) && !k.contains(['=', ';']) && safe_env_val(v) && !v.contains(';')
        });
        let wildcards = self.exe.matches('*').count();
        if !safe(&self.id)
            || !has_action
            || !backend_ok
            || !steam_id_ok
            || !env_ok
            || !overrides_ok
            || !self.append.iter().all(|arg| safe(arg))
            || self.unless.as_deref().is_some_and(|value| !safe(value))
            || !self.exe.to_ascii_lowercase().ends_with(".exe")
            || self
                .exe
                .split('/')
                .filter(|part| part.contains('*'))
                .count()
                > 1
            || wildcards > 1
            || confined(Path::new("/"), &self.exe.replace('*', "x")).is_err()
        {
            return Err(invalid(format!("invalid shim rule {}", self.id)));
        }
        Ok(())
    }

    pub(crate) fn effective_dll_overrides(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(backend) = self.graphics_backend.as_deref() {
            match backend {
                "dxmt" => parts.push("d3d10core,d3d11,dxgi=n,b;winemetal=b".to_owned()),
                "dxvk" => parts.push("d3d9,d3d10,d3d10_1,d3d10core,d3d11,dxgi=n,b".to_owned()),
                "d3dmetal" => parts.push("d3d11,d3d12,dxgi=n,b".to_owned()),
                "wined3d" => parts.push("d3d9,d3d10,d3d10_1,d3d10core,d3d11,dxgi=b".to_owned()),
                _ => {}
            }
        }
        for (dll, mode) in &self.dll_overrides {
            parts.push(format!("{dll}={mode}"));
        }
        parts.join(";")
    }

    pub(crate) fn encoded_env(&self) -> String {
        self.env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\\n")
    }

    /// Identifies the compiled behavior, so a changed rule replaces old wrappers.
    fn digest(&self) -> Result<String> {
        let text = format!(
            "{}\0{}\0{}\0{}\0{}",
            self.append.join(" "),
            self.unless.as_deref().unwrap_or(""),
            self.encoded_env(),
            self.effective_dll_overrides(),
            self.graphics_backend.as_deref().unwrap_or(""),
        );
        Ok(sha256_bytes(text.as_bytes())?[..16].to_owned())
    }

    pub(crate) fn marker(&self) -> Result<Vec<u8>> {
        Ok([MARKER, self.digest()?.as_bytes()].concat())
    }
}

/// Paths matching `pattern` below `root`, sorted. One component may contain a
/// single `*`; the rest must match literally. Used by Shim Rules and recipes.
pub(crate) fn expand(root: &Path, pattern: &str) -> Result<Vec<String>> {
    let Some((before, after)) = pattern.split_once('*') else {
        return Ok(vec![pattern.to_owned()]);
    };
    let (directory, prefix) = before.rsplit_once('/').unwrap_or(("", before));
    let (suffix, rest) = after.split_once('/').unwrap_or((after, ""));
    let parent = if directory.is_empty() {
        root.to_path_buf()
    } else {
        confined(root, directory)?
    };
    if !parent.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(parent)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() >= prefix.len() + suffix.len()
            && name.starts_with(prefix)
            && name.ends_with(suffix)
        {
            let path = [directory, name, rest]
                .iter()
                .filter(|part| !part.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("/");
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

fn is_portcellar_wrapper(bytes: &[u8]) -> bool {
    contains_bytes(bytes, MARKER) || EARLIER_MARKERS.iter().any(|m| contains_bytes(bytes, m))
}

fn real_path(target: &str) -> String {
    let stem = target
        .strip_suffix(".exe")
        .or_else(|| target.strip_suffix(".EXE"));
    format!("{}_real.exe", stem.unwrap_or(target))
}

/// Apply every rule below `drive_c`. `build` returns a compiled wrapper for a rule.
/// Returns the number of target executables currently wrapped by active Shim rules.
pub(crate) fn apply(
    drive_c: &Path,
    database: &ShimDatabase,
    build: impl Fn(&ShimRule) -> Result<PathBuf>,
) -> Result<usize> {
    let mut built = BTreeMap::new();
    let mut active = 0usize;
    for rule in &database.rules {
        let marker = rule.marker()?;
        for relative in expand(drive_c, &rule.exe)? {
            let target = confined(drive_c, &relative)?;
            if !target.try_exists()? {
                continue; // Not installed yet, or downloaded on first start.
            }
            let real = confined(drive_c, &real_path(&relative))?;
            let bytes = fs::read(&target)?;
            let ours = is_portcellar_wrapper(&bytes);
            if ours {
                if !real.is_file() || is_portcellar_wrapper(&fs::read(&real)?) {
                    return Err(invalid(format!(
                        "The original of {relative} is missing. Reinstall the application."
                    )));
                }
                if contains_bytes(&bytes, &marker) {
                    active += 1;
                    continue;
                }
            }
            if !built.contains_key(&rule.id) {
                let path = build(rule).map_err(|error| {
                    invalid(format!(
                        "Could not build compatibility rule {} ({error}). Install mingw-w64 and try again.",
                        rule.id
                    ))
                })?;
                if !contains_bytes(&fs::read(&path)?, &marker) {
                    return Err(invalid(format!("wrapper for {} lacks its marker", rule.id)));
                }
                let hash = sha256(&path)?;
                built.insert(rule.id.clone(), (path, hash));
            }
            let (path, hash) = &built[&rule.id];
            if !ours {
                // A vendor binary, new or replaced by an update: keep it as the original.
                managed_files::activate(&target, &real, &sha256(&target)?)?;
            }
            managed_files::activate(path, &target, hash)?;
            active += 1;
        }
    }
    Ok(active)
}

/// The wrapper for `rule`: the one compiled into the app bundle when PortCellar was built,
/// else compiled here with MinGW-w64 and cached by rule digest.
pub(crate) fn build_wrapper(rule: &ShimRule) -> Result<PathBuf> {
    rule.validate()?;
    let marker = rule.marker()?;
    let bundled = env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/shims")));
    if let Some(path) = bundled.and_then(|dir| wrapper_in(&dir, rule, &marker)) {
        return Ok(path);
    }
    compile_wrapper(rule, &env::temp_dir().join("portcellar-shim"))
}

fn wrapper_in(directory: &Path, rule: &ShimRule, marker: &[u8]) -> Option<PathBuf> {
    let path = directory.join(format!("{}.exe", rule.digest().ok()?));
    fs::read(&path)
        .is_ok_and(|bytes| contains_bytes(&bytes, marker))
        .then_some(path)
}

/// Compile the wrapper for `rule` into `directory` as `<digest>.exe`, reusing a current one.
pub(crate) fn compile_wrapper(rule: &ShimRule, directory: &Path) -> Result<PathBuf> {
    rule.validate()?;
    let digest = rule.digest()?;
    fs::create_dir_all(directory)?;
    let output = directory.join(format!("{digest}.exe"));
    let marker = rule.marker()?;
    if wrapper_in(directory, rule, &marker).is_some() {
        return Ok(output);
    }
    // The source stays out of `directory`, which may be the app bundle's.
    let scratch = env::temp_dir().join("portcellar-shim");
    fs::create_dir_all(&scratch)?;
    let source = scratch.join("shim-wrapper.c");
    fs::write(&source, WRAPPER_SOURCE)?;
    let append: String = rule.append.iter().map(|arg| format!(" {arg}")).collect();
    let env_encoded = rule.encoded_env();
    let overrides = rule.effective_dll_overrides();
    let defines = vec![
        format!("-DSHIM_APPEND=L\"{append}\""),
        format!(
            "-DSHIM_UNLESS=L\"{}\"",
            rule.unless.as_deref().unwrap_or("")
        ),
        format!("-DSHIM_ENV=L\"{env_encoded}\""),
        format!("-DSHIM_DLL_OVERRIDES=L\"{overrides}\""),
        format!("-DSHIM_MARKER=\"{}\"", String::from_utf8_lossy(&marker)),
    ];
    compile_steamwebhelper_wrapper(
        "PORTCELLAR_MINGW64_CC",
        "x86_64-w64-mingw32-gcc",
        &source,
        &output,
        &defines,
    )?;
    Ok(output)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn rules(append: &str) -> ShimDatabase {
        ShimDatabase::parse(&format!(
            r#"
[[rule]]
id = "test"
exe = "App/bin/cef.win*/helper.exe"
append = ["{append}"]
unless = "--type="
reason = "test"
"#
        ))
        .unwrap()
    }

    #[test]
    fn bundled_wrappers_are_used_only_with_the_rule_marker() {
        let rule = &rules("--a").rules[0];
        let dir = env::temp_dir().join(format!("portcellar-bundled-shims-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.exe", rule.digest().unwrap()));
        fs::write(&path, b"MZ stale wrapper").unwrap();
        assert_eq!(wrapper_in(&dir, rule, &rule.marker().unwrap()), None);
        fs::write(&path, [b"MZ ".as_slice(), &rule.marker().unwrap()].concat()).unwrap();
        assert_eq!(wrapper_in(&dir, rule, &rule.marker().unwrap()), Some(path));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_unsafe_rules() {
        for (exe, arg) in [
            ("../x.exe", "--a"),
            ("a/*/*.exe", "--a"),
            ("a/b.dll", "--a"),
            ("a/b.exe", "--a \"b\""),
            ("a/b.exe", "--a\\b"),
        ] {
            let text = format!(
                "[[rule]]\nid = \"x\"\nexe = '{exe}'\nappend = ['{arg}']\nreason = \"r\"\n"
            );
            assert!(ShimDatabase::parse(&text).is_err(), "{exe} {arg}");
        }
    }

    #[test]
    fn wraps_follows_updates_and_preserves_unknown_files() {
        let root = env::temp_dir().join(format!("pc-shim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("App/bin/cef.win64");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(root.join("App/bin/other")).unwrap();
        let wrapper_for = |rules: &ShimDatabase| {
            let path = root.join(format!("{}.wrapper", rules.rules[0].digest().unwrap()));
            fs::write(
                &path,
                [b"MZ".as_slice(), &rules.rules[0].marker().unwrap()].concat(),
            )
            .unwrap();
            path
        };
        let v1 = rules("--in-process-gpu");
        let w1 = wrapper_for(&v1);
        let builds = Cell::new(0);
        let build = |_: &ShimRule| {
            builds.set(builds.get() + 1);
            Ok(w1.clone())
        };
        let helper = dir.join("helper.exe");
        let real = dir.join("helper_real.exe");

        apply(&root, &v1, build).unwrap(); // Nothing installed yet.
        fs::write(&helper, b"vendor-1").unwrap();
        apply(&root, &v1, build).unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"vendor-1");
        assert_eq!(fs::read(&helper).unwrap(), fs::read(&w1).unwrap());
        apply(&root, &v1, build).unwrap();
        assert_eq!(builds.get(), 1);

        fs::write(&helper, b"vendor-2").unwrap(); // An update replaced the wrapper.
        apply(&root, &v1, build).unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"vendor-2");
        assert_eq!(fs::read(&helper).unwrap(), fs::read(&w1).unwrap());

        let v2 = rules("--disable-gpu"); // A changed rule replaces only the wrapper.
        let w2 = wrapper_for(&v2);
        apply(&root, &v2, |_| Ok(w2.clone())).unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"vendor-2");
        assert_eq!(fs::read(&helper).unwrap(), fs::read(&w2).unwrap());

        fs::remove_file(&real).unwrap();
        assert!(apply(&root, &v2, |_| Ok(w2.clone())).is_err());
        assert_eq!(fs::read(&helper).unwrap(), fs::read(&w2).unwrap());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_v2_env_overrides_and_graphics_backend_rules() {
        let db = ShimDatabase::parse(
            r#"
[[rule]]
id = "dxmt-game"
exe = "Steam/steamapps/common/Game/Game.exe"
steam_app_id = "250900"
graphics_backend = "dxmt"
env = { DXMT_CONFIG = "d3d11.preferredMaxFrameRate=60;" }
dll_overrides = { d3dcompiler_47 = "n,b" }
reason = "Per-game DXMT override inside shared Steam prefix"
"#,
        )
        .unwrap();
        assert_eq!(db.rules.len(), 1);
        let r = &db.rules[0];
        assert!(r
            .effective_dll_overrides()
            .contains("d3d10core,d3d11,dxgi=n,b"));
        assert!(r.effective_dll_overrides().contains("d3dcompiler_47=n,b"));
        assert_eq!(
            r.encoded_env(),
            "DXMT_CONFIG=d3d11.preferredMaxFrameRate=60;"
        );
        assert!(ShimDatabase::parse(
            r#"
[[rule]]
id = "bad-backend"
exe = "App/Game.exe"
graphics_backend = "unknown"
reason = "invalid"
"#,
        )
        .is_err());
    }
}
