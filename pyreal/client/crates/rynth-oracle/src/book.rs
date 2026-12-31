//! A character's quest notes: the quests in the Quest Timers window and the rewards recorded for
//! each quest. UtilityBelt's `quest_rewards.json` reads as well.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::files;
use crate::rewards::{Reward, COUNT_KEYS, MAX_PERCENT};
use crate::time;

/// The notes of one character. With none loaded nothing is kept.
#[derive(Debug, Default)]
pub struct Book {
    path: Option<PathBuf>,
    character: String,
    world: String,
    tracked: Vec<String>,
    rewards: BTreeMap<String, Reward>,
    /// Goes up with each change.
    pub revision: u32,
}

impl Book {
    pub fn loaded(&self) -> bool {
        self.path.is_some()
    }

    /// Opens a character's notes. Returns what to say of it, or nothing.
    pub fn load(&mut self, path: PathBuf, world: &str, character: &str) -> Option<String> {
        let revision = self.revision + 1;
        *self = Self {
            path: Some(path.clone()),
            character: character.into(),
            world: world.into(),
            revision,
            ..Self::default()
        };
        let text = files::read(&path)?;
        match serde_json::from_str(&text) {
            Ok(root) => {
                self.read(&root);
                None
            }
            Err(_) => {
                // Kept beside, since the next change writes the file again.
                let _ = std::fs::rename(&path, path.with_extension("json.bak"));
                Some("Couldn't read the saved quest notes, so they start empty. The old file is kept beside it as .bak.".into())
            }
        }
    }

    /// Takes the rewards of a UtilityBelt `quest_rewards.json`; how many were kept.
    pub fn import(&mut self, file: &Path) -> usize {
        let root = files::read(file).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let n = root.map_or(0, |r| self.read_rewards(&r));
        if n > 0 {
            self.changed();
        }
        n
    }

    /// Forgets the character. Each change was saved as it was made.
    pub fn clear(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            ..Self::default()
        };
    }

    pub fn tracked(&self) -> &[String] {
        &self.tracked
    }

    pub fn is_tracked(&self, flag: &str) -> bool {
        self.tracked.iter().any(|f| f.eq_ignore_ascii_case(flag))
    }

    pub fn set_tracked(&mut self, flag: &str, on: bool) {
        if !self.loaded() || flag.trim().is_empty() || on == self.is_tracked(flag) {
            return;
        }
        if on {
            self.tracked.push(flag.into());
        } else {
            self.tracked.retain(|f| !f.eq_ignore_ascii_case(flag));
        }
        self.changed();
    }

    pub fn reward(&self, flag: &str) -> Option<&Reward> {
        self.rewards.get(&flag.to_lowercase())
    }

    pub fn reward_count(&self) -> usize {
        self.rewards.len()
    }

    /// The recorded rewards' short text, or nothing.
    pub fn reward_text(&self, flag: &str) -> String {
        self.reward(flag)
            .map_or_else(String::new, Reward::short_summary)
    }

    /// Keeps a quest's rewards; an empty one removes them.
    pub fn set_reward(&mut self, flag: &str, reward: Reward) {
        if !self.loaded() || flag.trim().is_empty() {
            return;
        }
        if reward.is_empty() {
            self.rewards.remove(&flag.to_lowercase());
        } else {
            self.rewards.insert(flag.to_lowercase(), reward);
        }
        self.changed();
    }

    fn changed(&mut self) {
        self.revision += 1;
        if let Some(path) = &self.path {
            // A failed write keeps the old file.
            let _ = files::write(path, &self.to_json());
        }
    }

    fn to_json(&self) -> String {
        let rewards: Map<String, Value> = self
            .rewards
            .iter()
            .map(|(flag, r)| {
                let mut o = Map::new();
                o.insert("xpPercent".into(), json!(r.xp_percent));
                o.insert("lumPercent".into(), json!(r.lum_percent));
                o.insert("recordedLevel".into(), json!(r.level));
                for (key, n) in COUNT_KEYS.iter().zip(r.counts) {
                    o.insert((*key).into(), json!(n));
                }
                (flag.clone(), Value::Object(o))
            })
            .collect();
        let saved = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let root = json!({
            "schemaVersion": 1,
            "character": self.character,
            "world": self.world,
            "savedAtUtc": time::iso(saved),
            "tracked": self.tracked,
            "rewards": rewards,
        });
        format!("{root:#}\n")
    }

    fn read(&mut self, root: &Value) {
        if let Some(list) = prop(root, "tracked").and_then(Value::as_array) {
            for flag in list.iter().filter_map(Value::as_str) {
                let flag = flag.trim();
                if !flag.is_empty() && !self.is_tracked(flag) {
                    self.tracked.push(flag.into());
                }
            }
        }
        self.read_rewards(root);
    }

    fn read_rewards(&mut self, root: &Value) -> usize {
        let Some(rewards) = prop(root, "rewards").and_then(Value::as_object) else {
            return 0;
        };
        let mut kept = 0;
        for (flag, e) in rewards {
            let float = |name| prop(e, name).and_then(Value::as_f64).unwrap_or(0.0);
            let int = |name| {
                let n = prop(e, name).and_then(Value::as_i64).unwrap_or(0);
                i32::try_from(n.max(0)).unwrap_or(i32::MAX)
            };
            let r = Reward {
                xp_percent: float("xpPercent").clamp(0.0, MAX_PERCENT),
                lum_percent: float("lumPercent").clamp(0.0, MAX_PERCENT),
                level: int("recordedLevel"),
                counts: COUNT_KEYS.map(int),
            };
            let flag = flag.trim().to_lowercase();
            if !flag.is_empty() && !r.is_empty() {
                self.rewards.insert(flag, r);
                kept += 1;
            }
        }
        kept
    }
}

/// A key in any case: UtilityBelt writes "XpPercent".
fn prop<'a>(o: &'a Value, name: &str) -> Option<&'a Value> {
    o.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}
