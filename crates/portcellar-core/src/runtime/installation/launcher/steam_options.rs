//! Per-game launch options in Steam's `localconfig.vdf`, so a game started from
//! the Steam window gets the same arguments as one started from PortCellar.

use super::*;

/// `<account>/<app id>` -> the value PortCellar wrote.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Written {
    #[serde(default)]
    options: BTreeMap<String, String>,
}

/// Write `wanted` (App ID, arguments) for every signed-in account. Steam must be
/// stopped: it rewrites the file on exit. Options the user set, changed or
/// removed are left alone.
pub(super) fn apply(state: &Path, drive_c: &Path, wanted: &[(String, String)]) -> Result<()> {
    let userdata = confined(drive_c, "Steam/userdata")?;
    if !userdata.is_dir() {
        return Ok(());
    }
    let record_path = state.join("stores/steam-launch-options.toml");
    let mut record: Written = if record_path.try_exists()? {
        read_record(&record_path)?
    } else {
        Written::default()
    };
    for entry in fs::read_dir(&userdata)? {
        let name = entry?.file_name();
        let Some(account) = name
            .to_str()
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let config = confined(&userdata, &format!("{account}/config/localconfig.vdf"))?;
        if !config.is_file() {
            continue;
        }
        let original = fs::read_to_string(&config)?;
        let mut text = original.clone();
        for (app, args) in wanted {
            let key = format!("{account}/{app}");
            let ours = record.options.get(&key).map(String::as_str);
            if let Some(updated) = set_option(&text, app, args, ours)? {
                text = updated;
                record.options.insert(key, args.clone());
            }
        }
        if text == original {
            continue;
        }
        fs::copy(
            &config,
            config.with_file_name("localconfig.vdf.portcellar-backup"),
        )?;
        let tmp = config.with_file_name("localconfig.vdf.portcellar-new");
        fs::copy(&config, &tmp)?; // keeps the file mode
        fs::write(&tmp, &text)?;
        File::open(&tmp)?.sync_all()?;
        fs::rename(&tmp, &config)?;
        replace_record(&record_path, &record)?;
    }
    Ok(())
}

/// The text with `app`'s launch options set to `args`, or `None` when the current
/// value is not `ours` (the user's choice) or already matches.
fn set_option(text: &str, app: &str, args: &str, ours: Option<&str>) -> Result<Option<String>> {
    if args.contains(['"', '\\', '\n']) {
        return Err(invalid("launch arguments need VDF escaping"));
    }
    let path = [
        "UserLocalConfigStore",
        "Software",
        "Valve",
        "Steam",
        "apps",
        app,
    ];
    let lines: Vec<&str> = text.split('\n').collect();
    let mut open: Vec<&str> = Vec::new();
    let mut key = "";
    // Deepest block of `path` found so far: (levels matched, line of its brace).
    let mut deepest = (0, 0);
    let mut current = None;
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        let within = open.len() <= path.len()
            && open
                .iter()
                .zip(path)
                .all(|(have, want)| have.eq_ignore_ascii_case(want));
        if line == "{" {
            open.push(key);
            if within
                && open.len() <= path.len()
                && key.eq_ignore_ascii_case(path[open.len() - 1])
                && open.len() > deepest.0
            {
                deepest = (open.len(), index);
            }
        } else if line == "}" {
            if open.pop().is_none() {
                return Err(invalid("unbalanced localconfig.vdf"));
            }
        } else if let Some((name, rest)) = line.strip_prefix('"').and_then(|l| l.split_once('"')) {
            key = name;
            if within && open.len() == path.len() && name.eq_ignore_ascii_case("LaunchOptions") {
                let value = rest.trim().strip_prefix('"');
                let value = value.and_then(|v| v.strip_suffix('"')).unwrap_or_default();
                current = Some((index, value));
            }
        }
    }
    if !open.is_empty() || deepest.0 == 0 {
        return Err(invalid("unexpected localconfig.vdf structure"));
    }
    let value = current.map(|(_, value)| value).filter(|v| !v.is_empty());
    if value != ours || value == Some(args) {
        return Ok(None);
    }
    let mut out: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    let option = format!("\"LaunchOptions\"\t\t\"{args}\"");
    if let Some((index, _)) = current {
        out[index] = format!("{}{option}", "\t".repeat(path.len()));
        return Ok(Some(out.join("\n")));
    }
    let (matched, brace) = deepest;
    let mut block = vec![format!("{}{option}", "\t".repeat(path.len()))];
    for level in (matched..path.len()).rev() {
        let tabs = "\t".repeat(level);
        block.insert(0, format!("{tabs}{{"));
        block.insert(0, format!("{tabs}\"{}\"", path[level]));
        block.push(format!("{tabs}}}"));
    }
    out.splice(brace + 1..brace + 1, block);
    Ok(Some(out.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"Apps\"\n\t\t\t\t{\n\t\t\t\t\t\"10\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n\t\"WebStorage\"\n\t{\n\t\t\"json\"\t\t\"{\\\"LaunchOptions\\\":1}\"\n\t}\n}\n";

    fn set(text: &str, app: &str, args: &str, ours: Option<&str>) -> Option<String> {
        set_option(text, app, args, ours).unwrap()
    }

    #[test]
    fn adds_options_without_touching_other_lines() {
        let existing = set(CONFIG, "10", "-dx11", None).unwrap();
        assert_eq!(
            existing.replace("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-dx11\"\n", ""),
            CONFIG
        );
        // A game Steam has not seen yet, and an account with no games at all.
        let unseen = set(CONFIG, "20", "-dx11", None).unwrap();
        assert_eq!(set(&unseen, "20", "-dx11", Some("-dx11")), None);
        assert!(unseen.contains("\"LastPlayed\"\t\t\"1\""));
        let empty = set("\"UserLocalConfigStore\"\n{\n}\n", "20", "-dx11", None).unwrap();
        assert_eq!(set(&empty, "20", "-dx11", Some("-dx11")), None);
        assert_eq!(empty.matches('{').count(), empty.matches('}').count());
    }

    #[test]
    fn leaves_the_users_choice_alone() {
        let ours = set(CONFIG, "10", "-dx11", None).unwrap();
        let users = ours.replace("-dx11", "-windowed");
        assert_eq!(set(&users, "10", "-dx11", None), None); // set by the user
        assert_eq!(set(&users, "10", "-dx11", Some("-dx11")), None); // changed
        assert_eq!(set(CONFIG, "10", "-dx11", Some("-dx11")), None); // removed
        let cleared = ours.replace("-dx11", "");
        assert_eq!(set(&cleared, "10", "-dx11", Some("-dx11")), None); // cleared
                                                                       // Never set (Steam may keep an empty value), or still exactly what we wrote.
        assert_eq!(set(&cleared, "10", "-dx11", None), Some(ours.clone()));
        let newer = set(&ours, "10", "-dx12", Some("-dx11")).unwrap();
        assert_eq!(newer, ours.replace("-dx11", "-dx12"));
    }

    #[test]
    fn refuses_files_it_does_not_understand() {
        assert!(set_option("", "10", "-dx11", None).is_err());
        assert!(set_option(&CONFIG[..CONFIG.len() - 2], "10", "-dx11", None).is_err());
        assert!(set_option(CONFIG, "10", "\"", None).is_err());
    }

    #[test]
    fn apply_writes_every_account_once_and_keeps_a_backup() {
        let tmp = std::env::temp_dir().join(format!("pc-steam-options-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let drive_c = tmp.join("drive_c");
        let wanted = [("10".to_owned(), "-dx11".to_owned())];
        fs::create_dir_all(&drive_c).unwrap();
        apply(&tmp, &drive_c, &wanted).unwrap(); // Steam has not run yet
        let config = |account: &str| {
            drive_c.join(format!("Steam/userdata/{account}/config/localconfig.vdf"))
        };
        for account in ["1", "2"] {
            fs::create_dir_all(config(account).parent().unwrap()).unwrap();
            fs::write(config(account), CONFIG).unwrap();
        }
        fs::create_dir_all(drive_c.join("Steam/userdata/anonymous")).unwrap();
        apply(&tmp, &drive_c, &wanted).unwrap();
        for account in ["1", "2"] {
            let text = fs::read_to_string(config(account)).unwrap();
            assert!(text.contains("\"LaunchOptions\"\t\t\"-dx11\""));
            let backup = config(account).with_file_name("localconfig.vdf.portcellar-backup");
            assert_eq!(fs::read_to_string(backup).unwrap(), CONFIG);
        }
        // Removing the option in Steam is remembered on the next start.
        fs::write(config("1"), CONFIG).unwrap();
        apply(&tmp, &drive_c, &wanted).unwrap();
        assert_eq!(fs::read_to_string(config("1")).unwrap(), CONFIG);
        fs::remove_dir_all(&tmp).unwrap();
    }
}
