use super::*;
use pyreal_automation::HardStop;

fn at(now: f64) -> Seen {
    Seen {
        now,
        deaths: 0,
        alive: true,
        portal: false,
        landblock: Some(1),
        running: false,
    }
}

fn ready() -> Caster {
    Caster {
        knows: true,
        trained: true,
        held: true,
        in_pack: 0,
        magic_mode: true,
        mana: 100,
        cost: 50,
    }
}

fn burden(on: bool, home: Home) -> EndRules {
    let mut r = EndRules::default();
    r.burden.on = on;
    r.burden.home = home;
    r
}

fn carrying(b: u32) -> Facts {
    Facts {
        burden: Some(b),
        ..Facts::default()
    }
}

#[test]
fn the_defaults_are_as_before_and_write_no_key() {
    let (s, why) = EndRules::read(&toml::Table::new());
    assert_eq!((s, why), (EndRules::default(), None));
    assert!([s.burden, s.kits, s.ammo, s.vitae, s.route]
        .iter()
        .all(|r| !r.on && r.home == Home::Stay));
    assert_eq!(s.low_components, Home::Lifestone, "as RynthAi recalls");
    for stop in [
        HardStop::PackFull,
        HardStop::ComponentsOut,
        HardStop::SessionLimit(std::time::Duration::from_secs(1)),
        HardStop::NoProgress {
            activity: String::new(),
        },
    ] {
        assert_eq!(s.after(&stop), Home::Stay);
    }
    let mut doc = toml::Table::new();
    s.write_into(&mut doc);
    assert!(doc.is_empty(), "{doc}");
}

#[test]
fn the_choices_read_back_as_written_and_a_wrong_one_is_told() {
    let rule = |at, home| Rule { on: true, at, home };
    let s = EndRules {
        burden: rule(150, Home::Spell(48)),
        kits: rule(5, Home::Lifestone),
        ammo: rule(20, Home::Spell(2647)),
        vitae: rule(15, Home::Spell(2645)),
        route: rule(0, Home::Spell(1635)),
        no_components: Home::Lifestone,
        low_components: Home::Stay,
        pack_full: Home::Spell(48),
        other: Home::Spell(1635),
    };
    let mut doc = toml::Table::new();
    s.write_into(&mut doc);
    let doc: toml::Table = doc.to_string().parse().expect("toml");
    assert_eq!(EndRules::read(&doc), (s, None));
    let doc = "encumbered_recall = \"moon\"\nencumbered_at = 9000\n"
        .parse()
        .expect("toml");
    let (s, why) = EndRules::read(&doc);
    assert_eq!((s.burden.home, s.burden.at), (Home::Stay, 300));
    assert!(why.is_some_and(|w| w.contains("encumbered_recall")));
}

#[test]
fn a_burden_reached_in_the_run_stops_it_once_and_a_run_begun_over_it_goes_on() {
    let rules = burden(true, Home::Spell(48));
    let mut w = EndWatch::default();
    assert_eq!(w.look(&rules, 0.0, &carrying(90)), Ended::No);
    assert_eq!(w.look(&rules, 1.0, &carrying(101)), Ended::No, "for 2 s");
    assert_eq!(
        w.look(&rules, 3.0, &carrying(101)),
        Ended::Stop("Burden limit reached (101%)".into(), Home::Spell(48))
    );
    // Started again as it is: said once, and no second stop or recall.
    w.over();
    assert!(matches!(
        w.look(&rules, 10.0, &carrying(101)),
        Ended::Note(_)
    ));
    assert!((11..60).all(|t| w.look(&rules, f64::from(t), &carrying(101)) == Ended::No));
    // Under it once, it stops again.
    w.look(&rules, 60.0, &carrying(50));
    w.look(&rules, 61.0, &carrying(120));
    assert!(matches!(
        w.look(&rules, 63.0, &carrying(120)),
        Ended::Stop(..)
    ));
}

#[test]
fn a_stop_that_is_off_or_cannot_be_read_never_fires() {
    let mut w = EndWatch::default();
    for t in 0..30 {
        let f = carrying(if t < 5 { 10 } else { 300 });
        assert_eq!(w.look(&EndRules::default(), f64::from(t), &f), Ended::No);
        assert_eq!(
            EndWatch::default().look(&burden(true, Home::Stay), f64::from(t), &Facts::default()),
            Ended::No
        );
    }
}

#[test]
fn ammunition_must_stay_low_and_another_launcher_starts_over() {
    let mut rules = EndRules::default();
    rules.ammo.on = true;
    let f = |kind, n| Facts {
        ammo: Some((kind, n)),
        ..Facts::default()
    };
    let mut w = EndWatch::default();
    w.look(&rules, 0.0, &f(1, 200));
    assert_eq!(w.look(&rules, 1.0, &f(1, 40)), Ended::No);
    w.look(&rules, 10.0, &f(1, 200));
    assert_eq!(w.look(&rules, 20.0, &f(1, 40)), Ended::No, "more was made");
    assert!(matches!(w.look(&rules, 21.0, &f(2, 3)), Ended::Note(_)));
    assert_eq!(w.look(&rules, 60.0, &f(2, 3)), Ended::No);
    let mut w = EndWatch::default();
    w.look(&rules, 0.0, &f(1, 200));
    w.look(&rules, 1.0, &f(1, 40));
    assert!(matches!(w.look(&rules, 16.0, &f(1, 40)), Ended::Stop(..)));
}

#[test]
fn ammunition_is_not_low_while_the_bundles_carried_make_more() {
    let mut rules = EndRules::default();
    rules.ammo.on = true;
    let f = |n, ammo_makes| Facts {
        ammo: Some((1, n)),
        ammo_makes,
        ..Facts::default()
    };
    let mut w = EndWatch::default();
    // Low from the start with bundles, the run still stops once they are used up.
    assert!((0..100).all(|t| w.look(&rules, f64::from(t), &f(0, true)) == Ended::No));
    assert_eq!(w.look(&rules, 100.0, &f(40, false)), Ended::No);
    assert!(matches!(
        w.look(&rules, 115.0, &f(40, false)),
        Ended::Stop(..)
    ));
}

#[test]
fn a_finished_route_stops_the_run_in_the_frame_it_ends() {
    let mut rules = EndRules::default();
    rules.route.on = true;
    let f = |done| Facts {
        route_done: Some(done),
        ..Facts::default()
    };
    let mut w = EndWatch::default();
    assert_eq!(w.look(&rules, 0.0, &f(false)), Ended::No);
    assert_eq!(
        w.look(&rules, 1.0, &f(true)),
        Ended::Stop("Route complete".into(), Home::Stay)
    );
}

#[test]
fn a_spell_recall_takes_a_caster_then_magic_mode_then_casts_until_it_lands() {
    let mut r = Recall::new(Home::Spell(48), &at(0.0)).expect("a recall");
    let empty = Caster {
        held: false,
        in_pack: 2,
        magic_mode: false,
        ..ready()
    };
    let peace = Caster {
        magic_mode: false,
        ..ready()
    };
    assert_eq!(r.step(&at(0.1), false, || Some(empty)), Go::Wield(0));
    assert_eq!(r.step(&at(1.0), false, || Some(empty)), Go::Wait);
    assert_eq!(r.step(&at(2.2), false, || Some(empty)), Go::Wield(1));
    assert_eq!(r.step(&at(4.5), false, || Some(peace)), Go::MagicMode);
    assert_eq!(r.step(&at(6.6), false, || Some(ready())), Go::Cast(48));
    // A fizzle or an interruption is tried again 4 s on, not while the client is busy.
    assert_eq!(r.step(&at(8.0), false, || Some(ready())), Go::Wait);
    assert_eq!(r.step(&at(11.0), true, || Some(ready())), Go::Wait);
    assert_eq!(r.step(&at(12.0), false, || Some(ready())), Go::Cast(48));
    let portal = Seen {
        portal: true,
        ..at(14.0)
    };
    assert_eq!(r.step(&portal, false, || Some(ready())), Go::Wait);
    let there = |now| Seen {
        landblock: Some(9),
        ..at(now)
    };
    assert_eq!(r.step(&there(16.0), false, || Some(ready())), Go::Wait);
    assert_eq!(r.step(&there(17.5), false, || Some(ready())), Go::Landed);
}

#[test]
fn a_recall_that_cannot_go_says_why_and_ends() {
    let over = |home, c: Caster| {
        let mut r = Recall::new(home, &at(0.0)).expect("a recall");
        match r.step(&at(0.1), false, || Some(c)) {
            Go::Over(line) => line,
            go => panic!("{go:?}"),
        }
    };
    let unknown = Caster {
        knows: false,
        ..ready()
    };
    assert_eq!(
        over(Home::Spell(2647), unknown),
        "You have not learned Secondary Portal Recall. Your character will remain here."
    );
    let bare = Caster {
        held: false,
        ..ready()
    };
    assert!(over(Home::Spell(48), bare).contains("a wand, staff or orb"));
    let untrained = Caster {
        trained: false,
        ..ready()
    };
    assert!(over(Home::Spell(48), untrained).contains("Item Enchantment"));
    // No tie: the server's answer ends it, with no other try.
    let mut r = Recall::new(Home::Spell(48), &at(0.0)).expect("a recall");
    assert_eq!(r.step(&at(0.1), false, || Some(ready())), Go::Cast(48));
    assert_eq!(r.refused(0x0402), None, "a fizzle is tried again");
    assert!(matches!(r.refused(0x04A3), Some(Go::Over(l)) if l.contains("Portal Tie")));
    let mut r = Recall::new(Home::Spell(1635), &at(0.0)).expect("a recall");
    assert!(matches!(r.refused(0x049E), Some(Go::Over(l)) if l.contains("Lifestone Tie")));
    let dead = Seen {
        alive: false,
        ..at(1.0)
    };
    assert!(matches!(
        r.step(&dead, false, || Some(ready())),
        Go::Over(_)
    ));
    assert_eq!(Recall::new(Home::Stay, &at(0.0)), None);
}

#[test]
fn a_recall_gives_up_after_five_tries_or_a_minute() {
    let run = |home, c: Caster| {
        let mut r = Recall::new(home, &at(0.0)).expect("a recall");
        let mut sent = 0;
        for t in 1..200 {
            match r.step(&at(f64::from(t) * 0.5), false, || Some(c)) {
                Go::Over(line) => return (sent, line),
                Go::Cast(_) | Go::Lifestone => sent += 1,
                _ => {}
            }
        }
        panic!("it never ended");
    };
    let (n, line) = run(Home::Spell(48), ready());
    assert_eq!(n, 5);
    assert!(line.contains("after 5 attempts"), "{line}");
    let (n, line) = run(Home::Lifestone, Caster::default());
    assert_eq!(n, 5);
    assert_eq!(
        line,
        "The lifestone recall command failed to teleport your character after 5 attempts."
    );
    let tired = Caster {
        mana: 10,
        ..ready()
    };
    let (n, line) = run(Home::Spell(48), tired);
    assert_eq!(n, 0);
    assert!(line.contains("insufficient mana"), "{line}");
}
