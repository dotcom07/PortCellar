use crate::*;
mod bundle;
mod cellar;
mod compat_db;
mod compatibility;
mod components;
mod dependencies;
mod installation;
mod launch;
mod managed_files;
mod observe;
mod patches;
mod preflight;
mod profile;
mod provision;
mod recipe;
mod session;
mod shim;
mod smoke;
mod stage;
mod steam_cef;
mod store_library;
mod uninstall;
mod update;
mod wine;

pub use bundle::{
    app_bundled_runtime_root, bind_local_d3dmetal, d3dmetal_release, detect_local_d3dmetal,
    discover_graphics_layers, discover_runtime_bundles, graphics_component_catalog,
    host_macos_major, import_local_d3dmetal, inspect_runtime_bundle, open_source_wine_spec,
    prepare_d3dmetal_metalfx_bridge, read_local_d3dmetal, read_previous_d3dmetal,
    rollback_local_d3dmetal, runtime_update_available, setup_complete_runtime,
    setup_open_source_graphics, setup_open_source_wine, unbind_local_d3dmetal,
    validate_local_d3dmetal, D3dMetalRelease, GraphicsComponentSpec, GraphicsInstallResult,
    GraphicsLayers, LocalD3dMetalBinding, RuntimeBundle, D3DMETAL_RELEASES,
};
pub use cellar::{
    detect_new_executables, discover_gog_games, parse_gog_game_info, recommend_graphics_backend,
    snapshot_executables, CellarSpace, DetectedExecutable, GogGameInfo, SaveBackupManifest,
};
pub use compat_db::{
    compat_db_stats, lookup_anticheat_denied, lookup_compat_fix, search_compat_db, BackendDecision,
    CompatDbStats, ExternalReferenceData, PcGamingWikiReference, PortCellarMacosData,
    ProtonDbReference, ResolvedCompatFix, RuntimeGraphicsCapabilities,
};
pub use compatibility::engine_backend_matrix;
pub(crate) use compatibility::{
    engine_backend_candidates, engine_backend_compatibility, engine_backend_matrix_for_path,
    wine_engine_kind_for_path,
};
pub(crate) use components::runtime_components_for_engine;
pub use dependencies::{
    wine_bottle_mutation_plan, wine_bottle_rollback_plan, wine_bottle_snapshot_plan,
    wine_dependency_plans_for,
};
pub use installation::{
    delete_application, get_steam_game_backend, install_application, install_windows_steam,
    launch_steam_game, managed_applications, managed_launcher_statuses, open_application,
    open_windows_steam, prebuild_shim_wrappers, set_steam_game_backend, DeleteReport,
    GenericInstallationRequest, InstallationRequest, LauncherStatus, ManagedInstallation,
};
pub(crate) use installation::{managed_steam_client, reject_managed_path};
pub use launch::{
    game_installer_plan, game_launch_plan, game_launch_plan_with_stage, wine_steam_install_plan,
    wine_steam_login_plan_for,
};
pub use observe::{game_runtime_ready, observe_game_runtime, steam_session_ready};
pub use patches::{
    load_wine_patch_manifest, verify_wine_patches, PatchTier, PatchVerification, WinePatchEntry,
    WinePatchManifest,
};
pub use preflight::{game_runtime_preflight, inspect_game_runtime_preflight};
pub use profile::{apply_game_runtime_profile, game_runtime_profile_plan};
pub use provision::{
    list_dependencies, provision_compat_dependencies, provision_dependencies, DependencyInfo,
    ProvisionStep,
};
pub use session::apply_steam_session_reset;
pub use smoke::{
    game_smoke_evidence, load_game_compatibility_evidence, write_game_compatibility_evidence,
    write_game_smoke_evidence,
};
pub use stage::{prepare_game_runtime_stage, GameRuntimeStage};
pub use steam_cef::{apply_steam_cef_patch, wine_steam_cef_patch_plan_for};
pub(crate) use store_library::discover_managed_steam_games_with_options;
pub use store_library::{
    add_steam_library, discover_managed_gog_games, discover_managed_steam_games,
    list_steam_libraries, remove_steam_library, SteamInstalledGame, SteamLibraryDrive,
};
pub use uninstall::{
    execute_uninstall, plan_uninstall, UninstallOptions, UninstallPlan, UninstallReport,
    UninstallTarget,
};
pub use update::{
    apply_staged_update, check_for_updates, compare_versions, execute_update,
    parse_sha256sums_entry, stage_update, StagedUpdate, UpdateCheck, UpdateOptions, UpdateReport,
};
pub use wine::wine_steam_configure_plans_for;

#[cfg(test)]
pub(crate) use launch::{
    game_installer_plan_for, game_wine_direct_launch_plan, game_wine_steam_launch_plan,
    steam_arg_tokens, steam_install_uri, wine_steam_login_plan_for_runtime,
};
pub(crate) use launch::{steam_wine_args, wine_steam_stop_plan_for_runtime};
#[cfg(test)]
pub(crate) use profile::{
    game_runtime_profile_plan_for, prefix_path_from_windows_path, upsert_runtime_options,
};
pub(crate) use session::{
    kill_wine_steam_processes_for_prefix, wine_steam_session_reset_plan_for_runtime,
};
#[cfg(test)]
pub(crate) use session::{steam_session_backup_path, steam_session_reset_candidates};
pub(crate) use stage::game_runtime_stage_for;
pub(crate) use steam_cef::is_current_steamwebhelper_wrapper;
#[cfg(test)]
pub(crate) use steam_cef::steam_cef_patch_plan_for;
pub(crate) use wine::{
    env_flag_enabled, game_wine_installer_env, game_wine_launch_env, prepend_dll_override,
    steam_virtual_desktop_name, steam_virtual_desktop_setting, windows_path_for_host_path,
    windows_path_in_prefix, wine_env, wineserver_for_wine,
};
#[cfg(test)]
pub(crate) use wine::{
    prepend_env_path, steam_virtual_desktop_setting_from_value, wine_windows_version_plan,
    winecfg_for_wine,
};
