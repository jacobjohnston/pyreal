use super::*;
use crate::tinker::material as m;

const ITEM: u32 = 7;

fn skill_at(buffed: u32) -> impl Fn(u32) -> Skill {
    move |_| Skill {
        known: true,
        buffed,
        trained: true,
    }
}

fn breastplate(tinks: Option<u32>) -> Item {
    Item {
        id: ITEM,
        name: "Steel Breastplate".into(),
        item_type: 0x2,
        workmanship: 7.0,
        tinks,
        imbued: tinks.map(|_| false),
        ..Item::default()
    }
}

fn bag(id: u32, material: u32, workmanship: f64) -> Bag {
    Bag {
        id,
        material,
        workmanship,
        foolproof: false,
    }
}

fn ask(counts: &[(u32, u32)], floor: u32) -> Ask {
    Ask {
        bench: Bench::Armor,
        item: ITEM,
        counts: counts.iter().copied().collect(),
        floor,
    }
}

/// The game as a run sees it.
struct Game {
    items: Vec<Item>,
    bags: Vec<Bag>,
    skill: Box<dyn Fn(u32) -> Skill>,
    run_on: bool,
    place: Place,
    health: u32,
    lines: Vec<String>,
    questions: Vec<Question>,
    now: Duration,
}

impl Game {
    fn new(items: Vec<Item>, bags: Vec<Bag>, buffed: u32) -> Self {
        Self {
            items,
            bags,
            skill: Box::new(skill_at(buffed)),
            run_on: false,
            place: Place {
                cell: 0xA9B4_0001,
                x: 10.0,
                y: 10.0,
                z: 0.0,
            },
            health: 100,
            lines: Vec::new(),
            questions: Vec::new(),
            now: Duration::from_secs(10),
        }
    }

    fn look(&self) -> Look<'_> {
        Look {
            now: self.now,
            items: &self.items,
            bags: &self.bags,
            skill: &*self.skill,
            bonus: Bonus::default(),
            peace: true,
            health: Some(self.health),
            place: Some(self.place),
            busy: false,
            run_on: self.run_on,
            lines: &self.lines,
            questions: &self.questions,
        }
    }

    /// The runner's tick, then the lines and questions it saw cleared, and time moved on.
    fn tick(&mut self, r: &mut Runner) -> Option<Do> {
        let d = r.tick(&self.look());
        self.lines.clear();
        self.questions.clear();
        self.now += Duration::from_secs(1);
        d
    }

    fn bag_used(&mut self, id: u32) {
        self.bags.retain(|b| b.id != id);
    }
}

fn use_on(d: Option<Do>) -> (u32, u32) {
    match d {
        Some(Do::UseOn { item, target, .. }) => (item, target),
        other => panic!("expected a use, got {other:?}"),
    }
}

#[test]
fn it_starts_only_on_an_assessed_item_with_the_run_stopped_and_a_step_at_min_chance() {
    let r = Runner::default();
    let g = Game::new(vec![breastplate(None)], vec![bag(1, m::STEEL, 10.0)], 2000);
    assert!(r
        .can_start(&ask(&[(m::STEEL, 1)], 90), &g.look())
        .contains("must be assessed"));
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![bag(1, m::STEEL, 10.0)],
        2000,
    );
    assert!(r
        .can_start(&ask(&[], 90), &g.look())
        .contains("no tinkering steps are planned"));
    g.run_on = true;
    assert!(r
        .can_start(&ask(&[(m::STEEL, 1)], 90), &g.look())
        .contains("the macro must be stopped"));
    // Steel at Armor Tinkering 250 from a bag of 8 is 86%.
    let g = Game::new(vec![breastplate(Some(0))], vec![bag(1, m::STEEL, 8.0)], 250);
    assert_eq!(
        r.can_start(&ask(&[(m::STEEL, 1)], 90), &g.look()),
        "no step meets the minimum success chance of 90%"
    );
    assert_eq!(r.can_start(&ask(&[(m::STEEL, 1)], 80), &g.look()), "");
}

#[test]
fn each_step_waits_for_its_result_and_says_yes_only_at_min_chance() {
    let mut r = Runner::default();
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![bag(1, m::STEEL, 10.0), bag(2, m::STEEL, 9.0)],
        2000,
    );
    assert_eq!(r.start(&ask(&[(m::STEEL, 2)], 90), &g.look()), "");
    // Both bags reach the floor, so the worse one goes first.
    assert_eq!(use_on(g.tick(&mut r)), (2, ITEM));
    g.questions.push(Question {
        context: 40,
        item: 2,
        target: ITEM,
        percent: Some(99),
    });
    assert_eq!(
        g.tick(&mut r),
        Some(Do::Answer {
            question: 40,
            yes: true
        })
    );
    g.bag_used(2);
    g.lines.push(
        "Taku successfully applies the Steel Salvage (workmanship 9.00) to the Steel Breastplate."
            .into(),
    );
    assert_eq!(g.tick(&mut r), None);
    assert_eq!(use_on(g.tick(&mut r)), (1, ITEM));
    g.questions.push(Question {
        context: 41,
        item: 1,
        target: ITEM,
        percent: Some(85),
    });
    // The server's own chance is under the floor: No, which uses nothing, and the run ends.
    assert_eq!(
        g.tick(&mut r),
        Some(Do::Answer {
            question: 41,
            yes: false
        })
    );
    assert!(!r.running());
    assert!(r
        .last()
        .starts_with("1 bag of salvage applied to the Steel Breastplate."));
    assert!(r.last().contains("85%, below the minimum of 90%"));
}

#[test]
fn a_failure_ends_the_run_as_the_server_destroys_the_item() {
    let mut r = Runner::default();
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![bag(1, m::STEEL, 10.0), bag(2, m::STEEL, 10.0)],
        2000,
    );
    r.start(&ask(&[(m::STEEL, 2)], 90), &g.look());
    let (b, _) = use_on(g.tick(&mut r));
    g.bag_used(b);
    g.items.clear();
    g.lines.push(
        "Taku fails to apply the Steel Salvage (workmanship 10.00) to the Steel Breastplate. The target is destroyed."
            .into(),
    );
    assert_eq!(g.tick(&mut r), None);
    assert!(!r.running());
    assert!(r
        .last()
        .contains("the Steel attempt failed and the server destroyed the Steel Breastplate"));
    assert_eq!(r.lines.len(), 1);
}

#[test]
fn the_bag_and_item_going_together_is_a_failure_and_the_bag_going_alone_a_success() {
    let mut r = Runner::default();
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![
            bag(1, m::STEEL, 10.0),
            bag(2, m::STEEL, 10.0),
            bag(3, m::STEEL, 10.0),
        ],
        2000,
    );
    r.start(&ask(&[(m::STEEL, 3)], 90), &g.look());
    let (b, _) = use_on(g.tick(&mut r));
    // No line yet: the bag goes and the item stays past the grace.
    g.bag_used(b);
    for _ in 0..3 {
        assert_eq!(g.tick(&mut r), None);
    }
    let (b2, _) = use_on(g.tick(&mut r));
    assert_ne!(b, b2);
    // The first step's line, late, is not taken for the second's.
    g.lines.push(
        "Taku successfully applies the Steel Salvage (workmanship 10.00) to the Steel Breastplate."
            .into(),
    );
    assert_eq!(g.tick(&mut r), None);
    assert!(r.running());
    g.bag_used(b2);
    g.items.clear();
    assert_eq!(g.tick(&mut r), None);
    assert!(!r.running());
    assert!(r.last().starts_with("1 bag of salvage applied"));
    assert!(r.last().contains("destroyed"));
}

#[test]
fn a_step_under_min_chance_is_left_out_and_the_rest_go_on() {
    let mut r = Runner::default();
    // Steel from a bag of 8 is 86% at 250; the foolproof Peridot never fails.
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![
            Bag {
                foolproof: true,
                ..bag(1, m::PERIDOT, 1.0)
            },
            bag(2, m::STEEL, 8.0),
        ],
        250,
    );
    assert_eq!(
        r.start(&ask(&[(m::PERIDOT, 1), (m::STEEL, 1)], 90), &g.look()),
        ""
    );
    assert_eq!(use_on(g.tick(&mut r)), (1, ITEM));
    g.bag_used(1);
    g.lines.push("You apply the Foolproof Peridot.".into());
    assert_eq!(g.tick(&mut r), None);
    // Steel at one tink is harder still: left out, and the run ends with every step tried.
    assert_eq!(g.tick(&mut r), None);
    assert!(!r.running());
    let last = r.last();
    assert!(last.starts_with("1 bag of salvage applied"), "{last}");
    assert!(
        last.contains("Left out: Steel because the best available chance"),
        "{last}"
    );
    assert!(
        last.contains("all planned steps have been attempted"),
        "{last}"
    );
}

#[test]
fn moving_a_hit_or_starting_the_run_stops_it() {
    for change in 0..3 {
        let mut r = Runner::default();
        let mut g = Game::new(
            vec![breastplate(Some(0))],
            vec![bag(1, m::STEEL, 10.0)],
            2000,
        );
        r.start(&ask(&[(m::STEEL, 1)], 90), &g.look());
        match change {
            0 => g.place.x += 3.0,
            1 => g.health -= 10,
            _ => g.run_on = true,
        }
        assert_eq!(g.tick(&mut r), None);
        assert!(!r.running());
        let why = ["you moved", "you took damage", "the run was started"][change];
        assert!(r.last().contains(why), "{}", r.last());
    }
}

#[test]
fn a_refused_use_is_tried_again_then_given_up() {
    let mut r = Runner::default();
    let mut g = Game::new(
        vec![breastplate(Some(0))],
        vec![bag(1, m::STEEL, 10.0)],
        2000,
    );
    r.start(&ask(&[(m::STEEL, 1)], 90), &g.look());
    for _ in 0..3 {
        let _ = use_on(g.tick(&mut r));
        r.answered(Some(("you are too busy", true)), g.now);
        g.now += Duration::from_secs(2);
    }
    let _ = use_on(g.tick(&mut r));
    r.answered(Some(("you are too busy", true)), g.now);
    assert!(!r.running());
    assert!(r.last().contains("gave up after you are too busy"));
}
