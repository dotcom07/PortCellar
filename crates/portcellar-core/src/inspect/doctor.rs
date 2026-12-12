use super::*;
use crate::*;

/// Inspect the host and client without selecting a game or reading crash reports.
pub fn system_report() -> Result<DoctorReport> {
    Ok(report(None, inspect_steam_client()?, None))
}

pub(crate) fn doctor_report_for(
    profile: &dyn GameProfile,
    latest_crash: Option<CrashSummary>,
) -> DoctorReport {
    report(
        Some(profile),
        inspect_wine_steam_runtime_for(profile),
        latest_crash,
    )
}

fn report(
    profile: Option<&dyn GameProfile>,
    wine_steam: WineSteamRuntime,
    latest_crash: Option<CrashSummary>,
) -> DoctorReport {
    let host = inspect_host();
    let steam = inspect_steam();
    let game = profile.and_then(|profile| find_game_install(&steam, profile));
    let engines = inspect_engines(profile, game.as_ref(), &steam, &wine_steam);

    DoctorReport {
        host,
        steam,
        game,
        wine_steam,
        engines,
        latest_crash,
    }
}
