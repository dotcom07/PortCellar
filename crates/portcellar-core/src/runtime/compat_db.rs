//! Layered open-source game compatibility database engine.
//!
//! Strictly separates PortCellar first-party macOS data from external reference
//! databases and always gives macOS-verified results highest precedence:
//!
//! 1. First-party PortCellar game modules (`modules/<id>/`, checked by callers)
//! 2. PortCellar macOS/Apple Silicon overrides (`databases/macos-overrides.toml`)
//! 3. External community references (never proof of macOS playability alone):
//!    - `databases/umu-protonfixes/index.toml` (BSD-2-Clause)
//!    - `databases/pcgamingwiki/index.toml` (CC BY-SA 4.0)
//!    - `databases/protondb/index.toml` (Linux/Proton public summary, `linux_proton_only = true`)
//!    - `databases/winetricks-map.toml` (verb-to-native provisioner map)

use super::{
    bundle::{
        d3dmetal_release, discover_graphics_layers, discover_runtime_bundles, read_local_d3dmetal,
    },
    cellar::CellarSpace,
    managed_files::invalid,
};
use crate::{GraphicsBackend, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const UMU_PROTONFIXES_TOML: &str = include_str!("../../../../databases/umu-protonfixes/index.toml");
const PCGAMINGWIKI_TOML: &str = include_str!("../../../../databases/pcgamingwiki/index.toml");
const PROTONDB_TOML: &str = include_str!("../../../../databases/protondb/index.toml");
const WINETRICKS_MAP_TOML: &str = include_str!("../../../../databases/winetricks-map.toml");
const MACOS_OVERRIDES_TOML: &str = include_str!("../../../../databases/macos-overrides.toml");
const ANTICHEAT_DENIED_JSON: &str = include_str!("../../../../databases/anticheat-denied.json");

#[derive(Debug, Clone, Deserialize)]
struct AnticheatDeniedDoc {
    #[serde(default)]
    games: Vec<AnticheatDeniedEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct AnticheatDeniedEntry {
    title: String,
    #[serde(default)]
    appid: Option<String>,
    anticheat: String,
}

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
struct PcGamingWikiDoc {
    #[serde(default)]
    entries: Vec<PcGamingWikiEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct PcGamingWikiEntry {
    title: String,
    #[serde(default)]
    steam_app_id: Option<String>,
    #[serde(default)]
    gog_id: Option<String>,
    page_url: String,
    revision_id: u64,
    #[serde(default)]
    engines: Vec<String>,
    #[serde(default)]
    graphics_apis: Vec<String>,
    #[serde(default)]
    save_paths: Vec<String>,
    #[serde(default)]
    config_paths: Vec<String>,
    #[serde(default)]
    launch_args: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ProtonDbDoc {
    #[serde(default)]
    entries: Vec<ProtonDbEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct ProtonDbEntry {
    steam_app_id: String,
    title: String,
    tier: String,
    #[serde(default)]
    trending_tier: Option<String>,
    #[serde(default)]
    best_reported_tier: Option<String>,
    confidence: String,
    score: f64,
    total_reports: u64,
    url: String,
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
    pub pcgamingwiki_entries: usize,
    pub protondb_entries: usize,
    pub macos_override_entries: usize,
    pub winetricks_native_mappings: usize,
    pub store_counts: BTreeMap<String, usize>,
    pub upstream_source: String,
    pub upstream_license: String,
    pub upstream_repository: String,
    pub upstream_commit: String,
}

/// First-party PortCellar macOS data (strictly separated from external DBs).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortCellarMacosData {
    pub authority: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PcGamingWikiReference {
    pub page_url: String,
    pub revision_id: u64,
    pub engines: Vec<String>,
    pub graphics_apis: Vec<String>,
    pub save_paths: Vec<String>,
    pub config_paths: Vec<String>,
    pub launch_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProtonDbReference {
    pub linux_proton_only: bool,
    pub tier: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trending_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_reported_tier: Option<String>,
    pub confidence: String,
    pub score: f64,
    pub total_reports: u64,
    pub url: String,
}

/// External community metadata block — strictly read-only reference signals.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ExternalReferenceData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub umu_source_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub umu_source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pcgamingwiki: Option<PcGamingWikiReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protondb: Option<ProtonDbReference>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeGraphicsCapabilities {
    pub has_dxmt: bool,
    pub has_dxvk: bool,
    pub has_local_d3dmetal: bool,
    pub has_vkd3d: bool,
}

impl RuntimeGraphicsCapabilities {
    /// Detect available graphics translation layers in the active Cellar environment. Read-only.
    pub fn detect(cellar: &CellarSpace) -> Self {
        let bundles = discover_runtime_bundles(cellar);
        let layers = discover_graphics_layers(cellar);
        let has_dxmt_macdrv = bundles.iter().any(|b| b.supports_dxmt_macdrv);
        Self {
            has_dxmt: layers.dxmt_root.is_some() && has_dxmt_macdrv,
            has_dxvk: layers.dxvk_root.is_some(),
            // Auto only picks D3DMetal releases that passed rendering verification.
            has_local_d3dmetal: read_local_d3dmetal(cellar).is_some_and(|b| {
                d3dmetal_release(b.version.as_deref()).is_some_and(|r| r.rendering_verified)
            }),
            has_vkd3d: bundles.iter().any(|b| b.has_vkd3d),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackendDecision {
    pub backend: GraphicsBackend,
    pub evidence_tier: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResolvedCompatFix {
    pub store: String,
    pub store_id: String,
    pub title: String,
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portcellar_macos: Option<PortCellarMacosData>,
    pub external_reference: ExternalReferenceData,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anticheat_warning: Option<String>,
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

    /// Select the best macOS graphics backend using strict precedence:
    /// 1. First-party PortCellar macOS module / override (always prioritized)
    /// 2. External PCGamingWiki graphics APIs matched against local runtime capabilities
    /// 3. Safe local fallback (`DXMT` -> `DXVK` -> `WineD3D`)
    pub fn recommend_backend(&self, caps: RuntimeGraphicsCapabilities) -> BackendDecision {
        if let Some(mac) = &self.portcellar_macos {
            if let Some(raw) = &mac.recommended_backend {
                if let Some(backend) = parse_backend_name(raw) {
                    // Respect macOS override, noting capability fallbacks if requested D3D11/12 translator is absent.
                    let (selected, note) = match backend {
                        GraphicsBackend::Dxmt if !caps.has_dxmt && caps.has_dxvk => (
                            GraphicsBackend::Dxvk,
                            "PortCellar macOS override prefers DXMT, falling back to installed DXVK-macOS because active Wine lacks macdrv_functions export",
                        ),
                        GraphicsBackend::D3dMetal if !caps.has_local_d3dmetal && caps.has_dxmt => (
                            GraphicsBackend::Dxmt,
                            "PortCellar macOS override prefers D3DMetal, falling back to open-source DXMT because no rendering-verified local Apple D3DMetal is linked",
                        ),
                        other => (
                            other,
                            "Selected by PortCellar first-party macOS override (highest priority over external DBs)",
                        ),
                    };
                    return BackendDecision {
                        backend: selected,
                        evidence_tier: mac.authority.clone(),
                        reason: note.into(),
                    };
                }
            }
        }

        if let Some(pcgw) = &self.external_reference.pcgamingwiki {
            let apis: Vec<String> = pcgw
                .graphics_apis
                .iter()
                .map(|a| a.to_ascii_lowercase())
                .collect();
            let has_d3d12 = apis.iter().any(|a| a.contains("direct3d 12"));
            let has_d3d11_or_10 = apis
                .iter()
                .any(|a| a.contains("direct3d 11") || a.contains("direct3d 10"));
            let has_d3d9_or_legacy = apis
                .iter()
                .any(|a| a.contains("direct3d 9") || a.contains("direct3d 8"));
            let has_gl_or_vk = apis
                .iter()
                .any(|a| a.contains("opengl") || a.contains("vulkan"));

            if has_d3d12 && !has_d3d11_or_10 {
                return if caps.has_local_d3dmetal {
                    BackendDecision {
                        backend: GraphicsBackend::D3dMetal,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 12 only; using user-bound local Apple D3DMetal.".into(),
                    }
                } else if caps.has_vkd3d {
                    BackendDecision {
                        backend: GraphicsBackend::Vkd3d,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 12 only; using open-source vkd3d + MoltenVK.".into(),
                    }
                } else if caps.has_dxmt {
                    BackendDecision {
                        backend: GraphicsBackend::Dxmt,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 12; DXMT selected as fallback (bind local D3DMetal or vkd3d for D3D12).".into(),
                    }
                } else {
                    BackendDecision {
                        backend: GraphicsBackend::WineD3D,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 12, but no D3D12 translator (local D3DMetal or vkd3d) is installed.".into(),
                    }
                };
            }

            if has_d3d11_or_10 {
                return if caps.has_dxmt {
                    BackendDecision {
                        backend: GraphicsBackend::Dxmt,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason:
                            "PCGamingWiki reports Direct3D 10/11; using open-source DXMT (Metal)."
                                .into(),
                    }
                } else if caps.has_dxvk {
                    BackendDecision {
                        backend: GraphicsBackend::Dxvk,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 10/11; using open-source DXVK-macOS (Vulkan/MoltenVK).".into(),
                    }
                } else if caps.has_local_d3dmetal {
                    BackendDecision {
                        backend: GraphicsBackend::D3dMetal,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 10/11; using user-bound local Apple D3DMetal.".into(),
                    }
                } else {
                    BackendDecision {
                        backend: GraphicsBackend::WineD3D,
                        evidence_tier: "pcgamingwiki-graphics-api".into(),
                        reason: "PCGamingWiki reports Direct3D 10/11; falling back to WineD3D (install DXVK/DXMT for better shaders).".into(),
                    }
                };
            }

            if has_d3d9_or_legacy || has_gl_or_vk {
                return BackendDecision {
                    backend: GraphicsBackend::WineD3D,
                    evidence_tier: "pcgamingwiki-graphics-api".into(),
                    reason: "PCGamingWiki reports Direct3D 9 / OpenGL / Vulkan; WineD3D or native MoltenVK pass-through is recommended on macOS.".into(),
                };
            }
        }

        if caps.has_dxmt {
            BackendDecision {
                backend: GraphicsBackend::Dxmt,
                evidence_tier: "default-fallback".into(),
                reason:
                    "No explicit graphics API metadata; defaulting to installed open-source DXMT."
                        .into(),
            }
        } else if caps.has_dxvk {
            BackendDecision {
                backend: GraphicsBackend::Dxvk,
                evidence_tier: "default-fallback".into(),
                reason: "No explicit graphics API metadata; defaulting to installed open-source DXVK-macOS.".into(),
            }
        } else {
            BackendDecision {
                backend: GraphicsBackend::WineD3D,
                evidence_tier: "default-fallback".into(),
                reason: "No explicit graphics API metadata or external graphics translator installed; using built-in WineD3D.".into(),
            }
        }
    }
}

fn parse_backend_name(raw: &str) -> Option<GraphicsBackend> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(GraphicsBackend::Auto),
        "wined3d" => Some(GraphicsBackend::WineD3D),
        "scgl" => Some(GraphicsBackend::Scgl),
        "dxmt" => Some(GraphicsBackend::Dxmt),
        "dxvk" => Some(GraphicsBackend::Dxvk),
        "vkd3d" => Some(GraphicsBackend::Vkd3d),
        "d3dmetal" => Some(GraphicsBackend::D3dMetal),
        _ => None,
    }
}

struct LoadedCompatDb {
    umu: UmuIndexDoc,
    pcgw: PcGamingWikiDoc,
    protondb: ProtonDbDoc,
    verbs: WinetricksMapDoc,
    macos: MacosOverridesDoc,
    anticheat: AnticheatDeniedDoc,
}

impl LoadedCompatDb {
    fn load() -> Result<Self> {
        let umu: UmuIndexDoc = toml::from_str(UMU_PROTONFIXES_TOML)
            .map_err(|e| invalid(format!("invalid umu-protonfixes index: {e}")))?;
        let pcgw: PcGamingWikiDoc = toml::from_str(PCGAMINGWIKI_TOML)
            .map_err(|e| invalid(format!("invalid pcgamingwiki index: {e}")))?;
        let protondb: ProtonDbDoc = toml::from_str(PROTONDB_TOML)
            .map_err(|e| invalid(format!("invalid protondb index: {e}")))?;
        let verbs: WinetricksMapDoc = toml::from_str(WINETRICKS_MAP_TOML)
            .map_err(|e| invalid(format!("invalid winetricks-map.toml: {e}")))?;
        let macos: MacosOverridesDoc = toml::from_str(MACOS_OVERRIDES_TOML)
            .map_err(|e| invalid(format!("invalid macos-overrides.toml: {e}")))?;
        let anticheat: AnticheatDeniedDoc = serde_json::from_str(ANTICHEAT_DENIED_JSON)
            .map_err(|e| invalid(format!("invalid anticheat-denied.json: {e}")))?;
        Ok(Self {
            umu,
            pcgw,
            protondb,
            verbs,
            macos,
            anticheat,
        })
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
        let pcgw_match = self.pcgw.entries.iter().find(|e| match store_norm {
            "steam" => e
                .steam_app_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(id_norm)),
            "gog" => e
                .gog_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(id_norm)),
            _ => false,
        });
        // ProtonDB is keyed by Steam App ID (also linked when PCGamingWiki cross-maps a GOG ID to Steam).
        let steam_id_for_proton = if store_norm == "steam" {
            Some(id_norm)
        } else {
            pcgw_match.and_then(|p| p.steam_app_id.as_deref())
        };
        let protondb_match = steam_id_for_proton.and_then(|sid| {
            self.protondb
                .entries
                .iter()
                .find(|e| e.steam_app_id.eq_ignore_ascii_case(sid))
        });
        let macos_match = self
            .macos
            .entries
            .iter()
            .find(|e| e.store == store_norm && e.store_id.eq_ignore_ascii_case(id_norm));
        let anticheat_match = steam_id_for_proton.and_then(|sid| {
            self.anticheat.games.iter().find(|g| {
                g.appid
                    .as_deref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(sid))
            })
        });

        if umu_match.is_none()
            && pcgw_match.is_none()
            && protondb_match.is_none()
            && macos_match.is_none()
            && anticheat_match.is_none()
        {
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
        let mut external_reference = ExternalReferenceData::default();

        if let Some(u) = umu_match {
            sources.push(u.source.clone());
            title = u.title.clone();
            let url = format!(
                "{}/blob/{}/{}",
                self.umu.repository, self.umu.commit, u.source_file
            );
            source_file = Some(u.source_file.clone());
            source_url = Some(url.clone());
            external_reference.umu_source_file = Some(u.source_file.clone());
            external_reference.umu_source_url = Some(url);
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

        if let Some(p) = pcgw_match {
            sources.push("pcgamingwiki".into());
            if title.is_empty() {
                title = p.title.clone();
            }
            external_reference.pcgamingwiki = Some(PcGamingWikiReference {
                page_url: p.page_url.clone(),
                revision_id: p.revision_id,
                engines: p.engines.clone(),
                graphics_apis: p.graphics_apis.clone(),
                save_paths: p.save_paths.clone(),
                config_paths: p.config_paths.clone(),
                launch_args: p.launch_args.clone(),
            });
        }

        if let Some(pdb) = protondb_match {
            sources.push("protondb".into());
            if title.is_empty() {
                title = pdb.title.clone();
            }
            if pdb.tier.eq_ignore_ascii_case("borked") {
                let note = format!(
                    "ProtonDB (Linux/Proton reference only) rates this title '{}' across {} reports; check for anti-cheat or engine blockers.",
                    pdb.tier, pdb.total_reports
                );
                if !advisory_notes.contains(&note) {
                    advisory_notes.push(note);
                }
            }
            external_reference.protondb = Some(ProtonDbReference {
                linux_proton_only: true,
                tier: pdb.tier.clone(),
                trending_tier: pdb.trending_tier.clone(),
                best_reported_tier: pdb.best_reported_tier.clone(),
                confidence: pdb.confidence.clone(),
                score: pdb.score,
                total_reports: pdb.total_reports,
                url: pdb.url.clone(),
            });
        }

        let mut portcellar_macos = None;
        let mut module_id = None;
        let mut recommended_backend = None;
        if let Some(m) = macos_match {
            sources.push("portcellar-macos".into());
            title = m.title.clone();
            module_id = m.module_id.clone();
            recommended_backend = m.recommended_backend.clone();
            portcellar_macos = Some(PortCellarMacosData {
                authority: if m.module_id.is_some() {
                    "portcellar-first-party-module".into()
                } else {
                    "portcellar-macos-override".into()
                },
                module_id: m.module_id.clone(),
                recommended_backend: m.recommended_backend.clone(),
                notes: m.notes.clone(),
            });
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

        let anticheat_warning = anticheat_match.map(|ac| {
            sources.push("areweanticheatyet".into());
            if title.is_empty() {
                title = ac.title.clone();
            }
            let msg = format!(
                "Anti-cheat blocks Wine/macOS ({}): listed as Denied on Are We Anti-Cheat Yet.",
                ac.anticheat
            );
            if !advisory_notes.contains(&msg) {
                advisory_notes.push(msg.clone());
            }
            msg
        });

        Some(ResolvedCompatFix {
            store: store_norm.to_owned(),
            store_id: id_norm.to_owned(),
            title,
            sources,
            portcellar_macos,
            external_reference,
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
            anticheat_warning,
            has_additional_script_logic,
        })
    }
}

/// Look up whether a Steam App ID or exact game title is listed as anti-cheat
/// Denied for Wine/Proton on Are We Anti-Cheat Yet (MIT). Read-only.
pub fn lookup_anticheat_denied(store_id: Option<&str>, title: Option<&str>) -> Option<String> {
    let doc: AnticheatDeniedDoc = serde_json::from_str(ANTICHEAT_DENIED_JSON).ok()?;
    if let Some(sid) = store_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(entry) = doc.games.iter().find(|g| {
            g.appid
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(sid))
        }) {
            return Some(entry.anticheat.clone());
        }
    }
    if let Some(name) = title.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(entry) = doc
            .games
            .iter()
            .find(|g| g.title.eq_ignore_ascii_case(name))
        {
            return Some(entry.anticheat.clone());
        }
    }
    None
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
        "humble" => "humble",
        "itchio" => "itchio",
        "zoomplatform" => "zoomplatform",
        _ => "steam",
    }
}

/// Launch arguments PortCellar's own macOS overrides add, by Steam App ID.
pub(crate) fn macos_steam_launch_args() -> Result<Vec<(String, String)>> {
    let macos: MacosOverridesDoc = toml::from_str(MACOS_OVERRIDES_TOML)
        .map_err(|e| invalid(format!("invalid macos-overrides.toml: {e}")))?;
    Ok(macos
        .entries
        .into_iter()
        .filter(|e| e.store == "steam" && !e.args_append.is_empty())
        .map(|e| (e.store_id, e.args_append.join(" ")))
        .collect())
}

/// Summary statistics for all statically embedded open-source compatibility databases.
pub fn compat_db_stats() -> Result<CompatDbStats> {
    let db = LoadedCompatDb::load()?;
    let mut keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut store_counts = db.umu.store_counts.clone();
    for e in &db.umu.entries {
        keys.insert((e.store.clone(), e.store_id.clone()));
    }
    for e in &db.pcgw.entries {
        if let Some(sid) = &e.steam_app_id {
            if keys.insert(("steam".into(), sid.clone())) {
                *store_counts.entry("steam".into()).or_insert(0) += 1;
            }
        }
        if let Some(gid) = &e.gog_id {
            if keys.insert(("gog".into(), gid.clone())) {
                *store_counts.entry("gog".into()).or_insert(0) += 1;
            }
        }
    }
    for e in &db.macos.entries {
        if keys.insert((e.store.clone(), e.store_id.clone())) {
            *store_counts.entry(e.store.clone()).or_insert(0) += 1;
        }
    }
    Ok(CompatDbStats {
        total_entries: keys.len(),
        umu_protonfixes_entries: db.umu.entries.len(),
        pcgamingwiki_entries: db.pcgw.entries.len(),
        protondb_entries: db.protondb.entries.len(),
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

    // 1. PortCellar first-party macOS overrides appear first.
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

    // 2. PCGamingWiki entries (rich graphics API / save path metadata).
    for entry in &db.pcgw.entries {
        let matched = entry.title.to_ascii_lowercase().contains(&needle)
            || entry.steam_app_id.as_deref().is_some_and(|id| id == needle)
            || entry.gog_id.as_deref().is_some_and(|id| id == needle);
        if matched {
            if let Some(sid) = &entry.steam_app_id {
                let key = ("steam".to_owned(), sid.clone());
                if seen.insert(key) {
                    if let Some(resolved) = db.resolve("steam", sid) {
                        results.push(resolved);
                        if results.len() >= limit {
                            return Ok(results);
                        }
                    }
                }
            }
        }
    }

    // 3. umu-protonfixes community fixes.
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
    fn embedded_compat_databases_load_all_four_sources() {
        let stats = compat_db_stats().unwrap();
        assert!(stats.umu_protonfixes_entries >= 400);
        assert!(stats.pcgamingwiki_entries >= 25);
        assert!(stats.protondb_entries >= 25);
        assert!(stats.macos_override_entries >= 5);
        assert!(stats.winetricks_native_mappings >= 15);
        assert_eq!(stats.upstream_license, "BSD-2-Clause");
    }

    #[test]
    fn separates_portcellar_macos_from_external_and_selects_backend_by_api() {
        // First-party macOS override takes precedence over external Linux/Proton data.
        let isaac = lookup_compat_fix("steam", "250900")
            .unwrap()
            .expect("Isaac entry");
        assert_eq!(
            isaac.portcellar_macos.as_ref().unwrap().authority,
            "portcellar-first-party-module"
        );
        assert!(isaac.external_reference.pcgamingwiki.is_some());
        assert!(
            isaac
                .external_reference
                .protondb
                .as_ref()
                .unwrap()
                .linux_proton_only
        );

        // Mafia II DE (1030830) has no macOS override -> uses PCGamingWiki Direct3D 11 API.
        let mafia = lookup_compat_fix("steam", "1030830")
            .unwrap()
            .expect("Mafia II DE");
        assert!(mafia.portcellar_macos.is_none());
        let pcgw = mafia.external_reference.pcgamingwiki.as_ref().unwrap();
        assert!(pcgw.graphics_apis.iter().any(|a| a.contains("Direct3D 11")));
        assert!(!pcgw.save_paths.is_empty());

        let with_dxmt = mafia.recommend_backend(RuntimeGraphicsCapabilities {
            has_dxmt: true,
            has_dxvk: true,
            has_local_d3dmetal: false,
            has_vkd3d: false,
        });
        assert_eq!(with_dxmt.backend, GraphicsBackend::Dxmt);
        assert_eq!(with_dxmt.evidence_tier, "pcgamingwiki-graphics-api");

        let dxvk_only = mafia.recommend_backend(RuntimeGraphicsCapabilities {
            has_dxmt: false,
            has_dxvk: true,
            has_local_d3dmetal: false,
            has_vkd3d: false,
        });
        assert_eq!(dxvk_only.backend, GraphicsBackend::Dxvk);

        // Postal III (10220) is Direct3D 9 -> WineD3D on macOS, plus font verbs -> base-fonts.
        let postal = lookup_compat_fix("steam", "10220")
            .unwrap()
            .expect("Postal III");
        assert_eq!(postal.dependencies, vec!["base-fonts".to_string()]);
        assert_eq!(
            postal
                .recommend_backend(RuntimeGraphicsCapabilities {
                    has_dxmt: true,
                    has_dxvk: true,
                    has_local_d3dmetal: true,
                    has_vkd3d: true,
                })
                .backend,
            GraphicsBackend::WineD3D
        );
    }

    #[test]
    fn steam_dxvk_overrides_launch_options_and_anticheat_denied_work() {
        let ds3 = lookup_compat_fix("steam", "374320")
            .unwrap()
            .expect("DARK SOULS III");
        assert_eq!(ds3.recommended_backend.as_deref(), Some("dxvk"));

        let gmod = lookup_compat_fix("steam", "4000")
            .unwrap()
            .expect("Garry's Mod");
        assert!(gmod.args_append.iter().any(|a| a == "-nochromium"));

        let apex = lookup_compat_fix("steam", "1172470")
            .unwrap()
            .expect("Apex Legends");
        assert!(apex
            .anticheat_warning
            .as_deref()
            .is_some_and(|w| w.contains("Easy Anti-Cheat")));
        assert_eq!(
            lookup_anticheat_denied(Some("1085660"), None).as_deref(),
            Some("BattlEye")
        );
        assert_eq!(
            lookup_anticheat_denied(None, Some("Valorant")).as_deref(),
            Some("Vanguard")
        );
    }
}
