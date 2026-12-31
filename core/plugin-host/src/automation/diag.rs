//! RynthAi's Diagnostics settings: the trace level of each log category and Debug to chat, kept
//! in the character's `[diagnostics]` table, and handed to the engine's log and the host's trace
//! sink each frame.

use pyreal_plugin_api::{LogCat, TraceLevel, TraceLevels};

/// The character file's table.
pub const SECTION: &str = "diagnostics";

/// The Diagnostics settings, all off until the player says otherwise but the components warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagSettings {
    /// Traced lines go to the chat too.
    pub debug_to_chat: bool,
    pub trace: TraceLevels,
    pub chat: ChatMessages,
    /// Show No Components Warning: the Out of components window.
    pub components_warning: bool,
}

impl Default for DiagSettings {
    fn default() -> Self {
        Self {
            debug_to_chat: false,
            trace: TraceLevels::default(),
            chat: ChatMessages::default(),
            components_warning: true,
        }
    }
}

/// RynthAi's General > Chat Messages: which routine lines show in the chat. All off in Pyreal,
/// whose chat had none of them; the metas hear every one either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChatMessages {
    pub loot_pickups: bool,
    pub loot_rule: bool,
    pub loot_details: bool,
    pub casting: bool,
    pub progress: bool,
}

impl ChatMessages {
    /// Whether a line of `kind` shows in the chat. A loot rule's line is a loot detail too, as
    /// RynthAi has it, so it shows only with both on.
    #[must_use]
    pub const fn shows(&self, kind: pyreal_automation::Routine) -> bool {
        use pyreal_automation::Routine as R;
        match kind {
            R::LootPickup => self.loot_pickups,
            R::LootRule => self.loot_rule && self.loot_details,
            R::LootDetail => self.loot_details,
            R::Casting => self.casting,
            R::Progress => self.progress,
            R::Always => true,
        }
    }
}

/// The table's key of Show No Components Warning, written while it is off.
const WARNING_KEY: &str = "show_components_warning";

/// The table's keys of the five switches.
const CHAT_KEYS: [&str; 5] = [
    "show_loot_pickups",
    "show_loot_rule",
    "show_loot_details",
    "show_casting",
    "show_progress",
];

impl DiagSettings {
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        Self {
            debug_to_chat: t
                .get("debug_to_chat")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            trace: TraceLevels::parse(t.get("trace").and_then(toml::Value::as_str).unwrap_or("")),
            chat: {
                let on = |k: &str| t.get(k).and_then(toml::Value::as_bool).unwrap_or(false);
                ChatMessages {
                    loot_pickups: on(CHAT_KEYS[0]),
                    loot_rule: on(CHAT_KEYS[1]),
                    loot_details: on(CHAT_KEYS[2]),
                    casting: on(CHAT_KEYS[3]),
                    progress: on(CHAT_KEYS[4]),
                }
            },
            components_warning: t
                .get(WARNING_KEY)
                .and_then(toml::Value::as_bool)
                .unwrap_or(true),
        }
    }

    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let mut t = toml::Table::new();
        if self.debug_to_chat {
            t.insert("debug_to_chat".into(), true.into());
        }
        if self.trace.any() {
            t.insert("trace".into(), self.trace.to_words().into());
        }
        if !self.components_warning {
            t.insert(WARNING_KEY.into(), false.into());
        }
        let c = self.chat;
        for (k, on) in CHAT_KEYS.iter().zip([
            c.loot_pickups,
            c.loot_rule,
            c.loot_details,
            c.casting,
            c.progress,
        ]) {
            if on {
                t.insert((*k).into(), true.into());
            }
        }
        t
    }

    /// The levels in force: with LoS Debug Log on, Raycast at Info at the least.
    #[must_use]
    pub fn levels(&self, los_log: bool) -> TraceLevels {
        let mut l = self.trace;
        if los_log && l.get(LogCat::Raycast) < TraceLevel::Info {
            l.set(LogCat::Raycast, TraceLevel::Info);
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::DiagSettings;
    use pyreal_plugin_api::{LogCat, TraceLevel, TraceLevels};

    #[test]
    fn the_table_reads_back_and_the_los_log_raises_raycast_to_info() {
        let mut trace = TraceLevels::default();
        trace.set(LogCat::Doors, TraceLevel::Trace);
        let s = DiagSettings {
            debug_to_chat: true,
            trace,
            chat: super::ChatMessages {
                loot_pickups: true,
                casting: true,
                ..super::ChatMessages::default()
            },
            components_warning: false,
        };
        assert_eq!(DiagSettings::from_table(&s.to_table()), s);
        assert!(DiagSettings::default().to_table().is_empty());
        assert_eq!(s.levels(false).get(LogCat::Raycast), TraceLevel::Off);
        assert_eq!(s.levels(true).get(LogCat::Raycast), TraceLevel::Info);
        assert_eq!(s.levels(true).get(LogCat::Doors), TraceLevel::Trace);
    }

    #[test]
    fn a_loot_rules_line_shows_only_with_loot_details_on_too() {
        use pyreal_automation::Routine as R;
        let mut c = super::ChatMessages {
            loot_rule: true,
            ..super::ChatMessages::default()
        };
        assert!(!c.shows(R::LootRule) && !c.shows(R::LootPickup));
        c.loot_details = true;
        assert!(c.shows(R::LootRule) && c.shows(R::LootDetail));
        assert!(!super::ChatMessages::default().shows(R::Casting));
    }
}
