mod analyze;
mod anchors;
mod command;
mod error;
mod games;
mod inspect;
mod legacy;
mod runtime;
mod state;
mod types;

pub use analyze::{
    analyze_binary_file, analyze_game, analyze_game_directory, analyze_local_game,
    analyze_steam_client, collect_porting_analysis, collect_steam_client_analysis,
    default_matrix_cells, disassemble_pe_rva, discover_games, discover_local_games,
    find_pids_for_prefix, observe_windows_for_pids, parse_minidump_bytes, parse_minidump_file,
    parse_pe_bytes, parse_pe_file, parse_wine_trace_file, parse_wine_trace_text,
    resolve_pdata_function, resolve_rva, run_backend_matrix, run_traced_installation,
    scan_bytes_strings, scan_file_strings, scan_pe_isa_hazards, synthesize_porting_plan,
    write_local_game_analysis_artifacts, write_module_scaffold, write_porting_analysis_artifacts,
    write_steam_client_analysis_artifacts, ApiHazard, BinaryNode, ChannelCount, ChildProcessEvent,
    ClrSummary, CompatMatchSummary, DebugEntry, DeepPeReport, DisasmLine, DisasmResult,
    DiscoveryEntry, ExportSummary, ExtractedStrings, FrameAnalysis, GameDiscovery,
    GamePortingAnalysis, GameProfileCandidate, HotLoop, ImportModule, IsaHazardSummary, LoadedDll,
    LocalGameAnalysis, LocalGameAnalysisArtifacts, ManifestSummary, MatrixCell, MatrixReport,
    MinidumpException, MinidumpModule, MinidumpReport, MissingDll, ObservedWindow, PdataFunction,
    PeCharacteristics, PeSummary, PortingAnalysisArtifacts, PortingSynthesis, RichEntry,
    RichHeader, RuntimeSnapshot, SectionInfo, ShimCandidate, StaticGameReport, SteamAppManifest,
    SteamCefTargetAnalysis, SteamClientAnalysis, SteamClientAnalysisArtifacts,
    SteamClientAnalysisOptions, SteamClientBinary, SteamClientProbe, SteamClientProbeTick,
    SteamLogAnalysis, SteamPackageAnalysis, TlsSummary, TraceRunOptions, TracedRunResult,
    WindowObservation, WindowsExeCandidate, WineException, WineTraceReport,
    LOCAL_GAME_ANALYSIS_VERSION, PORTING_ANALYSIS_VERSION,
};
pub use anchors::{
    runtime_anchors, RuntimeAnchors, CROSSOVER_FOSS_BASELINE, ISAAC_APP_ID, ISAAC_APP_NAME,
    ISAAC_DXMT_CONFIG, ISAAC_RUNTIME_PROFILE_VERSION, ISAAC_STEAM_CLOUD_ENV,
    ISAAC_WINDOWS_DEPOT_ID, ISAAC_WINDOWS_EXE, ISAAC_WINE_WINDOWS_VERSION, LOCAL_WINE_BASELINE,
    PORTCELLAR_VERSION, STEAM_VIRTUAL_DESKTOP_NAME, STEAM_WINE_CEF_ARGS,
};
pub use command::{run_plan, run_plan_detached, run_plan_detached_with_log};
pub use error::{PortCellarError, Result};
pub use games::{
    isaac_profile, load_generic_game_profile, GameBinaryPatch, GameBinaryPatchKind, GameCapability,
    GameModule, GameModuleCatalog, GameModuleDescriptor, GameModuleProfileReference,
    GameModuleVariant, GameProfile, GameRuntimeArtifact, GameRuntimePolicy, GenericGameProfile,
    GenericGameProfileCatalog, GenericGameProfileCatalogEntry, GenericGameProfileDocument,
    GraphicsBackend, IsaacProfile, RuntimeDependency, SteamCefPolicy, SteamIntegration,
    WineRegistryEntry, WineRegistryValue, GENERIC_GAME_PROFILE_FORMAT_VERSION,
};
pub use inspect::{inspect_game_runtime, system_report};
pub use legacy::{
    apply_isaac_runtime_profile, doctor_report, isaac_launch_plan, isaac_runtime_profile_plan,
    kill_wine_steam_processes, wine_steam_cef_patch_plan, wine_steam_configure_plans,
    wine_steam_login_plan, wine_steam_session_reset_plan, wine_steam_stop_plan,
};
pub use runtime::{
    add_steam_library, app_bundled_runtime_root, apply_staged_update, bind_local_d3dmetal,
    check_for_updates, compare_versions, compat_db_stats, d3dmetal_release, delete_application,
    detect_local_d3dmetal, detect_new_executables, discover_gog_games, discover_graphics_layers,
    discover_managed_gog_games, discover_managed_steam_games, discover_runtime_bundles,
    execute_uninstall, execute_update, get_steam_game_backend, graphics_component_catalog,
    host_macos_major, import_local_d3dmetal, inspect_runtime_bundle, install_application,
    install_windows_steam, launch_steam_game, list_dependencies, list_steam_libraries,
    load_wine_patch_manifest, lookup_anticheat_denied, lookup_compat_fix, managed_applications,
    managed_launcher_statuses, open_application, open_source_wine_spec, open_windows_steam,
    parse_gog_game_info, parse_sha256sums_entry, plan_uninstall, prebuild_shim_wrappers,
    prepare_d3dmetal_metalfx_bridge, provision_compat_dependencies, provision_dependencies,
    read_local_d3dmetal, read_previous_d3dmetal, recommend_graphics_backend, remove_steam_library,
    rollback_local_d3dmetal, runtime_update_available, search_compat_db, set_steam_game_backend,
    setup_complete_runtime, setup_open_source_graphics, setup_open_source_wine,
    snapshot_executables, stage_update, unbind_local_d3dmetal, validate_local_d3dmetal,
    verify_wine_patches, BackendDecision, CellarSpace, CompatDbStats, D3dMetalRelease,
    DeleteReport, DependencyInfo, DetectedExecutable, ExternalReferenceData, GameRuntimeStage,
    GenericInstallationRequest, GogGameInfo, GraphicsComponentSpec, GraphicsInstallResult,
    GraphicsLayers, InstallationRequest, LauncherStatus, LocalD3dMetalBinding, ManagedInstallation,
    PatchTier, PatchVerification, PcGamingWikiReference, PortCellarMacosData, ProtonDbReference,
    ProvisionStep, ResolvedCompatFix, RuntimeBundle, RuntimeGraphicsCapabilities,
    SaveBackupManifest, StagedUpdate, SteamInstalledGame, SteamLibraryDrive, UninstallOptions,
    UninstallPlan, UninstallReport, UninstallTarget, UpdateCheck, UpdateOptions, UpdateReport,
    WinePatchEntry, WinePatchManifest, D3DMETAL_RELEASES,
};
pub use runtime::{
    apply_game_runtime_profile, apply_steam_cef_patch, apply_steam_session_reset,
    game_installer_plan, game_launch_plan, game_launch_plan_with_stage, game_runtime_preflight,
    game_runtime_profile_plan, game_runtime_ready, game_smoke_evidence,
    inspect_game_runtime_preflight, load_game_compatibility_evidence, observe_game_runtime,
    prepare_game_runtime_stage, steam_session_ready, wine_bottle_mutation_plan,
    wine_bottle_rollback_plan, wine_bottle_snapshot_plan, wine_dependency_plans_for,
    wine_steam_cef_patch_plan_for, wine_steam_configure_plans_for, wine_steam_install_plan,
    wine_steam_login_plan_for, write_game_compatibility_evidence, write_game_smoke_evidence,
};
pub use state::state_root;
pub use types::{
    BottleMutationPlan, BottleRollbackPlan, BottleSnapshotPlan, CommandPlan, CompatibilityStatus,
    CrashSummary, DoctorReport, EngineBackendCompatibility, EngineCandidate, EngineKind,
    GameCompatibilityEvidence, GameInstall, GameInstallerPlan, GameRuntimeObservation,
    GameRuntimeProfilePlan, GameSmokeEvidence, HostReport, IsaacInstall, IsaacRuntimeProfilePlan,
    LaunchMode, RuntimeComponent, RuntimeDependencyPlan, RuntimeDependencyStatus,
    RuntimeExecutionFingerprint, RuntimePreflight, SteamCefPatchPlan, SteamCefPatchResult,
    SteamCefPatchTarget, SteamReport, SteamSessionResetPlan, SteamSessionResetTarget,
    SteamWebHelperArch, WineBottle, WineMacDriverConfig, WineSteamRuntime,
    GAME_COMPATIBILITY_EVIDENCE_FORMAT_VERSION, GAME_COMPATIBILITY_EVIDENCE_FORMAT_VERSION_V1,
};

#[cfg(test)]
pub(crate) use analyze::*;
pub(crate) use anchors::{
    STEAM_CEF_CROSSOVER_POLICY_VALUE, STEAM_CEF_POLICY_ENV, STEAM_CEF_SINGLE_PROCESS_ARG,
    STEAM_WEBHELPER_WRAPPER_MARKER, STEAM_WEBHELPER_WRAPPER_SIZE_CEILING,
    STEAM_WEBHELPER_WRAPPER_SOURCE,
};
#[cfg(test)]
pub(crate) use command::shell_quote;
#[cfg(test)]
pub(crate) use games::isaac_steam_cloud_option_value_from;
pub(crate) use inspect::*;
pub(crate) use runtime::*;
pub(crate) use state::*;

#[cfg(test)]
mod tests;
