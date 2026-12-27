//! The client's own features a world may turn off in its policy's `[features]` table
//! (`docs/plugins/policy.md`).
//!
//! Each key names one feature the client offers the player itself, apart from any plugin. A world
//! that names a key `deny` has the client switch that feature off and grey it out in Settings with
//! the world's note. Keys this list does not have are kept as the world wrote them, so a newer
//! world's document reads the same in an older client.

/// One of the client's own features: the key a world's policy names it by, and its name for the
/// player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientFeature {
    pub key: &'static str,
    pub name: &'static str,
}

const fn f(key: &'static str, name: &'static str) -> ClientFeature {
    ClientFeature { key, name }
}

/// Every feature a world's policy can turn off, by area.
pub const CLIENT_FEATURES: &[ClientFeature] = &[
    // Chat
    f("chat_windows", "Extra chat windows"),
    f("chat_rules", "Chat rules"),
    f("chat_settings", "Chat text settings"),
    f("quiet_replies", "Quiet command replies"),
    // Items
    f("multi_select", "Selecting many items"),
    f("pack_filters", "Pack filters"),
    f("item_counts", "Item counts"),
    f("auto_sort", "Loot sorting"),
    f("tidy_pack", "Tidy Pack"),
    // Character
    f("enlightenment_calculator", "Enlightenment calculator"),
    f("titles", "Titles window"),
    f("quest_timers", "Quest timers"),
    f("tracker", "Tracker"),
    f("monsters", "Monsters journal"),
    // Maps and awareness
    f("radar_rings", "Radar range rings"),
    f("radar_styles", "Radar marker styles"),
    f("landscape_radar", "Landscape on the radar"),
    f("sense", "Sense"),
    f("dungeon_map", "Dungeon map"),
    f("nameplates", "Health bars over monsters"),
    f("travel", "Travel planner"),
    f("walk_to", "Walk to a place"),
    // Session
    f("reconnect", "Reconnect after a lost connection"),
];

/// The player's name for the feature `key`, when it is one this client has.
#[must_use]
pub fn feature_name(key: &str) -> Option<&'static str> {
    CLIENT_FEATURES
        .iter()
        .find(|f| f.key == key)
        .map(|f| f.name)
}

#[cfg(test)]
mod tests {
    use super::CLIENT_FEATURES;

    #[test]
    fn every_feature_key_is_unique_lowercase_and_listed_in_the_policy_doc() {
        let doc = include_str!("../../../docs/plugins/policy.md");
        for (i, f) in CLIENT_FEATURES.iter().enumerate() {
            assert!(
                f.key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{} is lowercase words joined by _",
                f.key
            );
            assert!(
                CLIENT_FEATURES[..i].iter().all(|o| o.key != f.key),
                "{} is named once",
                f.key
            );
            assert!(
                doc.contains(&format!("`{}`", f.key)),
                "docs/plugins/policy.md lists `{}`",
                f.key
            );
        }
    }
}
