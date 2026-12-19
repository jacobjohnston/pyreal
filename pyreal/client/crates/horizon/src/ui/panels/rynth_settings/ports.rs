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

use super::bind::{Bind, Client, Code, HuntField, LandField, LootField, MarkField, Press};
use super::{setting_rows, Row};
use crate::ui::panels::automation::combat::Tune;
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

/// A row of the looter's, over its setting `key`.
const fn rynth(id: &'static str, key: &'static str, code: Code, note: &'static str) -> Port {
    port(id, Bind::Engine(key, code), note)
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

/// A button of the looter's.
const fn rynth_press(id: &'static str, press: Press, note: &'static str) -> Port {
    port(id, Bind::Press(press), note)
}

/// A row that is one of the dashboard's own settings: it can be pinned to My settings.
const fn pinned(id: &'static str, s: Setting, note: &'static str) -> Port {
    let mut p = port(id, Bind::Setting(s), note);
    p.pin = Some(s);
    p
}

const COMBAT_METRES: &str = "RynthAi's combat \"yards\" are the game's metres, as Pyreal's are.";
const WHOLE_MINUTES: &str = "Pyreal keeps whole minutes, so this steps by sixty seconds.";
const SKIPPED: &str = "Unticked, Auto-Buff never casts it.";
const SHAPE: &str = "Whether the monster rule for anything else may cast this shape. With every \
     shape ticked Pyreal picks among them all, preferring none by these ticks.";

/// Ammo to Make's kinds in their order, as the engine words them. A test holds them to the
/// recipes' own list.
pub const AMMO_KIND_WORDS: &[&str] = &[
    "highest",
    "Deadly Prismatic",
    "Greater Prismatic",
    "Prismatic",
    "Greater Deadly Armor Piercing",
    "Greater Deadly Broadhead",
    "Greater Deadly Frog Crotch",
    "Deadly Broadhead",
    "Greater Deadly",
    "Greater Deadly Blunt",
    "Deadly",
    "Burning Sands",
    "Gear Blade Slashing",
    "Olthoi Acid",
    "Raider Lightning",
    "Deadly Acid",
    "Deadly Armor Piercing",
    "Deadly Blunt",
    "Deadly Fire",
    "Deadly Frog Crotch",
    "Deadly Frost",
    "Deadly Lightning",
    "Greater Acid",
    "Greater Fire",
    "Greater Frost",
    "Greater Lightning",
    "Deadly Barbed",
    "Greater Armor Piercing",
    "Greater Barbed",
    "Greater Frog Crotch",
    "Deadly Chorizite",
    "Greater Blunt",
    "Greater Broadhead",
    "Chorizite",
    "Greater",
    "Soulrender",
    "Fleshripper",
    "Acid",
    "Fire",
    "Frost",
    "Lightning",
    "Bloodletter",
    "Crystal-tip",
    "Armor Piercing",
    "Barbed",
    "Frog Crotch",
    "Blunt",
    "Broadhead",
    "Plain",
];

const AMMO_KINDS: Code = Code::Words(AMMO_KIND_WORDS);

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

const COVERAGES: &[&str] = &[
    "Whole dungeon",
    "Loops only",
    "Everything",
    "Sweep (by sight)",
    "Once through, then stop",
];

/// What a Custom colour row says.
const COLOUR_NOTE: &str =
    "Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC.";

/// Every row that is bound to a Pyreal setting.
pub static PORTS: &[Port] = &[
    // Interface.
    port("interface/look/theme", Bind::Client(Client::RynthTheme), "Pyreal's Theme takes its colors from Pyreal's color scheme. Custom draws RynthSuite in the colors below. Kept on this PC.").items(&["Pyreal's Theme", "Custom"]),
    port("interface/look/accent", Bind::Client(Client::RynthColour(0)), COLOUR_NOTE),
    port("interface/look/highlight", Bind::Client(Client::RynthColour(1)), COLOUR_NOTE),
    port("interface/look/background", Bind::Client(Client::RynthColour(2)), COLOUR_NOTE),
    port("interface/look/title-bars", Bind::Client(Client::RynthColour(3)), COLOUR_NOTE),
    port("interface/look/buttons", Bind::Client(Client::RynthColour(4)), COLOUR_NOTE),
    port("interface/look/borders", Bind::Client(Client::RynthColour(5)), COLOUR_NOTE),
    port("interface/look/text", Bind::Client(Client::RynthColour(6)), COLOUR_NOTE),
    port("interface/look/muted-text", Bind::Client(Client::RynthColour(7)), COLOUR_NOTE),
    port("interface/look/reset-colours", Bind::Press(Press::ResetColours), "Sets the Custom colors to the ones Pyreal's color scheme gives.").caption("Use the scheme's"),
    port("interface/text-size-in-game-panels/all-panels", Bind::Client(Client::Scale), "Pyreal's Interface Scale: the size of every window and the HUD together, in the steps the game window's size allows."),
    port("interface/your-vitals/lock-your-vitals-plate", Bind::Client(Client::HudLock), "Off opens Pyreal's HUD Layout window, where every HUD element can be moved. On saves the layout and closes it."),
    port("interface/in-the-retail-toolbar-s-place/shortcut-bar-size", Bind::Client(Client::HudSize("hotbars")), "The size of Pyreal's Hotbars, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/in-the-retail-toolbar-s-place/game-panel-buttons-size", Bind::Client(Client::HudSize("menu")), "The size of Pyreal's Main Menu, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/in-the-retail-toolbar-s-place/selection-size", Bind::Client(Client::HudSize("target")), "The size of Pyreal's Target Info, as HUD Layout keeps it. Text size is Pyreal's usual size.").greyed(HUD_SIZES_OUT),
    port("interface/window-layout/reset-this-character-s-layout", Bind::Open(WindowId::Layout), "Opens Pyreal's HUD Layout window: Default there puts the HUD back, then Save.").caption("HUD Layout..."),
    port("interface/window-layout/remember-open-windows-and-positions", Bind::Client(Client::RememberWindows), "Kept on this PC. Popped-out windows and the RynthAi dashboard keep their own places."),
    port("interface/window-layout/bring-windows-back", Bind::Press(Press::DockAll), "Docks every popped-out panel back into the game window."),
    // Game Client.
    port("game-client/performance/low-power-background-mode", Bind::Client(Client::LowPower), "The card stays until you press its Leave Low-Power Mode button."),
    // Hotkeys.
    port("hotkeys/top/hotkeys", Bind::Hotkeys, "Kept in hotkeys.txt in Pyreal's settings folder for every character on this PC, in RynthCore's own format, so a copy of RynthCore's file works here. The actions Pyreal can't do are kept in the file and never fire, and RynthCore's one-touch heal keys on F6, F7 and F8 are not added."),
    // General.
    port("general/starting-up/patrol-on-login", Bind::Hunt(HuntField::PatrolOnLogin), "As in RynthAi, one or the other with Hunt On Login: ticking it clears Hunt On Login."),
    port("general/starting-up/hunt-on-login", Bind::Hunt(HuntField::OnLogin), "Where to Hunt's On Login: an area hunt with Auto-Combat starts at login. As in RynthAi, it doesn't start in a dungeon, and ticking it clears Patrol On Login."),
    port("general/safety-stops/escape-acid-and-lava", Bind::Engine("safe.escape_hazards", Code::Flag), "A hunt walks back out of lava and acid."),
    port("general/safety-stops/stop-macro-on-death", Bind::StopOnDeath, "Staying Safe's After a death: Stop. Off picks \"Rebuff, go back and take the corpse back\"."),
    port("general/safety-stops/leave-game-on-death", Bind::Engine("safe.leave_on_death", Code::Words(&["off", "logout", ""])), "Log out sets Staying Safe's After a death to Stop and logs out after the minutes set there, one at the least. That log out follows other stops you didn't ask for too.").greyed(NO_EXIT),
    port("general/safety-stops/stop-macro-on-no-components", Bind::Engine("safe.components_stop", Code::Flag), "Stops automation after 3 refusals for missing components within a minute, or when a component carried at the start runs out. Off until turned on."),
    port("general/safety-stops/recall-when-low-on-components", Bind::Engine("recall.low_components", Code::Flag), ""),
    port("general/safety-stops/low-tapers-at", Bind::Engine("recall.low_tapers", Code::Num), ""),
    port("general/safety-stops/low-scarabs-at", Bind::Engine("recall.low_scarabs", Code::Num), ""),
    port("general/safety-stops/stop-macro-when-pack-full", Bind::Engine("safe.pack_full_stops", Code::Flag), "Stops the run when the packs are full and Auto-Sell is off or can't sell. Off, only looting stops."),
    port("general/on-death/recall-on-death", Bind::Engine("recall.after_death", Code::Words(&["off", "spell", "item"])), "The way back to the hunt after a death."),
    port("general/on-death/recall-spell", Bind::Engine("recall.spell", Code::Words(&["48"])), ""),
    port("general/on-death/recall-item", Bind::Engine("recall.item", Code::Text), "The item's name, or a part of it, as your packs show it."),
    port("general/between-fights/peace-mode-when-idle", Bind::Engine("combat.peace_when_idle", Code::Flag), "With Auto-Combat on, peace mode two seconds after the last fight. On until turned off."),
    port("general/between-fights/weapons-back-after-heals", Bind::Engine("heal.weapons_back", Code::Flag), "Auto-Heal's: the weapons held last in a melee or missile stance go back after its own heal, restam or remana spell, a second on, with nothing to fight. It gives up after 15 seconds."),
    port("general/fellowship/auto-fellowship-management", Bind::Engine("fellow.manage", Code::Flag), "Only the setting below uses it. No one is invited or dismissed. Off until turned on."),
    port("general/fellowship/open-fellowship-on-create", Bind::Engine("fellow.open_on_create", Code::Flag), "A fellowship a meta creates is opened once you lead it."),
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
    port("recharge/kits-potions/make-field-rations-below", Bind::Engine("buff.make_rations_below", Code::Num), "Auto-Buff cooks them with the Cooking Pot, as RynthAi, while Auto-Buff is on and out of a fight."),
    port("recharge/kits-potions/use-kits-in-magic-mode", Bind::Engine("heal.kits_in_magic", Code::Flag), "Off, in the magic stance the next way of healing goes."),
    port("recharge/kits-potions/peace-mode-for-kits", Bind::Engine("heal.peace_for_kits", Code::Flag), "As in RynthAi, the stance stays while combat holds it because no heal is landing."),
    port("recharge/kits-potions/use-potions", Bind::Engine("heal.use_potions", Code::Flag), "Off, Auto-Heal drinks no potion for any vital."),
    port("recharge/kits-potions/kit-min-success", Bind::Engine("heal.min_chance", Code::Num), "As in RynthAi, a healing kit is used only when its chance to work reaches this. Stamina kits have their own line. Pyreal starts at 50."),
    port("recharge/kits-potions/stamina-kit-min-success", Bind::Engine("heal.stamina_kit_min_chance", Code::Num), "As in RynthAi, a stamina kit whose chance to work is under this is never used."),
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
    port("combat/targeting/targeting", Bind::Engine("combat.ranking", Code::Words(&["weakest", "nearest", "farthest", "least_turning", "attacker"])), "The ways of choosing among monsters of one priority. The last is Pyreal's own.").items(RANKINGS),
    port("combat/targeting/target-lock", Bind::Engine("combat.target_lock", Code::Flag), ""),
    port("combat/targeting/fight-the-monster-i-select", Bind::Engine("combat.selected_first", Code::Flag), "It is fought ahead of every priority, out to the disengage range."),
    port("combat/targeting/debuff-every-monster-in-range-before-attacking", Bind::Engine("combat.debuff_all", Code::Flag), ""),
    port("combat/targeting/attempts-before-blacklist", Bind::Engine("combat.tries", Code::Num), "Attacks that do nothing before the monster is left alone for the time below."),
    port("combat/targeting/blacklist-timeout-sec", Bind::Engine("combat.unreached_seconds", Code::Num), ""),
    port("combat/targeting/no-progress-timeout-sec", Bind::Engine("combat.give_up_seconds", Code::Num), "0 never gives up; any other value is ten seconds at the least."),
    port("combat/targeting/cast-settle-ms", Bind::Engine("combat.attack_settle_ms", Code::Num), "How long an attack is given to show its effect before it counts as doing nothing."),
    port("combat/weapon-swaps/weakness-swap-min-gain", Bind::Engine("combat.swap_gain_percent", Code::Num), ""),
    port("combat/weapon-swaps/no-swap-under-target-health", Bind::Engine("combat.keep_weapon_under_percent", Code::Num), ""),
    port("combat/weapon-swaps/wait-after-target-switch-ms", Bind::Engine("combat.switch_wait_ms", Code::Num), "The attack waits with the swap."),
    port("combat/weapon-swaps/off-hand-default", Bind::Engine("combat.off_hand", Code::Words(&["auto", "shield", "weapon", "none"])), ""),
    port("combat/targeting/melee-through-walls", Bind::Engine("combat.melee_through_walls", Code::Flag), ""),
    port("combat/targeting/no-melee-in-lava-or-acid", Bind::Engine("combat.melee_off_hazards", Code::Flag), "Pyreal's own."),
    port("combat/line-of-sight/enable-raycasting", Bind::Engine("combat.sight", Code::Flag), "Pyreal looks for anything between you and a monster. Off, every monster counts as in sight."),
    port("combat/line-of-sight/lines-to-other-monsters", Bind::Client(Client::Mark(MarkField::LosOthers)), ""),
    port("combat/line-of-sight/show-line-of-sight", Bind::Client(Client::Mark(MarkField::Los)), "Pyreal paints a line to the combat target on the ground, green when clear and red when blocked. Lines to Other Monsters draws the others'."),
    port("combat/line-of-sight/use-arcs-for-missile-los", Bind::Engine("combat.missile_arcs", Code::Flag), "On in Pyreal until turned off."),
    port("combat/line-of-sight/bow", Bind::Engine("combat.bow_speed", Code::Num), ""),
    port("combat/line-of-sight/crossbow", Bind::Engine("combat.crossbow_speed", Code::Num), ""),
    port("combat/line-of-sight/atlatl", Bind::Engine("combat.thrown_speed", Code::Num), "Atlatls and every other thrown weapon."),
    port("combat/line-of-sight/magic-arc", Bind::Engine("combat.arc_speed", Code::Num), ""),
    port("combat/line-of-sight/arc-clearance-m", Bind::Engine("combat.arrow_arc_height", Code::Num), "RynthAi's Arc Clearance. Short shots that hardly rise are judged by the straight line."),
    port("combat/line-of-sight/arrow-arc-length-m", Bind::Engine("combat.arrow_arc_length", Code::Num), "Pyreal's own."),
    port("combat/line-of-sight/spell-arc-height-m", Bind::Engine("combat.spell_arc_height", Code::Num), "Pyreal's own."),
    port("combat/line-of-sight/spell-arc-length-m", Bind::Engine("combat.spell_arc_length", Code::Num), "Pyreal's own."),
    port("combat/pull-away-kite/pull-distance-m", Bind::Engine("combat.kite_metres", Code::Num), "Used by monsters whose rule says to pull away."),
    port("combat/pull-away-kite/tag-before-fleeing", Bind::Engine("combat.kite_tag_first", Code::Flag), ""),
    port("combat/missile-ammo-crafting/enable-missile-crafting", Bind::Engine("combat.missile_crafting", Code::Flag), "When the launcher in hand has nothing to shoot, it makes ammunition from the bundles carried."),
    port("combat/missile-ammo-crafting/ammo-to-make", Bind::Engine("combat.ammo_kind", AMMO_KINDS), ""),
    port("combat/missile-ammo-crafting/make-ammo-when-low", Bind::Engine("combat.make_ammo_when_low", Code::Flag), ""),
    port("combat/missile-ammo-crafting/when-fewer-than", Bind::Engine("combat.make_ammo_below", Code::Num), ""),
    port("combat/missile-ammo-crafting/make-up-to", Bind::Engine("combat.make_ammo_up_to", Code::Num), ""),
    port("combat/missile-ammo-crafting/make-ammo-now", Bind::Press(Press::Combat(&["ammo", "make"])), "Auto-Combat says in chat whether it starts."),
    port("combat/missile-ammo-crafting/stop-making-ammo", Bind::Press(Press::Combat(&["ammo", "stop"])), ""),
    port("combat/missile-ammo-crafting/ammo-status", Bind::Press(Press::Combat(&["ammo", "status"])), ""),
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
    port("spell-combat/casting/attack-spell-delay-ms", Bind::Engine("combat.spell_delay_ms", Code::Num), "Debuff casts are spaced by it too. A new target waits a third of a second at the most."),
    port("spell-combat/casting/cast-dispel-self", Bind::Engine("heal.cast_dispel_self", Code::Flag), "Auto-Heal casts it, after its own vitals and before others'. RynthAi only saves it for metas; this is VTank's rule."),
    port("spell-combat/casting/use-dispel-items", Bind::Engine("heal.use_dispel_items", Code::Flag), "Auto-Heal uses them, after Cast Dispel Self. RynthAi only saves it for metas; this is VTank's rule."),
    // Ranges.
    pinned("ranges/standard-ranges-yards/monster-range", Setting::MonsterRange, COMBAT_METRES),
    pinned("ranges/standard-ranges-yards/ring-range", Setting::RingRange, COMBAT_METRES),
    pinned("ranges/standard-ranges-yards/approach-range", Setting::ApproachRange, COMBAT_METRES),
    port("ranges/standard-ranges-yards/disengage-range", Bind::Engine("combat.disengage", Code::Num), COMBAT_METRES),
    pinned("ranges/corpse-acquisition-yards/corpse-max-yd", Setting::CorpseRange, "Kept in yards, as RynthAi does."),
    port("ranges/corpse-acquisition-yards/corpse-min-yd", Bind::Engine("rynth.range_min_yards", Code::Num), "How near the looter walks to a corpse, never farther than Corpse Max.").range((0.5, 20.0, 0.5)),
    // Navigation.
    pinned(
        "navigation/top/nav-point-reach-yd",
        Setting::NavReach,
        "A tenth of a metre at the least, as the dashboard sets it.",
    ),
    port(
        "navigation/top/boost-nav-priority",
        Bind::Hunt(HuntField::Walking(Tune::BoostNav)),
        "",
    ),
    port(
        "navigation/getting-back-on-route/go-to-closest-waypoint",
        Bind::Hunt(HuntField::Walking(Tune::ClosestWaypoint)),
        "A route started again still begins as Pyreal begins one.",
    ),
    port(
        "navigation/steering/stop-turn-angle",
        Bind::Hunt(HuntField::Walking(Tune::StopTurn)),
        "",
    ),
    port(
        "navigation/steering/resume-run-angle",
        Bind::Hunt(HuntField::Walking(Tune::ResumeTurn)),
        "",
    ),
    port(
        "navigation/steering/dead-zone",
        Bind::Hunt(HuntField::Walking(Tune::DeadZone)),
        "",
    ),
    port(
        "navigation/steering/sweep-detect-mult",
        Bind::Hunt(HuntField::Walking(Tune::Sweep)),
        "",
    ),
    port(
        "navigation/steering/lookahead-yd",
        Bind::Hunt(HuntField::Walking(Tune::Lookahead)),
        "",
    ),
    port(
        "navigation/steering/turn-rate-deg-s",
        Bind::Hunt(HuntField::Walking(Tune::TurnRate)),
        "",
    ),
    port(
        "navigation/steering/post-portal-delay-s",
        Bind::Hunt(HuntField::Walking(Tune::PostPortal)),
        "How long a route stands after its own portal and recall points.",
    ),
    port(
        "navigation/doors/open-doors-while-navigating",
        Bind::Hunt(HuntField::Walking(Tune::OpenDoors)),
        "Off, Pyreal still opens a door a walk is stopped at.",
    ),
    port(
        "navigation/doors/door-detection-range-yd",
        Bind::Hunt(HuntField::Walking(Tune::DoorRange)),
        "",
    ),
    port(
        "navigation/doors/only-doors-on-my-path",
        Bind::Hunt(HuntField::Walking(Tune::DoorsOnPath)),
        "",
    ),
    port(
        "navigation/doors/auto-unlock-doors",
        Bind::Hunt(HuntField::Walking(Tune::UnlockDoors)),
        "The keys carried are tried, then a lockpick. On unless turned off.",
    ),
    port(
        "navigation/doors/attack-through-doors",
        Bind::Engine("hunt.attack_through_doors", Code::Flag),
        "A locked door gets no key or lockpick from it. Those are tried when a route's walk fails at the door.",
    ),
    port(
        "navigation/dungeon-patrol/coverage",
        Bind::Engine(
            "hunt.coverage",
            Code::Words(&["patrol", "loops", "everything", "sweep", "explore"]),
        ),
        "Dead ends are counted over Pyreal's rooms. Once through, then stop is Pyreal's own.",
    )
    .items(COVERAGES),
    port(
        "navigation/dungeon-patrol/sight-distance-yd",
        Bind::Hunt(HuntField::Walking(Tune::Sight)),
        "",
    ),
    port(
        "navigation/dungeon-patrol/skip-dead-ends-up-to-cells",
        Bind::Hunt(HuntField::Walking(Tune::DeadEnds)),
        "",
    ),
    port(
        "navigation/dungeon-patrol/walk-into-rooms-from-yd",
        Bind::Hunt(HuntField::Walking(Tune::LookIn)),
        "A room this big across is never skipped as a dead end.",
    ),
    port(
        "navigation/dungeon-patrol/patrol-follows-monsters",
        Bind::Engine("hunt.follows_monsters", Code::Flag),
        "It runs the dungeon hunt's rounds (/ra dunhunt rounds) under the name Dungeon Patrol. Explore chosen under Coverage still explores.",
    ),
    port(
        "navigation/dungeon-patrol/avoid-lava-acid-floors",
        Bind::Engine("hunt.avoid_floors", Code::Flag),
        "The floor pictures are listed in HazardTextures.txt in Pyreal's RynthSuite folder, as RynthAi lists them. /ra hazard learnhere adds one.",
    ),
    port(
        "navigation/dungeon-patrol/traverse-known-traps",
        Bind::Engine("hunt.traverse_traps", Code::Flag),
        "",
    ),
    port(
        "navigation/dungeon-patrol/distance-from-walls-yd",
        Bind::Engine("hunt.wall_metres", Code::Num),
        "Kept in metres.",
    ),
    port(
        "navigation/nav-marker-display/breadcrumbs",
        Bind::Client(Client::Crumbs),
        "The one switch for the trail: on, it is kept and drawn on the ground and on the Navigation window's map. How far apart the breadcrumbs are laid and how many are kept are under Route Recording.",
    ),
    port(
        "navigation/route-recording/record-portals",
        Bind::Engine("routes.record_portals", Code::Flag),
        "",
    ),
    port(
        "navigation/route-recording/wait-after-a-portal-step-ms",
        Bind::Engine("routes.portal_pause_ms", Code::Num),
        "",
    ),
    port(
        "navigation/route-recording/record-spacing-m",
        Bind::Client(Client::RecordSpacing),
        "RynthAi's Record Spacing, from its Nav panel.",
    ),
    port(
        "navigation/route-recording/breadcrumb-spacing-m",
        Bind::Engine("routes.breadcrumb_spacing", Code::Num),
        "",
    ),
    port(
        "navigation/route-recording/breadcrumbs-kept",
        Bind::Engine("routes.breadcrumbs_most", Code::Num),
        "",
    ),
    port(
        "navigation/nav-marker-display/ring-thickness",
        Bind::Client(Client::Mark(MarkField::Ring)),
        "",
    ),
    port(
        "navigation/nav-marker-display/line-thickness",
        Bind::Client(Client::Mark(MarkField::Line)),
        "",
    ),
    port(
        "navigation/nav-marker-display/waypoint-labels",
        Bind::Client(Client::Mark(MarkField::Labels)),
        "Numbers at first. Names give the kind of thing done at a point, such as portal or jump. Off hides every label, the next points' too.",
    ),
    port(
        "navigation/nav-marker-display/guide-line",
        Bind::Client(Client::Mark(MarkField::Guide)),
        "Off at first. Pyreal draws it as a trail like the one between the route's points, to the next point however far it is when both ends are outdoors, laid on the land there.",
    ),
    port(
        "navigation/nav-marker-display/show-terrain-passability",
        Bind::Client(Client::Land(LandField::Terrain)),
        "Steep ground in red and water that stops a character in blue, judged on the original land as the server judges it. It starts off in Pyreal. RynthAi's own setting is on or off, and Pyreal adds Subtle.",
    ),
    port(
        "navigation/navmesh-view/show-navmesh",
        Bind::Client(Client::Land(LandField::Mesh)),
        "Pyreal colors the land itself. It judges each piece as the server does, and leaves buildings, trees and dungeons out.",
    ),
    port(
        "navigation/navmesh-view/green-floor",
        Bind::Client(Client::Land(LandField::Floor)),
        "",
    ),
    port(
        "navigation/navmesh-view/red-walls",
        Bind::Client(Client::Land(LandField::Walls)),
        "Pyreal colors the steep ground and the water itself, with a stronger edge where it meets walkable ground.",
    ),
    port(
        "navigation/navmesh-view/mesh-radius-m",
        Bind::Client(Client::Land(LandField::Radius)),
        "",
    ),
    port(
        "navigation/navmesh-view/mesh-detail-triangles",
        Bind::Client(Client::Land(LandField::Detail)),
        "The nearest triangles of the land are kept first. Pyreal draws them on the ground itself, so there is no buffer to share.",
    ),
    port(
        "navigation/outdoor-hunt/hunt-range-yd",
        Bind::Hunt(HuntField::Range),
        "Where to Hunt's range, whole metres (RynthAi's yards are the game's metres).",
    ),
    port(
        "navigation/outdoor-hunt/hunt-radius-yd",
        Bind::Hunt(HuntField::Radius),
        "Where to Hunt's radius, whole metres; 0 is anywhere.",
    ),
    port(
        "navigation/outdoor-hunt/go-for",
        Bind::Hunt(HuntField::Pick),
        "",
    ),
    // Spell difficulty.
    port("spell-combat/spell-difficulty-min-buffed-skill/level-1", Bind::Engine("combat.level_1", Code::Num), "Level I is always cast, whatever its number."),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-2", Bind::Engine("combat.level_2", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-3", Bind::Engine("combat.level_3", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-4", Bind::Engine("combat.level_4", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-5", Bind::Engine("combat.level_5", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-6", Bind::Engine("combat.level_6", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-7", Bind::Engine("combat.level_7", Code::Num), ""),
    port("spell-combat/spell-difficulty-min-buffed-skill/level-8", Bind::Engine("combat.level_8", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-1", Bind::Engine("buff.level_1", Code::Num), "Level I is always cast, whatever its number."),
    port("buffing/buff-difficulty-min-buffed-skill/level-2", Bind::Engine("buff.level_2", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-3", Bind::Engine("buff.level_3", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-4", Bind::Engine("buff.level_4", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-5", Bind::Engine("buff.level_5", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-6", Bind::Engine("buff.level_6", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-7", Bind::Engine("buff.level_7", Code::Num), ""),
    port("buffing/buff-difficulty-min-buffed-skill/level-8", Bind::Engine("buff.level_8", Code::Num), ""),
    // Buffing.
    port("buffing/top/enable-buffing", Bind::Feature(BotFeature::SelfBuff), "Auto-Buff's switch."),
    port("buffing/top/buff-profiles", Bind::Open(WindowId::RynthAi), "Opens the RynthAi panel, whose Loaded files drawer picks the buff profile.").caption("Open RynthSuite"),
    port("buffing/top/rebuff-when-idle", Bind::Engine("buff.rebuff_when_idle", Code::Flag), ""),
    port("buffing/top/rebuff-with-seconds-left", Bind::Engine("buff.rebuff_minutes", Code::Seconds), WHOLE_MINUTES).range((60.0, 1800.0, 60.0)),
    port("buffing/top/also-refresh-under-seconds-left", Bind::Engine("buff.refresh_minutes", Code::Seconds), WHOLE_MINUTES).range((60.0, 3600.0, 60.0)),
    port("buffing/top/idle-margin-minutes", Bind::Engine("buff.idle_margin_minutes", Code::Num), ""),
    port("buffing/top/cast-buffs-even-when-an-item-gives-them", Bind::Engine("buff.cast_over_item_buffs", Code::Flag), ""),
    port("buffing/top/recast-dispelled-buffs-in-a-fight", Bind::Engine("buff.recast_dispelled", Code::Flag), "A buff that is only running out still waits for the fight to end, and so does a dispelled one while your health is low."),
    port("buffing/top/skip-buffs-this-character-can-t-use", Bind::Engine("buff.skip_unusable", Code::Flag), "For the built-in buff list. A custom buff profile is cast as written."),
    port("buffing/top/use-fellowship-buffs-in-a-fellowship", Bind::Engine("buff.fellowship", Code::Flag), "Off until turned on, since the buffs land on other players."),
    port("buffing/top/buffs-left-out", Bind::Press(Press::BuffsLeftOut), ""),
    port("buffing/top/buff-spell-interval-ms", Bind::Engine("buff.cast_interval_ms", Code::Num), ""),
    port("buffing/top/use-buff-items", Bind::Engine("buff.use_items", Code::Flag), "Off until turned on. Items are used only while Auto-Buff is on and out of a fight."),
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
    rynth("looting/looter/peace-before-opening", "rynth.peace_before_open", Code::Flag, ""),
    rynth("looting/looter/drain-into-mana-stones", "rynth.mana_tapping", Code::Flag, "As in RynthAi, while it is on every corpse item waits for its appraisal, which carries its mana. Pyreal takes an item to drain only from a corpse you or a fellow killed, or a chest, and never anything you have worn or wielded."),
    rynth("looting/looter/drain-mana-at-least", "rynth.mana_tap_min", Code::Num, ""),
    rynth("looting/looter/mana-stones-to-keep", "rynth.mana_stones_keep", Code::Num, ""),
    rynth("looting/looter/drain-with-macro-off", "rynth.mana_tap_macro_off", Code::Flag, "RynthAi's Mana tap with macro off. Its refill of worn gear is Pyreal's Recharge Items."),
    rynth("looting/looter/loot-items-marked-keep", "rynth.loot_like_kept", Code::Flag, ""),
    rynth_press("looting/looter/why-not-looted", Press::Word(&["loot", "why"]), ""),
    rynth_press("looting/looter/stack-now", Press::Word(&["autostack"]), ""),
    rynth_press("looting/looter/cram-now", Press::Word(&["autocram"]), ""),
    port("looting/looter/level-viii-scrolls", Bind::Press(Press::Scrolls), ""),
    rynth_press("looting/looter/use-as-chest", Press::Word(&["itemtool", "chest", "set"]), ""),
    rynth_press("looting/looter/use-as-key", Press::Word(&["itemtool", "chest", "key"]), ""),
    rynth_press("looting/looter/start-chest-looter", Press::Word(&["itemtool", "chest", "start"]), ""),
    rynth_press("looting/looter/stop-chest-looter", Press::Word(&["itemtool", "chest", "stop"]), ""),
    port("looting/top/loot-profile", Bind::Loot(LootField::Profile), "The first choice is Pyreal's Keep marks only, with no profile."),
    port("looting/top/pickup-with-macro-off", Bind::Engine("rynth.pickup_chests", Code::Flag), "Off until turned on. It only takes, by the looter's rules, from a chest you open while Looting is off."),
    port("looting/top/leave-the-chest-open", Bind::Engine("rynth.pickup_leave_open", Code::Flag), ""),
    port("looting/top/enable-looting", Bind::Feature(BotFeature::Loot), "Auto-Loot's switch."),
    rynth("looting/top/boost-loot-priority", "rynth.boost", Code::Flag, ""),
    rynth("looting/top/loot-mode", "rynth.loot_mode", Code::Words(&["profile", "rares"]), ""),
    rynth("looting/top/loot-only-rare-corpses", "rynth.only_rare_corpses", Code::Flag, ""),
    rynth("looting/top/learn-unknown-spells", "rynth.read_unknown_scrolls", Code::Flag, ""),
    rynth("looting/top/chest-relock-wait-s", "rynth.chest_relock_seconds", Code::Num, "The wait of the chest looter with keys.").range((5.0, 600.0, 5.0)),
    rynth("looting/top/stop-looting-when-pack-full", "rynth.stop_when_pack_full", Code::Flag, ""),
    rynth("looting/top/loot-items-on-ground", "rynth.ground_loot", Code::Flag, ""),
    rynth("looting/loot-by-name/names", "rynth.loot_names", Code::Text, ""),
    rynth("looting/loot-by-name/radius-yd", "rynth.loot_name_radius_yards", Code::Num, ""),
    rynth("looting/corpse-ownership/loot-from", "rynth.loot_from", Code::Words(&["my kills", "fellowship", "all corpses"]), ""),
    rynth("looting/corpse-ownership/recover-my-corpse", "rynth.own_corpse", Code::Flag, ""),
    port("looting/corpse-ownership/travel-back-to-my-corpse", Bind::Engine("safe.travel_back", Code::Flag), "On, Keep Hunting goes back for the corpse after a death. Off, it still goes back to hunt and leaves the corpse."),
    port("looting/corpse-ownership/where-is-my-corpse", Bind::Press(Press::MarkCorpse), "Sets the map's waypoint on your last corpse and opens the map.").caption("Mark on map"),
    port("looting/corpse-ownership/go-to-my-corpse", Bind::Press(Press::GoToCorpse), "Only a corpse outdoors. Navigate plans the way there and walks it once."),
    port("looting/corpse-ownership/stop-going-to-my-corpse", Bind::Press(Press::StopCorpse), ""),
    rynth_press("looting/loot-timers-ms/optimized-defaults", Press::LootTimers, "Sets the six loot timers the Rynth looter reads to RynthAi's defaults."),
    rynth("looting/loot-timers-ms/content-settle", "rynth.content_settle_ms", Code::Num, "").range((50.0, 5000.0, 25.0)),
    rynth("looting/loot-timers-ms/empty-corpse-wait", "rynth.empty_corpse_ms", Code::Num, "").range((200.0, 10000.0, 25.0)),
    rynth("looting/loot-timers-ms/assess-window", "rynth.assess_window_ms", Code::Num, "").range((100.0, 10000.0, 25.0)),
    rynth("looting/loot-timers-ms/loot-retry-timeout", "rynth.retry_timeout_ms", Code::Num, "").range((150.0, 10000.0, 100.0)),
    rynth("looting/loot-timers-ms/corpse-open-retry", "rynth.open_retry_ms", Code::Num, "").range((500.0, 60000.0, 100.0)),
    rynth("looting/loot-timers-ms/corpse-timeout", "rynth.corpse_timeout_ms", Code::Num, "").range((2000.0, 60000.0, 500.0)),
    // Inventory.
    rynth("inventory/packs/enable-autostack", "rynth.auto_stack", Code::Flag, "The looter joins part stacks."),
    rynth("inventory/packs/enable-autocram", "rynth.auto_cram", Code::Flag, ""),
    port("inventory/packs/tidy-packs-now", Bind::Press(Press::TidyNow), "Tidies the main pack: part stacks joined and the pack put in order; while loot sorting is on, items its rules name go to their side packs.").caption("Tidy"),
    port("inventory/packs/floating-huds", Bind::Press(Press::ItemCounts), "Turns on Pyreal's Item Counts and opens the inventory: right-click an item and choose to count it on screen.").caption("Item Counts"),
    rynth("inventory/aetheria/unbox-aetheria-when-idle", "rynth.unbox_aetheria", Code::Flag, ""),
    rynth_press("inventory/aetheria/unbox-aetheria-now", Press::UnboxNow, "Auto-Loot must be on."),
    port("inventory/salvage/combine-salvage-bags", Bind::Loot(LootField::CombineBags), ""),
    rynth("inventory/salvage/combine-bags-during-salvage", "rynth.combine_during_salvage", Code::Flag, ""),
    rynth("inventory/salvage/salvage-without-the-panel", "rynth.salvage_without_panel", Code::Flag, "Off: Pyreal's own salvage panel opens and each batch, one material at a time, goes through it."),
    rynth("inventory/salvage-carried/salvage-carried-items", "rynth.salvage_carried", Code::Flag, ""),
    rynth("inventory/salvage-carried/only-from-main-pack", "rynth.salvage_main_only", Code::Flag, ""),
    rynth_press("inventory/salvage-carried/list-what-would-go", Press::Word(&["autosalvage"]), ""),
    rynth_press("inventory/salvage-carried/salvage-them-now", Press::Word(&["autosalvage", "force"]), ""),
    rynth_press("inventory/salvage-carried/salvage-status", Press::Word(&["salvstate"]), ""),
    // Vendoring.
    port("vendoring/autovendor/enabled", Bind::Engine("vendor.enabled", Code::Flag), "Pyreal's profiles are in its RynthSuite folder, in <server>\\AutoVendor\\<character>, <server>\\AutoVendor, AutoVendor\\<server> and AutoVendor. A RynthAi AutoVendor folder copied there whole is read. Auto-Sell keeps its own switch and trips."),
    port("vendoring/autovendor/test-mode-only-print-what-it-would-do", Bind::Engine("vendor.test_mode", Code::Flag), "Nothing is sent while this is on: no trade, no appraisal and no think tell."),
    port("vendoring/autovendor/buy", Bind::Engine("vendor.buy", Code::Flag), ""),
    port("vendoring/autovendor/sell", Bind::Engine("vendor.sell", Code::Flag), "What Auto-Sell would never sell is never sold here either: worn, attuned, retained, tinkered, imbued, inscribed, rare, Keep-marked, trade notes, never appraised, worth nothing, packs and foci."),
    port("vendoring/autovendor/only-sell-from-main-pack", Bind::Engine("vendor.main_pack_only", Code::Flag), ""),
    port("vendoring/autovendor/show-merchant-info", Bind::Engine("vendor.merchant_info", Code::Flag), ""),
    port("vendoring/autovendor/think-when-finished", Bind::Engine("vendor.think", Code::Flag), ""),
    port("vendoring/ub-vendor-open/tries", Bind::Engine("vendor.tries", Code::Num), "How many times /ub vendor open uses a vendor that has not opened."),
    port("vendoring/ub-vendor-open/time-between-tries-ms", Bind::Engine("vendor.tries_ms", Code::Num), "How long /ub vendor open waits between tries."),
    // Diagnostics.
    port("diagnostics/logging-debugging/log-folder", Bind::Press(Press::LogFolder), "Opens the folder of the automation logs, one file for each character."),
    // AutoTrade.
    port("vendoring/autotrade/enabled", Bind::Engine("trade.enabled", Code::Flag), ""),
    port("vendoring/autotrade/test-mode-only-print-what-it-would-add", Bind::Engine("trade.test_mode", Code::Flag), ""),
    port("vendoring/autotrade/only-trade-from-main-pack", Bind::Engine("trade.only_main_pack", Code::Flag), ""),
    port("vendoring/autotrade/auto-accept-after-adding", Bind::Engine("trade.auto_accept", Code::Flag), ""),
    port("vendoring/autotrade/think-when-finished", Bind::Engine("trade.think", Code::Flag), ""),
    port("vendoring/autotrade/auto-accept-trades-from", Bind::Engine("trade.accept_from", Code::Text), ""),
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
    // General.
    gap(
        "general/server-features/",
        "Vaulted dungeons",
        "Pyreal has no vaulted dungeon feature.",
    ),
    // Recharge.
    // Combat.
    gap(
        "combat/line-of-sight/los-debug-log",
        "Line of sight log",
        "Pyreal writes no log of its lines of sight.",
    ),
    gap(
        "combat/hitting-the-environment/",
        "Environment hits",
        "Pyreal has no response of its own to missiles or spells hitting the environment.",
    ),
    // Looting.
    gap(
        "looting/top/jump",
        "Jump when looting",
        "The looter doesn't jump when looting. The walk to a corpse takes its place.",
    ),
    gap(
        "looting/top/loot-nearby-chests",
        "Chest looting",
        "The looter loots a chest you open yourself. It doesn't go and open nearby ones.",
    ),
    // Inventory.
    gap(
        "inventory/giving-and-trading/",
        "Give interval",
        "Pyreal has no give interval to set.",
    ),
    // Diagnostics.
    gap(
        "diagnostics/logging-debugging/debug-to-chat",
        "Logging options",
        "Pyreal has no switch to print debug lines to chat.",
    ),
    gap(
        "diagnostics/trace-per-category/",
        "Trace categories",
        "Pyreal has no trace levels for each category.",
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
