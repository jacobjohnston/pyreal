//! Auto-Combat that doesn't stall: the attack cancelled on a switch, the stall ladder, ghosts,
//! monsters nothing reaches or out of reach, ammunition, the off hand, and weapon swaps that hold.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Side};
use pyreal_plugin_api::BotFeature;

use crate::character::Stance;
use crate::combat::{
    Arm, CombatSettings, Monster, MonsterRule, MonsterRules, OffHand, Weaknesses, Weapon,
    WeaponChoice,
};
use crate::combat::{Fixture, FixtureKind};
use crate::sample_combat::{
    ammo, monster, shield, weapon, Fight, ARROW, ARROWS, AXE, BOW, BUCKLER, HERE, QUARREL,
    QUARRELS, SWORD, WAND,
};
use crate::{Command, Place};

fn rule(name: &str, priority: i32) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        priority,
        ..MonsterRule::default()
    }
}

fn rules(rs: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rs),
        ..crate::sample_combat::settings()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

fn count(f: &Fight, c: &Command) -> usize {
    f.commands().iter().filter(|x| *x == c).count()
}

fn position(cmds: &[Command], from: usize, c: &Command) -> Option<usize> {
    cmds.iter()
        .skip(from)
        .position(|x| x == c)
        .map(|i| i + from)
}

/// Shares a test can change mid-fight.
#[derive(Clone, Default)]
struct Shares(Rc<RefCell<Vec<(DamageType, f32)>>>);

impl Shares {
    fn set(&self, rows: &[(DamageType, f32)]) {
        *self.0.borrow_mut() = rows.to_vec();
    }
}

impl Weaknesses for Shares {
    fn share(&self, _: &Monster, d: DamageType) -> Option<f32> {
        self.0
            .borrow()
            .iter()
            .find(|(t, _)| *t == d)
            .map(|(_, s)| *s)
    }
}

#[test]
fn a_target_switch_cancels_the_attack_on_the_last_monster_but_not_after_a_kill() {
    // The first dies and the second is fought: the server's attack ended with the kill.
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Banderling Scout", 3.0),
            monster(2, "Banderling Scout", 5.0),
        ],
    );
    on(&mut f);
    f.run(40);
    assert!(f.hp(1) <= 0 && f.struck().contains(&2));
    assert_eq!(count(&f, &Command::CancelAttack), 0, "{:?}", f.commands());
    // The player selects another while the first lives: cancelled, then the new one.
    let mut g = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Banderling Scout", 3.0),
            monster(2, "Banderling Scout", 5.0),
        ],
    );
    g.tough(1, 100_000);
    on(&mut g);
    g.run(10);
    g.field.selected = Some(2);
    g.run(20);
    let cmds = g.commands();
    let cancel = position(&cmds, 0, &Command::CancelAttack).expect("cancelled");
    assert!(
        matches!(
            cmds.get(cancel + 1),
            Some(Command::Attack { target: 2, .. })
        ),
        "{cmds:?}"
    );
    assert_eq!(count(&g, &Command::CancelAttack), 1);
}

/// The server repeats an attack with no look for a wall. With nothing else to fight, nothing used
/// to end it.
#[test]
fn an_attack_the_server_repeats_into_a_wall_is_cancelled() {
    let walled = |bow: bool| {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
        f.tough(1, 100_000);
        if bow {
            for w in &mut f.field.weapons {
                w.held = w.id == BOW;
            }
            f.character.stance = Stance::Missile;
        }
        on(&mut f);
        f.run(20);
        assert!(!f.struck().is_empty());
        let sent = f.commands().len();
        f.field.monsters[0].in_sight = Some(false);
        (f, sent)
    };
    // A shot at the first look, and once.
    let (mut f, sent) = walled(true);
    f.run(2);
    assert_eq!(f.commands()[sent..], [Command::CancelAttack]);
    f.run(60);
    let after = f.commands().split_off(sent + 1);
    let fights = |c: &Command| matches!(c, Command::Attack { .. } | Command::CancelAttack);
    assert!(!after.iter().any(fights), "{after:?}");
    // Back in sight, it is shot at again.
    f.field.monsters[0].in_sight = Some(true);
    f.run(20);
    assert!(f.commands()[sent..]
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    // A door jamb passing between does not end a swing; a wall that stays does.
    let (mut f, sent) = walled(false);
    f.run(3);
    f.field.monsters[0].in_sight = Some(true);
    f.run(3);
    let cancelled = |f: &Fight| {
        let all = f.commands();
        all[sent..].contains(&Command::CancelAttack)
    };
    assert!(!cancelled(&f), "{:?}", f.commands());
    f.field.monsters[0].in_sight = Some(false);
    f.run(7);
    assert!(cancelled(&f), "{:?}", f.commands());
}

#[test]
fn a_monster_nothing_reaches_is_left_after_about_three_and_a_half_seconds() {
    let pair = || {
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ]
    };
    // No hit, evade or resist ever comes back from it.
    let mut f = Fight::new(rules(vec![]), pair());
    f.ghosts = vec![1];
    on(&mut f);
    let left = "Drudge Skulker is left alone for 30 seconds: nothing sent at it hit it, missed it or was resisted.";
    let mut ticks = 0;
    while !logged(&f, left) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    assert!(
        (33..=45).contains(&ticks),
        "left after {ticks} tenths of a second"
    );
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2));
    // One that evades every blow is reached, so it is fought on.
    let mut g = Fight::new(rules(vec![]), pair());
    g.evaders = vec![1];
    on(&mut g);
    g.run(150);
    assert!(g.struck().iter().all(|id| *id == 1), "{:?}", g.struck());
    // One next to the character and hurting it is never left for it.
    let mut near = pair();
    near[0] = monster(1, "Drudge Skulker", 1.5);
    let mut h = Fight::new(rules(vec![]), near);
    h.ghosts = vec![1];
    on(&mut h);
    for _ in 0..15 {
        h.hit_by(1);
        h.run(10);
    }
    assert!(h.struck().iter().all(|id| *id == 1), "{:?}", h.struck());
}

/// Run until the one monster is left as unreached, then put `sight` on it.
fn left_unreached(f: &mut Fight, sight: Option<bool>) {
    let left = "Drudge Skulker is left alone for 30 seconds";
    let mut ticks = 0;
    while !logged(f, left) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    assert!(logged(f, left), "{:?}", f.commands());
    f.field.monsters[0].in_sight = sight;
}

/// How many attacks and walks have been asked for.
fn gone_at(f: &Fight) -> usize {
    let walks = f
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count();
    f.struck().len() + walks
}

#[test]
fn a_monster_left_unreached_and_out_of_sight_is_not_gone_back_to_when_the_half_minute_ends() {
    let melee = || Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    for (arm, mut f) in [("melee", melee()), ("wand", silent_wand())] {
        f.ghosts = vec![1];
        on(&mut f);
        // A wall stands between.
        left_unreached(&mut f, Some(false));
        let before = gone_at(&f);
        f.run(900);
        assert_eq!(gone_at(&f), before, "{arm}: {:?}", f.commands());
        // Seen again, it is fought at once.
        f.field.monsters[0].in_sight = Some(true);
        f.run(40);
        assert!(gone_at(&f) > before, "{arm}: {:?}", f.commands());
    }
    // Out of sight for good, it is not gone back to after the five minutes any monster left
    // waits either: as in RynthAi, none out of sight is fought.
    let mut f = melee();
    f.ghosts = vec![1];
    on(&mut f);
    left_unreached(&mut f, Some(false));
    let before = gone_at(&f);
    f.run(3100);
    assert_eq!(gone_at(&f), before, "{:?}", f.commands());
    // In sight all along, the half minute is all it waits.
    let mut f = silent_wand();
    on(&mut f);
    left_unreached(&mut f, Some(true));
    let before = gone_at(&f);
    f.run(250);
    assert_eq!(gone_at(&f), before);
    f.run(100);
    assert!(gone_at(&f) > before, "{:?}", f.commands());
}

/// Auto-Combat with the wand, over one monster no bolt ever reaches.
fn silent_wand() -> Fight {
    let settings = CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..crate::sample_combat::settings()
    };
    let mut f = Fight::new(settings, vec![monster(1, "Drudge Skulker", 15.0)]);
    f.ghosts = vec![1];
    // Mana for every bolt the test casts.
    f.character.mana = (10_000, 10_000);
    f
}

/// Tick until the first bolt has gone.
fn first_bolt(f: &mut Fight) {
    on(f);
    for _ in 0..50 {
        f.run(1);
        if !f.struck().is_empty() {
            return;
        }
    }
    panic!("no bolt: {:?}", f.commands());
}

#[test]
fn one_silent_bolt_with_another_still_in_flight_leaves_no_monster() {
    // Each cast is answered as it ends, 1.9 seconds after it went. The first bolt strikes
    // scenery, of which the server says nothing; the second's hit is told 4.4 seconds after
    // the first went.
    let mut f = silent_wand();
    on(&mut f);
    f.serving = false;
    let mut first = None;
    let mut sent = None;
    for tick in 0..120 {
        let casts = f.struck().len();
        f.after(0.1);
        if f.struck().len() > casts {
            first.get_or_insert(tick);
            sent = Some(tick);
        }
        // Everything but a cast is answered at once.
        if sent.is_none_or(|t| tick - t >= 19) {
            f.serve();
            sent = None;
        }
        if first.is_some_and(|t| tick - t == 43) {
            assert!(f.struck().len() >= 2, "{:?}", f.struck());
            assert!(
                !logged(&f, "is left alone"),
                "left though a bolt was on its way"
            );
            f.event(CombatEvent::Damage {
                side: Side::Dealt,
                other: Some(1),
                name: "Drudge Skulker".into(),
                amount: 12,
                damage_type: DamageType::Fire,
                critical: false,
                share: None,
                location: None,
                spell: None,
            });
        }
        if first.is_some_and(|t| tick - t == 55) {
            break;
        }
    }
    assert!(first.is_some(), "no bolt: {:?}", f.commands());
    assert!(!logged(&f, "is left alone"));
}

#[test]
fn three_silent_bolts_leave_a_monster_for_half_a_minute() {
    let mut f = silent_wand();
    first_bolt(&mut f);
    let left = "Drudge Skulker is left alone for 30 seconds: nothing sent at it hit it, missed it or was resisted.";
    let mut ticks = 0;
    while !logged(&f, left) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    // Three bolts, each given its second and a half before the next one counts.
    assert!(
        (44..=75).contains(&ticks),
        "left {ticks} tenths of a second after the first bolt"
    );
    let bolts = f.struck().len();
    assert!(bolts >= 3, "{bolts} bolts");
    f.run(280);
    assert_eq!(f.struck().len(), bolts, "left alone meanwhile");
    f.run(40);
    assert!(f.struck().len() > bolts, "tried again after half a minute");
}

#[test]
fn a_monster_hitting_you_that_no_bolt_reaches_is_walked_round_to_not_cast_at_for_ever() {
    // The client sees it in sight, but the server's monster stands round a corner: each bolt
    // strikes the wall, of which the server says nothing, while it hits the character.
    let mut f = silent_wand();
    f.field.monsters[0].distance = 3.0;
    f.field.monsters[0].in_sight = Some(true);
    let to = f.field.monsters[0].place.expect("placed");
    first_bolt(&mut f);
    let walk = Command::Walk {
        to,
        within: 1.0,
        drops: false,
    };
    let mut ticks = 0;
    while count(&f, &walk) == 0 && ticks < 200 {
        if ticks % 10 == 0 {
            f.hit_by(1);
        }
        f.run(1);
        ticks += 1;
    }
    assert_eq!(count(&f, &walk), 1, "{:?}", f.commands());
    assert!(
        (44..=75).contains(&ticks),
        "walked {ticks} tenths of a second after the first bolt"
    );
    assert!(logged(
        &f,
        "Repositioning. Drudge Skulker can hit you, but your attacks cannot reach it."
    ));
    assert!(!logged(&f, "is left alone"));
    // In sight as the client sees it, the walk is not let go at once.
    let bolts = f.struck().len();
    f.run(3);
    assert_eq!(f.struck().len(), bolts, "cast again before the walk ended");
}

#[test]
fn a_monster_hitting_you_that_no_swing_reaches_is_walked_up_to_not_swung_at_for_ever() {
    // The server's monster stands behind a door frame: the swings go out and nothing comes back.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 2.0)]);
    f.field.monsters[0].in_sight = Some(true);
    f.ghosts = vec![1];
    let to = f.field.monsters[0].place.expect("placed");
    on(&mut f);
    let walk = Command::Walk {
        to,
        within: 1.0,
        drops: false,
    };
    let mut ticks = 0;
    while count(&f, &walk) == 0 && ticks < 200 {
        // It strikes at the character, which evades it each time.
        if ticks % 25 == 0 {
            f.event(CombatEvent::Evaded {
                side: Side::Taken,
                other: None,
                name: "Drudge Skulker".into(),
            });
        }
        f.run(1);
        ticks += 1;
    }
    assert_eq!(count(&f, &walk), 1, "{:?}", f.commands());
    assert!(ticks <= 100, "walked after {ticks} tenths of a second");
    assert!(!logged(&f, "is left alone"));
}

/// The logged case: a Banderling Striker by a door strikes at the character, no swing at it is
/// answered and the step up is cut short at once.
#[test]
fn a_step_up_that_brings_no_blow_is_not_made_again_and_the_stall_ladder_runs() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Banderling Striker", 2.0)]);
    f.field.monsters[0].in_sight = Some(true);
    f.ghosts = vec![1];
    f.refuse_walks = Some(crate::activity::INTERRUPTED.into());
    let stood = f.field.monsters[0].place.expect("placed");
    on(&mut f);
    let peace = Command::Fight(false);
    let mut ticks = 0;
    while count(&f, &peace) == 0 && ticks < 600 {
        // It strikes at the character, which evades it each time, and shifts on its feet.
        if ticks % 34 == 0 {
            f.event(CombatEvent::Evaded {
                side: Side::Taken,
                other: None,
                name: "Banderling Striker".into(),
            });
            let x = stood.x + if ticks % 68 == 0 { 0.1 } else { 0.0 };
            f.field.monsters[0].place = Some(Place { x, ..stood });
        }
        f.run(1);
        ticks += 1;
    }
    let cmds = f.commands();
    let walks = cmds
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count();
    assert_eq!(walks, 1, "{cmds:?}");
    assert!(logged(&f, "to peace and back"));
    assert!(
        ticks <= 250,
        "to peace and back after {ticks} tenths of a second"
    );
    assert!(!logged(&f, "is left alone"));
}

#[test]
fn an_attack_with_no_swing_is_sent_again_two_and_a_half_seconds_after_its_bar_fills_and_six_running(
) {
    // A swing still playing is waited for as a run is.
    for (running, swinging, due) in [
        (false, false, 31..=38),
        (true, false, 55..=75),
        (false, true, 55..=75),
    ] {
        let at = unanswered_attack_let_go(running, swinging);
        assert!(
            due.contains(&at),
            "running {running}, swinging {swinging}: after {at} ticks"
        );
    }
}

/// The ticks until an attack no server answers is cancelled, with the character `running`,
/// `swinging` or standing still.
fn unanswered_attack_let_go(running: bool, swinging: bool) -> i32 {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut f);
    let attacks = |f: &Fight| {
        f.commands()
            .iter()
            .filter(|c| matches!(c, Command::Attack { .. }))
            .count()
    };
    let mut ticks = 0;
    while attacks(&f) == 0 {
        f.run(1);
        ticks += 1;
        assert!(ticks < 100, "an attack went out: {:?}", f.commands());
    }
    // From here the server answers nothing and the monster keeps hitting.
    f.serving = false;
    f.character.animating = swinging;
    let sent = f.commands().len();
    let mut cancelled = None;
    for tick in 0..120 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        if running {
            f.world.obs.position.as_mut().expect("placed").x += 0.4;
        }
        f.run(1);
        if f.commands()[sent..].contains(&Command::CancelAttack) {
            cancelled = Some(tick);
            break;
        }
    }
    let at = cancelled.unwrap_or_else(|| panic!("{:?}", f.commands()));
    // One attack went out unanswered.
    let unanswered = f.commands()[sent..]
        .iter()
        .filter(|c| matches!(c, Command::Attack { .. }))
        .count();
    assert_eq!(unanswered, 1, "{:?}", f.commands());
    at
}

#[test]
fn a_shot_at_point_blank_with_no_answer_is_sent_again_after_three_and_a_half_seconds() {
    for (metres, due) in [(2.0, 33..=40), (8.0, 55..=75)] {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", metres)]);
        f.field.weapons.retain(|w| w.id != SWORD);
        for w in &mut f.field.weapons {
            w.held = w.arm == Arm::Missile;
        }
        f.character.stance = Stance::Missile;
        f.set();
        on(&mut f);
        while !f
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Attack { .. }))
        {
            f.run(1);
        }
        f.serving = false;
        let let_go = (0..120).find(|_| {
            f.run(1);
            f.commands().contains(&Command::CancelAttack)
        });
        assert!(
            let_go.is_some_and(|t| due.contains(&t)),
            "{metres} m: {let_go:?} {:?}",
            f.commands()
        );
    }
}

#[test]
fn a_shot_at_point_blank_that_landed_is_not_let_go_while_its_answer_is_late() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 2.0)]);
    f.field.weapons.retain(|w| w.id != SWORD);
    for w in &mut f.field.weapons {
        w.held = w.arm == Arm::Missile;
    }
    f.character.stance = Stance::Missile;
    f.set();
    on(&mut f);
    while !f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { .. }))
    {
        f.run(1);
    }
    f.serving = false;
    f.run(28);
    let sent = f.commands().len();
    f.event(CombatEvent::Evaded {
        side: Side::Dealt,
        other: Some(1),
        name: "Drudge Skulker".into(),
    });
    f.run(20);
    assert_eq!(f.commands().len(), sent, "{:?}", f.commands());
}

#[test]
fn the_stall_ladder_sends_again_chooses_again_goes_to_peace_and_takes_the_weapon_up_again_then_rests(
) {
    // It is next to the character and hurts it, so it is never left; nothing the character sends
    // lands.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 1.5)]);
    f.ghosts = vec![1];
    let me = f.character.id;
    on(&mut f);
    let mut first = None;
    for tick in 0..200 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
        if first.is_none() && f.commands().contains(&Command::CancelAttack) {
            first = Some(tick);
        }
    }
    let first = first.expect("the ladder began");
    assert!((60..=75).contains(&first), "began at {first}");
    let cmds = f.commands();
    let step1 = position(&cmds, 0, &Command::CancelAttack).expect("sent again");
    let step2 = position(&cmds, step1 + 1, &Command::CancelAttack).expect("chosen again");
    let step3 = position(&cmds, step2 + 1, &Command::Fight(false)).expect("to peace");
    let step4 = position(
        &cmds,
        step3 + 1,
        &Command::Take {
            item: SWORD,
            container: me,
        },
    )
    .expect("put away");
    assert!(
        matches!(cmds.get(step1 + 1), Some(Command::Attack { .. })),
        "{cmds:?}"
    );
    assert_eq!(cmds.get(step3 + 1), Some(&Command::Ready));
    assert_eq!(cmds.get(step4 + 1), Some(&Command::Wield(SWORD)));
    assert!(logged(
        &f,
        "No blow landed on Drudge Skulker for 6 seconds, so the attack is sent again."
    ));
    assert!(logged(
        &f,
        "Nothing got a blow onto Drudge Skulker, so the fight goes on and tries again in 30 seconds."
    ));
    // The rest: the fight goes on with no step for 30 seconds, then the ladder starts again.
    let cancels = count(&f, &Command::CancelAttack);
    for tick in 0..250 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
    }
    assert_eq!(count(&f, &Command::CancelAttack), cancels);
    assert!(f.struck().len() > 30);
    for tick in 0..100 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
    }
    assert!(count(&f, &Command::CancelAttack) > cancels);
}

/// Run `ticks` with monster `id` hitting the character twice a second.
fn hit_for(f: &mut Fight, id: u32, ticks: usize) {
    for tick in 0..ticks {
        if tick % 5 == 0 {
            f.hit_by(id);
        }
        f.run(1);
    }
}

/// Run with monster `id` hitting the character until `text` is logged; the ticks it took.
fn hit_until(f: &mut Fight, id: u32, text: &str) -> usize {
    let mut ticks = 0;
    while !logged(f, text) {
        assert!(ticks < 4000, "never {text}: {:?}", f.commands());
        hit_for(f, id, 1);
        ticks += 1;
    }
    ticks
}

#[test]
fn a_monster_the_walk_never_reaches_is_left_though_it_hits_the_character_and_longer_each_time() {
    // Private issue 8: behind a wall, its own reach goes through and the walk to it stops short.
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Obsidian Gigas", 3.0),
            monster(2, "Banderling Scout", 9.0),
        ],
    );
    f.ghosts = vec![1];
    f.tough(2, 100_000);
    on(&mut f);
    let why = "the walk to it got no nearer than 3.0 meters, so a wall may be in the way.";
    let ticks = hit_until(
        &mut f,
        1,
        &format!("Obsidian Gigas is left alone for a minute: {why}"),
    );
    assert!((85..=110).contains(&ticks), "left after {ticks}");
    // The attack on it is stopped, the weapon stays in hand, and the next monster is fought.
    let cmds = f.commands();
    assert_eq!(count(&f, &Command::CancelAttack), 2, "{cmds:?}");
    assert!(!cmds.contains(&Command::Fight(false)), "{cmds:?}");
    let before = f.struck().len();
    hit_for(&mut f, 1, 500);
    assert_eq!(f.character.stance, Stance::Melee);
    assert!(f.struck()[before..].iter().all(|id| *id == 2));
    assert!(f.struck().len() > before);
    // It is tried again after the minute, and left for longer.
    f.field.monsters.retain(|m| m.id == 1);
    let rests = |f: &mut Fight| {
        let (mut rest, mut longest) = (0, 0);
        for _ in 0..2400 {
            let sent = f.struck().len();
            hit_for(f, 1, 1);
            rest = if f.struck().len() > sent { 0 } else { rest + 1 };
            longest = longest.max(rest);
        }
        longest
    };
    let longest = rests(&mut f);
    assert!((1190..=1260).contains(&longest), "rested {longest}");
}

/// Private issue 8, from range: a caster walked at a monster out of sight that went on hitting it,
/// walk after failed walk. As in RynthAi no walk is made, and nothing is sent at it.
#[test]
fn a_caster_sends_nothing_at_a_monster_out_of_sight_though_it_hits_the_character() {
    let mut m = monster(1, "Obsidian Gigas", 12.0);
    m.in_sight = Some(false);
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..rules(vec![])
        },
        vec![m],
    );
    for w in &mut f.field.weapons {
        w.held = w.id == crate::sample_combat::WAND;
    }
    f.character.stance = Stance::Magic;
    f.refuse_walks = Some("stuck".into());
    on(&mut f);
    hit_for(&mut f, 1, 1000);
    assert!(f.commands().is_empty(), "{:?}", f.commands());
    assert!(!logged(&f, "is left alone"));
}

/// Behind a locked door no way round is asked for: the monster is left until it is in sight.
#[test]
fn a_monster_hitting_through_a_locked_door_is_left_until_it_is_in_sight() {
    let mut m = monster(1, "Drudge Slave", 2.0);
    m.in_sight = Some(false);
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..rules(vec![])
        },
        vec![m],
    );
    for w in &mut f.field.weapons {
        w.held = w.id == crate::sample_combat::WAND;
    }
    f.character.stance = Stance::Magic;
    f.refuse_walks = Some("door_shut".into());
    on(&mut f);
    hit_for(&mut f, 1, 1700);
    assert!(f.commands().is_empty(), "{:?}", f.commands());
    // Come round to the character, it is fought at once.
    f.field.monsters[0].in_sight = Some(true);
    f.refuse_walks = None;
    hit_for(&mut f, 1, 50);
    let cmds = f.commands();
    assert!(
        cmds.iter().any(|c| matches!(c, Command::Cast { .. })),
        "{cmds:?}"
    );
    assert!(
        !cmds.iter().any(|c| matches!(c, Command::Walk { .. })),
        "{cmds:?}"
    );
}

/// A monster out of sight behind a locked door is chosen from nowhere, before the door or a few
/// steps aside of it where the hunt walks on: no walk to it is asked for.
#[test]
fn a_monster_out_of_sight_behind_a_locked_door_is_walked_to_from_nowhere() {
    let mut m = monster(1, "Tan Rat", 11.0);
    m.in_sight = Some(false);
    let mut f = Fight::new(rules(vec![]), vec![m]);
    let before_it = f.world.obs.position.expect("placed");
    f.field.fixtures = vec![Fixture {
        id: 9,
        name: "Door".into(),
        kind: FixtureKind::Door { open: false },
        place: Place {
            x: before_it.x + 5.0,
            ..before_it
        },
        distance: 5.0,
        lever_only: None,
    }];
    let aside = Place {
        y: before_it.y + 9.0,
        ..before_it
    };
    f.refuse_walks = Some("door_shut".into());
    on(&mut f);
    for _ in 0..10 {
        f.world.obs.position = Some(aside);
        f.run(1);
        f.world.obs.position = Some(before_it);
        f.run(12);
    }
    assert!(f.commands().is_empty(), "{:?}", f.commands());
    assert!(!logged(&f, "is left alone"));
}

#[test]
fn a_walk_that_gets_nearer_is_no_reason_to_leave_a_monster() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Obsidian Gigas", 9.0)]);
    f.ghosts = vec![1];
    on(&mut f);
    // Each step closes a metre, then it stands next to the monster.
    for _ in 0..20 {
        let m = &mut f.field.monsters[0];
        m.distance = (m.distance - 1.0).max(1.8);
        hit_for(&mut f, 1, 10);
    }
    assert!(!logged(&f, "is left alone"));
    assert!(logged(&f, "so the fight goes to peace and back"));
}

#[test]
fn after_five_monsters_no_walk_reached_with_no_blow_between_the_ladder_goes_on() {
    let names = ["One", "Two", "Three", "Four", "Five", "Six"];
    let mut f = Fight::new(
        rules(vec![]),
        (1..)
            .zip(names)
            .map(|(id, n)| monster(id, n, 2.9 + 0.1 * id as f32))
            .collect(),
    );
    f.ghosts = (1..=6).collect();
    on(&mut f);
    for (id, name) in (1..).zip(&names[..5]) {
        hit_until(&mut f, id, &format!("{name} is left alone for a minute"));
    }
    let peace = "Still no blow landed on Six, so the fight goes to peace and back.";
    hit_until(&mut f, 6, peace);
    assert!(!logged(&f, "Six is left alone"));
}

#[test]
fn a_still_silent_target_is_a_ghost_and_is_fought_again_once_it_moves() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 3)]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Banderling Scout", 9.0),
        ],
    );
    // The server answers only that the character is busy, and says nothing of the monster.
    f.stuck = vec![1];
    on(&mut f);
    let mut ticks = 0;
    while !f.struck().contains(&2) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    assert!((80..=100).contains(&ticks), "judged after {ticks}");
    assert!(f.commands().contains(&Command::CancelAttack));
    assert!(logged(
        &f,
        "Drudge Skulker seems to be gone from the server, so it is passed over until it moves or the server says anything of it."
    ));
    f.stuck.clear();
    f.run(40);
    f.bury();
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2), "still passed over");
    // It moves: fought again.
    let m = f
        .field
        .monsters
        .iter_mut()
        .find(|m| m.id == 1)
        .expect("there");
    m.distance = 4.0;
    if let Some(p) = m.place.as_mut() {
        p.x += 1.0;
    }
    f.run(20);
    assert_eq!(f.struck().last(), Some(&1));
}

#[test]
fn out_of_range_and_unknown_target_answers_act_at_once() {
    let monsters = || {
        vec![
            monster(1, "Drudge Skulker", 10.0),
            monster(2, "Banderling Scout", 12.0),
        ]
    };
    // With the target lock off, so the one out of reach is fought again once nearer.
    let mut f = Fight::new(
        CombatSettings {
            target_lock: false,
            ..rules(vec![rule("Drudge Skulker", 3)])
        },
        monsters(),
    );
    f.tough(2, 100_000);
    f.refuse.push_back("failed (0x0550)".into());
    on(&mut f);
    f.run(20);
    let struck = f.struck();
    assert_eq!(struck[0], 1);
    assert!(struck[1..].iter().all(|id| *id == 2), "{struck:?}");
    assert!(logged(
        &f,
        "Waiting for Drudge Skulker to come within attack range."
    ));
    // Two metres nearer is not enough; three is.
    f.field.monsters[0].distance = 8.0;
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2));
    f.field.monsters[0].distance = 6.5;
    f.run(20);
    assert_eq!(f.struck().last(), Some(&1));
    // The server does not know the target: passed over as a ghost at once.
    let mut g = Fight::new(rules(vec![rule("Drudge Skulker", 3)]), monsters());
    g.tough(2, 100_000);
    g.refuse.push_back("refused (0x042C)".into());
    on(&mut g);
    g.run(20);
    assert!(g.struck()[1..].iter().all(|id| *id == 2));
    assert!(logged(
        &g,
        "Drudge Skulker seems to be gone from the server"
    ));
}

fn archer(f: &mut Fight, held: bool) {
    for w in &mut f.field.weapons {
        if w.id == BOW {
            w.ammo = ARROW;
            w.held = held;
        } else {
            w.held = w.held && !held;
        }
    }
}

#[test]
fn a_launcher_readies_ammunition_that_fits_and_reloads_when_it_runs_out() {
    const MORE: u32 = 0x5000_2008;
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Longbow".into()),
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    archer(&mut f, false);
    f.field.ammo = vec![
        ammo(QUARRELS, "Quarrels", QUARREL, 50, false),
        ammo(ARROWS, "Arrows", ARROW, 3, false),
        ammo(MORE, "Arrows", ARROW, 2, false),
    ];
    f.tough(1, 100_000);
    on(&mut f);
    f.run(60);
    let cmds = f.commands();
    assert_eq!(
        cmds[..3],
        [Command::Wield(BOW), Command::Wield(ARROWS), Command::Ready],
        "{cmds:?}"
    );
    let reload = position(&cmds, 0, &Command::Wield(MORE)).expect("reloaded");
    let shots = cmds[..reload]
        .iter()
        .filter(|c| matches!(c, Command::Attack { .. }))
        .count();
    assert_eq!(shots, 3, "the first stack shot out: {cmds:?}");
    assert!(matches!(cmds.get(reload + 1), Some(Command::Attack { .. })));
    assert!(!cmds.contains(&Command::Wield(QUARRELS)));
}

#[test]
fn a_launcher_with_no_ammunition_that_fits_is_never_offered_and_says_so() {
    // Auto, with the bow first on the list: it has only quarrels, so the sword fights.
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    auto.damage = Some(DamageType::Pierce);
    let mut f = Fight::new(
        CombatSettings {
            weapons: vec!["Longbow".into(), "Jagged Sword".into()],
            ..rules(vec![auto])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    archer(&mut f, false);
    f.field.ammo = vec![ammo(QUARRELS, "Quarrels", QUARREL, 50, false)];
    on(&mut f);
    f.run(20);
    assert!(!f.commands().contains(&Command::Wield(BOW)));
    assert!(f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    // The bow held and nothing for it: said, and no shot.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    archer(&mut g, true);
    g.field.ammo = vec![ammo(QUARRELS, "Quarrels", QUARREL, 50, false)];
    on(&mut g);
    g.run(20);
    assert!(g.struck().is_empty(), "{:?}", g.commands());
    assert!(logged(&g, "There is no ammunition for the Longbow."));
}

#[test]
fn after_a_launcher_swap_the_new_launchers_ammunition_goes_on() {
    const XBOW: u32 = 0x5000_2009;
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Light Crossbow".into());
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 12.0)]);
    archer(&mut f, true);
    let mut xbow = weapon(
        XBOW,
        "Light Crossbow",
        Arm::Missile,
        DamageType::Pierce,
        false,
    );
    xbow.ammo = QUARREL;
    f.field.weapons.push(xbow);
    f.field.ammo = vec![
        ammo(ARROWS, "Arrows", ARROW, 50, true),
        ammo(QUARRELS, "Quarrels", QUARREL, 50, false),
    ];
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert_eq!(
        cmds[..2],
        [Command::Wield(XBOW), Command::Wield(QUARRELS)],
        "{cmds:?}"
    );
    assert!(cmds
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn a_shield_comes_off_for_a_caster_or_two_hander_and_goes_back_on_beside_the_sword() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![crate::Debuff::Imperil];
    r.damage = Some(DamageType::Slash);
    let mut f = Fight::new(
        rules(vec![r.clone()]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    f.tough(1, 100_000);
    let me = f.character.id;
    on(&mut f);
    f.run(60);
    let cmds = f.commands();
    let off = Command::Take {
        item: BUCKLER,
        container: me,
    };
    assert_eq!(cmds[..2], [off.clone(), Command::Wield(WAND)], "{cmds:?}");
    let sword = position(&cmds, 0, &Command::Wield(SWORD)).expect("the sword back");
    let buckler = position(&cmds, sword, &Command::Wield(BUCKLER)).expect("the buckler back");
    let attack = cmds
        .iter()
        .position(|c| matches!(c, Command::Attack { .. }))
        .expect("fought");
    assert!(buckler < attack, "{cmds:?}");
    assert!(f.field.shields[0].held);
    // A two-handed axe: the buckler comes off and stays off while it is held.
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut g = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 3.0)]);
    g.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    g.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .expect("axe")
        .two_handed = true;
    g.tough(1, 100_000);
    on(&mut g);
    g.run(30);
    assert_eq!(g.commands()[..2], [off.clone(), Command::Wield(AXE)]);
    assert!(!g.commands().contains(&Command::Wield(BUCKLER)));
    // None gives back the shield it took off for the wand; Shield puts one on.
    let mut h = Fight::new(
        CombatSettings {
            off_hand: OffHand::None,
            ..rules(vec![r])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    h.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    h.tough(1, 100_000);
    on(&mut h);
    h.run(60);
    let cmds = h.commands();
    assert_eq!(cmds[..2], [off, Command::Wield(WAND)], "{cmds:?}");
    let sword = position(&cmds, 0, &Command::Wield(SWORD)).expect("the sword back");
    assert!(
        position(&cmds, sword, &Command::Wield(BUCKLER)).is_some(),
        "{cmds:?}"
    );
    assert!(h.field.shields[0].held);
    // One the player left off stays off.
    let mut j = Fight::new(
        CombatSettings {
            off_hand: OffHand::None,
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    j.field.shields = vec![shield(BUCKLER, "Buckler", false)];
    j.tough(1, 100_000);
    on(&mut j);
    j.run(40);
    assert!(!j.commands().contains(&Command::Wield(BUCKLER)));
    let mut k = Fight::new(
        CombatSettings {
            off_hand: OffHand::Shield,
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    k.field.shields = vec![shield(BUCKLER, "Buckler", false)];
    k.tough(1, 100_000);
    on(&mut k);
    k.run(20);
    assert_eq!(k.commands()[..2], [Command::Ready, Command::Wield(BUCKLER)]);
}

#[test]
fn a_picked_two_hander_takes_the_shield_off_and_gives_it_back_with_off_hand_none() {
    let mut axe = rule("Drudge Skulker", 1);
    axe.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut sword = rule("Drudge Skulker", 1);
    sword.weapon = WeaponChoice::Named("Jagged Sword".into());
    let none = |r: MonsterRule| CombatSettings {
        off_hand: OffHand::None,
        ..rules(vec![r])
    };
    let mut f = Fight::new(none(axe), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    f.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .expect("axe")
        .two_handed = true;
    f.tough(1, 1_000_000);
    let me = f.character.id;
    on(&mut f);
    f.run(40);
    let off = Command::Take {
        item: BUCKLER,
        container: me,
    };
    assert_eq!(f.commands()[..2], [off, Command::Wield(AXE)]);
    assert_eq!(count(&f, &Command::Wield(BUCKLER)), 0);
    f.handle.set_settings(none(sword));
    f.run(60);
    assert_eq!(count(&f, &Command::Wield(BUCKLER)), 1, "{:?}", f.commands());
    assert!(f.field.shields[0].held);
}

#[test]
fn a_listed_shield_goes_on_by_itself_and_the_weapon_setting_dual_wields_where_it_is_trained() {
    const AXE: u32 = 0x5000_2021;
    const MACE: u32 = 0x5000_2022;
    let fight = |off_hand: OffHand, list: &[&str], dual: bool, rules_named: Vec<MonsterRule>| {
        let mut f = Fight::new(
            CombatSettings {
                off_hand,
                weapons: list.iter().map(ToString::to_string).collect(),
                ..rules(rules_named)
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        let main = f
            .field
            .weapons
            .iter()
            .find(|w| w.id == SWORD)
            .expect("a sword");
        let same = DamageType::from_mask(main.damage);
        f.field
            .weapons
            .push(weapon(AXE, "Axe", Arm::Melee, DamageType::Fire, false));
        f.field
            .weapons
            .push(weapon(MACE, "Mace", Arm::Melee, same, false));
        f.field.shields = vec![shield(BUCKLER, "Buckler", false)];
        if dual {
            f.character.skills.insert(
                49,
                crate::Skill {
                    trained: true,
                    ..crate::Skill::default()
                },
            );
        }
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        f.run(60);
        f.commands()
            .into_iter()
            .filter(|c| matches!(c, Command::Wield(_) | Command::WieldOff(_)))
            .collect::<Vec<_>>()
    };
    let sword = f_sword();
    let all = [sword.as_str(), "Axe", "Mace", "Buckler"];
    assert_eq!(
        fight(OffHand::Auto, &all, true, vec![]),
        [Command::Wield(BUCKLER)]
    );
    assert_eq!(
        fight(OffHand::Auto, &all[..3], true, vec![]),
        [],
        "none listed"
    );
    // The partner has the main weapon's damage type before the list's order.
    assert_eq!(
        fight(OffHand::Weapon, &all, true, vec![]),
        [Command::WieldOff(MACE)]
    );
    assert_eq!(
        fight(OffHand::Weapon, &all, false, vec![]),
        [Command::Wield(BUCKLER)],
        "Dual Wield is not trained"
    );
    // One a rule picks by name is kept for the main hand.
    let mut r = rule("Banderling", 1);
    r.weapon = WeaponChoice::Named("Mace".into());
    assert_eq!(
        fight(OffHand::Weapon, &all, true, vec![r]),
        [Command::WieldOff(AXE)]
    );
}

/// The name of the sword the tests' character holds.
fn f_sword() -> String {
    let f = Fight::new(rules(vec![]), vec![]);
    let sword = f.field.weapons.iter().find(|w| w.id == SWORD);
    sword.expect("a sword").name.clone()
}

/// `ShieldBackAfterDeath`: the shield worn at a death goes back on once it is carried again,
/// and not when something else is worn by then.
#[test]
fn the_shield_worn_at_a_death_goes_back_on_once_it_is_in_the_pack_again() {
    const KITE: u32 = 0x5000_2011;
    let fight = |died: bool, other: bool| {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
        f.field.shields = vec![shield(BUCKLER, "Buckler", true)];
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        f.run(20);
        // It dropped with the corpse, and is looted a while later.
        f.field.shields.clear();
        f.world.obs.deaths += u32::from(died);
        f.run(100);
        assert_eq!(count(&f, &Command::Wield(BUCKLER)), 0);
        if other {
            f.field.shields.push(shield(KITE, "Kite Shield", true));
            f.run(10);
            f.field.shields.clear();
        }
        f.field.shields.push(shield(BUCKLER, "Buckler", false));
        f.run(100);
        count(&f, &Command::Wield(BUCKLER))
    };
    assert_eq!(fight(true, false), 1);
    assert_eq!(fight(true, true), 0, "another shield was put on");
    assert_eq!(fight(false, false), 0, "no death");
}

#[test]
fn a_shield_the_packs_have_no_room_for_stays_on_and_the_sword_fights() {
    let mut debuffs = rule("Drudge Skulker", 1);
    debuffs.debuffs = vec![crate::Debuff::Imperil];
    debuffs.damage = Some(DamageType::Slash);
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    for r in [debuffs, named] {
        let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
        f.field.shields = vec![shield(BUCKLER, "Buckler", true)];
        for w in &mut f.field.weapons {
            w.two_handed |= w.id == AXE;
        }
        f.no_room = true;
        f.tough(1, 100_000);
        on(&mut f);
        f.run(100);
        let cmds = f.commands();
        let stows = cmds.iter().filter(|c| matches!(c, Command::Take { .. }));
        assert!(stows.count() <= 3, "{cmds:?}");
        assert!(f.field.shields[0].held);
        assert!(
            cmds.iter().any(|c| matches!(c, Command::Attack { .. })),
            "{cmds:?}"
        );
    }
}

#[test]
fn a_swap_needs_a_fifth_more_through_and_is_not_undone_within_twenty_seconds() {
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let fight = |shares: &Shares| {
        let mut f = Fight::new(
            rules(vec![auto.clone()]),
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.handle.set_weaknesses(Box::new(shares.clone()));
        f.tough(1, 1_000_000);
        f.blow = 1;
        f
    };
    // A tenth more is not worth a swap.
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 1.0), (DamageType::Fire, 1.1)]);
    let mut f = fight(&shares);
    on(&mut f);
    f.run(30);
    assert!(!f.commands().contains(&Command::Wield(AXE)));
    // Three tenths more is.
    shares.set(&[(DamageType::Slash, 1.0), (DamageType::Fire, 1.3)]);
    f.run(30);
    assert_eq!(count(&f, &Command::Wield(AXE)), 1, "{:?}", f.commands());
    // The sword much better again: not taken straight back up on the same monster.
    shares.set(&[(DamageType::Slash, 2.0), (DamageType::Fire, 1.3)]);
    f.run(150);
    assert_eq!(count(&f, &Command::Wield(SWORD)), 0);
    f.run(60);
    assert_eq!(count(&f, &Command::Wield(SWORD)), 1, "after 20 seconds");
}

#[test]
fn a_weapon_that_will_not_come_to_hand_rests_after_three_tries() {
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.refuse_wield = vec![AXE];
    f.refuse_wield_with = Some(0x0051);
    f.tough(1, 1_000_000);
    f.blow = 1;
    on(&mut f);
    f.run(100);
    assert_eq!(count(&f, &Command::Wield(AXE)), 3);
    assert!(logged(
        &f,
        "The Fire Axe could not be equipped after 3 attempts. Auto-Combat will skip it for a minute."
    ));
    assert!(f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    for _ in 0..12 {
        f.run(100);
    }
    assert!(
        count(&f, &Command::Wield(AXE)) > 3,
        "tried again after the rest"
    );
}

#[test]
fn a_weapon_picked_by_name_is_tried_whatever_its_requirement_reads_and_auto_never_picks_one_unmet()
{
    let unmet = |f: &mut Fight| {
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == AXE)
            .expect("axe")
            .unmet = Some("it needs 300 Heavy Weapons.".into());
    };
    let fight = |rules: CombatSettings, refused: bool| {
        let mut f = Fight::new(rules, vec![monster(1, "Drudge Skulker", 3.0)]);
        unmet(&mut f);
        if refused {
            f.refuse_wield = vec![AXE];
        }
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        f.run(40);
        f
    };
    let axe = || WeaponChoice::Named("Fire Axe".into());
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = axe();
    // The reading was wrong: the axe is fought with, by a rule or as the Default row's.
    let f = fight(rules(vec![named.clone()]), false);
    assert_eq!(f.field.held().map(|w| w.id), Some(AXE));
    let mut any = MonsterRule::anything_else();
    any.weapon = axe();
    let f = fight(rules(vec![rule("Drudge Skulker", 1), any]), false);
    assert_eq!(f.field.held().map(|w| w.id), Some(AXE));
    // The server says no: it stays in the pack and the fight goes on.
    let mut f = fight(rules(vec![named]), true);
    assert_eq!(count(&f, &Command::Wield(AXE)), 1, "{:?}", f.commands());
    let said = "The Fire Axe could not be equipped: it needs 300 Heavy Weapons. Auto-Combat will skip it for 10 minutes.";
    assert!(logged(&f, said));
    assert!(f.struck().contains(&1));
    // A buff that lets it be wielded ends the wait.
    f.refuse_wield.clear();
    for w in &mut f.field.weapons {
        w.unmet = None;
    }
    f.run(40);
    assert_eq!(f.field.held().map(|w| w.id), Some(AXE));
    // Nor by Auto, where it would be best.
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut g = Fight::new(rules(vec![auto]), vec![monster(1, "Drudge Skulker", 3.0)]);
    unmet(&mut g);
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 0.5), (DamageType::Fire, 1.5)]);
    g.handle.set_weaknesses(Box::new(shares.clone()));
    g.tough(1, 100_000);
    on(&mut g);
    g.run(20);
    assert!(!g.commands().contains(&Command::Wield(AXE)));
    // One Auto picked that the server says the skill is too low for is left for half an hour.
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut h = Fight::new(rules(vec![auto]), vec![monster(1, "Drudge Skulker", 3.0)]);
    h.handle.set_weaknesses(Box::new(shares));
    h.refuse_wield = vec![AXE];
    h.tough(1, 1_000_000);
    h.blow = 1;
    on(&mut h);
    h.run(1000);
    assert_eq!(count(&h, &Command::Wield(AXE)), 1);
    assert!(logged(
        &h,
        "The Fire Axe could not be equipped because the server requires a higher skill level to wield it. Auto-Combat will skip it for 30 minutes."
    ));
}

#[test]
fn a_picked_weapon_that_cant_be_used_is_told_of_in_chat_once() {
    let fight = |pick: WeaponChoice, change: &dyn Fn(&mut Fight)| {
        let mut r = rule("Drudge Skulker", 1);
        r.weapon = pick;
        let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
        f.handle.set_weaknesses(Box::new({
            let shares = Shares::default();
            shares.set(&[(DamageType::Slash, 0.5), (DamageType::Fire, 1.5)]);
            shares
        }));
        change(&mut f);
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        // Past the minute a refused pick rests, so it is refused again.
        f.run(1500);
        assert!(f.struck().contains(&1), "fought on: {:?}", f.commands());
        f.handle.take_kit_lines()
    };
    let named = |n: &str| WeaponChoice::Named(n.into());
    let refuse = |f: &mut Fight| f.refuse_wield = vec![AXE];
    assert_eq!(
        fight(named("Fire Axe"), &refuse),
        ["The Fire Axe could not be equipped because the server requires a higher skill level to wield it. Auto-Combat will skip it for a minute."]
    );
    assert_eq!(
        fight(named("Lost Mace"), &|_| ()),
        ["The Lost Mace selected for Drudge Skulker is missing from your packs. Switching weapons."]
    );
    let empty = |f: &mut Fight| {
        for w in &mut f.field.weapons {
            if w.id == BOW {
                w.ammo = ARROW;
            }
        }
    };
    assert_eq!(
        fight(named("Longbow"), &empty),
        ["No ammunition is available for the Longbow selected for Drudge Skulker. Switching weapons."]
    );
    // One the fight chose itself, and a pick that works, say nothing.
    assert!(fight(WeaponChoice::Auto, &refuse).is_empty());
    assert!(fight(named("Fire Axe"), &|_| ()).is_empty());
}

#[test]
fn auto_keeps_to_the_main_kind_so_an_archer_is_not_made_a_swordsman() {
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(rules(vec![auto]), vec![monster(1, "Drudge Skulker", 12.0)]);
    for w in &mut f.field.weapons {
        w.held = w.id == BOW;
    }
    let shares = Shares::default();
    shares.set(&[
        (DamageType::Slash, 2.0),
        (DamageType::Fire, 2.0),
        (DamageType::Pierce, 0.5),
    ]);
    f.handle.set_weaknesses(Box::new(shares));
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert!(
        !cmds.contains(&Command::Wield(SWORD)) && !cmds.contains(&Command::Wield(AXE)),
        "{cmds:?}"
    );
    assert!(cmds
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn a_slayer_of_the_monsters_kind_comes_before_the_table() {
    const OLTHOI: u32 = 31;
    let slayer = |f: &mut Fight, kind: u32| {
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == AXE)
            .expect("axe")
            .slayer = Some((kind, Some(1.5)));
        f.field.monsters[0].species = Some(OLTHOI);
    };
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut f, OLTHOI);
    on(&mut f);
    f.run(10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(AXE)));
    // An Auto rule whose table favours the sword still takes the slayer.
    let mut auto = rule("Olthoi Soldier", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut g = Fight::new(rules(vec![auto]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut g, OLTHOI);
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 2.0), (DamageType::Fire, 0.5)]);
    g.handle.set_weaknesses(Box::new(shares));
    on(&mut g);
    g.run(10);
    assert_eq!(g.commands().first(), Some(&Command::Wield(AXE)));
    // Of two slayers with one bonus, the one of the damage type it is weakest to, whichever is
    // held.
    let mut k = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut k, OLTHOI);
    for w in k.field.weapons.iter_mut().filter(|w| w.id == SWORD) {
        w.slayer = Some((OLTHOI, Some(1.5)));
    }
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 0.5), (DamageType::Fire, 2.0)]);
    k.handle.set_weaknesses(Box::new(shares));
    on(&mut k);
    k.run(10);
    assert_eq!(k.commands().first(), Some(&Command::Wield(AXE)));
    // A slayer of another kind is no slayer here.
    let mut h = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut h, 7);
    on(&mut h);
    h.run(10);
    assert!(!h.commands().contains(&Command::Wield(AXE)));
}

#[test]
fn a_monster_the_stall_ladder_chooses_again_is_passed_over_for_three_seconds_while_there_is_another(
) {
    let pair = vec![
        monster(1, "Drudge Skulker", 1.5),
        monster(2, "Drudge Skulker", 3.0),
    ];
    let mut f = Fight::new(
        CombatSettings {
            attack_settle: std::time::Duration::from_secs(60),
            ..rules(vec![])
        },
        pair,
    );
    f.ghosts = vec![1];
    f.tough(2, 100_000);
    on(&mut f);
    let mut ticks = 0;
    let stood = f.field.monsters[0].place.unwrap_or_default();
    // It keeps moving about, so it is no ghost.
    while !logged(&f, "so it is chosen again") && ticks < 300 {
        let x = f.field.monsters[0].place.map_or(0.0, |p| p.x + 0.1);
        f.field.monsters[0].place = Some(Place { x, ..stood });
        f.run(1);
        ticks += 1;
    }
    assert!(ticks < 300, "{:?}", f.commands());
    assert_eq!(f.struck().last(), Some(&1));
    let then = f.struck().len();
    f.run(20);
    assert_eq!(f.struck().get(then), Some(&2), "{:?}", f.struck());
}

#[test]
fn an_attack_refused_in_the_air_is_not_counted_against_the_monster() {
    let left = |code: &str| {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 1.5)]);
        f.tough(1, 100_000);
        for _ in 0..6 {
            f.refuse.push_back(format!("failed ({code})"));
        }
        on(&mut f);
        f.run(40);
        logged(&f, "is left alone")
    };
    assert!(!left("0x04EB"));
    assert!(left("0x0036"));
}

#[test]
fn slayer_type_40() {
    const DRUDGE: u32 = 3;
    let fight = |name: &str, species: Option<u32>| {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, name, 3.0)]);
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == AXE)
            .expect("axe")
            .slayer = Some((DRUDGE, Some(1.5)));
        f.field.monsters[0].species = species;
        on(&mut f);
        f.run(10);
        f.commands().first() == Some(&Command::Wield(AXE))
    };
    // 40 "Unknown" takes the type its name says, as RynthAi's.
    assert!(fight("Drudge Ravener", Some(40)));
    // A real type wins over the name; a name that says nothing leaves 40.
    assert!(!fight("Drudge Ravener", Some(14)));
    assert!(!fight("Lag Beast", Some(40)));
    // No type known is never guessed from the name.
    assert!(!fight("Drudge Ravener", None));
}

#[test]
fn a_monster_nothing_reaches_is_left_soon_though_each_swing_takes_two_seconds() {
    // The server answers a swing only as it ends, about 2.1 seconds after it went.
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ],
    );
    f.ghosts = vec![1];
    f.serving = false;
    on(&mut f);
    let mut first_swing = None;
    let mut left = None;
    for tick in 0..80 {
        f.after(0.1);
        let swung = f
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Attack { .. }));
        if swung && first_swing.is_none() {
            first_swing = Some(tick);
        }
        // Until the first swing everything is answered at once; then each swing as it ends.
        if !swung || first_swing.is_some_and(|t| (tick - t) % 21 == 20) {
            f.serve();
        }
        if left.is_none() && logged(&f, "nothing sent at it hit it") {
            left = Some(tick);
        }
    }
    let took = left.expect("left") - first_swing.expect("swung");
    assert!(
        took <= 45,
        "left {took} tenths of a second after the first swing"
    );
}

/// A bow in hand with pierce arrows ready and fire arrows in the pack.
fn fire_archer(settings: CombatSettings, shares: &Shares) -> Fight {
    let mut f = Fight::new(settings, vec![monster(1, "Drudge Skulker", 12.0)]);
    f.field.weapons = vec![weapon(
        BOW,
        "Longbow",
        Arm::Missile,
        DamageType::Pierce,
        true,
    )];
    f.field.weapons[0].ammo = ARROW;
    let mut fire = ammo(QUARRELS, "Fire Arrow", ARROW, 100, false);
    fire.damage = DamageType::Fire.mask();
    f.field.ammo = vec![ammo(ARROWS, "Arrow", ARROW, 500, true), fire];
    f.handle.set_weaknesses(Box::new(shares.clone()));
    f.tough(1, 1_000_000);
    f.blow = 1;
    f
}

#[test]
fn arrows_of_what_gets_through_better_are_put_on_at_most_once_in_fifteen_seconds() {
    let shares = Shares::default();
    // Shares near each other are no reason to change.
    shares.set(&[(DamageType::Pierce, 1.0), (DamageType::Fire, 1.005)]);
    let mut f = fire_archer(rules(vec![]), &shares);
    on(&mut f);
    f.run(30);
    assert_eq!(
        count(&f, &Command::Wield(QUARRELS)),
        0,
        "{:?}",
        f.commands()
    );
    shares.set(&[(DamageType::Pierce, 1.0), (DamageType::Fire, 1.5)]);
    f.run(20);
    assert_eq!(
        count(&f, &Command::Wield(QUARRELS)),
        1,
        "{:?}",
        f.commands()
    );
    // The other way about at once: not changed back for 15 seconds.
    shares.set(&[(DamageType::Pierce, 1.5), (DamageType::Fire, 1.0)]);
    f.run(100);
    assert_eq!(count(&f, &Command::Wield(ARROWS)), 0, "{:?}", f.commands());
    f.run(80);
    assert_eq!(count(&f, &Command::Wield(ARROWS)), 1, "{:?}", f.commands());
}

#[test]
fn arrows_of_the_rules_damage_type_are_put_on_without_a_weakness_table() {
    let mut named = rule("Drudge Skulker", 1);
    named.damage = Some(DamageType::Fire);
    let none = Shares::default();
    let mut f = fire_archer(rules(vec![named.clone()]), &none);
    on(&mut f);
    f.run(30);
    assert_eq!(
        count(&f, &Command::Wield(QUARRELS)),
        1,
        "{:?}",
        f.commands()
    );
    // Prismatic arrows strike with the bow's own type, whatever that is.
    let prismatic = |bow: DamageType| {
        let mut g = fire_archer(rules(vec![named.clone()]), &none);
        g.field.weapons[0].damage = bow.mask();
        g.field.ammo[1].name = "Prismatic Arrow".into();
        g.field.ammo[1].damage = 0;
        on(&mut g);
        g.run(30);
        count(&g, &Command::Wield(QUARRELS))
    };
    assert_eq!(
        prismatic(DamageType::Fire),
        1,
        "in a fire bow they strike fire"
    );
    assert_eq!(
        prismatic(DamageType::Pierce),
        0,
        "in a plain bow they pierce"
    );
    // With neither a rule's type nor a table, what is ready stays.
    let mut h = fire_archer(rules(vec![]), &none);
    on(&mut h);
    h.run(30);
    assert_eq!(
        count(&h, &Command::Wield(QUARRELS)),
        0,
        "{:?}",
        h.commands()
    );
}

#[test]
fn a_monster_nearly_dead_is_finished_with_the_weapon_in_hand_unless_its_rule_names_another() {
    let axe = || WeaponChoice::Named("Fire Axe".into());
    let fight = |keep: f32, weapon: WeaponChoice| {
        let mut named = rule("Drudge Skulker", 1);
        named.weapon = weapon;
        let mut f = Fight::new(
            CombatSettings {
                keep_weapon_under: keep,
                ..rules(vec![named])
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        let shares = Shares::default();
        shares.set(&[(DamageType::Slash, 0.5), (DamageType::Fire, 2.0)]);
        f.handle.set_weaknesses(Box::new(shares));
        f.wound(1, 200_000, 1_000_000);
        f.blow = 1;
        f
    };
    let usual = crate::sample_combat::settings().keep_weapon_under;
    let mut f = fight(usual, WeaponChoice::Auto);
    on(&mut f);
    f.run(30);
    assert_eq!(count(&f, &Command::Wield(AXE)), 0, "{:?}", f.commands());
    assert!(f.struck().contains(&1), "{:?}", f.commands());
    // Healthier than a quarter, the swap goes ahead.
    f.wound(1, 500_000, 1_000_000);
    f.run(30);
    assert_eq!(count(&f, &Command::Wield(AXE)), 1, "{:?}", f.commands());
    // Set to nothing, it never holds back.
    for (keep, weapon) in [(0.0, WeaponChoice::Auto), (usual, axe())] {
        let mut g = fight(keep, weapon);
        on(&mut g);
        g.run(30);
        assert_eq!(count(&g, &Command::Wield(AXE)), 1, "{:?}", g.commands());
    }
}

#[test]
fn a_rule_may_leave_the_off_hand_alone_where_the_fight_keeps_a_shield() {
    let mut r = rule("Drudge Skulker", 1);
    r.off_hand = Some(OffHand::None);
    let fight = |rs: Vec<MonsterRule>| {
        let mut f = Fight::new(
            CombatSettings {
                off_hand: OffHand::Shield,
                ..rules(rs)
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.field.shields = vec![shield(BUCKLER, "Buckler", false)];
        f.tough(1, 100_000);
        on(&mut f);
        f.run(20);
        count(&f, &Command::Wield(BUCKLER))
    };
    assert!(fight(vec![]) > 0, "the fight's own setting");
    assert_eq!(fight(vec![r.clone()]), 0);
    // With that monster dead the fight's own setting stands again.
    let mut f = Fight::new(
        CombatSettings {
            off_hand: OffHand::Shield,
            ..rules(vec![r])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.field.shields = vec![shield(BUCKLER, "Buckler", false)];
    on(&mut f);
    f.run(200);
    assert!(
        f.field.monster(1).is_none_or(|m| m.health == Some(0.0)),
        "it died"
    );
    assert!(count(&f, &Command::Wield(BUCKLER)) > 0);
}

#[test]
fn the_items_lists_caster_and_shield_are_taken_first_and_leave_the_weapons_to_pick_alone() {
    const BONE: u32 = 0x5000_2010;
    const KITE: u32 = 0x5000_2011;
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![crate::combat::Debuff::Imperil];
    let listed = |names: &[&str]| CombatSettings {
        weapons: names.iter().map(|n| (*n).to_owned()).collect(),
        ..rules(vec![r.clone()])
    };
    let fight = |s: CombatSettings| {
        let mut f = Fight::new(s, vec![monster(1, "Drudge Skulker", 3.0)]);
        f.field.weapons.push(weapon(
            BONE,
            "Bone Wand",
            Arm::Caster,
            DamageType::Other(0),
            false,
        ));
        f.tough(1, 100_000);
        f
    };
    // With no list the first caster carried debuffs; the list's caster goes first.
    let mut f = fight(rules(vec![r.clone()]));
    on(&mut f);
    f.run(10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(WAND)));
    let mut g = fight(listed(&["Bone Wand", "Sword Sold Long Ago"]));
    on(&mut g);
    g.run(30);
    assert_eq!(
        g.commands().first(),
        Some(&Command::Wield(BONE)),
        "{:?}",
        g.commands()
    );
    // A list of only casters and items gone leaves every weapon to fight with: the sword comes
    // back.
    assert!(
        g.commands().contains(&Command::Wield(SWORD)),
        "{:?}",
        g.commands()
    );
    // The Shield off hand puts on the list's shield before the first carried.
    let mut k = Fight::new(
        CombatSettings {
            off_hand: OffHand::Shield,
            weapons: vec!["Kite Shield".into()],
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    k.field.shields = vec![
        shield(BUCKLER, "Buckler", false),
        shield(KITE, "Kite Shield", false),
    ];
    k.tough(1, 100_000);
    on(&mut k);
    k.run(20);
    assert!(
        k.commands().contains(&Command::Wield(KITE)),
        "{:?}",
        k.commands()
    );
    assert!(!k.commands().contains(&Command::Wield(BUCKLER)));
}

#[test]
fn a_mages_listed_wands_are_chosen_by_the_damage_they_do_and_a_slayer_wand_comes_first() {
    use crate::combat::{Shape, SpellKind};
    use crate::sample_combat::spell;
    const FROST: u32 = 0x5000_2101;
    const NETHER: u32 = 0x5000_2102;
    const FROST_BOLT: u32 = 0x1201;
    const KIND: u32 = 7;
    // A mage listing a fire wand, held, then a frost wand with a bonus to cold and a nether one,
    // without Void Magic.
    let mage = |slayer_element: bool| {
        let mut auto = rule("Drudge Skulker", 1);
        auto.weapon = WeaponChoice::Auto;
        let mut f = Fight::new(
            CombatSettings {
                weapons: vec![
                    "Ivory Wand".into(),
                    "Frost Wand".into(),
                    "Nether Wand".into(),
                ],
                slayer_element,
                ..rules(vec![auto])
            },
            vec![monster(1, "Drudge Skulker", 12.0)],
        );
        for w in &mut f.field.weapons {
            w.held = w.id == WAND;
            if w.id == WAND {
                w.damage = DamageType::Fire.mask();
            }
        }
        f.field.weapons.push(Weapon {
            elemental: Some(1.3),
            ..weapon(FROST, "Frost Wand", Arm::Caster, DamageType::Cold, false)
        });
        f.field.weapons.push(weapon(
            NETHER,
            "Nether Wand",
            Arm::Caster,
            DamageType::Nether,
            false,
        ));
        f.field.spells.push(spell(
            FROST_BOLT,
            "Frost Bolt V",
            SpellKind::Attack(Shape::Bolt, DamageType::Cold),
            5,
        ));
        // Weakest to Nether, then Cold.
        let shares = Shares::default();
        shares.set(&[
            (DamageType::Fire, 1.0),
            (DamageType::Cold, 2.0),
            (DamageType::Nether, 3.0),
        ]);
        f.handle.set_weaknesses(Box::new(shares));
        f.tough(1, 100_000);
        f.character.mana = (100_000, 100_000);
        f
    };
    let frost_bolts = |f: &Fight| {
        f.commands()
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Command::Cast {
                        spell: FROST_BOLT,
                        ..
                    }
                )
            })
            .count()
    };
    // The frost wand comes out and frost bolts go: the nether wand needs Void Magic.
    let mut f = mage(false);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert!(cmds.contains(&Command::Wield(FROST)), "{cmds:?}");
    assert!(!cmds.contains(&Command::Wield(NETHER)), "{cmds:?}");
    assert!(frost_bolts(&f) > 0, "{cmds:?}");
    // A frost wand with no bonus does no more than frost bolts from the fire wand: no swap.
    let mut e = mage(false);
    e.field
        .weapons
        .iter_mut()
        .find(|w| w.id == FROST)
        .expect("frost wand")
        .elemental = None;
    on(&mut e);
    e.run(20);
    assert!(
        !e.commands().contains(&Command::Wield(FROST)),
        "{:?}",
        e.commands()
    );
    assert!(frost_bolts(&e) > 0, "{:?}", e.commands());
    // The fire wand slays its kind: it is kept, and casts frost, which does the most.
    let slays = |f: &mut Fight| {
        f.field.monsters[0].species = Some(KIND);
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == WAND)
            .expect("wand")
            .slayer = Some((KIND, Some(1.5)));
    };
    let mut g = mage(false);
    slays(&mut g);
    on(&mut g);
    g.run(20);
    assert!(
        !g.commands().contains(&Command::Wield(FROST)),
        "{:?}",
        g.commands()
    );
    assert!(frost_bolts(&g) > 0, "{:?}", g.commands());
    // Slayer Must Match Element: the element wanted is Cold, which the frost wand has.
    let mut h = mage(true);
    slays(&mut h);
    on(&mut h);
    h.run(20);
    assert!(
        h.commands().contains(&Command::Wield(FROST)),
        "{:?}",
        h.commands()
    );
}

// ---- Missile ammunition crafting ----

const HEADS: u32 = 0x5000_3101;
const SHAFTS: u32 = 0x5000_3102;

/// An archer with the bow in hand, nothing in the ammunition slot and bundles for plain arrows.
fn fletcher(monsters: Vec<Monster>, bundles: u32) -> Fight {
    use crate::combat::fletching::Bundle;
    let mut f = Fight::new(rules(vec![]), monsters);
    archer(&mut f, true);
    f.field.fletching = vec![
        Bundle {
            id: HEADS,
            name: "Bundle of Arrowheads".into(),
            count: bundles,
        },
        Bundle {
            id: SHAFTS,
            name: "Bundle of Arrowshafts".into(),
            count: bundles,
        },
    ];
    f
}

fn combines(f: &Fight) -> usize {
    f.commands()
        .iter()
        .filter(|c| {
            **c == Command::UseOn {
                item: HEADS,
                target: SHAFTS,
            }
        })
        .count()
}

#[test]
fn a_bow_with_nothing_to_shoot_crafts_from_the_bundles_wields_them_and_shoots() {
    use crate::sample_combat::FLETCHED;
    let mut f = fletcher(vec![monster(1, "Drudge Skulker", 12.0)], 5);
    f.tough(1, 100_000);
    on(&mut f);
    f.run(120);
    let cmds = f.commands();
    let first = position(
        &cmds,
        0,
        &Command::UseOn {
            item: HEADS,
            target: SHAFTS,
        },
    )
    .expect("crafted");
    let wield = position(&cmds, first, &Command::Wield(FLETCHED)).expect("wielded");
    assert!(
        cmds[wield..]
            .iter()
            .any(|c| matches!(c, Command::Attack { target: 1, .. })),
        "{cmds:?}"
    );
    assert!(
        (1..=2).contains(&combines(&f)),
        "the empty slot makes two combines at most: {cmds:?}"
    );
    assert!(f.field.ammo.iter().any(|a| a.id == FLETCHED && a.held));
}

#[test]
fn an_elemental_bow_shoots_its_own_element_before_what_the_monster_is_weak_to() {
    let fight = |bow: DamageType, elemental: bool, rule_wants: Option<DamageType>| {
        let shares = Shares::default();
        shares.set(&[(DamageType::Pierce, 1.0), (DamageType::Fire, 2.0)]);
        if bow == DamageType::Fire {
            shares.set(&[(DamageType::Pierce, 2.0), (DamageType::Fire, 1.0)]);
        }
        let mut named = rule("Drudge Skulker", 1);
        named.damage = rule_wants;
        let mut f = fire_archer(rules(vec![named]), &shares);
        f.field.weapons[0].damage = bow.mask();
        f.field.weapons[0].elemental_bow = elemental;
        on(&mut f);
        f.run(30);
        count(&f, &Command::Wield(QUARRELS))
    };
    assert_eq!(fight(DamageType::Fire, true, None), 1, "a fire bow");
    assert_eq!(
        fight(DamageType::Fire, true, Some(DamageType::Pierce)),
        0,
        "the rule's damage type comes first"
    );
    assert_eq!(fight(DamageType::Pierce, false, None), 1, "a plain bow");
    assert_eq!(fight(DamageType::Pierce, true, None), 0, "a pierce bow");
}

#[test]
fn a_launcher_with_its_own_ammunition_carried_counts_as_its_own_element() {
    let f = fire_archer(rules(vec![]), &Shares::default());
    let shoots = |bow: DamageType, quiver: bool, ready: bool| {
        let mut field = f.field.clone();
        field.weapons[0].damage = bow.mask();
        field.quiver = quiver;
        field.ammo[0].held = ready;
        field.load_launchers();
        (field.weapons[0].shoots, field.weapons[0].shoots_by_rule)
    };
    let (pierce, fire) = (DamageType::Pierce.mask(), DamageType::Fire.mask());
    assert_eq!(
        shoots(DamageType::Fire, false, true),
        (Some(fire), Some(pierce | fire))
    );
    assert_eq!(
        shoots(DamageType::Pierce, false, true),
        (Some(pierce), Some(pierce))
    );
    // The quiver's are prismatic, and what is ready is shot first.
    assert_eq!(
        shoots(DamageType::Cold, true, false),
        (Some(DamageType::Cold.mask()), Some(DamageType::Cold.mask()))
    );
    assert_eq!(
        shoots(DamageType::Cold, true, true),
        (Some(pierce), Some(pierce))
    );
}

#[test]
fn a_stack_that_runs_out_is_followed_by_more_of_the_same_kind() {
    const MORE: u32 = 0x5000_2008;
    let mut f = fletcher(vec![monster(1, "Drudge Skulker", 12.0)], 0);
    f.field.fletching.clear();
    f.field.ammo = vec![
        ammo(ARROWS, "Greater Arrow", ARROW, 3, true),
        ammo(QUARRELS, "Deadly Arrow", ARROW, 500, false),
        ammo(MORE, "greater arrow", ARROW, 200, false),
    ];
    f.tough(1, 1_000_000);
    f.blow = 1;
    on(&mut f);
    f.run(200);
    assert_eq!(count(&f, &Command::Wield(MORE)), 1, "{:?}", f.commands());
    assert_eq!(
        count(&f, &Command::Wield(QUARRELS)),
        0,
        "{:?}",
        f.commands()
    );
}

#[test]
fn ammunition_that_ran_out_is_made_between_fights_and_put_back_on_at_the_next() {
    let mut f = fletcher(vec![monster(1, "Drudge Skulker", 12.0)], 20);
    f.field.ammo = vec![
        ammo(ARROWS, "Arrow", ARROW, 3, true),
        ammo(QUARRELS, "Greater Arrow", ARROW, 500, false),
    ];
    f.tough(1, 1_000_000);
    f.blow = 1;
    on(&mut f);
    f.run(200);
    assert_eq!(
        count(&f, &Command::Wield(QUARRELS)),
        1,
        "the fight goes on with what is carried: {:?}",
        f.commands()
    );
    assert_eq!(combines(&f), 0, "none is made in a fight");
    // The fight over, two combines of the first kind, with Make ammo when low off.
    f.field.monsters.clear();
    f.run(400);
    assert!(logged(&f, "(the Arrow ran out)"), "{:?}", f.commands());
    assert_eq!(combines(&f), 2, "{:?}", f.commands());
    let made = (f.field.ammo.iter().find(|a| a.name == "Arrow"))
        .expect("made")
        .id;
    assert_eq!(count(&f, &Command::Wield(made)), 0);
    f.field.monsters = vec![monster(2, "Drudge Skulker", 12.0)];
    f.tough(2, 1_000_000);
    f.run(100);
    assert_eq!(count(&f, &Command::Wield(made)), 1, "{:?}", f.commands());
}

#[test]
fn the_universal_quiver_shoots_from_an_empty_slot_and_nothing_goes_on() {
    let fight = |carried: Vec<crate::Ammo>| {
        let mut f = fletcher(vec![monster(1, "Drudge Skulker", 12.0)], 5);
        f.field.quiver = true;
        f.field.ammo = carried;
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        f.run(120);
        let shots = f
            .commands()
            .iter()
            .filter(|c| matches!(c, Command::Attack { target: 1, .. }))
            .count();
        assert!(shots > 0, "{:?}", f.commands());
        assert_eq!(combines(&f), 0, "{:?}", f.commands());
        assert!(
            !f.commands().iter().any(|c| matches!(c, Command::Wield(_))),
            "{:?}",
            f.commands()
        );
        f
    };
    fight(Vec::new());
    fight(vec![ammo(ARROWS, "Arrow", ARROW, 50, false)]);
    // Quarrels in the slot would be tried in place of the quiver's.
    let f = fight(vec![ammo(QUARRELS, "Quarrel", QUARREL, 50, true)]);
    assert!(!f.field.ammo[0].held, "{:?}", f.commands());
}

#[test]
fn the_line_for_a_bow_with_nothing_to_shoot_says_crafting_will_try() {
    let mut f = fletcher(vec![monster(1, "Drudge Skulker", 12.0)], 0);
    f.field.fletching.clear();
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    assert!(logged(
        &f,
        "There is no ammunition for the Longbow. Missile crafting will try to make some."
    ));
}

#[test]
fn bundles_make_ammunition_only_with_crafting_on_and_bundles_for_the_launcher_in_hand() {
    use crate::Clock;
    let makes = |bundles, change: fn(&mut Fight)| {
        let mut f = fletcher(Vec::new(), bundles);
        if bundles == 0 {
            f.field.fletching.clear();
        }
        change(&mut f);
        f.set();
        f.handle.ammo_from_bundles(&f.world.obs, f.clock.now())
    };
    assert!(makes(3, |_| {}));
    assert!(!makes(0, |_| {}), "no bundles");
    assert!(
        !makes(3, |f| f.field.fletching.truncate(1)),
        "heads without shafts"
    );
    assert!(
        !makes(3, |f| f
            .field
            .weapons
            .iter_mut()
            .for_each(|w| w.held = false)),
        "no launcher in hand"
    );
    assert!(
        !makes(3, |f| {
            let mut s = f.handle.settings();
            s.ammo.craft = false;
            f.handle.set_settings(s);
        }),
        "crafting is off"
    );
}

#[test]
fn make_ammo_now_with_auto_combat_off_tops_off_once_nothing_is_near() {
    use crate::sample_combat::FLETCHED;
    use crate::Clock;
    let mut f = fletcher(Vec::new(), 20);
    f.field.ammo = vec![ammo(ARROWS, "Arrow", ARROW, 40, true)];
    f.set();
    let (line, ok) = f.handle.ammo_make_now(&f.world.obs, f.clock.now());
    assert!(ok, "{line}");
    f.run(80);
    assert_eq!(
        combines(&f),
        5,
        "460 to go at about 100 a combine: {:?}",
        f.commands()
    );
    let view = f.handle.ammo_view(&f.world.obs, f.clock.now(), false);
    assert_eq!(
        view.last,
        "Make ammo when low made 5 combines of Arrow, about 500 arrows, and stopped because it \
         made the 5 combines planned."
    );
    assert!(!view.running);
    assert!(
        !f.commands().contains(&Command::Wield(FLETCHED)),
        "the arrows in the slot stay there"
    );
}

#[test]
fn make_ammo_now_waits_while_a_monster_is_within_thirty_five_metres() {
    use crate::Clock;
    let mut f = fletcher(vec![monster(1, "Drudge Skulker", 20.0)], 20);
    f.field.ammo = vec![ammo(ARROWS, "Arrow", ARROW, 40, true)];
    f.set();
    assert!(f.handle.ammo_make_now(&f.world.obs, f.clock.now()).1);
    f.run(50);
    assert_eq!(combines(&f), 0);
    let view = f.handle.ammo_view(&f.world.obs, f.clock.now(), false);
    assert!(view.running, "Make ammo now still waits");
    assert!(
        view.status.contains("a monster is 20 m away"),
        "{}",
        view.status
    );
    f.field.monsters.clear();
    f.run(100);
    assert_eq!(combines(&f), 5, "{:?}", f.commands());
}

/// An archer fighting `id` with Hitting the Environment set to `env`, beside another monster.
fn env_archer(missile: crate::combat::EnvResponse) -> Fight {
    let mut f = Fight::new(
        CombatSettings {
            env: crate::combat::EnvRules {
                missile,
                ..crate::combat::EnvRules::default()
            },
            ..rules(vec![])
        },
        vec![
            monster(1, "Drudge Skulker", 15.0),
            monster(2, "Drudge Skulker", 18.0),
        ],
    );
    archer(&mut f, true);
    f.field.ammo = vec![ammo(ARROWS, "Arrows", ARROW, 500, true)];
    f.ghosts = vec![1];
    f.tough(2, 100_000);
    f
}

/// Tick `ticks` times, the server saying of each shot at monster 1 that it struck the
/// environment.
fn shots_hit_the_wall(f: &mut Fight, ticks: usize) {
    let shots = |f: &Fight| f.struck().iter().filter(|id| **id == 1).count();
    let mut said = shots(f);
    for _ in 0..ticks {
        let now = shots(f);
        for _ in said..now {
            f.world
                .obs
                .fight_lines
                .push(format!("{}.", crate::combat::MISSILE_ENV_LINE));
        }
        said = now;
        f.run(1);
    }
}

#[test]
fn missiles_that_keep_hitting_the_environment_walk_closer_once_then_leave_the_monster() {
    let mut f = env_archer(crate::combat::EnvResponse::CloserThenNew);
    on(&mut f);
    shots_hit_the_wall(&mut f, 30);
    // Two hits within the window: a straight move to within 9 m, 6 nearer than its 15, and no
    // way round a wall asked for.
    let moves: Vec<f32> = f
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::MoveTo {
                object: Some(1),
                range,
                drops: false,
                ..
            } => Some(*range),
            _ => None,
        })
        .collect();
    assert_eq!(moves, [9.0], "{:?}", f.commands());
    assert!(!f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Walk { .. })));
    assert!(
        logged(&f, "Moving closer to Drudge Skulker, to 9 m"),
        "{:#?}",
        f.engine.log().lines().map(|l| &l.text).collect::<Vec<_>>()
    );
    // Two more: another monster is in reach, so this one is left for Skip target.
    shots_hit_the_wall(&mut f, 60);
    assert!(
        logged(
            &f,
            "Drudge Skulker is left alone for 30 seconds: missiles keep hitting the walls or objects in the way."
        ),
        "{:?}",
        f.engine.log().lines().map(|l| &l.text).collect::<Vec<_>>()
    );
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2));
    // Pyreal's own rule for a monster nothing reaches stood aside for the response.
    assert!(!logged(&f, "nothing sent at it hit it"));
}

#[test]
fn with_hitting_the_environment_off_its_lines_change_nothing() {
    let mut f = env_archer(crate::combat::EnvResponse::Off);
    on(&mut f);
    shots_hit_the_wall(&mut f, 200);
    assert!(!f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Walk { .. })));
    assert!(!logged(&f, "keep hitting the walls"));
    // Pyreal's own rule leaves it as before.
    assert!(logged(&f, "nothing sent at it hit it"));
}

#[test]
fn spells_that_bring_no_word_leave_the_monster_for_another_with_new_target() {
    let mut f = Fight::new(
        CombatSettings {
            env: crate::combat::EnvRules {
                magic: crate::combat::EnvResponse::NewTarget,
                hits: 3,
                ..crate::combat::EnvRules::default()
            },
            ..rules(vec![])
        },
        vec![
            monster(1, "Drudge Skulker", 12.0),
            monster(2, "Drudge Skulker", 14.0),
        ],
    );
    for w in &mut f.field.weapons {
        w.held = w.id == WAND;
    }
    f.ghosts = vec![1];
    f.tough(2, 100_000);
    on(&mut f);
    let left = "Drudge Skulker is left alone for 30 seconds: spells keep stopping short of it.";
    let mut ticks = 0;
    while !logged(&f, left) && ticks < 300 {
        f.run(1);
        ticks += 1;
    }
    assert!(logged(&f, left), "{:?}", f.commands());
    let at_one = f.struck().iter().filter(|id| **id == 1).count();
    assert!(at_one >= 3, "{at_one} spells before it was left");
    f.run(30);
    assert_eq!(f.struck().last(), Some(&2));
}

#[test]
fn the_environment_response_chooses_as_rynthai_does() {
    use crate::combat::{env_step as step, EnvResponse as R, EnvRules, EnvStep as S};
    let rules = EnvRules::default();
    // Far off: closer by the step; never nearer than Closest.
    assert_eq!(step(R::Closer, 0, 20.0, &rules, true), S::Closer(14.0));
    assert_eq!(step(R::Closer, 0, 7.0, &rules, true), S::Closer(3.0));
    // Already close: another monster, or fought on with none.
    assert_eq!(step(R::Closer, 0, 3.2, &rules, true), S::NewTarget);
    assert_eq!(step(R::Closer, 0, 3.2, &rules, false), S::Keep);
    // New target: another where there is one, else closer.
    assert_eq!(step(R::NewTarget, 0, 20.0, &rules, true), S::NewTarget);
    assert_eq!(step(R::NewTarget, 0, 20.0, &rules, false), S::Closer(14.0));
    // Closer once, then a new target.
    assert_eq!(
        step(R::CloserThenNew, 0, 20.0, &rules, true),
        S::Closer(14.0)
    );
    assert_eq!(step(R::CloserThenNew, 1, 14.0, &rules, true), S::NewTarget);
    assert_eq!(step(R::Off, 0, 20.0, &rules, true), S::Keep);
}

#[test]
fn a_fight_that_begins_as_a_scroll_is_read_takes_its_stance_once_the_reading_ends() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 1.5)]);
    f.character.stance = Stance::Peace;
    f.character.busy = true;
    on(&mut f);
    f.run(20);
    assert_eq!(count(&f, &Command::Ready), 0, "{:?}", f.commands());
    f.character.busy = false;
    f.run(3);
    assert_eq!(count(&f, &Command::Ready), 1, "{:?}", f.commands());
    // One that never ends is not waited for.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 1.5)]);
    f.character.stance = Stance::Peace;
    f.character.busy = true;
    on(&mut f);
    f.run(60);
    assert_eq!(count(&f, &Command::Ready), 1, "{:?}", f.commands());
}

#[test]
fn a_monster_the_server_answers_no_attack_at_is_left_though_it_goes_out_of_range_between_them() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.unanswered = vec![1];
    on(&mut f);
    let left =
        "Drudge Skulker is left alone for 30 seconds: the server did not respond to any attacks against this target.";
    let mut tries = 0;
    while !logged(&f, left) && tries < 20 {
        tries += 1;
        f.run(30);
        f.field.monsters[0].distance = 100.0;
        f.run(8);
        f.field.monsters[0].distance = 3.0;
    }
    let lines = || {
        f.engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
    };
    assert!(logged(&f, left), "{:#?}", lines());
    let silent = |l: &&String| l.contains("let go of attacking");
    assert_eq!(lines().iter().filter(silent).count(), 5);
}

/// An activity that only notes whether a monster close by, or a blow, keeps the others waiting.
struct Onlooker(Rc<RefCell<(bool, bool)>>);

impl crate::Activity<Command> for Onlooker {
    fn id(&self) -> &'static str {
        "onlooker"
    }
    fn name(&self) -> &'static str {
        "Onlooker"
    }
    fn priority(&self) -> crate::Priority {
        crate::Priority::Loot
    }
    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }
    fn want(&mut self, view: &crate::View<'_>) -> Option<crate::Want> {
        *self.0.borrow_mut() = (view.world.threat.close, view.world.threat.struck());
        None
    }
    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Working
    }
    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::More
    }
}

#[test]
fn a_monster_left_alone_keeps_no_one_waiting_until_it_hits_the_character() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.ghosts = vec![1];
    let waits = Rc::new(RefCell::new((false, false)));
    f.engine.add(Box::new(Onlooker(Rc::clone(&waits))));
    on(&mut f);
    f.run(10);
    assert!(waits.borrow().0, "fought, it is a fight");
    left_unreached(&mut f, Some(true));
    f.run(5);
    assert!(!waits.borrow().0, "left alone, it is none");
    f.hit_by(1);
    f.run(2);
    assert!(waits.borrow().0, "hitting the character, it is one again");
}

#[test]
fn a_monster_passed_over_keeps_no_hunt_waiting_though_it_hits_the_character() {
    let gate = |metres: f32| Fixture {
        id: 0x7000_0001,
        name: "Gate".into(),
        kind: FixtureKind::Door { open: false },
        place: Place {
            x: HERE.x + metres,
            ..HERE
        },
        distance: metres,
        lever_only: None,
    };
    let near = || CombatSettings {
        range: 10.0,
        ..rules(vec![])
    };
    for (what, metres, fixtures) in [
        ("behind a closed door", 8.0, vec![gate(4.0)]),
        ("farther than the range", 30.0, vec![]),
    ] {
        let mut f = Fight::new(near(), vec![monster(1, "Se Sclavus", metres)]);
        f.field.fixtures = fixtures;
        let waits = Rc::new(RefCell::new((false, false)));
        f.engine.add(Box::new(Onlooker(Rc::clone(&waits))));
        on(&mut f);
        for _ in 0..5 {
            f.hit_by(1);
            f.run(10);
            assert_eq!(*waits.borrow(), (false, false), "{what}");
        }
        assert!(f.struck().is_empty(), "{what}: not fought");
    }
}

#[test]
fn a_bow_waits_while_the_character_runs_and_the_monster_is_not_left_alone_for_it() {
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Longbow".into()),
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    archer(&mut f, true);
    f.field.ammo = vec![ammo(ARROWS, "Arrows", ARROW, 50, true)];
    f.tough(1, 100_000);
    f.world.obs.on_foot = true;
    on(&mut f);
    f.run(40);
    assert!(f.struck().is_empty(), "{:?}", f.commands());
    assert!(!logged(&f, "left alone"));
    f.world.obs.on_foot = false;
    f.run(10);
    assert!(!f.struck().is_empty(), "{:?}", f.commands());
}

/// The server runs the character in at a monster until it gets there or is told to stop, and the
/// client holds peace back meanwhile. One that ran off past the range is let go of once, at the
/// reach it is kept to, and fought again only back inside the range.
#[test]
fn a_charge_at_a_monster_that_ran_past_the_range_is_cancelled() {
    let step = |f: &mut Fight, metres: f32| {
        let m = &mut f.field.monsters[0];
        m.distance += metres;
        m.place.as_mut().expect("placed").x += metres;
        f.run(1);
        f.field.monsters[0].distance
    };
    let attacks = |c: &[Command]| c.iter().any(|c| matches!(c, Command::Attack { .. }));
    // The range, Disengage Range, whether the server answers the attack, and where it is let go.
    for (range, disengage, answered, end) in [
        (12.0, 0.0, false, 15.0),
        (12.0, 0.0, true, 15.0),
        (12.0, 20.0, false, 20.0),
        (12.0, 5.0, false, 15.0),
    ] {
        let case = format!("{range} {disengage} {answered}");
        let mut f = Fight::new(
            CombatSettings {
                range,
                disengage,
                ..rules(vec![])
            },
            vec![monster(1, "Drudge Skulker", 10.0)],
        );
        f.tough(1, 100_000);
        if !answered {
            f.unanswered = vec![1];
        }
        on(&mut f);
        f.run(10);
        assert!(attacks(&f.commands()), "{case}: rig: it attacks");
        f.character.fighting = true;
        let mut at = 10.0;
        while at < end {
            at = step(&mut f, 0.5);
        }
        assert_eq!(count(&f, &Command::CancelAttack), 0, "{case}: kept at {at}");
        step(&mut f, 0.5);
        f.run(1);
        assert_eq!(count(&f, &Command::CancelAttack), 1, "{case}: let go");
        let sent = f.commands().len();
        for _ in 0..40 {
            at = step(&mut f, 0.5);
        }
        assert_eq!(f.commands().len(), sent, "{case}: {:?}", f.commands());
        // Back past the range it is left; inside it, fought again.
        while at > range + 1.0 {
            at = step(&mut f, -0.5);
        }
        f.run(10);
        assert!(!attacks(&f.commands()[sent..]), "{case}: at {at}");
        step(&mut f, -3.0);
        f.run(70);
        assert!(attacks(&f.commands()[sent..]), "{case}: fought again");
    }
}

/// The attack on a monster past the range is let go of while another inside it is fought next.
#[test]
fn a_monster_past_the_range_gives_way_to_one_inside_it_after_a_cancel() {
    let mut f = Fight::new(
        CombatSettings {
            range: 12.0,
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 5.0)],
    );
    f.tough(1, 100_000);
    on(&mut f);
    f.run(10);
    f.field.monsters[0].distance = 13.0;
    f.field.monsters.push(monster(2, "Drudge Skulker", 11.0));
    let sent = f.commands().len();
    f.run(20);
    let after = f.commands().split_off(sent);
    let cancel = position(&after, 0, &Command::CancelAttack).expect("cancelled");
    assert!(
        after[cancel..]
            .iter()
            .all(|c| !matches!(c, Command::Attack { target, .. } if *target == 1)),
        "{after:?}"
    );
    assert_eq!(f.struck().last(), Some(&2));
}
