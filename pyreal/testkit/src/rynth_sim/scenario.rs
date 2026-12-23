//! A rynth-sim scenario, a TOML file: who plays, where, with which RynthSuite features, for how
//! long. The ones the test kit carries are in `rynth-sim/` beside its manifest.

use std::path::{Path, PathBuf};

use pyreal_plugin_api::bots::BotFeature;
use serde::Deserialize;

/// One scenario.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    pub about: String,
    /// The character: a Pyreal character backup (its zip or the JSON in it); `~` is the home folder.
    pub character: String,
    /// The world whose RynthSuite settings the character brings (its RynthSuite folder's name).
    pub settings_world: String,
    /// The server key the character's Pyreal settings files carry (`<host>_<port>`).
    pub settings_host: String,
    /// Where the run begins: `<cell> <x> <y> <z> [<qw> <qx> <qy> <qz>]`, the cell in hex.
    pub at: String,
    /// Game minutes to run.
    pub minutes: f64,
    /// Lines run at the sim server's console before the character logs in.
    #[serde(default)]
    pub console: Vec<String>,
    /// What-ifs the sim server plays, which change its world (`no-traps`: no pressure plate
    /// fires). A run with one is a comparison, not the game.
    #[serde(default)]
    pub what_if: Vec<String>,
    /// Run the Horizon interface too, as the desktop does. Slower, and the client enters the
    /// world 2 s later, so a seed plays out differently.
    #[serde(default)]
    pub interface: bool,
    /// Changes to the character's own RynthSuite settings for this run, by section and key (as
    /// `[settings.auto_heal] health_below = 75`), made in the run's copy of its settings file.
    #[serde(default)]
    pub settings: toml::Table,
    /// Changes to every rule of the character's monster list for this run (as
    /// `[monster_rules] style = "drain"`), made in the run's copy of the list.
    #[serde(default)]
    pub monster_rules: toml::Table,
    /// What the player does once in the world, in order.
    #[serde(default, rename = "step")]
    pub steps: Vec<Step>,
    /// What the run must come to; a run that misses one fails.
    #[serde(default)]
    pub expect: Expect,
}

/// One thing the player does: after some seconds, or once RynthSuite's log says something,
/// switch features on or off and run lines at the server's console (`{character}` in them is the
/// character's name).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Seconds after the step before (the first: after entering the world).
    #[serde(default)]
    pub after: f64,
    /// Then wait until a line of RynthSuite's log holds this text, at most `max_wait` seconds.
    pub until_log: Option<String>,
    #[serde(default = "ten_minutes")]
    pub max_wait: f64,
    /// RynthSuite's features to switch on and off, by their keys (`combat`, `combat_roam`...).
    #[serde(default)]
    pub on: Vec<String>,
    #[serde(default)]
    pub off: Vec<String>,
    #[serde(default)]
    pub console: Vec<String>,
    /// Press the Patrol key (RynthAi's Dungeon Patrol) as the RynthAi window does.
    #[serde(default)]
    pub patrol: bool,
    /// Press the Patrol key as the RynthAi panel does: off when it shows on, else on.
    #[serde(default)]
    pub patrol_key: bool,
    /// Press the Hunt key as the RynthAi panel does: in a dungeon it is the Dungeon Patrol's.
    #[serde(default)]
    pub hunt_key: bool,
    /// Stop All, as the RynthAi panel's button.
    #[serde(default)]
    pub stop_all: bool,
    /// The panic key.
    #[serde(default)]
    pub panic: bool,
    /// Words run as `/ra` typed (`["dunnav-patrol"]`).
    #[serde(default)]
    pub ra: Vec<String>,
    /// What the step is, for the run's events.
    #[serde(default)]
    pub say: String,
}

const fn ten_minutes() -> f64 {
    600.0
}

/// The checks a run must pass besides living through it: a death always fails a run.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub min_kills: Option<u32>,
}

impl Scenario {
    /// Read the scenario in `path`.
    ///
    /// # Errors
    /// A file that does not read or parse.
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The character backup's path, `~` made the home folder.
    #[must_use]
    pub fn character_path(&self) -> PathBuf {
        match self.character.strip_prefix("~/") {
            Some(rest) => std::env::var_os("HOME").map_or_else(
                || PathBuf::from(&self.character),
                |h| PathBuf::from(h).join(rest),
            ),
            None => PathBuf::from(&self.character),
        }
    }

    /// Change one of the character's settings for this run: `section.key=value`, the value as
    /// TOML reads it (a number, `true`, a quoted text).
    ///
    /// # Errors
    /// A change that does not read.
    pub fn set(&mut self, change: &str) -> Result<(), String> {
        let (path, value) = change
            .split_once('=')
            .ok_or_else(|| format!("{change}: use section.key=value"))?;
        let (section, key) = path
            .trim()
            .split_once('.')
            .ok_or_else(|| format!("{change}: use section.key=value"))?;
        let v: toml::Table = format!("v = {}", value.trim())
            .parse()
            .map_err(|e| format!("{change}: {e}"))?;
        let value = v
            .get("v")
            .cloned()
            .ok_or_else(|| format!("{change}: no value"))?;
        let table = self
            .settings
            .entry(section.to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let toml::Value::Table(t) = table else {
            return Err(format!("{change}: {section} is not a section"));
        };
        t.insert(key.to_owned(), value);
        Ok(())
    }

    /// Change every rule of the character's monster list for this run: `key=value`, the value as
    /// TOML reads it.
    ///
    /// # Errors
    /// A change that does not read.
    pub fn set_rule(&mut self, change: &str) -> Result<(), String> {
        let (key, value) = change
            .split_once('=')
            .ok_or_else(|| format!("{change}: use key=value"))?;
        let v: toml::Table = format!("v = {}", value.trim())
            .parse()
            .map_err(|e| format!("{change}: {e}"))?;
        let value = v
            .get("v")
            .cloned()
            .ok_or_else(|| format!("{change}: no value"))?;
        self.monster_rules.insert(key.trim().to_owned(), value);
        Ok(())
    }

    /// Whether switching these on makes the character move about: a patrol, a route, a follow.
    #[must_use]
    pub fn moves(keys: &[String]) -> bool {
        keys.iter()
            .any(|k| matches!(k.as_str(), "combat_roam" | "combat_route" | "follow"))
    }

    /// The features named.
    ///
    /// # Errors
    /// A name that is no feature's key.
    pub fn features(keys: &[String]) -> Result<Vec<BotFeature>, String> {
        keys.iter()
            .map(|k| {
                BotFeature::ALL
                    .into_iter()
                    .find(|f| f.key() == k)
                    .ok_or_else(|| format!("no RynthSuite feature is called {k}"))
            })
            .collect()
    }
}

/// The scenarios the test kit carries.
#[must_use]
pub fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("rynth-sim")
}
