//! Scenarios of travel through the server: recall on death by spell and by item, the recall home
//! when components run low, a route's recall and portal points, and the hold through a portal.

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;
use pyreal_rules::weenie::item_type;

use super::kit::{carried, mage, route, Point, UNIT};
use super::scenario::{Activity, Pace, Scenario};
use super::{Report, Sim, Spec};
use crate::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

use Activity as A;
use BotFeature as F;

/// Where the hunt is, and the lifestone two map units south: nearly half a kilometre.
const HUNT: (f64, f64) = (42.10, 33.60);
const LIFESTONE: (f64, f64) = (40.10, 33.60);

/// Primary Portal Recall and Lifestone Recall.
const PORTAL_RECALL: u32 = 48;
const LIFESTONE_RECALL: u32 = 1635;

/// The travel scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "recall-on-death-by-spell",
        about: "Killed while away, the character comes back at a lifestone far from the hunt and casts Primary Portal Recall, which lands it back at the hunt.",
        features: &[F::CombatUnattended, F::Combat],
        activities: &[A::DeathRecovery, A::KeepHunting],
        rows: &["session:74", "session:70"],
        gap: None,
        run: recall_on_death_by_spell,
    },
    Scenario {
        name: "recall-on-death-by-item",
        about: "The same with a portal recall gem used from the pack.",
        features: &[F::CombatUnattended, F::Combat],
        activities: &[A::DeathRecovery, A::KeepHunting],
        rows: &["session:74", "session:70"],
        gap: None,
        run: recall_on_death_by_item,
    },
    Scenario {
        name: "recall-when-components-run-low",
        about: "Buffing burns the tapers down to the low mark: the run pauses and the character recalls to the lifestone, once.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &["buffheal:195", "session:92"],
        gap: None,
        run: recall_when_components_run_low,
    },
    Scenario {
        name: "route-recall-point",
        about: "A route's recall point casts Lifestone Recall, and the route goes on from the lifestone to its next point.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:54"],
        gap: None,
        run: route_recall_point,
    },
    Scenario {
        name: "route-end-recall",
        about: "A route walked once reaches its end with Stop Macro When The Route Ends on: the run stops and Lifestone Recall takes the character home, once.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &[],
        gap: None,
        run: route_end_recall,
    },
    Scenario {
        name: "ammunition-low-recall",
        about: "An archer's arrows fall to the low mark in a fight: the run stops and /lifestone takes the character away, once.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: ammunition_low_recall,
    },
    Scenario {
        name: "components-out-recall",
        about: "The tapers run out with Stop Macro On No Components on: the run stops and /lifestone takes the character away, once.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &[],
        gap: None,
        run: components_out_recall,
    },
    Scenario {
        name: "route-portal-point",
        about: "A route's portal point uses the portal, and the route goes on from where it lets out.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &[],
        gap: None,
        run: route_portal_point,
    },
    Scenario {
        name: "portal-walk-holds",
        about: "Buffs fall due while the route goes through a portal: nothing is cast from the portal's use until 5 s after the far side.",
        features: &[F::CombatRoute, F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &["session:68", "nav:68"],
        gap: None,
        run: portal_walk_holds,
    },
];

/// The recall spells the character knows.
fn with_recalls(run: PluginRun) -> PluginRun {
    run.with_spells(
        &[
            (PORTAL_RECALL, "Primary Portal Recall", 3),
            (LIFESTONE_RECALL, "Lifestone Recall", 3),
        ],
        true,
    )
}

/// A mage hunting away, its lifestone far south, with `settings` in its Keep Hunting file.
fn away_mage(name: &str, settings: &str) -> Spec {
    let mut spec = mage(name, 300.0);
    spec.me.lifestone = LIFESTONE;
    spec.me.drops_at_death = 0;
    spec.prepare = Some(with_recalls);
    spec.files = vec![("keep-hunting.toml".into(), format!("hours = 1\n{settings}"))];
    spec
}

/// Metres from map coordinates `a` to the character.
fn from(sim: &Sim, a: (f64, f64)) -> f64 {
    sim.run.player_place().map_or(f64::INFINITY, |(ns, ew, _)| {
        ((ns - a.0).powi(2) + (ew - a.1).powi(2)).sqrt() / UNIT
    })
}

/// Killed at the hunt, then back: whether `recall` landed and the character stood at the hunt.
fn died_and_recalled(sim: &mut Sim, recall: &str) {
    sim.world
        .recalls
        .insert("Primary Portal Recall".into(), HUNT);
    sim.run_for(0.5);
    sim.switch(F::CombatUnattended, true);
    sim.run_for(5.0);
    // A blow no one stands against, from a monster that leaves.
    let now = sim.now();
    sim.world
        .hurt_me(&mut sim.run, "Mudlurk Mosswart", 1000.0, now);
    sim.run_for(1.0);
    let died = sim.metrics.deaths >= 1;
    sim.check("the character died", died, sim.log_tail(4));
    let back = sim.run_until(90.0, |s| {
        s.world.me.alive() && s.world.me.portal_until.is_none() && from(s, LIFESTONE) < 20.0
    });
    sim.check("it came back at the lifestone", back, sim.log_tail(4));
    let since = sim.now();
    sim.run_until(60.0, |s| {
        s.world
            .recalled
            .iter()
            .any(|(t, n)| *t >= since && n == recall)
    });
    let recalled = sim
        .world
        .recalled
        .iter()
        .any(|(t, n)| *t >= since && n == recall);
    sim.check(
        &format!("{recall} landed within a minute"),
        recalled,
        format!("{:?}: {}", sim.world.recalled, sim.log_tail(6)),
    );
    sim.run_for(5.0);
    let d = from(sim, HUNT);
    sim.check("it stands at the hunt", d < 10.0, format!("{d:.0} m off"));
}

fn recall_on_death_by_spell(pace: &Pace) -> Report {
    let spec = away_mage(
        "recall-on-death-by-spell",
        "recall_after_death = \"spell\"\nrecall_spell = 48\n",
    );
    let mut sim = Sim::new(pace, spec);
    died_and_recalled(&mut sim, "Primary Portal Recall");
    sim.finish()
}

fn recall_on_death_by_item(pace: &Pace) -> Report {
    let mut spec = away_mage(
        "recall-on-death-by-item",
        "recall_after_death = \"item\"\nrecall_item = \"Portal Recall Gem\"\n",
    );
    spec.objects.push(ScriptedObject {
        spell_id: Some(48),
        useability: Some(0x0002),
        ..carried(0x5000_0801, "Portal Recall Gem", 100, item_type::GEM)
    });
    let mut sim = Sim::new(pace, spec);
    died_and_recalled(&mut sim, "Primary Portal Recall");
    let used = sim
        .sent_at
        .iter()
        .any(|(_, l)| l == &format!("use {:#x}", 0x5000_0801));
    sim.check("the gem was used", used, sim.log_tail(4));
    sim.finish()
}

fn recall_when_components_run_low(pace: &Pace) -> Report {
    let mut spec = away_mage(
        "recall-when-components-run-low",
        "recall_low_components = true\nlow_tapers = 10\n",
    );
    spec.buff_secs = Some(30.0);
    spec.me.components_in_pack = true;
    spec.me.component_burn = 1.0;
    spec.objects.push(ScriptedObject {
        stack: Some(14),
        max_stack: Some(100),
        class: super::TAPER.1,
        ..carried(
            0x5000_0401,
            "Prismatic Taper",
            140,
            item_type::SPELL_COMPONENTS,
        )
    });
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(240.0);
    let home: Vec<f64> = sim
        .world
        .recalled
        .iter()
        .filter(|(_, n)| n == "Lifestone Recall")
        .map(|(t, _)| *t)
        .collect();
    sim.check(
        "it recalls to the lifestone once",
        home.len() == 1,
        format!("{home:?}: {}", sim.log_tail(6)),
    );
    let d = from(&sim, LIFESTONE);
    sim.check(
        "it stands at the lifestone",
        d < 10.0,
        format!("{d:.0} m off"),
    );
    sim.finish()
}

fn route_recall_point(pace: &Pace) -> Report {
    let mut spec = mage("route-recall-point", 300.0);
    spec.prepare = Some(with_recalls);
    spec.me.lifestone = LIFESTONE;
    let a = (HUNT.0, HUNT.1 + 10.0 * UNIT);
    let b = (LIFESTONE.0 + 15.0 * UNIT, LIFESTONE.1);
    spec.files = vec![(
        "routes/Home.nav".into(),
        route(
            4,
            &[
                Point::At(a.0, a.1),
                Point::Recall(a.0, a.1, LIFESTONE_RECALL),
                Point::At(b.0, b.1),
            ],
        ),
    )];
    let mut sim = Sim::new(pace, spec);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Home.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let reached = sim.run_until(120.0, |s| from(s, b) <= 4.0);
    let recalled = sim
        .world
        .recalled
        .iter()
        .any(|(_, n)| n == "Lifestone Recall");
    sim.check("the recall point's spell landed", recalled, sim.log_tail(6));
    sim.check("the point after it is reached", reached, sim.log_tail(6));
    sim.finish()
}

/// The run is stopped and one recall took the character to the lifestone.
fn stopped_and_went_home(sim: &mut Sim) {
    let stopped = matches!(
        sim.run.host().automation().map(|a| a.engine.phase()),
        Some(pyreal_automation::Phase::Stopped(_))
    );
    sim.check("the run is stopped", stopped, sim.log_tail(6));
    let went = sim.world.recalled.clone();
    sim.check(
        "one recall lands",
        went.len() == 1 && went[0].1 == "Lifestone Recall",
        format!("{went:?}: {}", sim.log_tail(6)),
    );
    let d = from(sim, LIFESTONE);
    sim.check(
        "it stands at the lifestone",
        d < 10.0,
        format!("{d:.0} m off"),
    );
}

fn route_end_recall(pace: &Pace) -> Report {
    let mut spec = away_mage(
        "route-end-recall",
        "stop_route_end = true\nroute_end_recall = \"1635\"\n",
    );
    let end = (HUNT.0, HUNT.1 + 20.0 * UNIT);
    spec.files.push((
        "routes/Once.nav".into(),
        route(
            4,
            &[
                Point::At(HUNT.0, HUNT.1 + 10.0 * UNIT),
                Point::At(end.0, end.1),
            ],
        ),
    ));
    let mut sim = Sim::new(pace, spec);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Once.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let reached = sim.run_until(60.0, |s| from(s, end) <= 4.0);
    sim.check("the route's end is reached", reached, sim.log_tail(6));
    sim.run_for(60.0);
    stopped_and_went_home(&mut sim);
    sim.finish()
}

fn ammunition_low_recall(pace: &Pace) -> Report {
    let mut spec = super::scenarios_lanes::archer("ammunition-low-recall", 60);
    spec.me.lifestone = LIFESTONE;
    spec.files = vec![(
        "keep-hunting.toml".into(),
        "stop_low_ammo = true\nlow_ammo = 50\nlow_ammo_recall = \"lifestone\"\n".into(),
    )];
    let mut sim = Sim::new(pace, spec);
    super::kit::ring(&mut sim, &super::kit::drudge(), 8, 20.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(180.0);
    stopped_and_went_home(&mut sim);
    sim.finish()
}

fn components_out_recall(pace: &Pace) -> Report {
    let mut spec = away_mage(
        "components-out-recall",
        "components_stop = true\nno_components_recall = \"lifestone\"\n",
    );
    spec.buff_secs = Some(30.0);
    spec.me.components_in_pack = true;
    spec.me.component_burn = 1.0;
    spec.objects.push(ScriptedObject {
        stack: Some(6),
        max_stack: Some(100),
        class: super::TAPER.1,
        ..carried(
            0x5000_0401,
            "Prismatic Taper",
            60,
            item_type::SPELL_COMPONENTS,
        )
    });
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(180.0);
    stopped_and_went_home(&mut sim);
    sim.finish()
}

/// A route from the hunt through a portal 20 m east that lets out at the lifestone, to a point
/// beyond it.
fn through_a_portal(sim: &mut Sim) -> ((f64, f64), (f64, f64)) {
    let at = (HUNT.0, HUNT.1 + 20.0 * UNIT);
    let out = (LIFESTONE.0, LIFESTONE.1);
    sim.world
        .add_portal(&mut sim.run, "Portal to the Lifestone", at, out);
    (at, (LIFESTONE.0 + 15.0 * UNIT, LIFESTONE.1))
}

fn portal_route(at: (f64, f64), beyond: (f64, f64)) -> String {
    route(
        4,
        &[
            Point::At(HUNT.0, HUNT.1 + 15.0 * UNIT),
            Point::Portal(at.0, at.1, "Portal to the Lifestone", 0x1234, LIFESTONE),
            Point::At(beyond.0, beyond.1),
        ],
    )
}

fn route_portal_point(pace: &Pace) -> Report {
    let at = (HUNT.0, HUNT.1 + 20.0 * UNIT);
    let beyond = (LIFESTONE.0 + 15.0 * UNIT, LIFESTONE.1);
    let mut spec = mage("route-portal-point", 300.0);
    spec.files = vec![("routes/Portal.nav".into(), portal_route(at, beyond))];
    let mut sim = Sim::new(pace, spec);
    through_a_portal(&mut sim);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Portal.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let reached = sim.run_until(120.0, |s| from(s, beyond) <= 4.0);
    let through = sim
        .world
        .recalled
        .iter()
        .any(|(_, n)| n == "Portal to the Lifestone");
    sim.check("the portal is used", through, sim.log_tail(6));
    sim.check("the point beyond it is reached", reached, sim.log_tail(6));
    sim.finish()
}

fn portal_walk_holds(pace: &Pace) -> Report {
    let at = (HUNT.0, HUNT.1 + 20.0 * UNIT);
    let beyond = (LIFESTONE.0 + 15.0 * UNIT, LIFESTONE.1);
    let mut spec = mage("portal-walk-holds", 300.0);
    spec.buff_secs = Some(25.0);
    spec.files = vec![("routes/Portal.nav".into(), portal_route(at, beyond))];
    let mut sim = Sim::new(pace, spec);
    through_a_portal(&mut sim);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Portal.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(20.0);
    sim.switch(F::CombatRoute, true);
    sim.run_until(120.0, |s| from(s, beyond) <= 4.0);
    let used = sim
        .world
        .recalled
        .iter()
        .find(|(_, n)| n == "Portal to the Lifestone")
        .map(|(t, _)| *t);
    sim.check("the portal is used", used.is_some(), sim.log_tail(6));
    let out = used.map(|t| t + sim.world.timings.portal);
    let cast: Vec<f64> = sim
        .sent_at
        .iter()
        .filter(|(t, l)| {
            l.starts_with("cast ")
                && used.is_some_and(|u| *t >= u)
                && out.is_some_and(|o| *t < o + 5.0)
        })
        .map(|(t, _)| *t)
        .collect();
    sim.check(
        "nothing is cast from the portal until 5 s after the far side",
        cast.is_empty(),
        format!("casts at {cast:?}, portal at {used:?}"),
    );
    let _ = SCRIPTED_PLAYER;
    sim.finish()
}
