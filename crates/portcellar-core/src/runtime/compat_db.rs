//! Layered open-source game compatibility database engine.
//!
//! Precedence (highest to lowest):
//! 1. First-party PortCellar game modules (`modules/<id>/`, checked by callers)
//! 2. PortCellar macOS/Apple Silicon overrides (`databases/macos-overrides.toml`)
//! 3. Imported community fixes (`databases/umu-protonfixes/index.toml`, BSD-2-Clause)
//! 4. Winetricks verb translation (`databases/winetricks-map.toml`)
//!
//! Presence in this database never establishes verified macOS gameplay; it provides
//! inspectable dependency, DLL override, environment, and launch-argument defaults.

use super::managed_files::invalid;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const UMU_PROTONFIXES_TOML: &str = include_str!("../../../../databases/umu-protonfixes/index.toml");
const WINETRICKS_MAP_TOML: &str = include_str!("../../../../databases/winetricks-map.toml");
const MACOS_OVERRIDES_TOML: &str = include_str!("../../../../databases/macos-overrides.toml");

#[derive(Debug, Clone, Deserialize)]
struct UmuIndexDoc {
    source: String,
    license: String,
    repository: String,
    commit: String,
    #[serde(default)]
    store_counts: BTreeMap<String, usize>,
    #[serde(default)]
    entries: Vec<UmuEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct UmuEntry {
    store: String,
    store_id: String,
    title: String,
    source: String,
    source_file: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    winetricks_verbs: Vec<String>,
    #[serde(default)]
    dll_overrides: BTreeMap<String, String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    args_append: Vec<String>,
    #[serde(default)]
    has_additional_script_logic: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct WinetricksMapDoc {
    #[serde(default)]
    native_map: BTreeMap<String, String>,
    #[serde(default)]
    advisory_notes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct MacosOverridesDoc {
    #[serde(default)]
    entries: Vec<MacosOverrideEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct MacosOverrideEntry {
    store: String,
    store_id: String,
    title: String,
    #[serde(default)]
    recommended_backend: Option<String>,
    #[serde(default)]
    module_id: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    dll_overrides: BTreeMap<String, String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    args_append: Vec<String>,
    #[serde(default)]
    notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompatDbStats {
    pub total_entries: usize,
    pub umu_protonfixes_entries: usize,
    pub macos_override_entries: usize,
    pub winetricks_native_mappings: usize,
    pub store_counts: BTreeMap<String, usize>,
    pub upstream_source: String,
    pub upstream_license: String,
    pub upstream_repository: String,
    pub upstream_commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedCompatFix {
    pub store: String,
    pub store_id: String,
    pub title: String,
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_backend: Option<String>,
    pub dependencies: Vec<String>,
    pub unmapped_verbs: Vec<String>,
    pub dll_overrides: BTreeMap<String, String>,
    pub env: BTreeMap<String, String>,
    pub args_append: Vec<String>,
    pub advisory_notes: Vec<String>,
    pub has_additional_script_logic: bool,
}

impl ResolvedCompatFix {
    /// Format `dll_overrides` into a `WINEDLLOVERRIDES` string (e.g. `d3d9=n,b;xaudio2_7=n,b`).
    pub fn dll_overrides_string(&self) -> Option<String> {
        if self.dll_overrides.is_empty() {
            return None;
        }
        let joined = self
            .dll_overrides
            .iter()
            .map(|(dll, mode)| format!("{dll}={mode}"))
            .collect::<Vec<_>>()
            .join(";");
        Some(joined)
    }
}

struct LoadedCompatDb {
    umu: UmuIndexDoc,
    verbs: WinetricksMapDoc,
    macos: MacosOverridesDoc,
}

impl LoadedCompatDb {
    fn load() -> Result<Self> {
        let umu: UmuIndexDoc = toml::from_str(UMU_PROTONFIXES_TOML)
            .map_err(|e| invalid(format!("invalid umu-protonfixes index: {e}")))?;
        let verbs: WinetricksMapDoc = toml::from_str(WINETRICKS_MAP_TOML)
            .map_err(|e| invalid(format!("invalid winetricks-map.toml: {e}")))?;
        let macos: MacosOverridesDoc = toml::from_str(MACOS_OVERRIDES_TOML)
            .map_err(|e| invalid(format!("invalid macos-overrides.toml: {e}")))?;
        Ok(Self { umu, verbs, macos })
    }

    fn resolve(&self, store: &str, store_id: &str) -> Option<ResolvedCompatFix> {
        let store_norm = normalize_store(store);
        let id_norm = store_id.trim();

        let umu_match = self.umu.entries.iter().find(|e| {
            e.store == store_norm
                && (e.store_id.eq_ignore_ascii_case(id_norm)
                    || e.store_id
                        .strip_prefix("umu-")
                        .is_some_and(|stripped| stripped.eq_ignore_ascii_case(id_norm)))
        });
        let macos_match = self
            .macos
            .entries
            .iter()
            .find(|e| e.store == store_norm && e.store_id.eq_ignore_ascii_case(id_norm));

        if umu_match.is_none() && macos_match.is_none() {
            return None;
        }

        let mut sources = Vec::new();
        let mut dep_set = BTreeSet::new();
        let mut unmapped_verbs = Vec::new();
        let mut dll_overrides = BTreeMap::new();
        let mut env = BTreeMap::new();
        let mut args_append = Vec::new();
        let mut advisory_notes = Vec::new();
        let mut title = String::new();
        let mut source_file = None;
        let mut source_url = None;
        let mut has_additional_script_logic = false;

        if let Some(u) = umu_match {
            sources.push(u.source.clone());
            title = u.title.clone();
            source_file = Some(u.source_file.clone());
            source_url = Some(format!(
                "{}/blob/{}/{}",
                self.umu.repository, self.umu.commit, u.source_file
            ));
            has_additional_script_logic = u.has_additional_script_logic;
            if let Some(summary) = &u.summary {
                if !summary.is_empty() {
                    advisory_notes.push(summary.clone());
                }
            }
            for verb in &u.winetricks_verbs {
                let key = verb.to_ascii_lowercase();
                if let Some(native_dep) = self.verbs.native_map.get(&key) {
                    dep_set.insert(native_dep.clone());
                } else {
                    if !unmapped_verbs.contains(verb) {
                        unmapped_verbs.push(verb.clone());
                    }
                    if let Some(note) = self.verbs.advisory_notes.get(&key) {
                        if !advisory_notes.contains(note) {
                            advisory_notes.push(note.clone());
                        }
                    }
                }
            }
            for (k, v) in &u.dll_overrides {
                dll_overrides.insert(k.clone(), v.clone());
            }
            for (k, v) in &u.env {
                env.insert(k.clone(), v.clone());
            }
            for arg in &u.args_append {
                if !args_append.contains(arg) {
                    args_append.push(arg.clone());
                }
            }
        }

        let mut module_id = None;
        let mut recommended_backend = None;
        if let Some(m) = macos_match {
            sources.push("macos-overrides".into());
            title = m.title.clone();
            module_id = m.module_id.clone();
            recommended_backend = m.recommended_backend.clone();
            for dep in &m.dependencies {
                dep_set.insert(dep.clone());
            }
            for (k, v) in &m.dll_overrides {
                dll_overrides.insert(k.clone(), v.clone());
            }
            for (k, v) in &m.env {
                env.insert(k.clone(), v.clone());
            }
            for arg in &m.args_append {
                if !args_append.contains(arg) {
                    args_append.push(arg.clone());
                }
            }
            if let Some(note) = &m.notes {
                if !note.is_empty() && !advisory_notes.contains(note) {
                    advisory_notes.push(note.clone());
                }
            }
        }

        Some(ResolvedCompatFix {
            store: store_norm.to_owned(),
            store_id: id_norm.to_owned(),
            title,
            sources,
            source_file,
            source_url,
            module_id,
            recommended_backend,
            dependencies: dep_set.into_iter().collect(),
            unmapped_verbs,
            dll_overrides,
            env,
            args_append,
            advisory_notes,
            has_additional_script_logic,
        })
    }
}

fn normalize_store(store: &str) -> &str {
    match store.trim().to_ascii_lowercase().as_str() {
        "steam" => "steam",
        "gog" | "gog-galaxy" => "gog",
        "epic" | "egs" | "epic-games" => "epic",
        "ubisoft" | "ubisoft-connect" | "uplay" => "ubisoft",
        "ea" | "ea-app" | "origin" => "ea",
        "battlenet" | "battle-net" | "bnet" => "battlenet",
        "umu" => "umu",
        other => {
            // Leak-free static fallback; callers pass known store names.
            match other {
                "humble" => "humble",
                "itchio" => "itchio",
                "zoomplatform" => "zoomplatform",
                _ => "steam",
            }
        }
    }
}

/// Summary statistics for all statically embedded open-source compatibility databases.
pub fn compat_db_stats() -> Result<CompatDbStats> {
    let db = LoadedCompatDb::load()?;
    let mut keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut store_counts = db.umu.store_counts.clone();
    for e in &db.umu.entries {
        keys.insert((e.store.clone(), e.store_id.clone()));
    }
    for e in &db.macos.entries {
        if keys.insert((e.store.clone(), e.store_id.clone())) {
            *store_counts.entry(e.store.clone()).or_insert(0) += 1;
        }
    }
    Ok(CompatDbStats {
        total_entries: keys.len(),
        umu_protonfixes_entries: db.umu.entries.len(),
        macos_override_entries: db.macos.entries.len(),
        winetricks_native_mappings: db.verbs.native_map.len(),
        store_counts,
        upstream_source: db.umu.source,
        upstream_license: db.umu.license,
        upstream_repository: db.umu.repository,
        upstream_commit: db.umu.commit,
    })
}

/// Look up merged compatibility defaults for a store game (e.g. `("steam", "292030")`).
pub fn lookup_compat_fix(store: &str, store_id: &str) -> Result<Option<ResolvedCompatFix>> {
    let db = LoadedCompatDb::load()?;
    Ok(db.resolve(store, store_id))
}

/// Search embedded compatibility databases by title substring or exact store ID.
pub fn search_compat_db(query: &str, limit: usize) -> Result<Vec<ResolvedCompatFix>> {
    let db = LoadedCompatDb::load()?;
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut results = Vec::new();

    // Check macOS overrides first so first-party guidance appears at the top.
    for entry in &db.macos.entries {
        if entry.title.to_ascii_lowercase().contains(&needle)
            || entry.store_id.to_ascii_lowercase() == needle
        {
            let key = (entry.store.clone(), entry.store_id.clone());
            if seen.insert(key) {
                if let Some(resolved) = db.resolve(&entry.store, &entry.store_id) {
                    results.push(resolved);
                    if results.len() >= limit {
                        return Ok(results);
                    }
                }
            }
        }
    }

    for entry in &db.umu.entries {
        if entry.title.to_ascii_lowercase().contains(&needle)
            || entry.store_id.to_ascii_lowercase() == needle
        {
            let key = (entry.store.clone(), entry.store_id.clone());
            if seen.insert(key) {
                if let Some(resolved) = db.resolve(&entry.store, &entry.store_id) {
                    results.push(resolved);
                    if results.len() >= limit {
                        return Ok(results);
                    }
                }
            }
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_compat_databases_load_and_report_stats() {
        let stats = compat_db_stats().unwrap();
        assert!(
            stats.umu_protonfixes_entries >= 400,
            "expected hundreds of umu-protonfixes entries, got {}",
            stats.umu_protonfixes_entries
        );
        assert!(stats.macos_override_entries >= 5);
        assert!(stats.winetricks_native_mappings >= 15);
        assert_eq!(stats.upstream_license, "BSD-2-Clause");
    }

    #[test]
    fn resolves_macos_overrides_and_maps_winetricks_verbs() {
        let isaac = lookup_compat_fix("steam", "250900")
            .unwrap()
            .expect("Isaac override");
        assert_eq!(isaac.module_id.as_deref(), Some("binding-of-isaac-rebirth"));

        let witcher = lookup_compat_fix("steam", "292030")
            .unwrap()
            .expect("Witcher 3 override");
        assert_eq!(witcher.recommended_backend.as_deref(), Some("dxmt"));
        assert!(witcher.dependencies.iter().any(|d| d == "vcredist-latest"));

        // Postal III (10220) uses font protontricks verbs -> deduplicated to native base-fonts.
        let postal = lookup_compat_fix("steam", "10220")
            .unwrap()
            .expect("Postal III umu-protonfixes entry");
        assert_eq!(postal.dependencies, vec!["base-fonts".to_string()]);
        assert!(postal
            .source_url
            .as_deref()
            .is_some_and(|u| u.contains("gamefixes-steam/10220.py")));

        let hits = search_compat_db("witcher", 5).unwrap();
        assert!(!hits.is_empty());
    }
}
