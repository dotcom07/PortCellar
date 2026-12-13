use super::discovery::slugify;
use super::dynamic::trace::WineTraceReport;
use super::static_bin::graph::StaticGameReport;
use crate::{
    lookup_compat_fix, CellarSpace, GameCapability, GenericGameProfile, GraphicsBackend,
    PortCellarError, Result, RuntimeGraphicsCapabilities, SteamCefPolicy, SteamIntegration,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShimCandidate {
    pub relative_exe: String,
    pub args_append: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatMatchSummary {
    pub store: String,
    pub store_id: String,
    pub source_layers: Vec<String>,
    pub dependencies: Vec<String>,
    pub unmapped_verbs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortingSynthesis {
    pub recommended_backend: GraphicsBackend,
    pub fallback_backends: Vec<GraphicsBackend>,
    pub dependencies: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub dll_overrides: BTreeMap<String, String>,
    pub shim_candidates: Vec<ShimCandidate>,
    pub blockers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compat_db_match: Option<CompatMatchSummary>,
}

pub fn synthesize_porting_plan(
    static_report: &StaticGameReport,
    trace: Option<&WineTraceReport>,
    explicit_steam_id: Option<&str>,
) -> PortingSynthesis {
    let cellar = CellarSpace::open_default();
    let caps = RuntimeGraphicsCapabilities::detect(&cellar);

    let mut deps = BTreeSet::new();
    let mut env = BTreeMap::new();
    let mut dll_overrides = BTreeMap::new();
    let mut blockers = BTreeSet::new();
    let mut shim_candidates = Vec::new();
    let mut compat_match = None;
    let mut backend_from_db = None;

    let steam_id = explicit_steam_id.or(static_report.steam_app_id.as_deref());
    if let Some(id) = steam_id {
        if let Ok(Some(fix)) = lookup_compat_fix("steam", id) {
            let decision = fix.recommend_backend(caps);
            if decision.backend != GraphicsBackend::Auto {
                backend_from_db = Some(decision.backend);
            }
            for d in &fix.dependencies {
                deps.insert(d.clone());
            }
            for (k, v) in &fix.env {
                env.insert(k.clone(), v.clone());
            }
            for (k, v) in &fix.dll_overrides {
                dll_overrides.insert(k.clone(), v.clone());
            }
            compat_match = Some(CompatMatchSummary {
                store: "steam".into(),
                store_id: id.to_string(),
                source_layers: fix.sources.clone(),
                dependencies: fix.dependencies.clone(),
                unmapped_verbs: fix.unmapped_verbs.clone(),
            });
        }
    }

    let mut all_dll_names: BTreeSet<String> = static_report
        .missing_non_system_dlls
        .iter()
        .cloned()
        .collect();
    for node in static_report
        .primary_exe
        .iter()
        .chain(static_report.analyzed_dlls.iter())
    {
        for imp in node.pe.imports.iter().chain(node.pe.delay_imports.iter()) {
            all_dll_names.insert(imp.dll.clone());
        }
        if let Some(rich) = &node.pe.rich_header {
            for e in &rich.entries {
                if e.tool.starts_with("VS2013") {
                    deps.insert("vcredist-2013".into());
                } else if e.tool.starts_with("VS2015-2022") {
                    deps.insert("vcredist-latest".into());
                }
            }
        }
        if let Some(clr) = &node.pe.clr {
            if clr.major_runtime_version >= 4
                && static_report.engines.iter().any(|e| e == "dotnet-core")
            {
                deps.insert("dotnet-desktop-8".into());
            }
        }
    }
    if let Some(tr) = trace {
        for m in &tr.missing_dlls {
            all_dll_names.insert(m.dll.to_ascii_lowercase());
        }
    }

    for dll in &all_dll_names {
        if dll.starts_with("msvcr120") || dll.starts_with("msvcp120") {
            deps.insert("vcredist-2013".into());
        } else if dll.starts_with("vcruntime140")
            || dll.starts_with("msvcp140")
            || dll.starts_with("concrt140")
        {
            deps.insert("vcredist-latest".into());
        } else if dll.starts_with("d3dx9_")
            || dll.starts_with("d3dx10_")
            || dll.starts_with("d3dx11_")
            || dll == "d3dcompiler_43.dll"
            || dll == "xinput1_3.dll"
            || dll.starts_with("xactengine")
        {
            deps.insert("directx-june2010".into());
        } else if dll == "d3dcompiler_47.dll" {
            deps.insert("d3dcompiler-47".into());
        }
    }

    if !deps.is_empty() || static_report.engines.iter().any(|e| e == "cef-chromium") {
        deps.insert("base-fonts".into());
    }

    let (recommended_backend, fallback_backends) =
        select_backends(backend_from_db, &static_report.graphics_apis, caps);

    let has_cef = static_report
        .engines
        .iter()
        .any(|e| e == "cef-chromium" || e == "electron")
        || static_report
            .aggregated_layers
            .iter()
            .any(|l| l == "embedded-chromium");
    let has_writecopy_signal = static_report
        .aggregated_hazards
        .iter()
        .any(|h| h == "writecopy-or-protected-memory")
        || trace.is_some_and(|t| t.signals.iter().any(|s| s == "breakpoint-int3-trap"));
    if has_cef && has_writecopy_signal {
        env.entry("WINE_SIMULATE_WRITECOPY".into())
            .or_insert_with(|| "1".into());
    }

    if has_cef {
        for helper in &static_report.helper_executables {
            let lower = helper.to_ascii_lowercase();
            if lower.contains("helper")
                || lower.contains("cef")
                || lower.contains("web")
                || lower.contains("socialclub")
            {
                shim_candidates.push(ShimCandidate {
                    relative_exe: helper.clone(),
                    args_append: vec!["--in-process-gpu".into(), "--use-gl=angle".into()],
                    reason: "embedded-chromium-helper".into(),
                });
            }
        }
        if let Some(tr) = trace {
            for ch in &tr.child_processes {
                let lower = ch.exe.to_ascii_lowercase();
                if (lower.contains("helper") || lower.contains("cef") || lower.contains("web"))
                    && !shim_candidates
                        .iter()
                        .any(|s| s.relative_exe.eq_ignore_ascii_case(&ch.exe))
                {
                    shim_candidates.push(ShimCandidate {
                        relative_exe: ch.exe.clone(),
                        args_append: vec!["--in-process-gpu".into(), "--use-gl=angle".into()],
                        reason: "traced-chromium-child".into(),
                    });
                }
            }
        }
    }

    for drm in &static_report.drm_and_anticheat {
        if matches!(
            drm.as_str(),
            "easy-anti-cheat" | "battleye" | "vanguard" | "xigncode" | "nprotect-gameguard"
        ) {
            blockers.insert(format!("anti-cheat:{drm}"));
        }
    }
    for hz in &static_report.aggregated_hazards {
        if matches!(
            hz.as_str(),
            "avx512-evex-detected" | "direct-syscall-instructions"
        ) {
            blockers.insert(format!("isa:{hz}"));
        }
    }
    if let Some(tr) = trace {
        if tr.signals.iter().any(|s| s == "hot-loop-detected") {
            blockers.insert("dynamic:hot-loop-detected".into());
        }
        if tr.signals.iter().any(|s| s == "illegal-instruction") {
            blockers.insert("dynamic:illegal-instruction".into());
        }
    }

    PortingSynthesis {
        recommended_backend,
        fallback_backends,
        dependencies: deps.into_iter().collect(),
        env,
        dll_overrides,
        shim_candidates,
        blockers: blockers.into_iter().collect(),
        compat_db_match: compat_match,
    }
}

fn select_backends(
    from_db: Option<GraphicsBackend>,
    apis: &[String],
    caps: RuntimeGraphicsCapabilities,
) -> (GraphicsBackend, Vec<GraphicsBackend>) {
    let has = |api: &str| apis.iter().any(|a| a == api);
    let mut order = Vec::new();
    if let Some(db) = from_db {
        order.push(db);
    }
    if has("d3d12") {
        if caps.has_local_d3dmetal {
            order.push(GraphicsBackend::D3dMetal);
        }
        if caps.has_vkd3d {
            order.push(GraphicsBackend::Vkd3d);
        }
        if has("d3d11") && caps.has_dxmt {
            order.push(GraphicsBackend::Dxmt);
        }
    } else if has("d3d11") {
        if caps.has_dxmt {
            order.push(GraphicsBackend::Dxmt);
        }
        if caps.has_dxvk {
            order.push(GraphicsBackend::Dxvk);
        }
        if caps.has_local_d3dmetal {
            order.push(GraphicsBackend::D3dMetal);
        }
        order.push(GraphicsBackend::WineD3D);
    } else if has("d3d9") {
        if caps.has_dxvk {
            order.push(GraphicsBackend::Dxvk);
        }
        order.push(GraphicsBackend::WineD3D);
    } else if has("opengl") || has("d3d8-ddraw") || has("vulkan") {
        order.push(GraphicsBackend::WineD3D);
    } else {
        if caps.has_dxmt {
            order.push(GraphicsBackend::Dxmt);
        }
        if caps.has_dxvk {
            order.push(GraphicsBackend::Dxvk);
        }
        order.push(GraphicsBackend::WineD3D);
    }

    let mut dedup = Vec::new();
    for b in order {
        if !dedup.contains(&b) {
            dedup.push(b);
        }
    }
    let primary = dedup.first().copied().unwrap_or(GraphicsBackend::Auto);
    let fallbacks = dedup.into_iter().skip(1).collect();
    (primary, fallbacks)
}

pub fn write_module_scaffold(
    target_dir: &Path,
    module_id: Option<&str>,
    name: Option<&str>,
    static_report: &StaticGameReport,
    synth: &PortingSynthesis,
) -> Result<Vec<PathBuf>> {
    let derived_name = name
        .map(str::to_string)
        .or_else(|| {
            static_report
                .root
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "Windows Game".into());
    let id = module_id.map(str::to_string).unwrap_or_else(|| {
        let s = slugify(&derived_name);
        if s.is_empty() {
            "game".into()
        } else {
            s
        }
    });
    let exe_rel = static_report
        .primary_exe
        .as_ref()
        .map(|n| n.relative_path.clone())
        .unwrap_or_else(|| "Game.exe".into());

    let module_path = target_dir.join("module.toml");
    let profile_dir = target_dir.join("profiles");
    let profile_path = profile_dir.join("default.toml");
    if module_path.exists() || profile_path.exists() {
        return Err(PortCellarError::Message(format!(
            "refusing to overwrite existing scaffold in {}",
            target_dir.display()
        )));
    }
    fs::create_dir_all(&profile_dir)?;

    let stores_line = match &static_report.steam_app_id {
        Some(app_id) => format!("stores = {{ steam = \"{app_id}\" }}\n"),
        None => String::new(),
    };
    let module_toml = format!(
        "format_version = \"portcellar-module-v1\"\n\
         id = \"{id}\"\n\
         name = \"{}\"\n\
         revision = 1\n\n\
         [[variants]]\n\
         id = \"windows\"\n\
         name = \"Windows distribution (draft)\"\n\
         {stores_line}\n\
         [[variants.profiles]]\n\
         id = \"default\"\n\
         path = \"profiles/default.toml\"\n",
        derived_name.replace('"', "\\\"")
    );
    fs::write(&module_path, module_toml)?;

    let app_id = static_report
        .steam_app_id
        .clone()
        .unwrap_or_else(|| format!("local-{id}"));
    let mut profile = GenericGameProfile::new(app_id, &derived_name, &exe_rel)
        .with_bottle_name(format!("game-{id}"))
        .with_install_dir_hint(&derived_name)
        .with_runtime_profile_version(format!("{id}-draft-v1"))
        .with_wine_windows_version("win10")
        .with_graphics_backend(synth.recommended_backend)
        .with_steam_integration(
            if static_report.store_sdks.iter().any(|s| s == "steamworks") {
                SteamIntegration::Required
            } else {
                SteamIntegration::None
            },
        )
        .with_steam_cef_policy(SteamCefPolicy::WineDefault);

    for layer in &static_report.aggregated_layers {
        let cap = match layer.as_str() {
            "steamworks" => Some(GameCapability::Steamworks),
            "d3d12" => Some(GameCapability::Direct3d12),
            "d3d11/dxgi" => Some(GameCapability::Direct3d11),
            "d3d9" => Some(GameCapability::Direct3d9),
            "opengl" => Some(GameCapability::OpenGl),
            "vulkan" => Some(GameCapability::Vulkan),
            "media-codec" => Some(GameCapability::VideoPlayback),
            "audio" => Some(GameCapability::Audio),
            "anti-cheat-risk" => Some(GameCapability::AntiCheat),
            _ => None,
        };
        if let Some(c) = cap {
            profile = profile.with_capability(c);
        }
    }
    for (k, v) in &synth.env {
        profile = profile.with_runtime_environment(k, v);
    }
    if !synth.dll_overrides.is_empty() {
        let ov = synth
            .dll_overrides
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";");
        profile = profile.with_runtime_environment("WINEDLLOVERRIDES", ov);
    }
    profile.write_profile_toml(&profile_path)?;
    Ok(vec![module_path, profile_path])
}
