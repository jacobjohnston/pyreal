//! The run's own settings: the character's, copied from the player's folders and renamed for the
//! sim server, so that RynthSuite plays with the player's choices. The player's folders are only
//! read.

use std::path::{Path, PathBuf};

/// The backup's JSON in the run's folder, taken out of its zip when it is one.
///
/// # Errors
/// A backup that does not read, or a zip with no JSON in it.
pub fn backup_json(backup: &Path, out: &Path) -> Result<PathBuf, String> {
    let to = out.join("character.json");
    let bytes = std::fs::read(backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    if backup
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("{}: {e}", backup.display()))?;
        let name = zip
            .file_names()
            .find(|n| n.ends_with(".json"))
            .map(str::to_owned)
            .ok_or_else(|| format!("{} holds no record", backup.display()))?;
        let mut file = zip.by_name(&name).map_err(|e| e.to_string())?;
        let mut json = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut json).map_err(|e| e.to_string())?;
        std::fs::write(&to, json).map_err(|e| e.to_string())?;
    } else {
        std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
    }
    Ok(to)
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(());
    };
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in entries.flatten() {
        let path = e.path();
        let dest = to.join(e.file_name());
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            std::fs::copy(&path, &dest).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Copy what the player's folders keep for `from_world` (`from_host` in Pyreal's file names) into
/// the run's `settings` folder and the RynthSuite folder beside it, under `to_world` and `to_host`.
/// The settings folder is made new each run.
///
/// # Errors
/// A copy that fails.
pub fn copy_character_settings(
    player_settings: &Path,
    player_suite: &Path,
    settings: &Path,
    from_world: &str,
    from_host: &str,
    to_world: &str,
    to_host: &str,
) -> Result<(), String> {
    if settings.exists() {
        std::fs::remove_dir_all(settings).map_err(|e| format!("{}: {e}", settings.display()))?;
    }
    std::fs::create_dir_all(settings).map_err(|e| format!("{}: {e}", settings.display()))?;
    let rename = |name: &str| {
        name.replace(from_host, to_host)
            .replace(from_world, to_world)
    };
    if let Ok(entries) = std::fs::read_dir(player_settings) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            // The assessment cache names the other world's objects; the run assesses its own.
            if path.is_file() && name.contains(from_host) && !name.starts_with("assessments-") {
                std::fs::copy(&path, settings.join(rename(&name)))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
    }
    let prefs = player_settings.join("UserPreferences.ini");
    if prefs.is_file() {
        std::fs::copy(&prefs, settings.join("UserPreferences.ini")).map_err(|e| e.to_string())?;
    }
    copy_dir(
        &player_settings.join("automation").join(from_world),
        &settings.join("automation").join(to_world),
    )?;
    let suite = settings
        .parent()
        .map_or_else(|| settings.join("RynthSuite"), |p| p.join("RynthSuite"));
    if suite.exists() {
        std::fs::remove_dir_all(&suite).map_err(|e| format!("{}: {e}", suite.display()))?;
    }
    copy_dir(&player_suite.join(from_world), &suite.join(to_world))?;
    copy_dir(
        &player_suite.join("DungeonHazards"),
        &suite.join("DungeonHazards"),
    )?;
    Ok(())
}

/// Make `changes` (sections of keys) in the character's RynthSuite settings file in the run's own
/// RynthSuite folder, `<world>/Character/<character>.toml`, making the file when there is none.
///
/// # Errors
/// A file that does not read or write.
pub fn change_character_settings(
    settings: &Path,
    world: &str,
    character: &str,
    changes: &toml::Table,
) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let suite = settings
        .parent()
        .map_or_else(|| settings.join("RynthSuite"), |p| p.join("RynthSuite"));
    let file = suite
        .join(world)
        .join("Character")
        .join(format!("{character}.toml"));
    let mut doc: toml::Table = match std::fs::read_to_string(&file) {
        Ok(text) => text
            .parse()
            .map_err(|e| format!("{}: {e}", file.display()))?,
        // A file without its format line is refused.
        Err(_) => toml::Table::from_iter([("format".to_owned(), toml::Value::Integer(1))]),
    };
    for (section, keys) in changes {
        let toml::Value::Table(keys) = keys else {
            return Err(format!("settings.{section} is not a section"));
        };
        let entry = doc
            .entry(section.clone())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let toml::Value::Table(t) = entry {
            for (k, v) in keys {
                t.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, toml::to_string(&doc).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Make `changes` (keys) in every rule of each of the character's monster lists in the run's own
/// RynthSuite folder, `<world>/Character/Lists/monsters/*.toml`.
///
/// # Errors
/// A list that does not read or write.
pub fn change_monster_rules(
    settings: &Path,
    world: &str,
    changes: &toml::Table,
) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let suite = settings
        .parent()
        .map_or_else(|| settings.join("RynthSuite"), |p| p.join("RynthSuite"));
    let dir = suite
        .join(world)
        .join("Character")
        .join("Lists")
        .join("monsters");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Err(format!("{} holds no monster list", dir.display()));
    };
    for e in entries.flatten() {
        let file = e.path();
        if file.extension().is_none_or(|x| x != "toml") {
            continue;
        }
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let mut doc: toml::Table = text
            .parse()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if let Some(toml::Value::Array(rules)) = doc.get_mut("monster") {
            for rule in rules {
                if let toml::Value::Table(t) = rule {
                    for (k, v) in changes {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        std::fs::write(&file, toml::to_string(&doc).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}
