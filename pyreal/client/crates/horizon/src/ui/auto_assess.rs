//! Items assessed with no pointer on them: each item that reaches the packs, and what is in a
//! corpse once it is opened, so their details are known before they are looked at. An item that
//! changes is assessed again, so its details stay right.
//!
//! One is asked about every [`SPACING`] seconds, a corpse's contents first, then what changed. An
//! item with an answer already, kept or from this session, is passed over with nothing sent. One
//! the server never answered about is asked about once more. The asks go through [`Appraisals`],
//! so hovering the item later asks nothing more.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use crate::ui::appraisals::{self, Appraisals, ASK_AGAIN_AFTER};
use crate::ui::awareness::bits;
use crate::ui::game::{GameState, Item};
use crate::ui::Outcome;

/// How long after one ask the next may go, in seconds.
pub const SPACING: f64 = 0.3;

/// How many of the next items are watched ahead, so their known answers are in hand.
const LOOK_AHEAD: usize = 6;

/// How often an item that changed is asked about when no answer comes.
const CHANGED_TRIES: u8 = 2;

/// The items waiting to be assessed, and what was seen of the packs and the open corpse.
#[derive(Debug, Clone, Default)]
pub struct AutoAssess {
    /// The items in the packs and worn last frame.
    carried: BTreeSet<ObjectId>,
    /// The open corpse and the items of it already queued.
    corpse: Option<(ObjectId, BTreeSet<ObjectId>)>,
    /// What waits from the corpse, then from the packs.
    from_corpse: VecDeque<ObjectId>,
    from_packs: VecDeque<ObjectId>,
    /// The items asked about with no answer yet, and when; and the ones asked about twice.
    awaited: BTreeMap<ObjectId, f64>,
    again: BTreeSet<ObjectId>,
    /// How often each changed item was asked about with no new answer.
    changed: BTreeMap<ObjectId, u8>,
    /// The items watched last frame, whose answers this frame's state holds.
    watched: BTreeSet<ObjectId>,
    /// When the next ask may go.
    next_at: f64,
}

impl AutoAssess {
    /// Queue what is new in the packs and the open corpse, and ask about the next unknown item
    /// when [`SPACING`] has passed since the last ask. Off, or out of the world, it forgets all.
    pub fn step(
        &mut self,
        on: bool,
        state: &GameState,
        appraisals: &mut Appraisals,
        now: f64,
        out: &mut Outcome,
    ) {
        if !on || state.player_id.is_none() {
            *self = Self::default();
            return;
        }
        let carried = carried(state);
        for id in carried.keys() {
            if !self.carried.contains(id) {
                self.from_packs.push_back(*id);
            }
        }
        self.carried = carried.keys().copied().collect();
        let corpse = open_corpse(state);
        match (corpse, &mut self.corpse) {
            (Some((id, _)), Some((open, _))) if *open == id => {}
            (Some((id, _)), slot) => {
                *slot = Some((id, BTreeSet::new()));
                self.from_corpse.clear();
            }
            (None, slot) => {
                *slot = None;
                self.from_corpse.clear();
            }
        }
        let looted: BTreeMap<ObjectId, &Item> = corpse
            .map(|(_, items)| items.iter().map(|i| (i.id, i)).collect())
            .unwrap_or_default();
        if let Some((_, queued)) = &mut self.corpse {
            for id in looted.keys() {
                if queued.insert(*id) {
                    self.from_corpse.push_back(*id);
                }
            }
        }
        // An item that left the packs or the corpse is no longer asked about.
        self.from_corpse.retain(|id| looted.contains_key(id));
        self.from_packs.retain(|id| carried.contains_key(id));

        self.again
            .retain(|id| looted.contains_key(id) || carried.contains_key(id));
        let mut late = Vec::new();
        self.awaited.retain(|id, at| {
            let here = looted.contains_key(id) || carried.contains_key(id);
            if !here || appraisals::known(state, *id).is_some() {
                return false;
            }
            let waiting = now - *at < ASK_AGAIN_AFTER;
            if !waiting {
                late.push(*id);
            }
            waiting
        });
        for id in late {
            if self.again.insert(id) {
                if looted.contains_key(&id) {
                    self.from_corpse.push_back(id);
                } else {
                    self.from_packs.push_back(id);
                }
            }
        }

        let changing = &state.changed_items;
        self.changed.retain(|id, _| changing.contains(id));
        let changed: Vec<&Item> = changing
            .iter()
            .filter(|id| self.changed.get(id).is_none_or(|n| *n < CHANGED_TRIES))
            .filter_map(|id| carried.get(id).copied())
            .take(LOOK_AHEAD)
            .collect();
        if now >= self.next_at && self.from_corpse.is_empty() {
            let next = changed.iter().find(|i| {
                appraisals::known(state, i.id).is_some_and(|k| appraisals.ask_changed(i, k, now))
            });
            if let Some(item) = next {
                out.requests.push(UiRequest::Appraise(item.id));
                *self.changed.entry(item.id).or_default() += 1;
                self.next_at = now + SPACING;
            }
        }

        if now >= self.next_at {
            while let Some(id) = self
                .from_corpse
                .front()
                .or_else(|| self.from_packs.front())
                .copied()
            {
                // Its known answer, if any, comes the frame after it is first watched.
                if !self.watched.contains(&id) {
                    break;
                }
                self.pop(id);
                let Some(item) = looted
                    .get(&id)
                    .copied()
                    .or_else(|| carried.get(&id).copied())
                else {
                    continue;
                };
                if appraisals.want(item, appraisals::known(state, id), now) {
                    out.requests.push(UiRequest::Appraise(id));
                    self.awaited.insert(id, now);
                    self.next_at = now + SPACING;
                    break;
                }
            }
        }
        self.watched = self
            .from_corpse
            .iter()
            .chain(&self.from_packs)
            .take(LOOK_AHEAD)
            .chain(self.awaited.keys())
            .copied()
            .chain(changed.iter().map(|i| i.id))
            .collect();
        out.watch_appraisals.extend(self.watched.iter().copied());
    }

    /// How many items wait to be assessed.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.from_corpse.len() + self.from_packs.len()
    }

    fn pop(&mut self, id: ObjectId) {
        if self.from_corpse.front() == Some(&id) {
            self.from_corpse.pop_front();
        } else if self.from_packs.front() == Some(&id) {
            self.from_packs.pop_front();
        }
    }
}

/// The items in the main pack, the side packs and worn, by id.
fn carried(state: &GameState) -> BTreeMap<ObjectId, &Item> {
    state
        .pack
        .iter()
        .chain(
            state
                .side_packs
                .iter()
                .flat_map(|(pack, items)| std::iter::once(pack).chain(items)),
        )
        .chain(&state.equipped)
        .map(|i| (i.id, i))
        .collect()
}

/// The open loot when it is a corpse: its id and contents.
fn open_corpse(state: &GameState) -> Option<(ObjectId, &[Item])> {
    let (id, _, items) = state.loot.as_ref()?;
    state
        .blip_bits
        .get(id)
        .is_some_and(|b| b & bits::CORPSE != 0)
        .then_some((*id, items.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::appraisals::Appraised;

    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const CORPSE: ObjectId = ObjectId(0x8000_0100);

    fn item(id: u32) -> Item {
        Item {
            id: ObjectId(id),
            name: format!("Item {id:x}"),
            ..Item::default()
        }
    }

    fn state() -> GameState {
        GameState {
            player_id: Some(PLAYER),
            ..GameState::default()
        }
    }

    fn known(id: u32) -> Appraised {
        Appraised {
            id: ObjectId(id),
            delivery: 1,
            success: true,
            ..Appraised::default()
        }
    }

    /// Runs frames from `t` every `dt` seconds until `until`; the ids asked about, in order.
    fn run(a: &mut AutoAssess, s: &GameState, ap: &mut Appraisals, t: f64, until: f64) -> Vec<u32> {
        let mut asked = Vec::new();
        let mut now = t;
        while now < until {
            let mut out = Outcome::default();
            a.step(true, s, ap, now, &mut out);
            asked.extend(out.requests.iter().filter_map(|r| match r {
                UiRequest::Appraise(id) => Some(id.0),
                _ => None,
            }));
            now += 1.0 / 60.0;
        }
        asked
    }

    #[test]
    fn an_item_that_reaches_the_packs_is_asked_about_once() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = vec![item(1)];
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 1.0), [1]);
        s.pack.push(item(2));
        assert_eq!(run(&mut a, &s, &mut ap, 1.0, 3.0), [2]);
        // Hovering it later asks nothing more.
        assert!(!ap.want(&item(2), None, 3.0));
    }

    #[test]
    fn items_already_known_are_passed_over_with_nothing_sent() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = (1..=5).map(item).collect();
        s.appraised = vec![known(1), known(2), known(4)];
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 3.0), [3, 5]);
    }

    #[test]
    fn asks_are_spaced() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = (1..=20).map(item).collect();
        let asked = run(&mut a, &s, &mut ap, 0.0, 1.0);
        assert!((3..=4).contains(&asked.len()), "{asked:?}");
        assert_eq!(a.waiting(), 20 - asked.len());
    }

    #[test]
    fn an_opened_corpse_is_assessed_before_the_packs_and_a_chest_is_not() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = vec![item(1)];
        s.loot = Some((CORPSE, "Corpse of Drudge".into(), vec![item(10), item(11)]));
        s.blip_bits.insert(CORPSE, bits::CORPSE);
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 2.0), [10, 11, 1]);

        let chest = ObjectId(0x8000_0200);
        s.loot = Some((chest, "Chest".into(), vec![item(20)]));
        assert!(run(&mut a, &s, &mut ap, 2.0, 4.0).is_empty());
    }

    #[test]
    fn a_looted_item_is_not_asked_about_twice_as_it_reaches_the_pack() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.loot = Some((CORPSE, "Corpse of Drudge".into(), vec![item(10)]));
        s.blip_bits.insert(CORPSE, bits::CORPSE);
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 1.0), [10]);
        s.loot = Some((CORPSE, "Corpse of Drudge".into(), Vec::new()));
        s.pack = vec![item(10)];
        assert!(run(&mut a, &s, &mut ap, 1.0, 3.0).is_empty());
    }

    #[test]
    fn an_item_the_server_never_answered_about_is_asked_about_once_more() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = vec![item(1), item(2), item(3)];
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 2.0), [1, 2, 3]);
        // Two are answered, and one leaves the pack.
        s.appraised = vec![known(1)];
        s.pack = vec![item(1), item(2)];
        assert_eq!(run(&mut a, &s, &mut ap, 2.0, 100.0), [2]);
    }

    #[test]
    fn an_item_that_leaves_before_its_turn_is_not_asked_about() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = vec![item(1), item(2), item(3)];
        let first = run(&mut a, &s, &mut ap, 0.0, 0.1);
        assert_eq!(first, [1]);
        s.pack = vec![item(1), item(3)];
        assert_eq!(run(&mut a, &s, &mut ap, 0.1, 2.0), [3]);
    }

    #[test]
    fn off_nothing_is_asked() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.pack = vec![item(1)];
        let mut out = Outcome::default();
        for f in 0..120 {
            a.step(false, &s, &mut ap, f64::from(f) / 60.0, &mut out);
        }
        assert!(out.requests.is_empty());
        assert_eq!(a.waiting(), 0);
    }

    /// Runs [`run`] on a carried item 1 that changed, with its answer in hand.
    fn changed_state() -> GameState {
        let mut s = state();
        s.equipped = vec![item(1)];
        s.appraised = vec![Appraised {
            changed: true,
            ..known(1)
        }];
        s.changed_items = vec![ObjectId(1)];
        s
    }

    #[test]
    fn a_carried_item_that_changed_is_asked_about_again_with_no_pointer_on_it() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = changed_state();
        s.pack = vec![item(2)];
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 3.0), [1, 2], "changed first");
        // The answer came.
        s.changed_items.clear();
        s.appraised[0].changed = false;
        s.appraised[0].delivery += 1;
        s.appraised.push(known(2));
        assert!(run(&mut a, &s, &mut ap, 3.0, 40.0).is_empty());
        // It changed again.
        s.changed_items = vec![ObjectId(1)];
        s.appraised[0].changed = true;
        assert_eq!(run(&mut a, &s, &mut ap, 40.0, 42.0), [1]);
    }

    #[test]
    fn a_changed_item_that_gets_no_answer_is_asked_about_twice_and_left() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let s = changed_state();
        assert_eq!(run(&mut a, &s, &mut ap, 0.0, 9.0), [1]);
        assert_eq!(run(&mut a, &s, &mut ap, 9.0, 12.0), [1]);
        assert!(run(&mut a, &s, &mut ap, 12.0, 60.0).is_empty());
    }

    #[test]
    fn changed_items_wait_for_an_open_corpse_and_are_spaced() {
        let mut a = AutoAssess::default();
        let mut ap = Appraisals::default();
        let mut s = state();
        s.equipped = (1..=20).map(item).collect();
        s.appraised = (1..=20)
            .map(|i| Appraised {
                changed: true,
                ..known(i)
            })
            .collect();
        s.changed_items = (1..=20).map(ObjectId).collect();
        s.loot = Some((CORPSE, "Corpse of Drudge".into(), vec![item(30)]));
        s.blip_bits.insert(CORPSE, bits::CORPSE);
        let asked = run(&mut a, &s, &mut ap, 0.0, 1.0);
        assert_eq!(asked[0], 30);
        assert!((3..=4).contains(&asked.len()), "{asked:?}");
    }
}
