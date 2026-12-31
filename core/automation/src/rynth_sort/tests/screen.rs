//! What the window shows.

use super::*;
use crate::rynth_sort::controller::Sorter;
use crate::rynth_sort::jobs::PackJob;
use crate::rynth_sort::screen::{ago, found, ordinal, Arrivals, Goes, Has, Tone};
use crate::rynth_sort::{Desk, Screen, ScreenAsk, ScreenInputs, Selected, SortData};

fn desk(rules: Vec<SortRule>, packs: Packs) -> (Desk, Server) {
    let data = SortData {
        rules,
        packs_fixed: true,
        ..SortData::default()
    };
    let mut d = Desk::new("World", "Someone", data);
    let mut w = Server::new(packs);
    d.sorter.tick(&mut w, 0);
    (d, w)
}

fn screen(d: &Desk) -> Screen {
    Screen::build(
        &d.sorter,
        &d.session,
        &ScreenInputs {
            character: &d.character,
            server: &d.server,
            layouts: d.layouts,
            ..ScreenInputs::default()
        },
    )
}

#[test]
fn before_there_is_anything_to_show() {
    let blank = Screen::build(
        &Sorter::default(),
        &Default::default(),
        &ScreenInputs::default(),
    );
    assert_eq!(blank.not_ready, Some("Log in to sort your packs."));
    let d = Desk::new("World", "Someone", SortData::default());
    assert_eq!(screen(&d).not_ready, Some("Reading your packs..."));
}

#[test]
fn packs_tiles_and_what_would_move() {
    let rules = vec![
        SortRule::of(1, &[kinds::GEM], &[]),
        SortRule::of(2, &[kinds::GEM], &["Opal"]),
        SortRule::of(9, &[kinds::KEY], &[]),
    ];
    let (d, _) = desk(
        rules,
        packs(
            vec![
                gem(1, "Ruby"),
                item(2, "Stew", kinds::FOOD),
                item(5, "Key", kinds::KEY),
            ],
            vec![gem(3, "Black Opal"), gem(4, "Agate")],
            vec![],
        ),
    );
    let s = screen(&d);
    let goes = |id| s.tile(id).map(|t| t.goes);
    assert_eq!(goes(1), Some(Goes::Rule(1)));
    assert_eq!(goes(2), Some(Goes::Nowhere));
    assert_eq!(goes(3), Some(Goes::Rule(2)));
    assert_eq!(goes(5), Some(Goes::Missing));
    assert_eq!(s.tile(3).unwrap().by, "named \"Opal\"");
    assert_eq!(s.moves_count, 2);
    assert_eq!(
        (s.moves[0].text.as_str(), s.moves[0].right.as_str()),
        ("Ruby", "Sack")
    );
    assert_eq!(s.moves[0].sub, "Rule: Gems");
    assert_eq!(s.packs[0].coming, [(1, "Ruby is coming here".to_owned())]);
    let labels =
        |n: usize| -> Vec<&str> { s.packs[n].chips.iter().map(|c| c.label.as_str()).collect() };
    assert_eq!(labels(0), ["Gems"]);
    assert_eq!(labels(1), ["Gems (overflow)", "named \"Opal\""]);
    assert_eq!(s.orphans.len(), 1);
    assert_eq!(
        s.kinds.iter().find(|k| k.class == kinds::KEY).unwrap().has,
        Has::Missing
    );
    assert_eq!((s.status.tone, s.status.pill), (Tone::Off, "Off"));
    assert_eq!(
        s.status.text,
        "Nothing moves by itself. A sort would move 2 items."
    );
    let why: String = s.why(s.tile(1).unwrap()).into_iter().map(|w| w.0).collect();
    assert_eq!(why, "Goes to Sack by the rule Gems.");
    assert!(found(s.tile(1).unwrap(), "rub") && !found(s.tile(1).unwrap(), ""));
}

#[test]
fn a_pack_with_a_job_says_what_it_takes_or_why_not() {
    let (mut d, mut w) = desk(vec![], packs(vec![gem(1, "Ruby")], vec![], vec![]));
    let job = |kind, mule: &str| ScreenAsk::SetJob {
        pack: 1,
        kind,
        mule: mule.to_owned(),
    };
    d.ask(job(Some(JobKind::Mule), " Packrat "), &Selected::Nothing);
    assert_eq!(
        d.sorter.data.jobs,
        [PackJob {
            kind: JobKind::Mule,
            pack_id: SACK,
            pack: 1,
            mule: "Packrat".to_owned()
        }]
    );
    d.sorter.tick(&mut w, 2000);
    let s = screen(&d);
    let j = s.packs[0].job.as_ref().expect("a job");
    assert!(
        j.problem
            && j.line
                .starts_with("Mule can't work now: no loot profile is loaded.")
    );
    assert_eq!(j.label, "Mule: Packrat");
    w.jobs.insert(
        JobKind::Mule,
        JobAnswer::Picks {
            items: [1].into(),
            by: "Packrat.utl".to_owned(),
        },
    );
    d.sorter.tick(&mut w, 4000);
    let s = screen(&d);
    assert_eq!(s.tile(1).unwrap().goes, Goes::Job(1));
    assert_eq!(s.moves[0].sub, "Job: Mule");
    assert_eq!(
        s.packs[0].job.as_ref().unwrap().line,
        "Takes what RynthAi's AutoTrade would give Packrat (Packrat.utl)."
    );
}

#[test]
fn layouts_folds_and_settings() {
    let (mut d, _) = desk(vec![], packs(gems(2, 1), vec![], vec![]));
    assert!(screen(&d).layouts.is_empty(), "worked out only while shown");
    let none = Selected::Nothing;
    d.ask(ScreenAsk::WantLayouts(true), &none);
    let s = screen(&d);
    assert_eq!(s.layouts.len(), 4);
    assert_eq!(s.layouts[0].moves, "2 would move");
    assert_eq!(s.layouts[0].left, "Each kind you carry has a pack.");
    d.ask(ScreenAsk::UseLayout("Everyday"), &none);
    assert_eq!(d.sorter.data.rules.len(), 2);
    d.ask(ScreenAsk::Undo, &none);
    assert!(d.sorter.data.rules.is_empty());
    d.ask(ScreenAsk::FoldAll(true), &none);
    d.ask(
        ScreenAsk::Fold {
            pack: POUCH,
            folded: false,
        },
        &none,
    );
    d.ask(ScreenAsk::SettleSecs(99), &none);
    let s = screen(&d);
    assert!(s.packs[0].folded && !s.packs[1].folded);
    assert_eq!(s.settings.settle_secs, 30);
}

#[test]
fn small_words() {
    assert_eq!(
        [1, 2, 3, 4, 11, 12, 21].map(ordinal),
        ["1st", "2nd", "3rd", "4th", "11th", "12th", "21st"]
    );
    assert_eq!(
        (ago(59_999), ago(180_000)),
        ("just now".to_owned(), "3 min ago".to_owned())
    );
}

#[test]
fn a_tile_pops_when_it_comes_to_another_pack() {
    let (mut d, mut w) = desk(vec![], packs(vec![gem(1, "Ruby")], vec![], vec![]));
    let mut a = Arrivals::default();
    a.update(&screen(&d), 0.0);
    assert!(a.progress(1, 0.0) >= 1.0);
    let it = w.take(1);
    w.pack_mut(SACK).items.push(it);
    d.sorter.tick(&mut w, 2000);
    a.update(&screen(&d), 2.0);
    assert!((a.progress(1, 2.3) - 0.5).abs() < 1e-6);
    assert!(a.progress(1, 3.0) >= 1.0);
}
