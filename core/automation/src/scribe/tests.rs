use std::cell::RefCell;
use std::collections::BTreeSet;
use std::time::Duration;

use super::{
    can_make, find, missing, name_of, recipes, steps, Do, Job, Lists, Look, Pack, Recipe, Task,
};

const SCARAB: u32 = super::data::SCARAB;

fn recipe(name: &str) -> &'static Recipe {
    find(name, recipes().iter()).unwrap()
}

/// A world with the recipes' items by id, one stack each, and the spells known.
#[derive(Default)]
struct Game {
    items: Vec<(u32, u32, u32)>,
    next: u32,
    known: RefCell<BTreeSet<u32>>,
    peace: bool,
    now: u64,
}

impl Game {
    fn with(classes: &[(u32, u32)]) -> Self {
        let mut g = Self {
            peace: true,
            next: 100,
            ..Self::default()
        };
        for (class, count) in classes {
            g.add(*class, *count);
        }
        g
    }

    fn add(&mut self, class: u32, count: u32) {
        if let Some(i) = self.items.iter_mut().find(|i| i.1 == class) {
            i.2 += count;
        } else {
            self.next += 1;
            self.items.push((self.next, class, count));
        }
    }

    fn pack(&self) -> Pack {
        Pack::of(
            self.items
                .iter()
                .map(|(id, c, n)| (*id, *c, name_of(*c), *n)),
        )
    }

    fn class(&self, id: u32) -> u32 {
        self.items.iter().find(|i| i.0 == id).unwrap().1
    }

    fn take(&mut self, id: u32) {
        let i = self.items.iter().position(|i| i.0 == id).unwrap();
        self.items[i].2 -= 1;
        if self.items[i].2 == 0 {
            self.items.remove(i);
        }
    }

    fn step(&mut self, job: &mut Job) -> Option<Do> {
        self.now += 1;
        let pack = self.pack();
        let known = self.known.borrow().clone();
        job.step(&Look {
            now: Duration::from_secs(self.now),
            pack: &pack,
            peace: self.peace,
            knows: &|s| known.contains(&s),
        })
    }

    /// Do what the server would.
    fn serve(&mut self, job: &mut Job, d: Do) {
        match d {
            Do::Peace => self.peace = true,
            Do::UseOn { item, target } => {
                let (from, onto) = (self.class(item), self.class(target));
                let made = if onto == SCARAB {
                    recipes().iter().find(|r| r.base == from).unwrap().infused
                } else if let Some(r) = recipes()
                    .iter()
                    .find(|r| r.quill == from && r.glyph == onto)
                {
                    r.scroll
                } else {
                    recipes()
                        .iter()
                        .find(|r| r.infused == from && r.ink == onto)
                        .unwrap()
                        .quill
                };
                self.take(item);
                self.take(target);
                self.add(made, 1);
            }
            Do::Read(id) => {
                let class = self.class(id);
                let r = recipes().iter().find(|r| r.scroll == class).unwrap();
                self.known.borrow_mut().extend(r.spells.iter().copied());
                self.take(id);
            }
        }
        job.answered(Ok(()));
    }

    fn run(&mut self, job: &mut Job) -> Vec<Do> {
        let mut sent = Vec::new();
        for _ in 0..100 {
            if job.outcome().is_some() {
                break;
            }
            if let Some(d) = self.step(job) {
                sent.push(d);
                self.serve(job, d);
            }
        }
        sent
    }
}

fn pieces(r: &Recipe, glyphs: u32) -> Vec<(u32, u32)> {
    vec![(r.base, 1), (SCARAB, 1), (r.ink, 1), (r.glyph, glyphs)]
}

#[test]
fn every_scroll_of_the_scripts_table_has_its_whole_recipe() {
    assert_eq!(recipes().len(), super::data::SCROLLS.len());
    assert_eq!(recipes().len(), 203);
    for r in recipes() {
        for class in [r.scroll, r.glyph, r.quill, r.ink, r.infused, r.base] {
            assert_ne!(name_of(class), "?", "{r:?}");
        }
        assert!(!r.spells.is_empty());
    }
    assert!(super::data::NAMES.windows(2).all(|w| w[0].0 < w[1].0));
}

#[test]
fn what_can_be_made_and_what_is_missing_are_counted_as_the_script_counts() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 2));
    assert_eq!(can_make(r, &g.pack()), 1);
    assert_eq!(steps(r, &g.pack()).len(), 3);
    g.add(r.quill, 1);
    assert_eq!(can_make(r, &g.pack()), 2);
    assert_eq!(steps(r, &g.pack()).len(), 1);
    let empty = Game::with(&[]);
    assert_eq!(
        missing(r, &empty.pack()),
        vec![r.glyph, r.ink, r.base, SCARAB]
    );
    let l = Lists::of(&g.pack(), &|_| false);
    assert!(l.make.iter().any(|x| x.recipe == r && x.count == 2));
    assert!(l.missing.iter().all(|(x, _)| *x != r));
}

#[test]
fn an_item_with_an_unknown_class_is_taken_by_its_name() {
    let r = recipe("Focus Self");
    let p = Pack::of([(1, 999_999, name_of(r.glyph), 3)]);
    assert_eq!(p.count(r.glyph), 3);
}

#[test]
fn a_scroll_is_made_in_three_combines_and_read() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 1));
    g.peace = false;
    let mut job = Job::new(Task::Make {
        recipes: vec![r],
        read_after: true,
    });
    let sent = g.run(&mut job);
    assert_eq!(sent.len(), 5, "peace, three combines, the read: {sent:?}");
    assert_eq!(sent[0], Do::Peace);
    assert!(matches!(sent[4], Do::Read(_)));
    assert_eq!(job.outcome(), Some("Made 1 scroll(s), learned 1."));
    assert!(r.spells.iter().all(|s| g.known.borrow().contains(s)));
}

#[test]
fn a_scroll_whose_pieces_an_earlier_one_used_is_skipped() {
    let (a, b) = (recipe("Focus Self"), recipe("Strength Self"));
    assert_eq!((a.base, a.ink), (b.base, b.ink));
    let mut g = Game::with(&pieces(a, 1));
    g.add(b.glyph, 1);
    let mut job = Job::new(Task::Make {
        recipes: vec![a, b],
        read_after: false,
    });
    g.run(&mut job);
    assert_eq!(
        job.outcome(),
        Some("Made 1 scroll(s), 1 skipped (out of a piece).")
    );
}

#[test]
fn a_combine_that_makes_nothing_stops_the_job() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 1));
    let mut job = Job::new(Task::Make {
        recipes: vec![r],
        read_after: true,
    });
    assert!(matches!(g.step(&mut job), Some(Do::UseOn { .. })));
    job.answered(Ok(()));
    for _ in 0..10 {
        assert_eq!(g.step(&mut job), None);
    }
    let said = job.outcome().unwrap();
    assert!(said.contains("didn't make a"), "{said}");
}

#[test]
fn a_refused_combine_or_read_stops_the_job() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 1));
    let mut job = Job::new(Task::Make {
        recipes: vec![r],
        read_after: true,
    });
    g.step(&mut job);
    job.answered(Err("busy".into()));
    g.step(&mut job);
    assert!(job.outcome().unwrap().contains("busy"));

    let mut g = Game::with(&[(r.scroll, 1)]);
    let mut job = Job::new(Task::Read(vec![r]));
    assert!(matches!(g.step(&mut job), Some(Do::Read(_))));
    for _ in 0..10 {
        g.step(&mut job);
    }
    assert!(job.outcome().unwrap().contains("didn't teach"));
}

#[test]
fn a_spell_already_known_is_not_counted_as_learned() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&[(r.scroll, 1)]);
    g.known.borrow_mut().extend(r.spells.iter().copied());
    let mut job = Job::new(Task::Read(vec![r]));
    assert!(g.run(&mut job).is_empty());
    assert_eq!(job.outcome(), Some("Learned 0 spell(s)."));
}

#[test]
fn an_error_answer_for_a_combine_that_worked_stops_nothing() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 1));
    let mut job = Job::new(Task::Make {
        recipes: vec![r],
        read_after: false,
    });
    for _ in 0..20 {
        if let Some(d) = g.step(&mut job) {
            g.serve(&mut job, d);
            job.answered(Err("busy".into()));
        }
    }
    assert_eq!(job.outcome(), Some("Made 1 scroll(s)."));
}

#[test]
fn stop_lets_the_running_step_finish_and_sends_no_more() {
    let r = recipe("Focus Self");
    let mut g = Game::with(&pieces(r, 1));
    let mut job = Job::new(Task::Make {
        recipes: vec![r],
        read_after: true,
    });
    let first = g.step(&mut job).unwrap();
    job.stop();
    g.serve(&mut job, first);
    assert_eq!(g.step(&mut job), None);
    assert_eq!(
        job.outcome(),
        Some("Made 0 scroll(s), learned 0. Stopped: stopped.")
    );
}

#[test]
fn a_name_picks_one_scroll_or_says_which_match() {
    assert_eq!(
        find("focus self", recipes().iter()).unwrap().name,
        "Focus Self"
    );
    assert!(find("protection", recipes().iter())
        .unwrap_err()
        .contains("scrolls match"));
    assert!(find("nonsense", recipes().iter()).is_err());
}
