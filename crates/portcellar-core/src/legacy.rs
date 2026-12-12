//! Compatibility entry points for the original built-in Isaac workflow.
//! New callers select a profile or inspect the Steam client directly.
use crate::*;

pub(crate) fn analysis_report(app_id: &str) -> Option<DoctorReport> {
    (app_id == ISAAC_APP_ID).then(doctor_report)
}

/// Historical Isaac diagnostics. Use [system_report] for host and client state.
pub fn doctor_report() -> DoctorReport {
    let profile = isaac_profile();
    doctor_report_for(&profile, latest_crash_for(profile.install_dir_hint()))
}

pub fn isaac_launch_plan(mode: LaunchMode) -> Result<CommandPlan> {
    game_launch_plan(&isaac_profile(), mode)
}

pub fn isaac_runtime_profile_plan() -> Result<IsaacRuntimeProfilePlan> {
    game_runtime_profile_plan(&isaac_profile())
}

pub fn wine_steam_login_plan(legacy_login: bool) -> Result<CommandPlan> {
    wine_steam_login_plan_for(&isaac_profile(), legacy_login)
}

pub fn wine_steam_configure_plans() -> Result<Vec<CommandPlan>> {
    wine_steam_configure_plans_for(&isaac_profile())
}

pub fn wine_steam_cef_patch_plan() -> Result<SteamCefPatchPlan> {
    wine_steam_cef_patch_plan_for(&isaac_profile())
}

pub fn apply_isaac_runtime_profile() -> Result<IsaacRuntimeProfilePlan> {
    apply_game_runtime_profile(&isaac_profile())
}

pub fn wine_steam_stop_plan() -> Result<CommandPlan> {
    wine_steam_stop_plan_for_runtime(&inspect_game_runtime(&isaac_profile()))
}

pub fn wine_steam_session_reset_plan() -> Result<SteamSessionResetPlan> {
    wine_steam_session_reset_plan_for_runtime(&inspect_game_runtime(&isaac_profile()))
}

pub fn kill_wine_steam_processes() -> Result<Vec<u32>> {
    kill_wine_steam_processes_for_prefix(&wine_prefix_for(&isaac_profile()))
}
