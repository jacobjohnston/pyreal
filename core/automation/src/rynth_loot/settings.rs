//! The Rynth looter's settings, with RynthAi's own names in their comments and RynthAi's
//! defaults. Each is read from `auto-loot.toml` and set by its `rynth_` key.

use std::time::Duration;

/// Metres in a yard: RynthAi's loot ranges are in yards.
const YARD: f32 = 0.9144;

/// Whose corpses are looted (RynthAi's Loot From).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LootFrom {
    #[default]
    MyKills,
    Fellowship,
    AllCorpses,
}

impl LootFrom {
    /// The setting's value by name: "my kills", "fellowship" or "all corpses".
    #[must_use]
    pub fn named(v: &str) -> Option<Self> {
        let v = v.to_ascii_lowercase();
        if v.starts_with("my") {
            Some(Self::MyKills)
        } else if v.starts_with("fellow") {
            Some(Self::Fellowship)
        } else if v.starts_with("all") {
            Some(Self::AllCorpses)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct RynthSettings {
    /// `rynth_loot_from` (Loot From).
    pub loot_from: LootFrom,
    /// `rynth_only_rare_corpses` (Loot Only Rare Corpses).
    pub only_rare_corpses: bool,
    /// `rynth_own_corpse` (Recover My Corpse): everything on your own death corpse is taken back.
    pub own_corpse: bool,
    /// `rynth_boost` (Boost Loot Priority): corpses ahead of a fight that is not engaged.
    pub boost: bool,
    /// `rynth_range_max_yards` (Corpse Approach Range): how far off a corpse is claimed.
    pub range_max_yards: f32,
    /// `rynth_range_min_yards`: how near the walk to it ends.
    pub range_min_yards: f32,
    /// `rynth_open_retry_ms` (Corpse Open Retry).
    pub open_retry: Duration,
    /// `rynth_corpse_timeout_ms` (Corpse Timeout): the time spent on one corpse since its last
    /// item was taken before it is given up.
    pub corpse_timeout: Duration,
    /// `rynth_empty_corpse_ms` (Empty Corpse Wait).
    pub empty_corpse: Duration,
    /// `rynth_content_settle_ms` (Content Settle).
    pub content_settle: Duration,
    /// `rynth_assess_window_ms` (Assess Window).
    pub assess_window: Duration,
    /// `rynth_retry_timeout_ms` (Loot Retry Timeout): how long an answered pickup has to show.
    pub retry_timeout: Duration,
    /// `rynth_stop_when_pack_full` (Stop Looting When Pack Full).
    pub stop_when_pack_full: bool,
    /// `rynth_read_unknown_scrolls` (Learn Unknown Spells).
    pub read_unknown_scrolls: bool,
    /// `rynth_combine_salvage` (Combine Salvage).
    pub combine_salvage: bool,
    /// `rynth_combine_during_salvage` (Combine Bags During Salvage).
    pub combine_during_salvage: bool,
    /// `rynth_salvage_without_panel` (Salvage Without The Panel): on, a batch goes to the server
    /// as the salvage request alone; off, the salvaging tool opens the salvage panel first and
    /// the batch is put in it and salvaged from there, as RynthAi does without the setting.
    pub salvage_without_panel: bool,
    /// `rynth_salvage_carried` (Salvage Carried Items): `/ub autosalvage force` may salvage what
    /// was carried already. Off, it only lists.
    pub salvage_carried: bool,
    /// `rynth_salvage_main_only` (`AutoSalvage.OnlyFromMainPack`): that command reaches only the
    /// main pack.
    pub salvage_main_only: bool,
    /// `rynth_peace_before_open` (Peace Mode When Idle, as it bears on looting).
    pub peace_before_open: bool,
    /// `rynth_loot_mode` (Loot Mode): "rares" takes only rares and needed mana stones.
    pub rares_mode: bool,
    /// `rynth_ground_loot` (Ground Loot): what lies on the ground that the profile wants.
    pub ground_loot: bool,
    /// `rynth_nearby_chests` (Loot Nearby Chests): chests in loot range are opened and looted.
    pub nearby_chests: bool,
    /// `rynth_jump_loot` (Jump When Looting): a corpse's items are taken in a jump, which the
    /// server lets skip the bend-down where its `allow_jump_loot` is on.
    pub jump_loot: bool,
    /// `rynth_loot_salvage_without_ust` (Loot Salvage Without A UST): with no salvaging tool, an
    /// item only a Salvage rule wants is taken and kept in the pack.
    pub salvage_without_ust: bool,
    /// `rynth_walk_to_corpse_min` (Walk to Corpse Min before opening): the walk to a corpse ends
    /// within Corpse Min before it is opened; off, it is opened from where the character stands
    /// and the server walks it there.
    pub walk_to_corpse_min: bool,
    /// `rynth_loot_names` (Loot by Name): names, `|` between them; `*part*` matches a part.
    pub loot_names: String,
    /// `rynth_loot_name_radius_yards`.
    pub loot_name_radius_yards: f32,
    /// `rynth_chest_relock_seconds` (Chest re-lock wait).
    pub chest_relock_seconds: u32,
    /// `rynth_mana_tapping` (Mana Stone Tapping).
    pub mana_tapping: bool,
    /// `rynth_mana_tap_min`: the least mana an item must hold to be taken and drained.
    pub mana_tap_min: u32,
    /// `rynth_mana_stones_keep`: how many mana stones are looted up to.
    pub mana_stones_keep: u32,
    /// `rynth_mana_tap_macro_off` (Mana tap with macro off): an item taken to drain is drained
    /// with Auto-Loot off too. On by default, as in RynthAi.
    pub mana_tap_macro_off: bool,
    /// `rynth_unbox_aetheria` (Unbox Aetheria When Idle).
    pub unbox_aetheria: bool,
    /// `rynth_auto_cram` (Auto Cram): loose items of the main pack go into side packs.
    pub auto_cram: bool,
    /// `rynth_auto_stack` (Auto Stack): part stacks are put together.
    pub auto_stack: bool,
    /// `rynth_pickup_chests` (Pickup with macro off): a chest the player opens while Looting
    /// is off is looted by the loot profile.
    pub pickup_chests: bool,
    /// `rynth_pickup_leave_open` (Leave the chest open): and it is not shut after.
    pub pickup_leave_open: bool,
    /// `rynth_loot_like_kept` (Loot Items Marked Keep), Pyreal's own: a Keep mark on a carried
    /// item takes others of its class and name, ahead of the profile. Off by default.
    pub loot_like_kept: bool,
    /// `rynth_mark_sell_junk` (Mark Sell Loot As Junk), Pyreal's own: what a Sell rule picks up is
    /// marked Junk, and a Junk mark on a carried item does not leave others a Sell rule takes. Off
    /// by default.
    pub mark_sell_junk: bool,
}

impl Default for RynthSettings {
    fn default() -> Self {
        Self {
            loot_from: LootFrom::MyKills,
            only_rare_corpses: false,
            own_corpse: true,
            boost: false,
            range_max_yards: 10.0,
            range_min_yards: 2.0,
            open_retry: Duration::from_millis(1500),
            corpse_timeout: Duration::from_millis(12_000),
            empty_corpse: Duration::from_millis(300),
            content_settle: Duration::from_millis(100),
            assess_window: Duration::from_millis(300),
            retry_timeout: Duration::from_millis(1000),
            stop_when_pack_full: true,
            read_unknown_scrolls: true,
            combine_salvage: true,
            combine_during_salvage: true,
            salvage_without_panel: true,
            salvage_carried: false,
            salvage_main_only: false,
            peace_before_open: true,
            rares_mode: false,
            ground_loot: false,
            nearby_chests: false,
            jump_loot: false,
            salvage_without_ust: false,
            walk_to_corpse_min: true,
            loot_names: String::new(),
            loot_name_radius_yards: 30.0,
            chest_relock_seconds: 125,
            mana_tapping: true,
            mana_tap_min: 2500,
            mana_stones_keep: 5,
            mana_tap_macro_off: true,
            unbox_aetheria: false,
            auto_cram: false,
            auto_stack: true,
            pickup_chests: true,
            pickup_leave_open: true,
            loot_like_kept: false,
            mark_sell_junk: false,
        }
    }
}

/// Every key [`RynthSettings::set`] takes.
pub const KEYS: [&str; 40] = [
    "rynth_loot_from",
    "rynth_only_rare_corpses",
    "rynth_own_corpse",
    "rynth_boost",
    "rynth_range_max_yards",
    "rynth_range_min_yards",
    "rynth_open_retry_ms",
    "rynth_corpse_timeout_ms",
    "rynth_empty_corpse_ms",
    "rynth_content_settle_ms",
    "rynth_assess_window_ms",
    "rynth_retry_timeout_ms",
    "rynth_stop_when_pack_full",
    "rynth_read_unknown_scrolls",
    "rynth_combine_salvage",
    "rynth_combine_during_salvage",
    "rynth_salvage_without_panel",
    "rynth_salvage_carried",
    "rynth_salvage_main_only",
    "rynth_peace_before_open",
    "rynth_loot_mode",
    "rynth_ground_loot",
    "rynth_nearby_chests",
    "rynth_jump_loot",
    "rynth_loot_salvage_without_ust",
    "rynth_walk_to_corpse_min",
    "rynth_loot_names",
    "rynth_loot_name_radius_yards",
    "rynth_chest_relock_seconds",
    "rynth_mana_tapping",
    "rynth_mana_tap_min",
    "rynth_mana_stones_keep",
    "rynth_mana_tap_macro_off",
    "rynth_unbox_aetheria",
    "rynth_auto_cram",
    "rynth_auto_stack",
    "rynth_pickup_chests",
    "rynth_pickup_leave_open",
    "rynth_loot_like_kept",
    "rynth_mark_sell_junk",
];

impl RynthSettings {
    /// The farthest a corpse is claimed, metres.
    #[must_use]
    pub fn range_max(&self) -> f32 {
        self.range_max_yards * YARD
    }

    /// How near the walk to a corpse ends, metres: never past the claim range.
    #[must_use]
    pub fn range_min(&self) -> f32 {
        (self.range_min_yards * YARD).min(self.range_max())
    }

    /// Set `key` to `value`; times and yards are clamped to what makes sense.
    ///
    /// # Errors
    /// The key is none of [`KEYS`], or the value does not read.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let flag = || crate::loot::yes_no(key, value);
        let number = || {
            value
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{key} takes a number."))
        };
        // A time in milliseconds, between RynthAi's floor for it and a generous ceiling.
        let time = |floor: u64, ceiling: u64| -> Result<Duration, String> {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = number()?.max(0.0) as u64;
            Ok(Duration::from_millis(ms.clamp(floor, ceiling)))
        };
        let whole = |floor: f32, ceiling: f32| -> Result<u32, String> {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = number()?.clamp(floor, ceiling) as u32;
            Ok(n)
        };
        match key {
            "rynth_loot_from" => {
                self.loot_from = LootFrom::named(value.trim_matches('"'))
                    .ok_or_else(|| format!("{key} takes my kills, fellowship or all corpses."))?;
            }
            "rynth_only_rare_corpses" => self.only_rare_corpses = flag()?,
            "rynth_own_corpse" => self.own_corpse = flag()?,
            "rynth_boost" => self.boost = flag()?,
            "rynth_range_max_yards" => self.range_max_yards = number()?.clamp(1.0, 60.0),
            "rynth_range_min_yards" => self.range_min_yards = number()?.clamp(0.5, 20.0),
            "rynth_open_retry_ms" => self.open_retry = time(500, 60_000)?,
            "rynth_corpse_timeout_ms" => self.corpse_timeout = time(2000, 120_000)?,
            "rynth_empty_corpse_ms" => self.empty_corpse = time(200, 10_000)?,
            "rynth_content_settle_ms" => self.content_settle = time(50, 5000)?,
            "rynth_assess_window_ms" => self.assess_window = time(100, 10_000)?,
            "rynth_retry_timeout_ms" => self.retry_timeout = time(150, 10_000)?,
            "rynth_stop_when_pack_full" => self.stop_when_pack_full = flag()?,
            "rynth_read_unknown_scrolls" => self.read_unknown_scrolls = flag()?,
            "rynth_combine_salvage" => self.combine_salvage = flag()?,
            "rynth_combine_during_salvage" => self.combine_during_salvage = flag()?,
            "rynth_salvage_without_panel" => self.salvage_without_panel = flag()?,
            "rynth_salvage_carried" => self.salvage_carried = flag()?,
            "rynth_salvage_main_only" => self.salvage_main_only = flag()?,
            "rynth_peace_before_open" => self.peace_before_open = flag()?,
            "rynth_loot_mode" => {
                self.rares_mode = match value.trim().trim_matches('"').to_ascii_lowercase().as_str()
                {
                    "profile" => false,
                    "rares" | "rare" => true,
                    _ => return Err(format!("{key} takes profile or rares.")),
                };
            }
            "rynth_ground_loot" => self.ground_loot = flag()?,
            "rynth_nearby_chests" => self.nearby_chests = flag()?,
            "rynth_jump_loot" => self.jump_loot = flag()?,
            "rynth_loot_salvage_without_ust" => self.salvage_without_ust = flag()?,
            "rynth_walk_to_corpse_min" => self.walk_to_corpse_min = flag()?,
            "rynth_loot_names" => self.loot_names = super::byname::clean_list(value),
            "rynth_loot_name_radius_yards" => {
                self.loot_name_radius_yards = number()?.clamp(3.0, 200.0);
            }
            "rynth_chest_relock_seconds" => self.chest_relock_seconds = whole(1.0, 600.0)?,
            "rynth_mana_tapping" => self.mana_tapping = flag()?,
            "rynth_mana_tap_min" => self.mana_tap_min = whole(0.0, 1_000_000.0)?,
            "rynth_mana_stones_keep" => self.mana_stones_keep = whole(0.0, 999.0)?,
            "rynth_mana_tap_macro_off" => self.mana_tap_macro_off = flag()?,
            "rynth_unbox_aetheria" => self.unbox_aetheria = flag()?,
            "rynth_auto_cram" => self.auto_cram = flag()?,
            "rynth_auto_stack" => self.auto_stack = flag()?,
            "rynth_pickup_chests" => self.pickup_chests = flag()?,
            "rynth_pickup_leave_open" => self.pickup_leave_open = flag()?,
            "rynth_loot_like_kept" => self.loot_like_kept = flag()?,
            "rynth_mark_sell_junk" => self.mark_sell_junk = flag()?,
            _ => return Err(format!("Auto-Loot has no setting {key}.")),
        }
        Ok(())
    }
}
