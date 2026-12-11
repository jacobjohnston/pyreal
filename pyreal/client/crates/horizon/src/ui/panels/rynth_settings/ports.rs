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
    /// Which of Auto-Loot's two looters the row is for.
    pub looter: Looter,
}

/// Which of Auto-Loot's two looters, Pyreal's or the Rynth looter, a row is for.
#[derive(Debug, Clone, Copy)]
pub enum Looter {
    /// Either, or the row is nothing to do with looting.
    Either,
    /// The row's bind is Pyreal's looter's; while the Rynth looter is picked it is this setting
    /// instead, with its range (for a number) and its note.
    Instead {
        key: &'static str,
        code: Code,
        range: Option<(f64, f64, f64)>,
        note: &'static str,
    },
    /// Pyreal's looter's alone: held while the Rynth looter is picked, saying this.
    Pyreal(&'static str),
    /// The Rynth looter's alone: held while Pyreal's is picked.
    Rynth,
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

    /// While the Rynth looter is picked the row is its setting `key`.
    const fn rynth(mut self, key: &'static str, code: Code, note: &'static str) -> Self {
        self.looter = Looter::Instead {
            key,
            code,
            range: None,
            note,
        };
        self
    }

    /// [`Self::rynth`] for a number with a range of its own.
    const fn rynth_number(
        mut self,
        key: &'static str,
        range: (f64, f64, f64),
        note: &'static str,
    ) -> Self {
        self.looter = Looter::Instead {
            key,
            code: Code::Num,
            range: Some(range),
            note,
        };
        self
    }

    const fn pyreal_only(mut self, why: &'static str) -> Self {
        self.looter = Looter::Pyreal(why);
        self
    }
}

/// A row of the Rynth looter's alone, over its setting `key`.
const fn rynth(id: &'static str, key: &'static str, code: Code, note: &'static str) -> Port {
    let mut p = port(id, Bind::Engine(key, code), note);
    p.looter = Looter::Rynth;
    p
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
        looter: Looter::Either,
    }
}

/// A button of the Rynth looter's alone.
const fn rynth_press(id: &'static str, press: Press, note: &'static str) -> Port {
    let mut p = port(id, Bind::Press(press), note);
    p.looter = Looter::Rynth;
    p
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
    port("interface/window-layout/bring-windows-back", Bind::Press(Press::DockAll), "Docks every popped-out panel back into the game window."),
    // Game Client.
    port("game-client/performance/video-patch", Bind::Client(Client::LowPower), "Pyreal's Low-Power Mode in the background, kept for this character: a small card stands in for the world only while Auto-Buff or Keep Hunting While I Am Away runs.").greyed(LOW_POWER_OUT),
    // General.
    port("general/starting-up/patrol-on-login", Bind::Hunt(HuntField::OnLogin), "One switch with Hunt On Login in Pyreal: ticking either ticks both. In a dungeon the hunt patrols its rooms."),
    port("general/starting-up/hunt-on-login", Bind::Hunt(HuntField::OnLogin), "Where to Hunt's On Login: an area hunt with Auto-Combat starts at login."),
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
    port("recharge/kits-potions/use-potions", Bind::Engine("heal.use_potions", Code::Flag), "Off, Auto-Heal drinks no potion for any vital."),
    port("recharge/kits-potions/kit-min-success", Bind::Engine("heal.min_chance", Code::Num), "Pyreal's number is for every way of healing but stamina kits: a way surer than this later in the order is used before one under it, and the surest when none reaches it. Pyreal starts at 50."),
    port("recharge/kits-potions/use-kits-in-magic-mode", Bind::Engine("heal.kits_in_magic", Code::Flag), ""),
    port("recharge/kits-potions/stamina-kit-min-success", Bind::Engine("heal.stamina_kit_min_chance", Code::Num), "A stamina kit under this gives way to a surer way later in the order, and the surest is used when none reaches it."),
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
    // Ranges.
    pinned("ranges/standard-ranges-yards/monster-range", Setting::MonsterRange, COMBAT_METRES),
    pinned("ranges/standard-ranges-yards/ring-range", Setting::RingRange, COMBAT_METRES),
    port("ranges/standard-ranges-yards/disengage-range", Bind::Engine("combat.disengage", Code::Num), COMBAT_METRES),
    pinned("ranges/corpse-acquisition-yards/corpse-max-yd", Setting::CorpseRange, METRES).rynth_number("rynth.range_max_yards", (1.0, 60.0, 0.5), "The Rynth looter keeps yards, as RynthAi does."),
    port("ranges/corpse-acquisition-yards/corpse-min-yd", Bind::Engine("loot.walk_within", Code::Yards), "Auto-Loot walks up to a corpse until it is this near, and never stops farther off than the corpse opens from. Kept in metres, half a metre at the least.").range((0.55, 20.0, 0.5)).rynth_number("rynth.range_min_yards", (0.5, 20.0, 0.5), "How near the Rynth looter walks to a corpse, never farther than Corpse Max."),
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
        "navigation/dungeon-patrol/avoid-lava-acid-floors",
        Bind::Engine("hunt.avoid_floors", Code::Flag),
        "The floor pictures are listed in HazardTextures.txt in Pyreal's RynthSuite folder, as RynthAi lists them. /ra hazard learnhere adds one.",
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
        "Numbers at first. Names give the kind of thing done at a point, such as portal or jump.",
    ),
    port(
        "navigation/nav-marker-display/guide-line",
        Bind::Client(Client::Mark(MarkField::Guide)),
        "Off at first. Pyreal draws it as a trail like the one between the route's points, to the next point however far it is when both ends are outdoors, laid on the land there.",
    ),
    port(
        "navigation/nav-marker-display/show-terrain-passability",
        Bind::Client(Client::Land(LandField::Terrain)),
        "Steep ground in red and water that stops a character in blue, judged on the original land as the server judges it. It starts off in Pyreal.",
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
    // Pyreal's own looter section.
    port("looting/looter/looter", Bind::Loot(LootField::Looter), "Pyreal's is the usual one."),
    rynth("looting/looter/peace-before-opening", "rynth.peace_before_open", Code::Flag, ""),
    rynth("looting/looter/drain-into-mana-stones", "rynth.mana_tapping", Code::Flag, "As in RynthAi, while it is on every corpse item waits for its appraisal, which carries its mana. Pyreal takes an item to drain only from a corpse you or a fellow killed, or a chest, and never anything you have worn or wielded."),
    rynth("looting/looter/drain-mana-at-least", "rynth.mana_tap_min", Code::Num, ""),
    rynth("looting/looter/mana-stones-to-keep", "rynth.mana_stones_keep", Code::Num, ""),
    rynth_press("looting/looter/why-not-looted", Press::Word(&["loot", "why"]), ""),
    rynth_press("looting/looter/stack-now", Press::Word(&["autostack"]), ""),
    rynth_press("looting/looter/cram-now", Press::Word(&["autocram"]), ""),
    port("looting/looter/level-viii-scrolls", Bind::Press(Press::Scrolls), "Works with either looter."),
    rynth_press("looting/looter/use-as-chest", Press::Word(&["itemtool", "chest", "set"]), ""),
    rynth_press("looting/looter/use-as-key", Press::Word(&["itemtool", "chest", "key"]), ""),
    rynth_press("looting/looter/start-chest-looter", Press::Word(&["itemtool", "chest", "start"]), ""),
    rynth_press("looting/looter/stop-chest-looter", Press::Word(&["itemtool", "chest", "stop"]), ""),
    port("looting/top/loot-profile", Bind::Loot(LootField::Profile), "The first choice is Pyreal's Keep marks only, with no profile. Both looters use it."),
    port("looting/top/pickup-with-macro-off", Bind::Engine("rynth.pickup_chests", Code::Flag), "Off until turned on. It only takes, by the Rynth looter's rules and with either looter picked, from a chest you open while Looting is off."),
    port("looting/top/leave-the-chest-open", Bind::Engine("rynth.pickup_leave_open", Code::Flag), ""),
    port("looting/top/enable-looting", Bind::Feature(BotFeature::Loot), "Auto-Loot's switch, for whichever looter is picked under Looter."),
    port("looting/top/boost-loot-priority", Bind::Engine("loot.boost", Code::Flag), "").rynth("rynth.boost", Code::Flag, ""),
    port("looting/top/loot-mode", Bind::Engine("loot.mode", Code::Words(&["profile", "rares"])), "Pyreal's looter takes only rares, and no mana stones. It opens no chest in that mode.").rynth("rynth.loot_mode", Code::Words(&["profile", "rares"]), ""),
    rynth("looting/top/loot-only-rare-corpses", "rynth.only_rare_corpses", Code::Flag, ""),
    port("looting/top/learn-unknown-spells", Bind::Engine("loot.learn_spells", Code::Flag), "").rynth("rynth.read_unknown_scrolls", Code::Flag, ""),
    port("looting/top/loot-nearby-chests", Bind::Loot(LootField::Chests), "Auto-Loot's Open and loot chests too.").pyreal_only("The Rynth looter loots a chest you open yourself. It doesn't go and open nearby ones."),
    port("looting/top/chest-relock-wait-s", Bind::Engine("loot.chest_reset_seconds", Code::Num), "How long before a chest already looted is opened again.").rynth_number("rynth.chest_relock_seconds", (5.0, 600.0, 5.0), "The wait of the chest looter with keys, on Auto-Loot's row."),
    rynth("looting/top/stop-looting-when-pack-full", "rynth.stop_when_pack_full", Code::Flag, ""),
    rynth("looting/top/loot-items-on-ground", "rynth.ground_loot", Code::Flag, ""),
    rynth("looting/loot-by-name/names", "rynth.loot_names", Code::Text, ""),
    rynth("looting/loot-by-name/radius-yd", "rynth.loot_name_radius_yards", Code::Num, ""),
    port("looting/corpse-ownership/loot-from", Bind::Engine("loot.from", Code::Words(&["mine", "fellows", "all"])), "").rynth("rynth.loot_from", Code::Words(&["my kills", "fellowship", "all corpses"]), ""),
    port("looting/corpse-ownership/recover-my-corpse", Bind::Engine("loot.own_corpse", Code::Flag), "").rynth("rynth.own_corpse", Code::Flag, ""),
    port("looting/corpse-ownership/travel-back-to-my-corpse", Bind::Engine("safe.travel_back", Code::Flag), "On, Keep Hunting goes back for the corpse after a death. Off, it still goes back to hunt and leaves the corpse."),
    port("looting/corpse-ownership/where-is-my-corpse", Bind::Press(Press::MarkCorpse), "Sets the map's waypoint on your last corpse and opens the map.").caption("Mark on map"),
    port("looting/corpse-ownership/go-to-my-corpse", Bind::Press(Press::GoToCorpse), "Only a corpse outdoors. Navigate plans the way there and walks it once."),
    port("looting/corpse-ownership/stop-going-to-my-corpse", Bind::Press(Press::StopCorpse), ""),
    rynth_press("looting/loot-timers-ms/optimized-defaults", Press::LootTimers, "Sets the six loot timers the Rynth looter reads to RynthAi's defaults."),
    rynth("looting/loot-timers-ms/content-settle", "rynth.content_settle_ms", Code::Num, "").range((50.0, 5000.0, 25.0)),
    port("looting/loot-timers-ms/empty-corpse-wait", Bind::Engine("loot.empty_wait_ms", Code::Num), "How long Auto-Loot waits for an opened corpse to show what it holds.").range((500.0, 10000.0, 100.0)).rynth_number("rynth.empty_corpse_ms", (200.0, 10000.0, 25.0), ""),
    port("looting/loot-timers-ms/assess-window", Bind::Engine("loot.assess_wait_ms", Code::Num), "How long Auto-Loot waits for an item's appraisal.").range((500.0, 10000.0, 100.0)).rynth_number("rynth.assess_window_ms", (100.0, 10000.0, 25.0), ""),
    rynth("looting/loot-timers-ms/loot-retry-timeout", "rynth.retry_timeout_ms", Code::Num, "").range((150.0, 10000.0, 100.0)),
    port("looting/loot-timers-ms/corpse-open-retry", Bind::Engine("loot.open_retry_ms", Code::Num), "How long before a corpse that would not open is tried again.").range((1000.0, 60000.0, 1000.0)).rynth_number("rynth.open_retry_ms", (500.0, 60000.0, 100.0), ""),
    rynth("looting/loot-timers-ms/corpse-timeout", "rynth.corpse_timeout_ms", Code::Num, "").range((2000.0, 60000.0, 500.0)),
    // Inventory.
    port("inventory/packs/enable-autostack", Bind::Engine("loot.tidy", Code::Flag), "Auto-Loot's tidy: after looting it joins part stacks in the main pack and puts the pack in order.").rynth("rynth.auto_stack", Code::Flag, "The Rynth looter joins part stacks."),
    rynth("inventory/packs/enable-autocram", "rynth.auto_cram", Code::Flag, ""),
    port("inventory/packs/tidy-packs-now", Bind::Press(Press::TidyNow), "Tidies the main pack: part stacks joined and the pack put in order; while loot sorting is on, items its rules name go to their side packs.").caption("Tidy"),
    port("inventory/packs/floating-huds", Bind::Press(Press::ItemCounts), "Turns on Pyreal's Item Counts and opens the inventory: right-click an item and choose to count it on screen.").caption("Item Counts"),
    rynth("inventory/aetheria/unbox-aetheria-when-idle", "rynth.unbox_aetheria", Code::Flag, ""),
    rynth_press("inventory/aetheria/unbox-aetheria-now", Press::UnboxNow, "Auto-Loot must be on."),
    port("inventory/salvage/combine-salvage-bags", Bind::Loot(LootField::CombineBags), "Auto-Loot's Combine salvage bags of one material.").rynth("rynth.combine_salvage", Code::Flag, ""),
    rynth("inventory/salvage/combine-bags-during-salvage", "rynth.combine_during_salvage", Code::Flag, ""),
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
    gap(
        "interface/look/",
        "Saved color schemes",
        "Pyreal keeps one set of colors of your own, under Custom. It has no saved schemes to name or delete.",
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
        "recharge/kits-potions/peace-mode-for-kits",
        "Kit modes",
        "Auto-Heal has no switch to go to peace mode for a kit.",
    ),
    // Combat.
    gap(
        "combat/weapon-swaps/",
        "Weapon swap options",
        "Pyreal has no preference for dual wielding; Off-hand Default says what the other hand holds.",
    ),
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
        "Dispels and mana charges",
        "RynthAi saves this and its engine never acts on it, so there is nothing to port.",
    ),
    // Ranges.
    gap(
        "ranges/standard-ranges-yards/",
        "Approach range",
        "Pyreal has no approach range (RynthAi's own engine leaves it unread).",
    ),
    // Navigation.
    gap(
        "navigation/nav-marker-display/route-overlay",
        "Route overlay",
        "Pyreal always marks the route on the ground and shows it on the Navigation card.",
    ),
    gap(
        "navigation/nav-marker-display/height-offset",
        "Marker height",
        "Pyreal paints its marks onto the ground itself, so they have no height to set.",
    ),
    gap(
        "navigation/nav-marker-display/slope-sink",
        "Marker height on slopes",
        "Pyreal paints its marks onto the ground itself, so a slope needs no correction.",
    ),
    gap(
        "navigation/tier-2-tuning/",
        "Tier 2 movement",
        "Pyreal has no second movement tier (RynthAi's engine leaves these unread).",
    ),
    // Buffing.
    // Looting.
    gap(
        "looting/top/jump",
        "Jump when looting",
        "Neither looter jumps when looting. The walk to a corpse takes its place.",
    ),
    gap(
        "looting/loot-timers-ms/",
        "Loot timers",
        "Neither looter has this delay. Each pickup waits for the server's answer.",
    ),
    // Inventory.
    gap(
        "inventory/ac-s-own-bags/",
        "AC's own bags",
        "Pyreal has no retail bags to switch to.",
    ),
    gap(
        "inventory/salvage/",
        "Salvage options",
        "Pyreal sends the salvage request itself and never opens a salvage panel, so there is nothing to switch.",
    ),
    gap(
        "inventory/salvage-timers-ms-first-fast/",
        "Salvage timers",
        "These time the clicks in RynthAi's salvage panel. Pyreal opens no panel and waits for the server's answer.",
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
