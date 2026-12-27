//! The bot simulator's tier: every scenario at full speed on one seed, each asserting its outcomes
//! (a known gap asserting that it still fails, so the lane that closes it flips it), the coverage
//! file, and one seed giving the same run at two speeds.

use pyreal_testkit::sim::{coverage, scenario, scenarios, Pace, Speed};

mod rynth_sim;

/// The seed the tier runs every scenario on.
const SEED: u64 = 1;

/// Run the scenario `name` and hold it to its verdict.
fn verdict(name: &str) {
    let s = scenario::find(name).unwrap_or_else(|| panic!("no scenario named {name}"));
    let r = scenario::run(&s, &Pace::headless(SEED));
    match s.gap {
        None => assert!(r.passed(), "{}", r.text()),
        Some(g) => assert!(
            !r.passed(),
            "{name} passes now: clear its known gap ({g}) and run `cargo xtask sim --write-coverage`\n{}",
            r.text()
        ),
    }
}

macro_rules! scenarios {
    ($($(#[$attr:meta])* $test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            $(#[$attr])*
            fn $test() {
                verdict($name);
            }
        )*

        #[test]
        fn every_scenario_has_its_test() {
            let tested = [$($name),*];
            for s in scenarios::ALL {
                assert!(tested.contains(&s.name), "{} has no test in tests/sim/main.rs", s.name);
            }
        }
    };
}

scenarios! {
    drudges_melee => "drudges-melee",
    poor_network_fight => "poor-network-fight",
    ghost_is_left_quickly => "ghost-is-left-quickly",
    monster_on_another_floor => "monster-on-another-floor",
    bow_wields_its_arrows => "bow-wields-its-arrows",
    player_takes_the_controls => "player-takes-the-controls",
    heal_kit_under_fire => "heal-kit-under-fire",
    failed_kits_are_used_again => "failed-kits-are-used-again",
    potions_without_healing => "potions-without-healing",
    heal_spells_through_fizzles => "heal-spells-through-fizzles",
    no_step_back_from_a_fight => "no-step-back-from-a-fight",
    self_buff_round => "self-buff-round",
    armor_banes_cast_on_oneself => "armor-banes-cast-on-oneself",
    buffs_go_in_the_fight => "buffs-go-in-the-fight",
    loot_own_kills_only => "loot-own-kills-only",
    fellowship_kills_are_looted => "fellowship-kills-are-looted",
    rares_are_kept => "rares-are-kept",
    unknown_scrolls_are_read => "unknown-scrolls-are-read",
    full_pack_stops_looting_not_the_run => "full-pack-stops-looting-not-the-run",
    vendor_trip => "vendor-trip",
    never_sells_a_rare => "never-sells-a-rare",
    follow_the_leader => "follow-the-leader",
    four_clients => "four-clients",
    repeating_commands_keep_their_own_meaning => "repeating-commands-keep-their-own-meaning",
    metas_skip_disabled_rules => "metas-skip-disabled-rules",
    metas_keep_vt_lines_off_chat => "metas-keep-vt-lines-off-chat",
    hunt_a_route => "hunt-a-route",
    patrol_covers_every_room => "patrol-covers-every-room",
    death_recovery_walks_back => "death-recovery-walks-back",
    dead_character_holds => "dead-character-holds",
    keep_hunting_hour => "keep-hunting-hour",
    #[ignore = "eight hours of sim time: run it with cargo xtask sim"] keep_hunting_8h_soak => "keep-hunting-8h-soak",
}

#[test]
fn every_feature_and_activity_has_a_scenario_and_the_coverage_file_is_current() {
    let p = coverage::problems(scenarios::ALL, coverage::FILE);
    assert!(p.is_empty(), "{}", p.join("\n"));
}

#[test]
fn one_seed_gives_the_same_run_at_two_speeds() {
    let s = scenario::find("drudges-melee").expect("the scenario");
    let fast = scenario::run(&s, &Pace::headless(7));
    let again = scenario::run(&s, &Pace::headless(7));
    assert_eq!(
        fast.outcome_text(),
        again.outcome_text(),
        "two runs at full speed"
    );
    let paced = scenario::run(
        &s,
        &Pace {
            seed: 7,
            speed: Speed::Times(400.0),
            verbose: false,
            watch: None,
        },
    );
    assert_eq!(
        fast.outcome_text(),
        paced.outcome_text(),
        "full speed and 400 times real time"
    );
    let other = scenario::run(&s, &Pace::headless(8));
    assert_ne!(
        fast.outcome_text(),
        other.outcome_text(),
        "another seed, another run"
    );
}

/// The scenarios added after the first version (the world's and the lanes'), each held to its
/// verdict; the retail ones are in the `dat` tier.
mod more {
    use super::verdict;
    use pyreal_testkit::sim::{coverage, scenario};

    macro_rules! more_scenarios {
        ($($test:ident => $name:literal),* $(,)?) => {
            $(
                #[test]
                fn $test() {
                    verdict($name);
                }
            )*

            #[test]
            fn every_newer_scenario_has_its_test() {
                let tested = [$($name),*];
                for s in scenario::more().filter(|s| !scenario::needs_retail_data(s)) {
                    assert!(tested.contains(&s.name), "{} has no test in tests/sim/main.rs", s.name);
                }
            }
        };
    }

    more_scenarios! {
        outdoor_hunt_goes_to_monsters => "outdoor-hunt-goes-to-monsters",
        lever_pulled_before_the_door => "lever-pulled-before-the-door",
        dungeon_rooms_found_under_attack => "dungeon-rooms-found-under-attack",
        recall_on_death_by_spell => "recall-on-death-by-spell",
        recall_on_death_by_item => "recall-on-death-by-item",
        recall_when_components_run_low => "recall-when-components-run-low",
        route_recall_point => "route-recall-point",
        route_end_recall => "route-end-recall",
        ammunition_low_recall => "ammunition-low-recall",
        components_out_recall => "components-out-recall",
        route_portal_point => "route-portal-point",
        portal_walk_holds => "portal-walk-holds",
        stance_before_the_first_swing => "stance-before-the-first-swing",
        casts_in_magic_mode => "casts-in-magic-mode",
        components_run_out => "components-run-out",
        potions_on_cooldown => "potions-on-cooldown",
        unmet_weapon_never_wielded => "unmet-weapon-never-wielded",
        shield_off_for_the_two_hander => "shield-off-for-the-two-hander",
        corpse_behind_a_wall_is_walked_round => "corpse-behind-a-wall-is-walked-round",
        corpse_beyond_a_portal_is_not_walked_into_it => "corpse-beyond-a-portal-is-not-walked-into-it",
        archer_holds_looting => "archer-holds-looting",
        lever_door_takes_a_moment => "lever-door-takes-a-moment",
        lava_on_the_way => "lava-on-the-way",
        strangers_hunt_the_camp => "strangers-hunt-the-camp",
        top_off_between_fights => "top-off-between-fights",
        emergency_kit_first => "emergency-kit-first",
        caster_swap_to_heal => "caster-swap-to-heal",
        stamina_to_health_first => "stamina-to-health-first",
        life_mage_drinks_no_potions => "life-mage-drinks-no-potions",
        combat_gets_the_turn_when_heals_fail => "combat-gets-the-turn-when-heals-fail",
        unhurtable_left_for_the_other => "unhurtable-left-for-the-other",
        quiver_runs_out => "quiver-runs-out",
        a_pack_of_four_gets_a_ring => "a-pack-of-four-gets-a-ring",
    a_drain_opens_on_a_hardy_monster => "a-drain-opens-on-a-hardy-monster",
        corpse_that_never_opens => "corpse-that-never-opens",
        looting_stops_short_of_the_swap_slots => "looting-stops-short-of-the-swap-slots",
        known_scroll_left => "known-scroll-left",
        meta_command_words => "meta-command-words",
        meta_reads_rynthai_conditions => "meta-reads-rynthai-conditions",
        straight_walk_into_a_short_wall => "straight-walk-into-a-short-wall",
        metas_follow_the_pause => "metas-follow-the-pause",
        combat_keeps_heal_and_buff_on => "combat-keeps-heal-and-buff-on",
        meta_rests_combat_while_selling => "meta-rests-combat-while-selling",
        combat_refused_where_heal_is_not_allowed => "combat-refused-where-heal-is-not-allowed",
        metas_load_from_the_folder => "metas-load-from-the-folder",
        vt_meta_load => "vt-meta-load",
        loot_run_keeps_the_controls => "loot-run-keeps-the-controls",
        left_monster_fought_when_it_hits => "left-monster-fought-when-it-hits",
        attacker_behind_a_wall_not_chased => "attacker-behind-a-wall-not-chased",
        unplaced_attacker_is_fought => "unplaced-attacker-is-fought",
        drain_heals_in_a_fight => "drain-heals-in-a-fight",
        far_corruption_is_cast_again => "far-corruption-is-cast-again",
        corrosion_then_corruption_far_off => "corrosion-then-corruption-far-off",
        fizzled_debuff_before_the_attacks => "fizzled-debuff-before-the-attacks",
        debuff_out_of_range_is_given_up_on => "debuff-out-of-range-is-given-up-on",
        fight_outranks_a_begun_corpse => "fight-outranks-a-begun-corpse",
        struck_mid_walk_fights => "struck-mid-walk-fights",
        reads_wait_for_the_loot_run => "reads-wait-for-the-loot-run",
        buffs_go_before_near_corpses => "buffs-go-before-near-corpses",
        unseen_monster_behind_a_wall_is_no_fight => "unseen-monster-behind-a-wall-is-no-fight",
        loot_starves_after_8_seconds => "loot-starves-after-8-seconds",
        fighter_and_a_drudge_behind_a_wall => "fighter-and-a-drudge-behind-a-wall",
        fighter_and_a_drudge_behind_a_wall_on_a_route => "fighter-and-a-drudge-behind-a-wall-on-a-route",
        fighter_and_a_drudge_in_sight => "fighter-and-a-drudge-in-sight",
        archer_and_a_drudge_behind_a_wall => "archer-and-a-drudge-behind-a-wall",
        archer_and_a_drudge_behind_a_wall_on_a_route => "archer-and-a-drudge-behind-a-wall-on-a-route",
        archer_and_a_drudge_in_sight => "archer-and-a-drudge-in-sight",
        mage_and_a_drudge_behind_a_wall => "mage-and-a-drudge-behind-a-wall",
        mage_and_a_drudge_behind_a_wall_on_a_route => "mage-and-a-drudge-behind-a-wall-on-a-route",
        mage_and_a_drudge_in_sight => "mage-and-a-drudge-in-sight",
        arcs_under_a_low_ceiling => "arcs-under-a-low-ceiling",
        arcs_at_a_doorway => "arcs-at-a-doorway",
        arcs_up_a_stair => "arcs-up-a-stair",
        arcs_past_a_pillar => "arcs-past-a-pillar",
        arcs_in_the_open => "arcs-in-the-open",
        arcs_and_no_bolt_known => "arcs-and-no-bolt-known",
    }

    #[test]
    fn the_newer_scenarios_coverage_file_is_current() {
        let more: Vec<_> = scenario::more().collect();
        let p = coverage::problems_more(&more, coverage::MORE_FILE);
        assert!(p.is_empty(), "{}", p.join("\n"));
    }
}
