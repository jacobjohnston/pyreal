//! Taking turns: a heal stops an action in flight, held actions are chosen again, timeouts are
//! the host's, and the log says who waits on what.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, Shared, TestActivity};
use crate::{ActionKind, Answer, InputKind, LineKind, Priority, GAVE_WAY, PLAYER_TOOK_OVER};

/// Loot picking up a gem, and a heal that wants nothing yet.
fn loot_and_heal(heals_first: bool, kind: ActionKind) -> (Rig, Shared, Shared) {
    let mut r = Rig::new();
    let mut loot = TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot));
    if heals_first {
        loot = loot.heals_first();
    }
    let l = r.add(
        loot,
        Some("a corpse"),
        Some(action(kind, "picking up a gem")),
    );
    let h = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        None,
        Some(action(ActionKind::Use, "using a healing kit")),
    );
    r.on(BotFeature::Loot).unwrap();
    r.on(BotFeature::Vitals).unwrap();
    r.tick();
    assert_eq!(r.world.whats(), ["picking up a gem"]);
    (r, l, h)
}

fn health_low(h: &Shared) {
    let mut s = h.borrow_mut();
    s.want = Some("health is low".into());
    s.urgent = true;
}

/// The routine lines of the log.
fn routine(r: &Rig) -> Vec<String> {
    r.auto
        .log()
        .lines()
        .filter(|l| l.routine && l.kind == LineKind::Decision)
        .map(|l| l.text.clone())
        .collect()
}

#[test]
fn a_heal_stops_an_action_in_flight_that_gives_way_and_goes_at_once() {
    let (mut r, loot, heal) = loot_and_heal(true, ActionKind::PickUp);
    health_low(&heal);
    r.after(0.1);
    assert_eq!(r.world.count("cancel 1"), 1, "{:?}", r.world.calls);
    assert_eq!(loot.borrow().answers, [Answer::Failed(GAVE_WAY.into())]);
    assert_eq!(r.world.whats(), ["picking up a gem", "using a healing kit"]);
    assert_eq!(r.auto.current(), Some("heal"));
    assert!(routine(&r).contains(&"loot gave way to heal: picking up a gem was stopped.".into()));
}

#[test]
fn an_action_that_does_not_give_way_is_waited_for_and_the_log_says_so_once() {
    let (mut r, loot, heal) = loot_and_heal(false, ActionKind::PickUp);
    health_low(&heal);
    for _ in 0..5 {
        r.after(0.1);
    }
    assert_eq!(r.world.whats(), ["picking up a gem"]);
    assert!(loot.borrow().answers.is_empty());
    assert_eq!(r.world.count("cancel 1"), 0);
    let waits: Vec<String> = routine(&r)
        .into_iter()
        .filter(|l| l.contains("waits until"))
        .collect();
    assert_eq!(
        waits,
        ["heal waits until loot has finished picking up a gem."]
    );
    assert!(
        !r.lines(LineKind::Decision)
            .iter()
            .any(|l| l.contains("waits until") && !waits.contains(l)),
        "routine only"
    );
}

#[test]
fn a_want_that_is_not_urgent_does_not_stop_an_action_in_flight() {
    let (mut r, loot, heal) = loot_and_heal(true, ActionKind::PickUp);
    heal.borrow_mut().want = Some("a kit's use is due to be read".into());
    r.run(1.0, 0.1);
    assert_eq!(r.world.whats(), ["picking up a gem"]);
    assert!(loot.borrow().answers.is_empty());
}

#[test]
fn a_give_or_a_trade_in_flight_never_stops_for_a_heal() {
    for kind in [
        ActionKind::Give,
        ActionKind::Trade,
        ActionKind::Chat,
        ActionKind::Mode,
    ] {
        let (mut r, loot, heal) = loot_and_heal(true, kind);
        health_low(&heal);
        r.after(0.1);
        assert_eq!(r.world.whats(), ["picking up a gem"], "{kind:?}");
        assert!(loot.borrow().answers.is_empty(), "{kind:?}");
    }
}

#[test]
fn a_step_back_stops_for_a_heal_though_it_comes_first() {
    let mut r = Rig::new();
    let stay = r.add(
        TestActivity::new("stay alive", Priority::Safety, Some(BotFeature::Combat)).heals_first(),
        Some("health fell fast"),
        Some(action(ActionKind::Move, "stepping back from the fight")),
    );
    let heal = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        None,
        Some(action(ActionKind::Use, "using a healing kit")),
    );
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::Vitals).unwrap();
    r.tick();
    assert_eq!(r.world.whats(), ["stepping back from the fight"]);
    stay.borrow_mut().want = None;
    health_low(&heal);
    r.after(0.1);
    assert_eq!(stay.borrow().answers, [Answer::Failed(GAVE_WAY.into())]);
    assert_eq!(
        r.world.whats(),
        ["stepping back from the fight", "using a healing kit"]
    );
}

#[test]
fn the_combat_and_safety_activities_give_way_to_heals() {
    let (acts, _) = crate::auto_combat::<String>(crate::CombatSettings::default());
    for a in &acts {
        assert!(a.gives_way_to_heals(), "{}", a.name());
    }
    let loot: &dyn crate::Activity<String> = &crate::RynthLoot::default();
    assert!(loot.gives_way_to_heals());
    let buff: &dyn crate::Activity<String> = &crate::AutoBuff::new(crate::BuffSettings::default());
    assert!(buff.gives_way_to_heals());
}

#[test]
fn a_host_timeout_is_no_answer_not_a_failure() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        Some("health is low"),
        Some(action(ActionKind::Use, "using a healing kit")),
    );
    r.on(BotFeature::Vitals).unwrap();
    r.tick();
    r.world.answer_last(Err("timeout"));
    r.after(0.1);
    assert_eq!(a.borrow().answers, [Answer::TimedOut]);
    assert!(Answer::TimedOut.is_soft());
}

#[test]
fn uses_casts_and_stances_wait_rynthai_s_times_and_the_rest_the_host_queue_s() {
    // ActionPacer: a use in the world 5 s, a cast 7 s, a stance change 2 s.
    let s = Duration::from_secs;
    assert_eq!(ActionKind::Use.default_timeout(), s(5));
    assert_eq!(ActionKind::Cast.default_timeout(), s(7));
    assert_eq!(ActionKind::Mode.default_timeout(), s(2));
    assert_eq!(ActionKind::Attack.default_timeout(), s(21));
    assert_eq!(ActionKind::PickUp.default_timeout(), s(21));
    // An attack walked to for ten seconds is still waited for.
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("combat", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge"),
        Some(action(ActionKind::Attack, "attacking a drudge")),
    );
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    r.run(10.0, 0.5);
    assert!(a.borrow().answers.is_empty());
    assert_eq!(r.world.sent.len(), 1);
}

#[test]
fn a_cast_with_no_answer_in_7_seconds_is_let_go_of_by_the_world() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    let id = r.world.sent[0].0;
    r.run(6.5, 0.5);
    assert!(r.world.let_go.is_empty());
    r.run(1.0, 0.5);
    assert_eq!(a.borrow().answers, [Answer::TimedOut]);
    assert_eq!(r.world.let_go, [id]);
    assert_eq!(r.world.count("halt"), 0, "nothing else is stopped");
}

/// A buff cast held while the player has the controls, and a heal by kit that does not wait.
fn held_buff() -> (Rig, Shared, Shared) {
    let mut r = Rig::new();
    let b = r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)).heals_first(),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    let h = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        None,
        Some(action(ActionKind::Use, "using a healing kit")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.on(BotFeature::Vitals).unwrap();
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert!(r.world.sent.is_empty(), "the cast waits for the player");
    (r, b, h)
}

#[test]
fn a_held_action_gives_way_to_a_heal_that_does_not_wait_for_the_player() {
    let (mut r, buff, heal) = held_buff();
    heal.borrow_mut().want = Some("health is low".into());
    r.after(0.1);
    assert_eq!(buff.borrow().answers, [Answer::Failed(GAVE_WAY.into())]);
    assert_eq!(r.world.whats(), ["using a healing kit"]);
    let lines = routine(&r);
    assert!(
        lines.contains(&"buff holds casting Strength Self while you have the controls.".into()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"buff: casting Strength Self gave way to heal.".into()),
        "{lines:?}"
    );
}

#[test]
fn a_held_action_is_chosen_afresh_when_the_players_hold_ends() {
    let (mut r, buff, _) = held_buff();
    r.run(2.5, 0.5);
    assert!(r.world.sent.is_empty());
    let held = routine(&r)
        .iter()
        .filter(|l| l.contains("while you have the controls"))
        .count();
    assert_eq!(held, 1, "said once");
    let asked = buff.borrow().nexts;
    r.run(1.0, 0.5);
    assert_eq!(
        buff.borrow().answers,
        [Answer::Failed(PLAYER_TOOK_OVER.into())]
    );
    assert!(buff.borrow().nexts > asked, "asked again");
    assert_eq!(r.world.whats(), ["casting Strength Self"]);
}

#[test]
fn a_rate_limited_action_says_what_waits_and_goes_when_it_may() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)).heals_first(),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer_last(Ok(()));
    r.after(0.1);
    assert_eq!(r.world.sent.len(), 1, "one cast a second");
    assert!(routine(&r)
        .contains(&"buff waits a moment before the next cast: casting Strength Self.".into()));
    r.run(1.0, 0.1);
    assert_eq!(r.world.sent.len(), 2);
}

/// A character with `health` of 300.
fn health(r: &mut Rig, now: u32) {
    let c = crate::Character {
        health: (now, 300),
        ..crate::Character::default()
    };
    r.world.obs.character = Some(std::sync::Arc::new(c));
}

/// A fight that attacks whenever it has the turn, and a character at full health.
fn fighting() -> (Rig, Shared) {
    let mut r = Rig::new();
    let f = r.add(
        TestActivity::new("fight", Priority::Combat, Some(BotFeature::Combat)),
        Some("a monster"),
        Some(action(ActionKind::Attack, "attacking")),
    );
    r.on(BotFeature::Combat).unwrap();
    health(&mut r, 300);
    r.tick();
    assert_eq!(r.world.whats(), ["attacking"]);
    (r, f)
}

#[test]
fn nothing_acts_while_the_character_is_dead_and_until_5_seconds_after_it_is_back() {
    let (mut r, f) = fighting();
    health(&mut r, 0);
    r.world.obs.deaths = 1;
    r.after(0.1);
    assert_eq!(r.world.count("halt"), 1, "the attack in flight stops");
    assert_eq!(f.borrow().resets, 1);
    r.run(20.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking"]);
    assert_eq!(r.auto.status().line, "Waiting while the character is dead.");
    health(&mut r, 300);
    r.run(4.5, 0.5);
    assert_eq!(r.world.whats(), ["attacking"], "not until 5 seconds after");
    r.run(1.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking", "attacking"]);
    let notes = r.lines(LineKind::Note);
    assert!(notes.contains(
        &"Automation waits while the character is dead, until 5 seconds after it is back."
            .to_owned()
    ));
    assert!(notes.contains(&"The character is back, so automation goes on.".to_owned()));
}

#[test]
fn nothing_acts_during_the_player_s_trip_from_travel_and_until_5_seconds_after_it_lands() {
    let (mut r, f) = fighting();
    r.world.obs.travelling = true;
    r.after(0.1);
    assert_eq!(r.world.count("halt"), 1, "the attack in flight stops");
    assert_eq!(f.borrow().resets, 1);
    r.run(20.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking"]);
    assert_eq!(
        r.auto.status().line,
        "Waiting while your trip from Travel is under way."
    );
    // The trip ends with its recall: the wait counts from the landing.
    r.world.obs.travelling = false;
    r.world.obs.portal_space = true;
    r.run(10.0, 0.5);
    r.world.obs.portal_space = false;
    r.run(4.5, 0.5);
    assert_eq!(r.world.whats(), ["attacking"], "not until 5 seconds after");
    r.run(1.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking", "attacking"]);
    let notes = r.lines(LineKind::Note);
    assert!(notes.contains(
        &"Automation waits while your trip from Travel is under way, until 5 seconds after it ends."
            .to_owned()
    ));
    assert!(notes.contains(&"Your trip from Travel is over, so automation goes on.".to_owned()));
}

#[test]
fn a_death_counts_even_before_the_health_shows_it_and_the_lifestone_portal_holds_on() {
    let (mut r, _) = fighting();
    r.world.obs.deaths = 1;
    r.after(0.5);
    r.world.obs.portal_space = true;
    r.run(10.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking"]);
    r.world.obs.portal_space = false;
    r.run(4.5, 0.5);
    assert_eq!(r.world.whats(), ["attacking"]);
    r.run(1.0, 0.5);
    assert_eq!(r.world.whats(), ["attacking", "attacking"]);
}

// RynthAi has no portal hold: a portal by itself holds nothing, and only a death's hold lasts
// through the portal space on the way back (RynthAiPlugin.Safety.cs).
#[test]
fn portal_space_by_itself_holds_nothing() {
    let mut r = Rig::new();
    let t = r.add(
        TestActivity::new("travel", Priority::Travel, Some(BotFeature::CombatRoute)),
        Some("a portal"),
        Some(action(ActionKind::Move, "going through the portal")),
    );
    r.on(BotFeature::CombatRoute).unwrap();
    r.tick();
    r.world.obs.portal_space = true;
    r.run(3.0, 0.5);
    assert_eq!(r.world.count("halt"), 0);
    assert_eq!(r.world.count("cancel 1"), 0);
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert_eq!(
        t.borrow().answers,
        [Answer::Done],
        "the journey is answered"
    );
    r.after(0.5);
    assert_eq!(r.world.whats().len(), 2, "the next goes at once");
    let all: Vec<String> = r.auto.log().lines().map(|l| l.text.clone()).collect();
    assert!(!all.iter().any(|l| l.contains("portal space")), "{all:?}");
}

/// A test activity with a kit for its next action, or a cap on how long it starves, or one that
/// chooses its action afresh after a hold.
struct Shaped {
    inner: TestActivity,
    kit: bool,
    starve: Option<Duration>,
    replans: bool,
}

impl crate::Activity<String> for Shaped {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn name(&self) -> &str {
        self.inner.name()
    }

    fn priority(&self) -> Priority {
        self.inner.priority()
    }

    fn feature(&self) -> Option<BotFeature> {
        self.inner.feature()
    }

    fn gives_way_to_heals(&self) -> bool {
        self.inner.gives_way_to_heals()
    }

    fn next_is_kit_or_potion(&self) -> bool {
        self.kit
    }

    fn starves_after(&self) -> Option<Duration> {
        self.starve
    }

    fn replans(&self) -> bool {
        self.replans
    }

    fn want(&mut self, v: &crate::View<'_>) -> Option<crate::Want> {
        self.inner.want(v)
    }

    fn next(&mut self, v: &crate::View<'_>, b: &mut crate::Budget<'_>) -> crate::Step<String> {
        self.inner.next(v, b)
    }

    fn answered(&mut self, a: &Answer, v: &crate::View<'_>) -> crate::After {
        self.inner.answered(a, v)
    }
}

/// Add `a` shaped, wanting `want` and sending `repeat`.
fn shaped(
    r: &mut Rig,
    a: TestActivity,
    kit: bool,
    starve: Option<u64>,
    want: &str,
    repeat: crate::Action<String>,
) -> Shared {
    let s = std::rc::Rc::clone(&a.script);
    {
        let mut b = s.borrow_mut();
        b.want = Some(want.to_owned());
        b.repeat = Some(repeat);
    }
    r.auto.add(Box::new(Shaped {
        inner: a,
        kit,
        starve: starve.map(Duration::from_secs),
        replans: false,
    }));
    s
}

/// Tick every half second for `secs`, the server answering every action at once.
fn served(r: &mut Rig, secs: f64) {
    let mut t = 0.0;
    while t < secs - 1e-9 {
        r.after(0.5);
        for id in r.world.outstanding.clone() {
            r.world.answer(id, Ok(()));
        }
        t += 0.5;
    }
}

fn count(r: &Rig, what: &str) -> usize {
    r.world.whats().iter().filter(|w| *w == what).count()
}

/// A heal under its line that never lands, and a fight, with the character hurt and fighting.
fn heals_and_fight(kit: bool) -> (Rig, Shared) {
    let mut r = Rig::new();
    let heal = shaped(
        &mut r,
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        kit,
        None,
        "health is low",
        action(
            if kit {
                ActionKind::Use
            } else {
                ActionKind::Cast
            },
            "healing",
        ),
    );
    heal.borrow_mut().urgent = true;
    shaped(
        &mut r,
        TestActivity::new("fight", Priority::Combat, Some(BotFeature::Combat)).heals_first(),
        false,
        None,
        "a monster",
        action(ActionKind::Attack, "attacking"),
    );
    r.on(BotFeature::Vitals).unwrap();
    r.on(BotFeature::Combat).unwrap();
    let c = crate::Character {
        health: (100, 300),
        fighting: true,
        ..crate::Character::default()
    };
    r.world.obs.character = Some(std::sync::Arc::new(c));
    (r, heal)
}

#[test]
fn combat_has_the_turn_for_5_seconds_after_6_seconds_of_heals_that_do_not_land() {
    let (mut r, _) = heals_and_fight(false);
    served(&mut r, 6.0);
    assert_eq!(
        count(&r, "attacking"),
        0,
        "the heals hold the turn 6 seconds"
    );
    served(&mut r, 5.0);
    let attacks = count(&r, "attacking");
    assert!(attacks >= 5, "combat has the turn: {:?}", r.world.whats());
    let heals = count(&r, "healing");
    served(&mut r, 2.0);
    assert!(
        count(&r, "healing") > heals,
        "the heals again after 5 seconds"
    );
    let all = routine(&r);
    assert!(all.contains(&"No heal has landed for 6 seconds in the fight, so combat has the turn for 5 seconds. Kits and potions still go.".to_owned()), "{all:?}");
    assert!(
        all.contains(&"The heals have the turn again because its 5 seconds are over.".to_owned())
    );
}

/// The character fighting with `health` of 300.
fn hurt(r: &mut Rig, health: u32) {
    r.world.obs.character = Some(std::sync::Arc::new(crate::Character {
        health: (health, 300),
        fighting: true,
        ..crate::Character::default()
    }));
}

#[test]
fn combat_never_has_the_turn_from_the_heals_with_health_very_low() {
    // The developer's death: two kits failed at 21 percent and combat cast in the next turn.
    for kit in [false, true] {
        let (mut r, _) = heals_and_fight(kit);
        hurt(&mut r, 60);
        served(&mut r, 15.0);
        assert_eq!(
            count(&r, "attacking"),
            0,
            "kit {kit}: {:?}",
            r.world.whats()
        );
    }
    // A turn under way ends when health falls under the line.
    let (mut r, _) = heals_and_fight(false);
    served(&mut r, 7.0);
    assert!(routine(&r)
        .iter()
        .any(|l| l.starts_with("No heal has landed")));
    hurt(&mut r, 60);
    served(&mut r, 1.0);
    let attacks = count(&r, "attacking");
    served(&mut r, 4.0);
    assert_eq!(count(&r, "attacking"), attacks, "{:?}", r.world.whats());
    assert!(routine(&r)
        .contains(&"The heals have the turn again because health is very low.".to_owned()));
}

#[test]
fn a_heal_that_lands_or_no_fight_keeps_the_turn_with_the_heals() {
    // Health rises 3 percent every 5 seconds: heals land.
    let (mut r, _) = heals_and_fight(false);
    for i in 0..6 {
        served(&mut r, 5.0);
        let c = crate::Character {
            health: (100 + 10 * (i + 1), 300),
            fighting: true,
            ..crate::Character::default()
        };
        r.world.obs.character = Some(std::sync::Arc::new(c));
    }
    assert_eq!(count(&r, "attacking"), 0);
    // No fight: nothing for combat to do with the turn.
    let (mut r, _) = heals_and_fight(false);
    r.world.obs.character = Some(std::sync::Arc::new(crate::Character {
        health: (100, 300),
        ..crate::Character::default()
    }));
    served(&mut r, 15.0);
    assert_eq!(count(&r, "attacking"), 0);
}

#[test]
fn a_kit_or_potion_takes_turns_with_combat_while_combat_has_the_turn() {
    let (mut r, _) = heals_and_fight(true);
    served(&mut r, 6.0);
    let (kits, attacks) = (count(&r, "healing"), count(&r, "attacking"));
    assert_eq!(attacks, 0);
    served(&mut r, 4.5);
    assert!(count(&r, "healing") > kits, "kits keep going");
    assert!(
        count(&r, "healing") - kits <= 2,
        "at most one kit every 2.5 seconds: {:?}",
        r.world.whats()
    );
    assert!(count(&r, "attacking") > 2, "and combat swings between them");
    let sent = r.world.whats();
    let release = &sent[kits..];
    assert!(
        release
            .windows(2)
            .all(|w| w[0] != w[1] || w[0] == "attacking"),
        "never two kits in a row: {release:?}"
    );
}

#[test]
fn the_heal_hold_counts_through_the_heals_own_waits_between_kits() {
    // The heal is urgent only while it has a kit to use, not while it waits to see it land.
    let (mut r, heal) = heals_and_fight(false);
    for i in 0..14 {
        heal.borrow_mut().urgent = i % 2 == 0;
        served(&mut r, 0.5);
    }
    assert!(count(&r, "attacking") > 0, "{:?}", r.world.whats());
}

#[test]
fn an_activity_with_a_starvation_cap_has_a_turn_once_it_has_waited_that_long() {
    let mut r = Rig::new();
    shaped(
        &mut r,
        TestActivity::new("fight", Priority::Combat, Some(BotFeature::Combat)),
        false,
        None,
        "a monster",
        action(ActionKind::Attack, "attacking"),
    );
    shaped(
        &mut r,
        TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot)),
        false,
        Some(30),
        "a corpse",
        action(ActionKind::Use, "opening a corpse"),
    );
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::Loot).unwrap();
    served(&mut r, 29.0);
    assert_eq!(count(&r, "opening a corpse"), 0);
    served(&mut r, 2.0);
    assert_eq!(count(&r, "opening a corpse"), 1, "{:?}", r.world.whats());
    served(&mut r, 20.0);
    assert_eq!(
        count(&r, "opening a corpse"),
        1,
        "one turn, then the cap again"
    );
    served(&mut r, 11.0);
    assert_eq!(count(&r, "opening a corpse"), 2);
    assert!(
        routine(&r).contains(&"loot waited 30 seconds behind fight, so it has a turn.".to_owned())
    );
}

#[test]
fn a_starving_activity_never_goes_ahead_of_an_urgent_want() {
    let mut r = Rig::new();
    let heal = shaped(
        &mut r,
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        true,
        None,
        "health is low",
        action(ActionKind::Use, "healing"),
    );
    heal.borrow_mut().urgent = true;
    shaped(
        &mut r,
        TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot)),
        false,
        Some(5),
        "a corpse",
        action(ActionKind::Use, "opening a corpse"),
    );
    r.on(BotFeature::Vitals).unwrap();
    r.on(BotFeature::Loot).unwrap();
    served(&mut r, 30.0);
    assert_eq!(count(&r, "opening a corpse"), 0);
}

#[test]
fn a_starvation_turn_is_said_once_while_a_held_action_keeps_it_waiting() {
    // The developer's log: a heal's cast held while the player had the controls, and Auto-Loot's
    // starvation turn said on every tick until the hold ended.
    let mut r = Rig::new();
    let heal = TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals));
    {
        let mut b = heal.script.borrow_mut();
        b.want = Some("health is low".into());
        b.repeat = Some(action(ActionKind::Cast, "going into the magic stance"));
    }
    // Auto-Heal chooses afresh after a hold, as the live one does.
    r.auto.add(Box::new(Shaped {
        inner: heal,
        kit: false,
        starve: None,
        replans: true,
    }));
    shaped(
        &mut r,
        TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot)),
        false,
        Some(3),
        "a corpse",
        action(ActionKind::Use, "opening a corpse"),
    );
    r.on(BotFeature::Vitals).unwrap();
    r.on(BotFeature::Loot).unwrap();
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert!(r.world.sent.is_empty(), "the cast waits for the player");
    // Ticks as often as a frame, past the cap, while the hold lasts.
    for _ in 0..300 {
        r.after(0.02);
    }
    let said = routine(&r)
        .iter()
        .filter(|l| l.ends_with("so it has a turn."))
        .count();
    assert_eq!(said, 1, "{:?}", routine(&r));
}
