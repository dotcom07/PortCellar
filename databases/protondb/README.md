# ProtonDB Community Summary Reference

The entries in `databases/protondb/index.toml` are read-only snapshots from
[ProtonDB](https://www.protondb.com/)'s public summary endpoint
(`https://www.protondb.com/api/v1/reports/summaries/<app_id>.json`).

- **Scope**: ProtonDB reflects **Linux / Valve Proton** community reports, **not**
  macOS Wine/DXMT/DXVK/Rosetta 2 behavior.
- **Usage in PortCellar**: Used strictly as a secondary external signal (for
  example, flagging anti-cheat or `borked` Linux/Wine titles) beneath PortCellar's
  first-party macOS modules (`modules/<id>/`) and macOS overrides
  (`databases/macos-overrides.toml`).
