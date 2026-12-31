//! Every named setting: writing it changes what is in force, and a character who comes back finds
//! it as it was left.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use pyreal_automation::Shape;
use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};

use super::KNOBS;
use crate::automation::away::AfterDeath;
use crate::automation::files::named::{Act, Kind};
use crate::automation::{Native, RangeChange};

/// A folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-knobs-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    fn login(&self) -> Native {
        Native::open(Some(&self.0), "Thistledown", "Mira")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A value to write for every setting that is not a yes or no, none of them what it starts as.
const VALUES: &[(&str, &str)] = &[
    ("rynth.loot_from", "all corpses"),
    ("rynth.loot_mode", "rares"),
    ("rynth.range_max_yards", "23.5"),
    ("rynth.range_min_yards", "3.5"),
    ("rynth.open_retry_ms", "1700"),
    ("rynth.corpse_timeout_ms", "15000"),
    ("rynth.empty_corpse_ms", "450"),
    ("rynth.content_settle_ms", "150"),
    ("rynth.assess_window_ms", "600"),
    ("rynth.retry_timeout_ms", "1300"),
    ("rynth.loot_names", "Unearthed Cache | *Doubloon*"),
    ("rynth.loot_name_radius_yards", "45"),
    ("rynth.chest_relock_seconds", "90"),
    ("rynth.mana_tap_min", "3100"),
    ("rynth.mana_stones_keep", "9"),
    ("combat.melee_power", "37"),
    ("combat.melee_height", "low"),
    ("combat.missile_power", "63"),
    ("combat.missile_height", "low"),
    ("combat.dirty_order", "low,high"),
    ("combat.dirty_then", "low"),
    ("combat.varied_min", "23"),
    ("combat.varied_max", "77"),
    ("combat.ranking", "attacker"),
    ("combat.tries", "7"),
    ("combat.unreached_seconds", "45"),
    ("combat.attack_settle_ms", "1700"),
    ("combat.spell_delay_ms", "900"),
    ("buff.cast_interval_ms", "650"),
    ("buff.stuck_cast_break_ms", "6500"),
    ("combat.give_up_seconds", "95"),
    ("combat.swap_gain_percent", "35"),
    ("combat.swaps_per_minute", "9"),
    ("combat.keep_weapon_under_percent", "15"),
    ("combat.off_hand", "shield"),
    ("combat.bow_speed", "31.5"),
    ("combat.crossbow_speed", "33"),
    ("combat.thrown_speed", "27"),
    ("combat.arc_speed", "21"),
    ("combat.arrow_arc_height", "1.5"),
    ("combat.arrow_arc_length", "35"),
    ("combat.spell_arc_height", "0.8"),
    ("combat.spell_arc_length", "45"),
    ("combat.kite_metres", "14"),
    ("combat.pet_monsters", "4"),
    ("combat.pet_refill_at", "5"),
    ("buff.make_rations_below", "12"),
    ("combat.pet_range", "33"),
    ("combat.disengage", "44"),
    ("combat.ring_targets", "6"),
    ("combat.blast_targets", "5"),
    ("combat.wall_range", "17"),
    ("combat.wall_targets", "6"),
    ("heal.min_chance", "73"),
    ("heal.stamina_kit_min_chance", "45"),
    ("heal.others_range", "35"),
    ("heal.infuse_own_mana_above", "60"),
    ("heal.health_others_to", "90"),
    ("heal.stamina_others_to", "80"),
    ("heal.mana_others_to", "70"),
    ("combat.switch_wait_ms", "1200"),
    ("safe.leave_on_death", "logout"),
    ("safe.stop_after_deaths", "5"),
    ("safe.stop_after_hours", "9"),
    ("recall.after_death", "spell"),
    ("recall.spell", "157"),
    ("recall.item", "Lugian Orb"),
    ("recall.low_tapers", "17"),
    ("trade.accept_from", "Mule One;Mule .*"),
    ("recall.low_scarabs", "9"),
    ("recall.encumbered_at", "150"),
    ("recall.after_encumbered", "2647"),
    ("recall.low_kits", "7"),
    ("recall.after_low_kits", "lifestone"),
    ("recall.low_ammo", "120"),
    ("recall.after_low_ammo", "48"),
    ("recall.vitae_at", "15"),
    ("recall.after_vitae", "1635"),
    ("recall.after_route_end", "2645"),
    ("recall.after_no_components", "lifestone"),
    ("recall.after_low_components", "none"),
    ("recall.after_pack_full", "2647"),
    ("recall.after_other_stops", "lifestone"),
    ("hunt.coverage", "sweep"),
    ("hunt.wall_metres", "1.5"),
    ("hunt.use_names", "Crystal, Lever"),
    ("hunt.use_reach", "7.5"),
    ("hunt.camp_empty", "12"),
    ("hunt.camp_fight", "18"),
    ("hunt.camp_loot", "9"),
    ("combat.approach", "6"),
    ("routes.portal_pause_ms", "2500"),
    ("routes.breadcrumb_spacing", "4.5"),
    ("routes.breadcrumbs_most", "600"),
    ("buff.rebuff_minutes", "7"),
    ("buff.refresh_minutes", "11"),
    ("buff.idle_margin_minutes", "3"),
    ("combat.level_1", "51"),
    ("combat.level_2", "91"),
    ("combat.level_3", "131"),
    ("combat.level_4", "171"),
    ("combat.level_5", "211"),
    ("combat.level_6", "251"),
    ("combat.level_7", "291"),
    ("combat.level_8", "331"),
    ("buff.level_1", "53"),
    ("buff.level_2", "93"),
    ("buff.level_3", "133"),
    ("buff.level_4", "173"),
    ("buff.level_5", "213"),
    ("buff.level_6", "253"),
    ("buff.level_7", "293"),
    ("buff.level_8", "333"),
    ("combat.ammo_kind", "Deadly Prismatic"),
    ("combat.make_ammo_below", "250"),
    ("combat.make_ammo_up_to", "750"),
    ("vendor.tries", "7"),
    ("vendor.tries_ms", "2000"),
    ("trade.give_interval_ms", "400"),
    ("diag.trace", "Combat=1,Doors=2"),
    ("combat.env_missile", "closer"),
    ("combat.env_magic", "new_target"),
    ("combat.env_hits", "4"),
    ("combat.env_window", "40"),
    ("combat.env_step", "8"),
    ("combat.env_closest", "5"),
    ("combat.env_skip", "60"),
    ("buffbot.max_queue", "7"),
    ("buffbot.range", "35"),
    ("buffbot.keyword", "bb please"),
    ("buffbot.allow", "Mule One, Friend Name"),
    ("buffbot.buffs", "Strength Self, Armor Self"),
];

fn all(n: &Native) -> BTreeMap<&'static str, String> {
    n.knobs().into_iter().collect()
}

/// What to write to `key` when it holds `now`.
fn other(key: &str, now: &str) -> String {
    if let Some((_, v)) = VALUES.iter().find(|(k, _)| *k == key) {
        return (*v).to_owned();
    }
    match now {
        "yes" => "no".to_owned(),
        "no" => "yes".to_owned(),
        _ => panic!("{key} holds {now:?} and has no value to write in VALUES"),
    }
}

/// Bolts are the shape cast when none is on, so another is on before they are turned off.
fn before_writing(n: &mut Native, key: &str) {
    if key == "shape.bolt" {
        n.set_knob("shape.arc", "yes").expect("taken");
    }
}

/// The settings that may change along with `key`, because Pyreal keeps them together.
fn with(key: &str) -> &'static [&'static str] {
    match key {
        "combat.missile_power" => &["combat.missile_auto"],
        // A shot's percent reads as the swing's while the shot's power is automatic.
        "combat.melee_power" => &["combat.missile_power"],
        "combat.varied_min" => &["combat.varied_max"],
        "combat.varied_max" => &["combat.varied_min"],
        "safe.leave_on_death" => &["safe.travel_back"],
        "safe.travel_back" => &["safe.leave_on_death"],
        "recall.after_death" => &["recall.spell", "recall.item"],
        "recall.spell" => &["recall.after_death", "recall.item"],
        "recall.item" => &["recall.after_death", "recall.spell"],
        "buff.rebuff_when_idle" => &["buff.idle_margin_minutes"],
        "buff.idle_margin_minutes" => &["buff.rebuff_when_idle"],
        _ => &[],
    }
}

#[test]
fn every_setting_has_one_name_and_a_value_to_write() {
    let names: BTreeSet<&str> = KNOBS.iter().map(|k| k.key).collect();
    assert_eq!(names.len(), KNOBS.len(), "a name is listed twice");
    for (key, _) in VALUES {
        assert!(names.contains(key), "{key} is no setting");
    }
}

#[test]
fn a_setting_written_is_in_force_and_found_again_at_the_next_login() {
    for k in KNOBS {
        let s = Scratch::new();
        let mut n = s.login();
        before_writing(&mut n, k.key);
        let before = all(&n);
        let value = other(k.key, &before[k.key]);
        assert_ne!(before[k.key], value, "{} would not change", k.key);
        let serial = n.settings_serial();
        n.set_knob(k.key, &value)
            .unwrap_or_else(|e| panic!("{}: {e}", k.key));
        assert_ne!(n.settings_serial(), serial, "{}", k.key);

        let after = all(&n);
        assert_eq!(after[k.key], value, "{} in force", k.key);
        for (key, was) in &before {
            if *key != k.key && !with(k.key).contains(key) {
                assert_eq!(&after[key], was, "{} also changed {key}", k.key);
            }
        }

        drop(n);
        let again = s.login();
        assert_eq!(all(&again), after, "{} after a new login", k.key);
    }
}

#[test]
fn every_setting_comes_back_with_the_settings_profile_it_was_saved_in() {
    let s = Scratch::new();
    let mut n = s.login();
    let act = |n: &mut Native, act: Act| {
        let done = n
            .named(Kind::Profile, act, None)
            .unwrap_or_else(|e| panic!("{e}"));
        if done.reload {
            *n = s.login();
        }
    };
    let save = |name: &str| Act::SaveAs {
        name: name.into(),
        replace: false,
    };
    act(&mut n, save("Plain"));
    let plain = all(&n);
    act(&mut n, save("Mine"));
    for k in KNOBS {
        let value = other(k.key, &plain[k.key]);
        n.set_knob(k.key, &value).expect("taken");
    }
    let mine = all(&n);
    let differ = |now: &BTreeMap<&'static str, String>, was: &BTreeMap<&'static str, String>| {
        now.iter()
            .filter(|(k, v)| was[*k] != **v)
            .map(|(k, v)| format!("{k}: {v}, was {}", was[k]))
            .collect::<Vec<_>>()
    };
    act(&mut n, Act::Choose("Plain".into()));
    assert_eq!(differ(&all(&n), &plain), Vec::<String>::new());
    act(&mut n, Act::Choose("Mine".into()));
    assert_eq!(differ(&all(&n), &mine), Vec::<String>::new());
    drop(n);
    assert_eq!(differ(&all(&s.login()), &mine), Vec::<String>::new());
}

#[test]
fn a_setting_is_in_force_with_no_settings_folder() {
    for k in KNOBS {
        let mut n = Native::open(None, "Thistledown", "Mira");
        before_writing(&mut n, k.key);
        let value = other(k.key, &all(&n)[k.key]);
        n.set_knob(k.key, &value)
            .unwrap_or_else(|e| panic!("{}: {e}", k.key));
        assert_eq!(all(&n)[k.key], value, "{}", k.key);
    }
}

#[test]
fn what_is_read_is_what_other_windows_set() {
    let s = Scratch::new();
    let mut n = s.login();
    n.set_heal("use_potions", "no").expect("set");
    let mut safe = n.knob_settings().safe;
    safe.escape_hazards = false;
    n.set_stay_safe(safe);
    let read = all(&n);
    assert_eq!(read["heal.use_potions"], "no");
    assert_eq!(read["safe.escape_hazards"], "no");
}

#[test]
fn a_value_out_of_range_is_brought_into_it_and_a_wrong_one_is_refused() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    for (key, written, held) in [
        ("combat.tries", "500", "20"),
        ("combat.tries", "0", "1"),
        ("combat.give_up_seconds", "3", "10"),
        ("combat.give_up_seconds", "0", "0"),
        ("combat.bow_speed", "900", "80"),
        ("heal.min_chance", "250", "100"),
        ("heal.stamina_kit_min_chance", "250", "100"),
        ("heal.others_range", "500", "200"),
        ("heal.others_range", "0", "1"),
        ("combat.switch_wait_ms", "9000", "3000"),
        ("combat.melee_power", "49.6", "50"),
        // The most is 4 m since the floor map (2026-12-14); it was 2 m.
        ("hunt.wall_metres", "9", "4"),
        ("hunt.wall_metres", "0.1", "0.5"),
        // Use When Passing's names are trimmed, and its reach kept to 1 to 20 yards.
        ("hunt.use_names", " Crystal ,, switch ", "Crystal, switch"),
        ("hunt.use_reach", "50", "20"),
        ("hunt.use_reach", "0", "1"),
        ("hunt.camp_empty", "0", "3"),
        ("hunt.camp_fight", "90", "60"),
        ("hunt.camp_loot", "0", "1"),
    ] {
        n.set_knob(key, written).expect("taken");
        assert_eq!(all(&n)[key], held, "{key} {written}");
    }
    let before = all(&n);
    for (key, value) in [
        ("combat.tries", "many"),
        ("combat.sight", "perhaps"),
        ("combat.ranking", "furthest"),
        ("combat.melee_height", "knee"),
        ("safe.leave_on_death", "quit"),
        ("recall.after_death", "walk"),
        ("hunt.coverage", "spiral"),
    ] {
        assert!(n.set_knob(key, value).is_err(), "{key} took {value}");
    }
    assert!(n.set_knob("combat.no_such", "yes").is_err());
    assert_eq!(all(&n), before);
}

#[test]
fn a_world_that_refuses_a_feature_refuses_its_settings() {
    let s = Scratch::new();
    let mut n = s.login();
    let mut policy = WorldPolicy {
        published: true,
        ..WorldPolicy::default()
    };
    for f in [
        BotFeature::Vitals,
        BotFeature::SelfBuff,
        BotFeature::Loot,
        BotFeature::VendorTrip,
        BotFeature::Macros,
    ] {
        policy.bots.rules.insert(f.key().to_owned(), BotRule::Deny);
    }
    n.world.policy = policy;
    n.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(0));
    let before = all(&n);
    let mut refused = 0;
    for k in KNOBS.iter().filter(|k| k.group.gate().is_some()) {
        let value = other(k.key, &before[k.key]);
        assert!(n.set_knob(k.key, &value).is_err(), "{}", k.key);
        refused += 1;
    }
    assert!(refused > 20);
    assert_eq!(all(&n), before);
}

#[test]
fn units_are_the_ones_the_names_say() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    for (key, value) in [
        ("combat.keep_weapon_under_percent", "15"),
        ("combat.unreached_seconds", "45"),
        ("combat.attack_settle_ms", "1700"),
        ("buff.rebuff_minutes", "7"),
        ("buff.idle_margin_minutes", "3"),
        ("buff.refresh_minutes", "11"),
    ] {
        n.set_knob(key, value).expect("set");
    }
    let s = n.knob_settings();
    assert!((s.combat.keep_weapon_under - 0.15).abs() < 1e-6);
    assert_eq!(s.combat.leave_unreached, Duration::from_secs(45));
    assert_eq!(s.combat.attack_settle, Duration::from_millis(1700));
    assert_eq!(s.buff.rebuff_before, Duration::from_secs(7 * 60));
    assert_eq!(s.buff.idle_top_up, Duration::from_secs(10 * 60));
    assert_eq!(s.buff.refresh_under, Duration::from_secs(11 * 60));
}

#[test]
fn the_idle_margin_is_kept_while_rebuff_when_idle_is_off() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    let margin = |n: &Native| {
        let s = n.knob_settings().buff;
        s.idle_top_up.saturating_sub(s.rebuff_before).as_secs() / 60
    };
    // A new character's, as the tooltip says.
    assert_eq!(margin(&n), 10);
    for set in [None, Some("4")] {
        if let Some(v) = set {
            n.set_knob("buff.idle_margin_minutes", v).expect("set");
        }
        let was = margin(&n);
        n.set_knob("buff.rebuff_when_idle", "no").expect("off");
        assert!(n.knob_settings().buff.idle_top_up.is_zero());
        n.set_knob("buff.rebuff_when_idle", "yes").expect("on");
        assert_eq!(margin(&n), was);
    }
    // A meta turns it on too where the character's file has it off.
    n.set_knob("buff.rebuff_when_idle", "no").expect("off");
    n.meta_setting("idlebufftopoff", "true").expect("on");
    assert_eq!(margin(&n), 4);
}

#[test]
fn the_flight_speeds_start_as_the_games() {
    use pyreal_client_runtime::flight::{
        ARC_SPELL_SPEED, BOW_SPEED, CLEARANCE, CROSSBOW_SPEED, THROWN_SPEED,
    };
    let sight = pyreal_automation::CombatSettings::default().sight;
    for (set, game) in [
        (sight.bow, BOW_SPEED),
        (sight.crossbow, CROSSBOW_SPEED),
        (sight.thrown, THROWN_SPEED),
        (sight.arc_spell, ARC_SPELL_SPEED),
        (sight.arrow_height, CLEARANCE),
        (sight.spell_height, 0.0),
        (sight.arrow_length, 0.0),
        (sight.spell_length, 0.0),
    ] {
        assert!((set - game).abs() < f32::EPSILON, "{set} {game}");
    }
}

#[test]
fn a_buff_level_is_the_heals_level_too_and_is_found_again_at_the_next_login() {
    let dir = Scratch::new();
    let mut n = dir.login();
    assert_eq!(all(&n)["buff.level_7"], "335");
    assert_eq!(all(&n)["combat.level_8"], "435");
    n.set_knob("buff.level_7", "310").expect("taken");
    n.set_knob("combat.level_8", "400").expect("taken");
    assert_eq!(n.in_force.heal.levels.of(7), 310);
    let n = dir.login();
    assert_eq!(all(&n)["buff.level_7"], "310");
    assert_eq!(all(&n)["combat.level_8"], "400");
    assert_eq!(all(&n)["combat.level_7"], "335");
    assert_eq!(n.in_force.heal.levels.of(7), 310);
}

#[test]
fn leave_game_on_death_exit_logs_out_and_closes_the_game() {
    let s = Scratch::new();
    let mut n = s.login();
    n.set_knob("safe.leave_on_death", "exit").expect("taken");
    assert_eq!(all(&n)["safe.leave_on_death"], "exit");
    let safe = n.away_host.stay_safe;
    assert!(safe.close_game && safe.log_out_minutes >= 1);
    assert_eq!(safe.after_death, AfterDeath::Stop);
    assert_eq!(safe.then_line(), "Closes the game a minute after it stops.");
    n.set_knob("safe.leave_on_death", "logout").expect("taken");
    assert_eq!(all(&n)["safe.leave_on_death"], "logout");
    assert!(!n.away_host.stay_safe.close_game);
    n.set_knob("safe.leave_on_death", "exit").expect("taken");
    n.set_knob("safe.leave_on_death", "off").expect("taken");
    assert_eq!(all(&n)["safe.leave_on_death"], "off");
    assert!(!n.away_host.stay_safe.close_game);
}

#[test]
fn going_back_to_the_corpse_ends_leaving_the_game() {
    let s = Scratch::new();
    let mut n = s.login();
    n.set_knob("safe.leave_on_death", "exit").expect("taken");
    n.set_knob("safe.travel_back", "yes").expect("taken");
    assert_eq!(all(&n)["safe.leave_on_death"], "off");
    let safe = n.away_host.stay_safe;
    assert_eq!(safe.then_line(), "Stays where it stopped, at peace.");
    assert_eq!(safe.limits().log_out_after, None);
}

#[test]
fn a_traced_categorys_lines_reach_the_chat_with_debug_to_chat_and_the_los_log_raises_raycast() {
    use crate::trace::cat_log;
    use pyreal_plugin_api::{LogCat, TraceLevel};
    let s = Scratch::new();
    let mut n = s.login();
    let mut printed = Vec::new();
    n.trace_step(&mut printed);
    cat_log!(
        info,
        "nav",
        LogCat::Doors,
        "door {:08X}: targeted",
        0x7000_0001_u32
    );
    n.trace_step(&mut printed);
    assert!(printed.is_empty(), "nothing traced");
    n.set_knob("diag.trace", "Doors=1").expect("taken");
    n.set_knob("diag.debug_to_chat", "yes").expect("taken");
    assert_eq!(all(&n)["diag.trace"], "Doors=1");
    n.trace_step(&mut printed);
    cat_log!(
        info,
        "nav",
        LogCat::Doors,
        "door {:08X}: targeted",
        0x7000_0001_u32
    );
    cat_log!(info, "nav", LogCat::Navigation, "a walk");
    n.trace_step(&mut printed);
    let said: Vec<String> = printed.iter().map(|m| m.body.clone()).collect();
    assert_eq!(said, ["[Doors] door 70000001: targeted"]);
    // LoS Debug Log puts Raycast at Info, so its lines are the log's too.
    n.set_knob("combat.los_log", "yes").expect("taken");
    n.trace_step(&mut printed);
    assert_eq!(
        n.engine.log().trace_levels().get(LogCat::Raycast),
        TraceLevel::Info
    );
    cat_log!(
        debug,
        "automation",
        LogCat::Raycast,
        "Line of sight: a wall"
    );
    n.trace_step(&mut printed);
    assert!(n
        .engine
        .log()
        .lines()
        .any(|l| l.cat == LogCat::Raycast && l.text == "Line of sight: a wall"));
}

/// The six shape rows for the rule for anything else, in [`Shape::ALL`]'s order.
fn shape_rows(n: &Native) -> Vec<String> {
    let read = all(n);
    ["bolt", "streak", "arc", "ring", "blast", "wall"]
        .iter()
        .map(|s| read[format!("shape.{s}").as_str()].clone())
        .collect()
}

fn default_shapes(n: &Native) -> Vec<Shape> {
    n.knob_settings().combat.rules.default_rule().shapes.clone()
}

#[test]
fn a_rule_naming_no_shape_shows_the_shapes_auto_combat_casts() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    assert!(default_shapes(&n).is_empty());
    assert_eq!(shape_rows(&n), ["yes", "no", "no", "no", "no", "no"]);
    n.set_combat_range(RangeChange::Blast(12.0));
    assert_eq!(shape_rows(&n), ["yes", "no", "no", "no", "no", "no"]);
    // A row written as it reads leaves the rule naming none.
    n.set_knob("shape.bolt", "yes").expect("taken");
    assert!(default_shapes(&n).is_empty());
}

#[test]
fn ticking_or_unticking_a_shape_names_the_ones_left_on() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    n.set_knob("shape.arc", "yes").expect("taken");
    assert_eq!(default_shapes(&n), [Shape::Bolt, Shape::Arc]);
    n.set_knob("shape.ring", "yes").expect("taken");
    n.set_knob("shape.arc", "no").expect("taken");
    assert_eq!(default_shapes(&n), [Shape::Bolt, Shape::Ring]);
    // The last one off leaves bolts.
    for s in ["bolt", "ring"] {
        n.set_knob(&format!("shape.{s}"), "no").expect("taken");
    }
    assert_eq!(default_shapes(&n), [Shape::Bolt]);
}

#[test]
fn all_six_shapes_ticked_are_saved_by_name_and_found_again_at_the_next_login() {
    let s = Scratch::new();
    let mut n = s.login();
    for shape in ["streak", "arc", "ring", "blast", "wall"] {
        n.set_knob(&format!("shape.{shape}"), "yes").expect("taken");
    }
    assert_eq!(default_shapes(&n), Shape::ALL);
    assert_eq!(shape_rows(&n), ["yes"; 6]);
    drop(n);
    let again = s.login();
    assert_eq!(default_shapes(&again), Shape::ALL);
    assert_eq!(shape_rows(&again), ["yes"; 6]);
}

#[test]
fn the_void_debuffs_are_the_default_rules_in_the_order_they_are_cast_and_are_kept() {
    use pyreal_automation::combat::Debuff;
    let s = Scratch::new();
    let mut n = s.login();
    let default = |n: &Native| {
        n.knob_settings()
            .combat
            .rules
            .default_rule()
            .debuffs
            .clone()
    };
    let voids = [
        ("debuff.festering", Debuff::FesteringCurse),
        ("debuff.weaken", Debuff::Weaken),
        ("debuff.destructive", Debuff::Destructive),
        ("debuff.corruption", Debuff::Corruption),
        ("debuff.corrosion", Debuff::Corrosion),
    ];
    for (key, _) in voids {
        assert_eq!(all(&n)[key], "no", "{key} is off at the start");
        n.set_knob(key, "yes").expect("taken");
        n.set_knob(key, "yes").expect("taken twice");
    }
    let mut order = voids.map(|(_, d)| d);
    order.reverse();
    assert_eq!(default(&n), order);
    n.set_knob("debuff.weaken", "no").expect("taken");
    drop(n);
    let again = s.login();
    for (key, d) in voids {
        let on = d != Debuff::Weaken;
        assert_eq!(all(&again)[key], if on { "yes" } else { "no" }, "{key}");
        assert_eq!(default(&again).contains(&d), on, "{key}");
    }
}

#[test]
fn ra_healothers_turns_heal_others_on_and_off_and_is_kept() {
    let s = Scratch::new();
    let mut n = s.login();
    let word = |w: &str| {
        let words: Vec<String> = w.split_whitespace().map(str::to_owned).collect();
        crate::botwords::read("ra", &words).expect("reads")
    };
    assert_eq!(all(&n)["heal.heal_others"], "no", "off at the start");
    // A line set while it is off does not turn it on, now or at the next login.
    n.set_heal("health_others_below", "50").expect("taken");
    assert_eq!(all(&n)["heal.heal_others"], "no");
    drop(n);
    let mut n = s.login();
    assert_eq!(all(&n)["heal.heal_others"], "no", "still off");
    n.answer_word("ra", word("healothers on"), false)
        .expect("taken");
    drop(n);
    let mut n = s.login();
    assert_eq!(all(&n)["heal.heal_others"], "yes", "kept");
    let said = n
        .answer_word("ra", word("healothers off"), false)
        .expect("taken");
    assert_eq!(said, "Heal Others is disabled.");
    drop(n);
    let mut n = s.login();
    assert_eq!(all(&n)["heal.heal_others"], "no", "kept");
    let said = n
        .answer_word("ra", word("healothers"), false)
        .expect("taken");
    assert!(said.starts_with("Heal Others is enabled."), "{said}");
    let said = n
        .answer_word("ra", word("healothers status"), true)
        .expect("reads");
    assert!(
        said.starts_with("Heal Others is enabled.")
            && said.ends_with("No fellowship members or other local characters detected."),
        "{said}"
    );
}

/// Settings changed at random by three characters in turn, one name on two worlds among them:
/// each comes back to its own as it left them. (The spells not to cast, the shapes and the
/// debuffs are the buff profiles' and the monster rules', which a world's characters share.)
#[test]
fn settings_changed_at_random_stay_each_characters_own() {
    let shared = |k: &str| {
        ["buff.cast.", "shape.", "debuff."]
            .iter()
            .any(|p| k.starts_with(p))
    };
    for seed in 1..=6u64 {
        let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut pick = move |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            usize::try_from(r % n as u64).expect("small")
        };
        let s = Scratch::new();
        let who = [
            ("Thistledown", "Mira"),
            ("Thistledown", "Tolan"),
            ("Leafcull", "Mira"),
        ];
        let mut left = [None, None, None];
        let mut ops: Vec<String> = Vec::new();
        for stay in 0..12 {
            let i = pick(3);
            let mut n = Native::open(Some(&s.0), who[i].0, who[i].1);
            let start = all(&n);
            if let Some(left) = &left[i] {
                let left: &BTreeMap<&str, String> = left;
                let lost: Vec<_> = left
                    .iter()
                    .filter(|(k, v)| !shared(k) && start[*k] != **v)
                    .map(|(k, v)| format!("{k} left {v}, found {}", start[k]))
                    .collect();
                assert!(
                    lost.is_empty(),
                    "seed {seed}, stay {stay}, {:?}: {lost:#?}\n{ops:#?}",
                    who[i]
                );
            }
            for _ in 0..pick(12) {
                let k = &KNOBS[pick(KNOBS.len())];
                let now = all(&n);
                let value = other(k.key, &now[k.key]);
                ops.push(format!("{i} {} {} -> {value}", k.key, now[k.key]));
                if let Err(why) = n.set_knob(k.key, &value) {
                    panic!("seed {seed}, {}: {why}", k.key);
                }
            }
            left[i] = Some(all(&n));
        }
    }
}

/// Settings changed, profiles saved, loaded, renamed and moved to Deleted at random, with a new
/// login now and then: the settings are always the ones last changed or loaded.
#[test]
fn settings_and_profiles_changed_at_random_are_never_lost_or_mixed() {
    use crate::automation::files::named::{Act, Kind};
    let shared = |k: &str| {
        ["buff.cast.", "shape.", "debuff."]
            .iter()
            .any(|p| k.starts_with(p))
    };
    for seed in 1..=4u64 {
        let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut pick = move |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            usize::try_from(r % n as u64).expect("small")
        };
        // Two characters share the profiles' lists; one alone has them for itself.
        let names: &[&str] = if seed % 2 == 0 {
            &["Mira"]
        } else {
            &["Mira", "Tolan"]
        };
        let same = |k: &str| names.len() > 1 && shared(k);
        let s = Scratch::new();
        type Set = BTreeMap<&'static str, String>;
        let mut saved: BTreeMap<String, Set> = BTreeMap::new();
        let mut now: Vec<Option<(Set, Option<String>)>> = vec![None; names.len()];
        let mut ops: Vec<String> = Vec::new();
        for _ in 0..60 {
            let i = pick(names.len());
            let mut n = Native::open(Some(&s.0), "Thistledown", names[i]);
            let found = all(&n);
            let (mut set, mut used) = now[i].take().unwrap_or_else(|| (found.clone(), None));
            let lost: Vec<_> = set
                .iter()
                .filter(|(k, v)| !same(k) && found[*k] != **v)
                .map(|(k, v)| format!("{k} was {v}, found {}", found[k]))
                .collect();
            assert!(
                lost.is_empty(),
                "seed {seed}, {}: {lost:#?}\n{ops:#?}",
                names[i]
            );
            let name = ["Main", "Tank", "Mage"][pick(3)].to_owned();
            let act = match pick(9) {
                0 | 1 => Act::Choose(name.clone()),
                2 => Act::Save,
                3 => Act::SaveAs {
                    name: name.clone(),
                    replace: true,
                },
                4 => Act::Rename(name.clone()),
                5 => Act::Delete,
                6 => Act::Reload,
                _ => {
                    for _ in 0..=pick(4) {
                        let k = &KNOBS[pick(KNOBS.len())];
                        let value = other(k.key, &all(&n)[k.key]);
                        ops.push(format!("{} {} -> {value}", names[i], k.key));
                        n.set_knob(k.key, &value).expect(k.key);
                    }
                    now[i] = Some((all(&n), used));
                    continue;
                }
            };
            let done = n.named(Kind::Profile, act.clone(), None);
            ops.push(format!("{} {act:?}: {done:?}", names[i]));
            if done.is_ok() {
                match act {
                    Act::Choose(to) => {
                        if let Some(left) = used.replace(to.clone()) {
                            saved.insert(left, set);
                        }
                        set = saved[&to].clone();
                    }
                    Act::Save => {
                        saved.insert(used.clone().expect("in use"), set.clone());
                    }
                    Act::SaveAs { name, .. } => {
                        saved.insert(name.clone(), set.clone());
                        used = Some(name);
                    }
                    Act::Rename(to) => {
                        let was = saved.remove(&used.expect("in use")).expect("saved");
                        saved.insert(to.clone(), was);
                        used = Some(to);
                    }
                    Act::Delete => {
                        saved.remove(&used.take().expect("in use"));
                    }
                    Act::Reload => set = saved[used.as_ref().expect("in use")].clone(),
                    Act::New(_) => {}
                }
            }
            now[i] = Some((set, used));
        }
    }
}
