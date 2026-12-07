//! The one table that says, for every row of RynthAi's Settings, whether Pyreal has the setting
//! behind it: [`PORTS`] lists the rows that are bound to a Pyreal setting and [`GAPS`] says, by
//! the rows' ids, what is missing for all the others. A row of neither kind is a mistake the
//! tests find; so is a bound id with no row or a gap that matches none.
//!
//! The window greys every row without a port and badges it Not ported yet; the audit
//! ([`super::audit`]) lists the same table. To port a row: bind it here, and the window, its
//! counts and the audit follow.

use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel::Setting;

use super::bind::{Bind, Client, Code, HuntField, LootField, Press};
use super::{setting_rows, Row};
use crate::ui::panels::WindowId;

/// A row bound to a Pyreal setting.
#[derive(Debug, Clone, Copy)]
pub struct Port {
    /// The row's id ([`Row::id`]).
    pub id: &'static str,
    /// Where the value lives.
    pub bind: Bind,
    /// How Pyreal's setting differs from RynthAi's (units, choices left out), for the row's
    /// tooltip and the audit; empty where it is the same.
    pub note: &'static str,
    /// The dashboard's My settings entry for it, which the row can be pinned to.
    pub pin: Option<Setting>,
    /// Choices of a list that Pyreal can't do, by place, and why: greyed in the list.
    pub greyed_items: &'static [(usize, &'static str)],
    /// Pyreal's choices where they are not RynthAi's; empty for the row's own.
    pub items: &'static [&'static str],
    /// The number's least, most and step where Pyreal's are not RynthAi's.
    pub range: Option<(f64, f64, f64)>,
    /// A button's caption where RynthAi's would say something Pyreal does not do.
    pub caption: Option<&'static str>,
}

impl Port {
    const fn items(mut self, items: &'static [&'static str]) -> Self {
        self.items = items;
        self
    }

    const fn greyed(mut self, greyed: &'static [(usize, &'static str)]) -> Self {
        self.greyed_items = greyed;
        self
    }

    const fn range(mut self, range: (f64, f64, f64)) -> Self {
        self.range = Some(range);
        self
    }

    const fn caption(mut self, caption: &'static str) -> Self {
        self.caption = Some(caption);
        self
    }
}

const fn port(id: &'static str, bind: Bind, note: &'static str) -> Port {
    Port {
        id,
        bind,
        note,
        pin: None,
        greyed_items: &[],
        items: &[],
        range: None,
        caption: None,
    }
}

/// A row that is one of the dashboard's own settings: it can be pinned to My settings.
const fn pinned(id: &'static str, s: Setting, note: &'static str) -> Port {
    let mut p = port(id, Bind::Setting(s), note);
    p.pin = Some(s);
    p
}

const METRES: &str = "Pyreal keeps whole metres: a yard here is 0.9144 of one.";
const COMBAT_METRES: &str = "RynthAi's combat \"yards\" are the game's metres, as Pyreal's are.";
const WHOLE_MINUTES: &str = "Pyreal keeps whole minutes, so this steps by sixty seconds.";
const SKIPPED: &str = "Unticked, Auto-Buff never casts it.";
const SHAPE: &str = "Whether the monster rule for anything else may cast this shape. With every \
     shape ticked Pyreal picks among them all, preferring none by these ticks.";

/// RynthAi's attack heights in its order.
const HEIGHTS: Code = Code::Words(&["low", "medium", "high"]);

/// RynthAi's Dirty Fighting orders in its order, as the engine words them.
const DIRTY_ORDERS: &[&str] = &[
    "high,medium,low",
    "high,low,medium",
    "medium,high,low",
    "medium,low,high",
    "low,high,medium",
    "low,medium,high",
    "high,medium",
    "high,low",
    "medium,high",
    "medium,low",
    "low,high",
    "low,medium",
    "high",
    "medium",
    "low",
];

const HUD_SIZE_RANGE: &str = "Pyreal's HUD sizes run from 0.6 to 2 times its usual size.";
const HUD_SIZES_OUT: &[(usize, &str)] = &[
    (1, HUD_SIZE_RANGE),
    (2, HUD_SIZE_RANGE),
    (9, HUD_SIZE_RANGE),
];

const ONLY_UNFOCUSED: &str = "Pyreal saves drawing only while another window is active.";
const LOW_POWER_OUT: &[(usize, &str)] = &[(2, ONLY_UNFOCUSED), (3, ONLY_UNFOCUSED)];

const NO_EXIT: &[(usize, &str)] = &[(
    2,
    "Pyreal logs the character out; it has no choice to close the game.",
)];

const RANKINGS: &[&str] = &[
    "Lowest health",
    "Closest",
    "Farthest",
    "Least turning",
    "Whatever is hitting me",
];
const RANKINGS_OUT: &[(usize, &str)] = &[
    (2, "Pyreal never picks a monster for being the farthest."),
    (3, "Pyreal never picks a monster by how far it must turn."),
];

const COVERAGES: &[&str] = &[
    "Whole dungeon",
    "Loops only",
    "Everything",
    "Sweep (by sight)",
    "Once through, then stop",
];
const COVERAGES_OUT: &[(usize, &str)] = &[
    (0, "Pyreal skips no dead ends; Everything walks every room."),
    (1, "Pyreal has no patrol of the loops alone."),
];

/// Every row that is bound to a Pyreal setting.
pub static PORTS: &[Port] = &[
    // Interface.
    port("interface/look/theme", Bind::Client(Client::Scheme), "Pyreal's own colour schemes, kept on this PC."),
    port("interface/look/reset-colours", Bind::Press(Press::ResetColours), "Puts back Pyreal's usual scheme, Horizon.").caption("Use Horizon"),
    port("interface/text-size-in-game-panels/all-panels", Bind::Client(Client::Scale), "Pyreal's Interface Scale: the size of every window and the HUD together, in the steps the game window's size allows."),
    port("interface/your-vitals/lock-your-vitals-plate", Bind::Client(Client::HudLock), "Off opens Pyreal's HUD Layout window, where every HUD element can be moved. On saves the layout and closes it."),
    port("interface/in-the-retail-toolbar-s-place/shortcut-bar-size", Bind::Client(Client::HudSize("hotbars")), "The size of Pyreal's Hotbars, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/in-the-retail-toolbar-s-place/game-panel-buttons-size", Bind::Client(Client::HudSize("menu")), "The size of Pyreal's Main Menu, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/in-the-retail-toolbar-s-place/selection-size", Bind::Client(Client::HudSize("target")), "The size of Pyreal's Target Info, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/window-layout/reset-this-character-s-layout", Bind::Open(WindowId::Layout), "Opens Pyreal's HUD Layout window: Default there puts the HUD back, then Save.").caption("HUD Layout..."),
    port("interface/window-layout/bring-windows-back", Bind::Press(Press::DockAll), "Docks every popped-out panel back into the game window."),
    // Game Client.
    port("game-client/performance/video-patch", Bind::Client(Client::LowPower), "Pyreal's Low-Power Mode in the background, kept for this character: a small card stands in for the world only while Auto-Buff or Keep Hunting While I Am Away runs.").greyed(LOW_POWER_OUT),
    // General.
    port("general/starting-up/patrol-on-login", Bind::Hunt(HuntField::OnLogin), "One switch with Hunt On Login in Pyreal: ticking either ticks both. In a dungeon the hunt patrols its rooms."),
    port("general/starting-up/hunt-on-login", Bind::Hunt(HuntField::OnLogin), "Where to Hunt's On Login: an area hunt with Auto-Combat starts at login."),
    port("general/safety-stops/escape-acid-and-lava", Bind::Engine("safe.escape_hazards", Code::Flag), "A hunt walks back out of lava and acid."),
    port("general/safety-stops/stop-macro-on-death", Bind::StopOnDeath, "Staying Safe's After a death: Stop. Off picks \"Rebuff, go back and take the corpse back\"."),
    port("general/safety-stops/leave-game-on-death", Bind::Engine("safe.leave_on_death", Code::Words(&["off", "logout", ""])), "Log out sets Staying Safe's After a death to Stop and logs out after the minutes set there, one at the least. That log out follows other stops you didn't ask for too.").greyed(NO_EXIT),
    port("general/safety-stops/stop-macro-on-no-components", Bind::Engine("safe.components_stop", Code::Flag), "Keep Hunting's run stops when a spell component runs out. On in Pyreal until turned off."),
    port("general/safety-stops/recall-when-low-on-components", Bind::Engine("recall.low_components", Code::Flag), ""),
    port("general/safety-stops/low-tapers-at", Bind::Engine("recall.low_tapers", Code::Num), ""),
    port("general/safety-stops/low-scarabs-at", Bind::Engine("recall.low_scarabs", Code::Num), ""),
    port("general/safety-stops/stop-macro-when-pack-full", Bind::Engine("safe.pack_full_stops", Code::Flag), "Stops the run when the packs are full and Auto-Sell is off or can't sell. Off, only looting stops."),
    port("general/on-death/recall-on-death", Bind::Engine("recall.after_death", Code::Words(&["off", "spell", "item"])), "The way back to the hunt after a death."),
    port("general/on-death/recall-spell", Bind::Engine("recall.spell", Code::Words(&["48"])), ""),
    port("general/on-death/recall-item", Bind::Engine("recall.item", Code::Text), "The item's name, or a part of it, as your packs show it."),
    // Recharge.
    pinned("recharge/in-combat-target-within-monster-range/heal-at", Setting::HealAt, ""),
    pinned("recharge/in-combat-target-within-monster-range/re-stam-at", Setting::RestamAt, ""),
    pinned("recharge/in-combat-target-within-monster-range/re-stam-to", Setting::RestamTo, ""),
    pinned("recharge/in-combat-target-within-monster-range/get-mana-at", Setting::GetManaAt, ""),
    pinned("recharge/idle-top-off-no-targets-in-range/top-hp", Setting::TopHp, ""),
    pinned("recharge/idle-top-off-no-targets-in-range/top-stam", Setting::TopStam, ""),
    pinned("recharge/idle-top-off-no-targets-in-range/top-mana", Setting::TopMana, ""),
    pinned("recharge/kits-potions/emergency-heal-at", Setting::EmergencyHealAt, ""),
    pinned("recharge/kits-potions/stamina-to-health-at", Setting::StaminaToHealthAt, ""),
    pinned("recharge/kits-potions/stamina-to-health-min-stamina", Setting::StaminaToHealthStamina, ""),
    port("recharge/kits-potions/use-potions", Bind::Engine("heal.use_potions", Code::Flag), "Off, Auto-Heal drinks no potion for any vital."),
    port("recharge/kits-potions/kit-min-success", Bind::Engine("heal.min_chance", Code::Num), "Pyreal has one number for every way of healing: a way surer than this later in the order is used before one under it, and the surest when none reaches it. Pyreal starts at 50."),
    // Combat.
    port("combat/attack-power-height/use-recklessness", Bind::Engine("combat.recklessness", Code::Flag), ""),
    port("combat/attack-power-height/melee-auto-power", Bind::Engine("combat.melee_auto", Code::Flag), ""),
    port("combat/attack-power-height/melee-power", Bind::Engine("combat.melee_power", Code::Num), ""),
    port("combat/attack-power-height/melee-attack-height", Bind::Engine("combat.melee_height", HEIGHTS), ""),
    port("combat/attack-power-height/missile-auto-power", Bind::Engine("combat.missile_auto", Code::Flag), ""),
    port("combat/attack-power-height/missile-power", Bind::Engine("combat.missile_power", Code::Num), ""),
    port("combat/attack-power-height/missile-attack-height", Bind::Engine("combat.missile_height", HEIGHTS), ""),
    port("combat/attack-power-height/dirty-fighting-rotation", Bind::Engine("combat.dirty_fighting", Code::Flag), ""),
    port("combat/attack-power-height/effect-order", Bind::Engine("combat.dirty_order", Code::Words(DIRTY_ORDERS)), ""),
    port("combat/attack-power-height/then-attack", Bind::Engine("combat.dirty_then", Code::Words(&["setting", "low", "medium", "high"])), ""),
    port("combat/variable-power-monster-rules/variable-min", Bind::Engine("combat.varied_min", Code::Num), ""),
    port("combat/variable-power-monster-rules/variable-max", Bind::Engine("combat.varied_max", Code::Num), ""),
    port("combat/targeting/targeting", Bind::Engine("combat.ranking", Code::Words(&["weakest", "nearest", "", "", "attacker"])), "Pyreal's ways of choosing among monsters of one priority; the last is its own.").items(RANKINGS).greyed(RANKINGS_OUT),
    port("combat/targeting/target-lock", Bind::Engine("combat.target_lock", Code::Flag), ""),
    port("combat/targeting/fight-the-monster-i-select", Bind::Engine("combat.selected_first", Code::Flag), "A monster of higher priority still comes first."),
    port("combat/targeting/debuff-every-monster-in-range-before-attacking", Bind::Engine("combat.debuff_all", Code::Flag), ""),
    port("combat/targeting/attempts-before-blacklist", Bind::Engine("combat.tries", Code::Num), "Attacks that do nothing before the monster is left alone for the time below."),
    port("combat/targeting/blacklist-timeout-sec", Bind::Engine("combat.unreached_seconds", Code::Num), ""),
    port("combat/targeting/no-progress-timeout-sec", Bind::Engine("combat.give_up_seconds", Code::Num), "0 never gives up; any other value is ten seconds at the least."),
    port("combat/targeting/cast-settle-ms", Bind::Engine("combat.attack_settle_ms", Code::Num), "How long an attack is given to show its effect before it counts as doing nothing."),
    port("combat/weapon-swaps/weakness-swap-min-gain", Bind::Engine("combat.swap_gain_percent", Code::Num), ""),
    port("combat/weapon-swaps/no-swap-under-target-health", Bind::Engine("combat.keep_weapon_under_percent", Code::Num), ""),
    port("combat/weapon-swaps/off-hand-default", Bind::Engine("combat.off_hand", Code::Words(&["auto", "shield", "weapon", "none"])), ""),
    port("combat/line-of-sight/enable-raycasting", Bind::Engine("combat.sight", Code::Flag), "Pyreal looks for anything between you and a monster. Off, every monster counts as in sight."),
    port("combat/line-of-sight/use-arcs-for-missile-los", Bind::Engine("combat.missile_arcs", Code::Flag), "On in Pyreal until turned off."),
    port("combat/line-of-sight/bow", Bind::Engine("combat.bow_speed", Code::Num), ""),
    port("combat/line-of-sight/crossbow", Bind::Engine("combat.crossbow_speed", Code::Num), ""),
    port("combat/line-of-sight/atlatl", Bind::Engine("combat.thrown_speed", Code::Num), "Atlatls and every other thrown weapon."),
    port("combat/line-of-sight/magic-arc", Bind::Engine("combat.arc_speed", Code::Num), ""),
    port("combat/pull-away-kite/pull-distance-m", Bind::Engine("combat.kite_metres", Code::Num), "Used by monsters whose rule says to pull away."),
    port("combat/pull-away-kite/tag-before-fleeing", Bind::Engine("combat.kite_tag_first", Code::Flag), ""),
    port("combat/native-attack-and-pets/summon-pets", Bind::Engine("combat.summon", Code::Flag), ""),
    port("combat/native-attack-and-pets/pet-min-monsters", Bind::Engine("combat.pet_monsters", Code::Num), ""),
    port("combat/native-attack-and-pets/pet-range", Bind::Engine("combat.pet_range", Code::Num), ""),
    // Spell Combat.
    port("spell-combat/attack-spell-shapes-default-monster/use-streaks-instead-of-bolts", Bind::Engine("shape.streak", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/use-arcs-instead-of-bolts", Bind::Engine("shape.arc", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/use-blasts-instead-of-bolts", Bind::Engine("shape.blast", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/use-bolts", Bind::Engine("shape.bolt", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/use-rings-when-monsters-crowd", Bind::Engine("shape.ring", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/use-walls-when-monsters-line-up", Bind::Engine("shape.wall", Code::Flag), SHAPE),
    port("spell-combat/attack-spell-shapes-default-monster/per-monster", Bind::Open(WindowId::Monsters), "Opens Pyreal's Monsters window."),
    port("spell-combat/ring-spell-override/min-ring-targets", Bind::Engine("combat.ring_targets", Code::Num), ""),
    pinned("spell-combat/blast-spell-override/blast-range-yd", Setting::Blast, COMBAT_METRES),
    port("spell-combat/blast-spell-override/min-blast-targets", Bind::Engine("combat.blast_targets", Code::Num), ""),
    port("spell-combat/wall-spell-override/wall-range-yd", Bind::Engine("combat.wall_range", Code::Num), COMBAT_METRES),
    port("spell-combat/wall-spell-override/min-wall-targets", Bind::Engine("combat.wall_targets", Code::Num), ""),
    // Ranges.
    pinned("ranges/standard-ranges-yards/monster-range", Setting::MonsterRange, COMBAT_METRES),
    pinned("ranges/standard-ranges-yards/ring-range", Setting::RingRange, COMBAT_METRES),
    port("ranges/standard-ranges-yards/disengage-range", Bind::Engine("combat.disengage", Code::Num), COMBAT_METRES),
    pinned("ranges/corpse-acquisition-yards/corpse-max-yd", Setting::CorpseRange, METRES),
    port("ranges/corpse-acquisition-yards/corpse-min-yd", Bind::Engine("loot.walk_within", Code::Yards), "Auto-Loot walks up to a corpse until it is this near, and never stops farther off than the corpse opens from. Kept in metres, half a metre at the least.").range((0.55, 20.0, 0.5)),
    // Navigation.
    pinned("navigation/top/nav-point-reach-yd", Setting::NavReach, "A tenth of a metre at the least, as the dashboard sets it."),
    port("navigation/nav-marker-display/route-overlay", Bind::Client(Client::NavMarkers), "Pyreal's Navigation Markers: all of its marks in the world."),
    port("navigation/dungeon-patrol/coverage", Bind::Engine("hunt.coverage", Code::Words(&["", "", "patrol", "sweep", "explore"])), "Everything walks every room, round after round. Sweep stops only in rooms near enough to see the rest, by a distance of Pyreal's own.").items(COVERAGES).greyed(COVERAGES_OUT),
    port("navigation/outdoor-hunt/hunt-range-yd", Bind::Hunt(HuntField::Range), "Where to Hunt's range, whole metres (RynthAi's yards are the game's metres)."),
    port("navigation/outdoor-hunt/hunt-radius-yd", Bind::Hunt(HuntField::Radius), "Where to Hunt's radius, whole metres; 0 is anywhere."),
    port("navigation/outdoor-hunt/go-for", Bind::Hunt(HuntField::Pick), ""),
    // Buffing.
    port("buffing/top/enable-buffing", Bind::Feature(BotFeature::SelfBuff), "Auto-Buff's switch."),
    port("buffing/top/buff-profiles", Bind::Open(WindowId::RynthAi), "Opens the RynthAi panel, whose Loaded files drawer picks the buff profile.").caption("Open RynthAi"),
    port("buffing/top/rebuff-when-idle", Bind::Engine("buff.rebuff_when_idle", Code::Flag), ""),
    port("buffing/top/rebuff-with-seconds-left", Bind::Engine("buff.rebuff_minutes", Code::Seconds), WHOLE_MINUTES).range((60.0, 1800.0, 60.0)),
    port("buffing/top/also-refresh-under-seconds-left", Bind::Engine("buff.refresh_minutes", Code::Seconds), WHOLE_MINUTES).range((60.0, 3600.0, 60.0)),
    port("buffing/top/idle-margin-minutes", Bind::Engine("buff.idle_margin_minutes", Code::Num), ""),
    port("buffing/top/cast-buffs-even-when-an-item-gives-them", Bind::Engine("buff.cast_over_item_buffs", Code::Flag), ""),
    port("buffing/protections-untick-to-skip/armor", Bind::Engine("buff.cast.armor", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/fire-protection", Bind::Engine("buff.cast.fire_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/cold-protection", Bind::Engine("buff.cast.cold_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/acid-protection", Bind::Engine("buff.cast.acid_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/lightning-protection", Bind::Engine("buff.cast.lightning_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/blade-protection", Bind::Engine("buff.cast.blade_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/piercing-protection", Bind::Engine("buff.cast.piercing_protection", Code::Flag), SKIPPED),
    port("buffing/protections-untick-to-skip/bludgeoning-protection", Bind::Engine("buff.cast.bludgeoning_protection", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/impenetrability", Bind::Engine("buff.cast.impenetrability", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/flame-bane", Bind::Engine("buff.cast.flame_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/frost-bane", Bind::Engine("buff.cast.frost_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/acid-bane", Bind::Engine("buff.cast.acid_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/lightning-bane", Bind::Engine("buff.cast.lightning_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/blade-bane", Bind::Engine("buff.cast.blade_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/piercing-bane", Bind::Engine("buff.cast.piercing_bane", Code::Flag), SKIPPED),
    port("buffing/banes-untick-to-skip/bludgeoning-bane", Bind::Engine("buff.cast.bludgeoning_bane", Code::Flag), SKIPPED),
    // Looting.
    port("looting/top/loot-profile", Bind::Loot(LootField::Profile), "The first choice is Pyreal's Keep marks only, with no profile."),
    port("looting/top/enable-looting", Bind::Feature(BotFeature::Loot), "Auto-Loot's switch."),
    port("looting/top/boost-loot-priority", Bind::Engine("loot.boost", Code::Flag), ""),
    port("looting/top/learn-unknown-spells", Bind::Engine("loot.learn_spells", Code::Flag), ""),
    port("looting/top/loot-nearby-chests", Bind::Loot(LootField::Chests), "Auto-Loot's Open and loot chests too."),
    port("looting/top/chest-relock-wait-s", Bind::Engine("loot.chest_reset_seconds", Code::Num), "How long before a chest already looted is opened again."),
    port("looting/corpse-ownership/loot-from", Bind::Engine("loot.from", Code::Words(&["mine", "fellows", "all"])), ""),
    port("looting/corpse-ownership/recover-my-corpse", Bind::Engine("loot.own_corpse", Code::Flag), ""),
    port("looting/corpse-ownership/travel-back-to-my-corpse", Bind::Engine("safe.travel_back", Code::Flag), "On, Keep Hunting goes back for the corpse after a death. Off, it still goes back to hunt and leaves the corpse."),
    port("looting/corpse-ownership/where-is-my-corpse", Bind::Press(Press::MarkCorpse), "Sets the map's waypoint on your last corpse and opens the map.").caption("Mark on map"),
    port("looting/loot-timers-ms/empty-corpse-wait", Bind::Engine("loot.empty_wait_ms", Code::Num), "How long Auto-Loot waits for an opened corpse to show what it holds.").range((500.0, 10000.0, 100.0)),
    port("looting/loot-timers-ms/assess-window", Bind::Engine("loot.assess_wait_ms", Code::Num), "How long Auto-Loot waits for an item's appraisal.").range((500.0, 10000.0, 100.0)),
    port("looting/loot-timers-ms/corpse-open-retry", Bind::Engine("loot.open_retry_ms", Code::Num), "How long before a corpse that would not open is tried again.").range((1000.0, 60000.0, 1000.0)),
    // Inventory.
    port("inventory/packs/enable-autostack", Bind::Engine("loot.tidy", Code::Flag), "Auto-Loot's tidy: after looting it joins part stacks in the main pack and puts the pack in order."),
    port("inventory/packs/tidy-packs-now", Bind::Press(Press::TidyNow), "Tidies the main pack: part stacks joined and the pack put in order; while loot sorting is on, items its rules name go to their side packs.").caption("Tidy"),
    port("inventory/packs/floating-huds", Bind::Press(Press::ItemCounts), "Turns on Pyreal's Item Counts and opens the inventory: right-click an item and choose to count it on screen.").caption("Item Counts"),
    port("inventory/salvage/combine-salvage-bags", Bind::Loot(LootField::CombineBags), "Auto-Loot's Combine salvage bags of one material."),
    // Diagnostics.
    port("diagnostics/logging-debugging/log-folder", Bind::Press(Press::LogFolder), "Opens the folder of the automation logs, one file for each character."),
];

/// What the rows under `prefix` (an id or the start of ids) lack in Pyreal.
#[derive(Debug, Clone, Copy)]
pub struct Gap {
    pub prefix: &'static str,
    /// The feature to build, for the audit's list of what to build next.
    pub group: &'static str,
    /// What is missing, in a sentence: the badge's tooltip.
    pub missing: &'static str,
}

const fn gap(prefix: &'static str, group: &'static str, missing: &'static str) -> Gap {
    Gap {
        prefix,
        group,
        missing,
    }
}

/// What is missing for every row without a port; the first prefix that starts a row's id says.
pub static GAPS: &[Gap] = &[
    // Interface.
    gap(
        "interface/look/rynthai-dashboard-look",
        "Dashboard look",
        "Pyreal's RynthAi panel has one look, with no retail-style one.",
    ),
    gap(
        "interface/look/",
        "Colours of your own",
        "Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete.",
    ),
    gap(
        "interface/text-size-in-game-panels/",
        "Text size per panel",
        "Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own.",
    ),
    gap(
        "interface/rynthcore-toolbar/",
        "RynthCore toolbar",
        "Pyreal has no RynthCore icon bar to size or lay out.",
    ),
    gap(
        "interface/hide-the-game-s-own/ac-s-own-bags",
        "AC's own bags",
        "Pyreal has no retail inventory to switch to: its own is the only one.",
    ),
    gap(
        "interface/hide-the-game-s-own/rynth-loot-window",
        "Loot window choice",
        "Pyreal's loot window is the only one it has, so there is nothing to turn off or cover.",
    ),
    gap(
        "interface/hide-the-game-s-own/hide-ac-s-loot-window",
        "Loot window choice",
        "Pyreal's loot window is the only one it has, so there is nothing to turn off or cover.",
    ),
    gap(
        "interface/hide-the-game-s-own/",
        "Hiding retail pieces",
        "Pyreal draws its own interface and never the retail pieces, so there are none to hide.",
    ),
    gap(
        "interface/your-vitals/show-target-stamina-mana",
        "Target stamina and mana",
        "Pyreal's Target Info shows a target's health, with no stamina or mana bars to turn on.",
    ),
    gap(
        "interface/your-vitals/",
        "Debuffed vitals",
        "Pyreal's vitals bars have no switch for greying the part a debuff takes.",
    ),
    gap(
        "interface/chat-windows/",
        "Chat window minimal mode",
        "Pyreal's chat windows have no minimal mode that hides their tabs and frame.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/day-night-timer",
        "Day and night timer",
        "Pyreal has no day and night timer.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/spell-bar",
        "Spell bar window",
        "Pyreal's spells are on its own HUD; it has no second spell bar window to turn on.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/shortcut-bar-2",
        "Extra shortcut bars",
        "Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/shortcut-bar-3",
        "Extra shortcut bars",
        "Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/shortcut-bar-4",
        "Extra shortcut bars",
        "Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size.",
    ),
    gap(
        "interface/in-the-retail-toolbar-s-place/",
        "Showing HUD pieces",
        "Pyreal's Hotbars, Main Menu and Target Info have sizes (bound here) and no switch to show or hide them.",
    ),
    gap(
        "interface/window-layout/remember-open-windows-and-positions",
        "Window layout memory",
        "Pyreal always remembers where its windows were; there is no switch to stop it.",
    ),
    gap(
        "interface/window-layout/panel-layout-per-character",
        "Window layout memory",
        "Pyreal always keeps a HUD layout for each character; there is no switch to share one.",
    ),
    gap(
        "interface/window-layout/layout-for-new-characters",
        "Window layout memory",
        "Pyreal has no layout that new characters start from. Named layouts are saved and loaded under Loaded files.",
    ),
    gap(
        "interface/window-layout/pop-outs-return-to-their-last-spot",
        "Window layout memory",
        "Pyreal's popped-out panels always return to their last spot; there is no switch.",
    ),
    gap(
        "interface/window-layout/save-layout-now",
        "Window layout memory",
        "Pyreal saves its windows' places by itself, and HUD Layout has its own Save.",
    ),
    // Game Client.
    gap(
        "game-client/game-window/borderless-windowed",
        "Game window",
        "Pyreal has Full Screen, a borderless window over the whole screen, under Pyreal Options. It has no borderless window of a smaller size.",
    ),
    gap(
        "game-client/game-window/",
        "Game window",
        "Pyreal has no switch for keeping its window's place for each character.",
    ),
    gap(
        "game-client/performance/background-identify",
        "Background identify",
        "Pyreal has one switch for this under Pyreal Options, assessing what is looted. It has no All, Limited and Off levels for what is identified in the background.",
    ),
    gap(
        "game-client/performance/frame-cap-while-patched",
        "Frame limits",
        "Pyreal's Low-Power Mode draws a small card and has no frame cap to set.",
    ),
    gap(
        "game-client/performance/",
        "Frame limits",
        "Pyreal has no frame rate to set: in the background it draws about ten frames a second by itself, or two with Slow Down in the Background (Pyreal Options).",
    ),
    gap(
        "game-client/disconnects-and-updates/close-client-on-server-disconnect",
        "Disconnect handling",
        "Pyreal has no switch to close itself when the server disconnects.",
    ),
    gap(
        "game-client/disconnects-and-updates/",
        "Held reloads",
        "Pyreal has no RynthCore engine to reload, so no reload to hold.",
    ),
    gap(
        "game-client/server/",
        "Server pick",
        "Pyreal picks its server on the connect screen; it has no server to force for a character.",
    ),
    // Hotkeys.
    gap(
        "hotkeys/top/insert-key-releases-the-ui",
        "Insert toggle",
        "Pyreal has no Insert toggle that passes clicks through its windows.",
    ),
    gap(
        "hotkeys/top/",
        "Hotkeys editor",
        "Pyreal binds keys on its own Key Bindings page (Pyreal Options), which has Stop All Automation and Panic. RynthAi's list of actions is not in it.",
    ),
    // General.
    gap(
        "general/starting-up/start-macro-on-login",
        "Login behaviour",
        "Pyreal turns back on the features that were on when the character left; it has no switch to start them at every login.",
    ),
    gap(
        "general/starting-up/resume-meta-after-reload",
        "Login behaviour",
        "Pyreal always brings a meta's switch back as it was; there is no setting to stop that.",
    ),
    gap(
        "general/starting-up/yield-to-vtank",
        "VTank",
        "Pyreal has no VTank to yield to.",
    ),
    gap(
        "general/between-fights/peace-mode-when-idle",
        "Idle peace mode",
        "Pyreal's Auto-Combat has no setting to go to peace mode with nothing to fight.",
    ),
    gap(
        "general/between-fights/",
        "Weapons after heals",
        "Pyreal always puts the weapon back after healing with a caster from the pack; there is no switch for it.",
    ),
    gap(
        "general/safety-stops/",
        "Component warning",
        "Pyreal warns on its HUD as components run low; it has no popup warning to switch.",
    ),
    gap(
        "general/fellowship/",
        "Fellowship management",
        "Pyreal has no automatic fellowship management.",
    ),
    gap(
        "general/server-features/",
        "Vaulted dungeons",
        "Pyreal has no vaulted dungeon feature.",
    ),
    // Recharge.
    gap(
        "recharge/kits-potions/make-field-rations-below",
        "Field rations",
        "Pyreal makes no field rations.",
    ),
    gap(
        "recharge/kits-potions/use-kits-in-magic-mode",
        "Kit modes",
        "Auto-Heal has no switch for using kits in magic mode.",
    ),
    gap(
        "recharge/kits-potions/peace-mode-for-kits",
        "Kit modes",
        "Auto-Heal has no switch to go to peace mode for a kit.",
    ),
    gap(
        "recharge/kits-potions/stamina-kit-min-success",
        "Stamina kit success",
        "Pyreal has one success number for every way of healing, set by the kit success row, with none of its own for stamina kits.",
    ),
    // Combat.
    gap(
        "combat/targeting/",
        "Melee through walls",
        "Pyreal has no setting of its own for melee and sight; Enable Raycasting turns every sight check on or off.",
    ),
    gap(
        "combat/weapon-swaps/wait-after-target-switch-ms",
        "Weapon swap options",
        "Pyreal has no wait to set after it switches target.",
    ),
    gap(
        "combat/weapon-swaps/",
        "Weapon swap options",
        "Pyreal has no preference for dual wielding; Off-hand Default says what the other hand holds.",
    ),
    gap(
        "combat/line-of-sight/",
        "Line of sight details",
        "Pyreal draws no lines of sight, writes no log of them, and keeps an arc's clearance to itself.",
    ),
    gap(
        "combat/hitting-the-environment/",
        "Environment hits",
        "Pyreal has no response of its own to missiles or spells hitting the environment.",
    ),
    gap(
        "combat/missile-ammo-crafting/",
        "Missile ammo crafting",
        "Pyreal does not craft missile ammunition.",
    ),
    gap(
        "combat/native-attack-and-pets/",
        "Native attack",
        "Pyreal has no switch for the game's own attack.",
    ),
    // Spell Combat.
    gap(
        "spell-combat/casting/",
        "Spell casting options",
        "Pyreal has no attack spell delay, self or item dispels, or mana charge option to set.",
    ),
    gap(
        "spell-combat/spell-difficulty-min-buffed-skill/",
        "Spell difficulty tiers",
        "Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level.",
    ),
    // Ranges.
    gap(
        "ranges/standard-ranges-yards/",
        "Approach range",
        "Pyreal has no approach range (RynthAi's own engine leaves it unread).",
    ),
    // Navigation.
    gap(
        "navigation/top/",
        "Navigation priority",
        "Pyreal has no priority boost for navigation.",
    ),
    gap(
        "navigation/nav-marker-display/",
        "Nav marker details",
        "Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line.",
    ),
    gap(
        "navigation/navmesh-view/",
        "Navmesh view",
        "Pyreal has no navmesh to draw.",
    ),
    gap(
        "navigation/doors/",
        "Door options",
        "Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice.",
    ),
    gap(
        "navigation/getting-back-on-route/",
        "Rejoining a route",
        "Pyreal always rejoins a route at its nearest point after being moved away; there is no switch.",
    ),
    gap(
        "navigation/dungeon-patrol/avoid-lava-acid-floors",
        "Dungeon patrol details",
        "Pyreal's hunts walk round spots that hurt; there is no switch for it.",
    ),
    gap(
        "navigation/dungeon-patrol/",
        "Dungeon patrol details",
        "Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set.",
    ),
    gap(
        "navigation/steering/post-portal-delay-s",
        "Steering tuning",
        "Pyreal has no wait after a portal to set.",
    ),
    gap(
        "navigation/steering/",
        "Steering tuning",
        "Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set.",
    ),
    gap(
        "navigation/tier-2-tuning/",
        "Tier 2 movement",
        "Pyreal has no second movement tier (RynthAi's engine leaves these unread).",
    ),
    // Buffing.
    gap(
        "buffing/top/recast-dispelled-buffs-in-a-fight",
        "Buffing options",
        "Auto-Buff casts what is missing by its own rules; there is no switch for dispelled buffs in a fight.",
    ),
    gap(
        "buffing/top/skip-buffs-this-character-can-t-use",
        "Buffing options",
        "Pyreal buffs only the items worn and the skills trained; there is no switch for it.",
    ),
    gap(
        "buffing/top/use-fellowship-buffs-in-a-fellowship",
        "Fellowship buffs",
        "Pyreal casts no fellowship buffs.",
    ),
    gap(
        "buffing/top/buffs-left-out",
        "Buffs left out",
        "Pyreal has no list of the buffs it leaves out to print.",
    ),
    gap(
        "buffing/top/buff-spell-interval-ms",
        "Buffing options",
        "Pyreal paces its casting itself, with no interval to set.",
    ),
    gap(
        "buffing/top/",
        "Buff items",
        "Pyreal has no switch for buffing from items.",
    ),
    gap(
        "buffing/buff-difficulty-min-buffed-skill/",
        "Spell difficulty tiers",
        "Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level.",
    ),
    // Looting.
    gap(
        "looting/top/loot-mode",
        "Loot modes",
        "Pyreal loots by a loot profile and the Keep marks, with no rares and mana stones mode.",
    ),
    gap(
        "looting/top/loot-only-rare-corpses",
        "Loot modes",
        "Pyreal has no setting to loot rare corpses only.",
    ),
    gap(
        "looting/top/pickup-with-macro-off",
        "Pickup with the bot off",
        "Pyreal loots only while Auto-Loot is on.",
    ),
    gap(
        "looting/top/leave-the-chest-open",
        "Pickup with the bot off",
        "Pyreal has no setting to leave a chest open.",
    ),
    gap(
        "looting/top/stop-looting-when-pack-full",
        "Full pack",
        "Pyreal always stops looting when the packs are full; there is no switch.",
    ),
    gap(
        "looting/top/jump",
        "Jump when looting",
        "Pyreal does not jump when looting.",
    ),
    gap(
        "looting/top/",
        "Ground items",
        "Pyreal's Auto-Loot takes from corpses and chests only.",
    ),
    gap(
        "looting/corpse-ownership/",
        "Walking to your corpse on demand",
        "Pyreal's Travel, which walks to a place, is held back in this version, so there is no walk to start or stop by hand. Where Is My Corpse marks it on the map, and Keep Hunting goes back for it after a death.",
    ),
    gap(
        "looting/loot-by-name/",
        "Loot by name",
        "Pyreal has no list of names to open or pick up.",
    ),
    gap(
        "looting/loot-timers-ms/",
        "Loot timers",
        "Pyreal paces these steps itself, with no timer or preset to set.",
    ),
    // Inventory.
    gap(
        "inventory/ac-s-own-bags/",
        "AC's own bags",
        "Pyreal has no retail bags to switch to.",
    ),
    gap(
        "inventory/packs/",
        "Autocram",
        "Pyreal moves items to side packs only by its loot sorting rules; it has no autocram.",
    ),
    gap(
        "inventory/aetheria/",
        "Aetheria unboxing",
        "Pyreal does not unbox Aetheria.",
    ),
    gap(
        "inventory/salvage/",
        "Salvage options",
        "Pyreal always salvages without the panel, and has no setting to join bags during salvage.",
    ),
    gap(
        "inventory/salvage-timers-ms-first-fast/",
        "Salvage timers",
        "Pyreal paces its salvaging itself, with no timers to set.",
    ),
    gap(
        "inventory/giving-and-trading/",
        "Give interval",
        "Pyreal has no give interval to set.",
    ),
    gap(
        "inventory/item-info/",
        "Item info",
        "Pyreal prints no line about an item as it is selected, so it has no options for one.",
    ),
    // Vendoring.
    gap(
        "vendoring/autovendor/",
        "AutoVendor",
        "Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor.",
    ),
    gap(
        "vendoring/ub-vendor-open/",
        "Vendor open retries",
        "Pyreal opens vendors on its trips itself, with no tries or wait to set.",
    ),
    // Diagnostics.
    gap(
        "diagnostics/logging-debugging/debug-to-chat",
        "Logging options",
        "Pyreal has no switch to print debug lines to chat.",
    ),
    gap(
        "diagnostics/logging-debugging/daily-rynthai-log-file",
        "Logging options",
        "Pyreal always writes its automation log, one file for each character; there is no daily file or switch.",
    ),
    gap(
        "diagnostics/logging-debugging/",
        "Logging options",
        "Pyreal keeps each log under a size by itself, so there is nothing to prune.",
    ),
    gap(
        "diagnostics/trace-per-category/",
        "Trace categories",
        "Pyreal has no trace levels for each category.",
    ),
    gap(
        "diagnostics/ui-frame-cost/",
        "UI frame cost log",
        "Pyreal's performance panel shows frame times; it has no slow frame log or breakdown.",
    ),
];

/// What the window knows of one row.
#[derive(Debug, Clone, Copy)]
pub enum Status {
    Ported(&'static Port),
    Missing(&'static Gap),
}

/// The port of the row `id`, if it has one.
#[must_use]
pub fn port_of(id: &str) -> Option<&'static Port> {
    PORTS.iter().find(|p| p.id == id)
}

/// What the table says of row `id`: its port, or what is missing; none for an id no row has a
/// place in.
#[must_use]
pub fn status(id: &str) -> Option<Status> {
    if let Some(p) = port_of(id) {
        return Some(Status::Ported(p));
    }
    GAPS.iter()
        .find(|g| id.starts_with(g.prefix))
        .map(Status::Missing)
}

/// How many rows of a tab are ported, and how many it has.
#[must_use]
pub fn counts(tab: &super::Tab) -> (usize, usize) {
    let rows = tab.rows.iter().filter(|r| r.is_setting());
    let total = rows.clone().count();
    let ported = rows.filter(|r| port_of(r.id).is_some()).count();
    (ported, total)
}

/// How many rows are ported, and how many there are, in every tab.
#[must_use]
pub fn totals() -> (usize, usize) {
    super::tabs()
        .iter()
        .map(counts)
        .fold((0, 0), |(a, b), (p, t)| (a + p, b + t))
}

/// Whether `row` is ported.
#[must_use]
pub fn is_ported(row: &Row) -> bool {
    row.is_setting() && port_of(row.id).is_some()
}

/// Every row with no port and no gap to say what is missing, and every port and gap that fits no
/// row: what the tests keep empty.
#[must_use]
pub fn mistakes() -> Vec<String> {
    let mut out = Vec::new();
    for (_, r) in setting_rows() {
        if status(r.id).is_none() {
            out.push(format!("{} has neither a port nor a gap", r.id));
        }
    }
    for p in PORTS {
        if !setting_rows().any(|(_, r)| r.id == p.id) {
            out.push(format!("port {} fits no row", p.id));
        }
        if PORTS.iter().filter(|q| q.id == p.id).count() > 1 {
            out.push(format!("port {} is listed twice", p.id));
        }
    }
    for g in GAPS {
        if !setting_rows().any(|(_, r)| r.id.starts_with(g.prefix) && port_of(r.id).is_none()) {
            out.push(format!("gap {} fits no unported row", g.prefix));
        }
    }
    out
}
