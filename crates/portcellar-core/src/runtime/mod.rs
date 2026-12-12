use crate::*;
mod compatibility;
mod components;
mod dependencies;
mod installation;
mod launch;
mod managed_files;
mod observe;
mod preflight;
mod profile;
mod session;
mod smoke;
mod stage;
mod steam_cef;
mod wine;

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
pub(crate) use installation::reject_managed_path;
pub use installation::{InstallationRequest, ManagedInstallation};
pub use launch::{
    game_installer_plan, game_launch_plan, game_launch_plan_with_stage, wine_steam_install_plan,
    wine_steam_login_plan_for,
};
pub use observe::{game_runtime_ready, observe_game_runtime, steam_session_ready};
pub use preflight::{game_runtime_preflight, inspect_game_runtime_preflight};
pub use profile::{apply_game_runtime_profile, game_runtime_profile_plan};
pub use session::apply_steam_session_reset;
pub use smoke::{
    game_smoke_evidence, load_game_compatibility_evidence, write_game_compatibility_evidence,
    write_game_smoke_evidence,
};
pub use stage::{prepare_game_runtime_stage, GameRuntimeStage};
pub use steam_cef::{apply_steam_cef_patch, wine_steam_cef_patch_plan_for};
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
