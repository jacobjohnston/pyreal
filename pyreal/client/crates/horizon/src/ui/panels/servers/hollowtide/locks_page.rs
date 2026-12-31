//! The Locked Items page, and what is known of each item's lock.
//!
//! The server lists locked items by name alone. Where the player carries as many items of a name as
//! are locked, each of them is; where they carry more, only the ones locked or unlocked by their
//! own number this login are sure, and the player chooses among the rest.

use std::collections::{BTreeMap, VecDeque};

use pyreal_primitives::ObjectId;

use super::super::asks::Asks;
use super::super::shell::{ago, Card, Press, View, GOLD, RED};
use super::super::Page;
use super::locks::{self, Locked, Said};
use super::table::{self, Column, Row, Tone};
use super::{LOCKED, LOCKS_PAGE};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Drop};
use crate::ui::paint::Align;

/// How long a lock sent waits for the server's word, in seconds.
const WAIT: f64 = 8.0;

/// A lock or unlock sent.
#[derive(Debug, Clone)]
struct Sent {
    item: ObjectId,
    at: f64,
}

/// The locked items.
#[derive(Debug, Default)]
pub struct Locks {
    read: Option<Locked>,
    /// What the server said this login of items by their own number.
    known: BTreeMap<ObjectId, bool>,
    sent: VecDeque<Sent>,
    /// The name whose items are open to choose from.
    pub choosing: Option<String>,
    /// Why the last lock or unlock changed nothing.
    refused: Option<String>,
    scroll: f32,
}

/// An item carried, and where it is kept.
struct Carried<'a> {
    item: &'a Item,
    place: String,
}

fn carried(state: &GameState) -> Vec<Carried<'_>> {
    let at = |place: &str, item| Carried {
        item,
        place: place.to_owned(),
    };
    let mut all: Vec<Carried<'_>> = state.equipped.iter().map(|i| at("Equipped", i)).collect();
    all.extend(state.pack.iter().map(|i| at("Main pack", i)));
    for (n, (pack, items)) in state.side_packs.iter().enumerate() {
        all.push(at("Pack slot", pack));
        let place = format!("Side pack {}", n + 1);
        all.extend(items.iter().map(|i| at(&place, i)));
    }
    all
}

/// The items the server's `name` can be: the ones called that, else the ones whose material
/// stands before it (`Gold Diadem` for its `Diadem`).
fn called<'s, 'a>(all: &'s [Carried<'a>], name: &str) -> Vec<&'s Carried<'a>> {
    let exact: Vec<_> = all.iter().filter(|c| c.item.name == name).collect();
    if !exact.is_empty() {
        return exact;
    }
    let ends = |c: &&Carried<'_>| {
        let before = c.item.name.strip_suffix(name);
        before.is_some_and(|b| b.ends_with(' '))
    };
    all.iter().filter(ends).collect()
}

/// The locked items of one name.
struct Group<'s, 'a> {
    name: String,
    /// How many of them are locked.
    locked: usize,
    of: Vec<&'s Carried<'a>>,
}

impl Locks {
    pub(super) fn answered(&mut self, lines: &[String]) -> bool {
        let read = locks::read(lines);
        let some = read.is_some();
        if some {
            self.read = read;
            self.refused = None;
        }
        some
    }

    /// The line that locks or unlocks `item`, sent at `now`.
    pub fn send(&mut self, item: ObjectId, lock: bool, now: f64) -> String {
        self.sent.retain(|s| now - s.at < WAIT);
        self.sent.push_back(Sent { item, at: now });
        self.refused = None;
        let verb = if lock { "lockitem" } else { "unlockitem" };
        format!("/{verb} 0x{:08X}", item.0)
    }

    pub(super) fn hear(&mut self, text: &str, now: f64) {
        let Some(said) = locks::said(text) else {
            return;
        };
        self.sent.retain(|s| now - s.at < WAIT);
        let (name, lock) = match said {
            Said::Locked(name) => (name, true),
            Said::Unlocked(name) => (name, false),
            Said::NotCarried => {
                self.sent.pop_front();
                self.refused = Some("You do not carry that item.".to_owned());
                return;
            }
            Said::Refused { .. } => return,
        };
        // The server answers in the order it was asked.
        if let Some(s) = self.sent.pop_front() {
            self.known.insert(s.item, lock);
        }
        // `already` changes nothing on the list.
        if text.contains(" already ") {
            return;
        }
        if let Some(read) = &mut self.read {
            if lock {
                read.names.push(name);
                read.total += 1;
            } else if let Some(i) = read.names.iter().position(|n| *n == name) {
                read.names.remove(i);
                read.total = read.total.saturating_sub(1);
            }
        }
    }

    fn groups<'s, 'a>(&self, all: &'s [Carried<'a>]) -> Vec<Group<'s, 'a>> {
        let names = self.read.iter().flat_map(|r| &r.names);
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for name in names {
            *counts.entry(name).or_default() += 1;
        }
        counts
            .into_iter()
            .map(|(name, locked)| Group {
                name: name.to_owned(),
                locked,
                of: called(all, name),
            })
            .collect()
    }

    /// Whether `item` is locked, `None` where the server's list leaves it open or was not read.
    #[must_use]
    pub fn locked(&self, state: &GameState, item: ObjectId) -> Option<bool> {
        if let Some(known) = self.known.get(&item) {
            return Some(*known);
        }
        let read = self.read.as_ref()?;
        let all = carried(state);
        let group = self
            .groups(&all)
            .into_iter()
            .find(|g| g.of.iter().any(|c| c.item.id == item));
        match group {
            Some(g) if self.sure(&g).contains(&item) => Some(true),
            Some(_) => None,
            // Past forty the server names no more.
            None => (read.total <= read.names.len()).then_some(false),
        }
    }

    /// The items of `group` that are locked for certain.
    fn sure(&self, group: &Group<'_, '_>) -> Vec<ObjectId> {
        let open: Vec<ObjectId> = group
            .of
            .iter()
            .map(|c| c.item.id)
            .filter(|id| self.known.get(id) != Some(&false))
            .collect();
        if open.len() <= group.locked {
            return open;
        }
        let known = |id: &ObjectId| self.known.get(id) == Some(&true);
        open.into_iter().filter(known).collect()
    }

    pub(super) fn card(&self, state: &GameState, asks: &Asks, now: f64) -> Card {
        let card = Card {
            title: "Locked Items",
            mark: "icon.chest",
            buttons: vec![("Open Locked Items", Press::Go(Page::Own(LOCKS_PAGE)))],
            ..Card::default()
        };
        let (Some(read), Some(at)) = (&self.read, asks.read_at((&LOCKED, 0))) else {
            return Card {
                note: Some("Not read yet".into()),
                ..card
            };
        };
        let all = carried(state);
        let worn = self
            .groups(&all)
            .iter()
            .filter(|g| self.sure(g).len() == g.of.len())
            .flat_map(|g| &g.of)
            .filter(|c| c.item.worn != 0)
            .count();
        let worn = (worn > 0).then(|| (format!("{worn} equipped"), String::new()));
        Card {
            big: Some(format!("{} locked", read.total)),
            rows: worn.into_iter().collect(),
            note: Some(format!("Updated {}", ago(now - at))),
            ..card
        }
    }

    pub(super) fn draw(
        &mut self,
        v: &mut View<'_, '_, '_>,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let k = v.k();
        let now = v.now();
        let title = self.read.as_ref().map_or_else(
            || "Locked Items".to_owned(),
            |l| format!("Locked Items ({})", l.total),
        );
        let mut r = v.title("icon.chest", &title, r);
        let all = carried(v.state);

        let strip = Rect::new(r.x, r.y, r.w, 34.0 * k);
        kit::well(v.p, strip);
        let holding = v
            .ctx
            .drag
            .as_ref()
            .filter(|d| d.active && d.spell.is_none())
            .map(|d| d.item)
            .filter(|id| all.iter().any(|c| c.item.id == *id));
        if holding.is_some() {
            v.ctx.drops.push((strip, Some(Drop::Window)));
            v.p.outline(strip, k.max(1.0), GOLD);
        }
        let says = "Drag an item here to lock it";
        let style = v.st.text;
        v.cut(&style, strip, Align::Centre, says);
        let over = v.ctx.input.hover(&strip);
        if let Some(item) = holding.filter(|_| over && !v.ctx.input.down[0]) {
            let line = self.send(item, true, now);
            v.say(line);
        }
        let mut y = strip.bottom() + 8.0 * k;
        if let Some(why) = self.refused.clone() {
            let at = Rect::new(r.x, y, r.w, 24.0 * k);
            table::bar(v, at, RED, &why);
            y = at.bottom() + 8.0 * k;
        }
        r = Rect::new(r.x, y, r.w, r.bottom() - y);

        let Some(read) = &self.read else {
            let well = Rect::new(r.x, r.y, r.w, (90.0 * k).min(r.h));
            kit::well(v.p, well);
            v.unread((&LOCKED, 0), well);
            return;
        };
        let total = read.total;
        let named = read.names.len();
        let foot = 60.0 * k;
        let list = Rect::new(r.x, r.y, r.w, r.h - foot);
        let bottom = if total == 0 {
            let well = Rect::new(list.x, list.y, list.w, (90.0 * k).min(list.h));
            table::empty(v, well, "You have no locked items.");
            well.bottom()
        } else {
            self.list(v, &all, controls, list)
        };
        let says = "The server refuses to drop, give away, salvage, sell or drain a locked item. You can still equip, use and trade it.";
        let y = v.para(r.x, bottom + 6.0 * k, r.w, says);
        let says = if total > named {
            format!("Hollowtide names {named} of your {total} locked items.")
        } else {
            "Hollowtide lists locked items by name. Where you carry several of one name, choose the one to unlock.".to_owned()
        };
        v.para(r.x, y, r.w, &says);
    }

    /// The items; where the list ends.
    fn list(
        &mut self,
        v: &mut View<'_, '_, '_>,
        all: &[Carried<'_>],
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) -> f32 {
        enum Does {
            Unlock(ObjectId),
            Choose(String),
            Nothing,
        }
        let mut rows = Vec::new();
        let mut does = Vec::new();
        for g in self.groups(all) {
            let sure = self.sure(&g);
            for c in g.of.iter().filter(|c| sure.contains(&c.item.id)) {
                let cells = [c.item.name.clone(), c.place.clone(), String::new()];
                rows.push(Row::of(cells).button(Some("Unlock")));
                does.push(Does::Unlock(c.item.id));
            }
            let open: Vec<_> =
                g.of.iter()
                    .filter(|c| {
                        let id = c.item.id;
                        !sure.contains(&id) && self.known.get(&id) != Some(&false)
                    })
                    .collect();
            let left = g.locked.saturating_sub(sure.len());
            if left == 0 {
                continue;
            }
            if open.is_empty() {
                let cells = [g.name.clone(), "Not in your packs".into(), String::new()];
                rows.push(Row::of(cells).tone(1, Tone::Dim));
                does.push(Does::Nothing);
                continue;
            }
            let chosen = self.choosing.as_ref() == Some(&g.name);
            let cells = [
                g.name.clone(),
                format!("{} carried", open.len()),
                format!("{left} of these locked"),
            ];
            let label = if chosen { "Close" } else { "Choose" };
            rows.push(Row::of(cells).tone(2, Tone::Of(GOLD)).button(Some(label)));
            does.push(Does::Choose(g.name.clone()));
            if chosen {
                for c in open {
                    let name = format!("    {}", c.item.name);
                    let cells = [name, c.place.clone(), String::new()];
                    rows.push(Row::of(cells).button(Some("Unlock")));
                    does.push(Does::Unlock(c.item.id));
                }
            }
        }
        let columns = [
            Column("Item", 0.0, Align::Left),
            Column("Kept In", 150.0, Align::Left),
            Column("", 160.0, Align::Left),
        ];
        let (bottom, pressed) = table::draw(v, &columns, &rows, &mut self.scroll, controls, r);
        match pressed.and_then(|i| does.into_iter().nth(i)) {
            Some(Does::Unlock(item)) => {
                let now = v.now();
                let line = self.send(item, false, now);
                v.say(line);
            }
            Some(Does::Choose(name)) => {
                let open = self.choosing.as_ref() == Some(&name);
                self.choosing = (!open).then_some(name);
            }
            Some(Does::Nothing) | None => {}
        }
        bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, name: &str) -> Item {
        Item {
            id: ObjectId(id),
            name: name.to_owned(),
            ..Item::default()
        }
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    /// A Gold Diadem, two Pearl Rings and an Atlan Sword carried; the diadem and a ring locked.
    fn packs() -> (GameState, Locks) {
        let state = GameState {
            pack: vec![item(1, "Gold Diadem"), item(2, "Pearl Ring")],
            side_packs: vec![(item(9, "Sack"), vec![item(3, "Pearl Ring")])],
            equipped: vec![item(4, "Atlan Sword")],
            ..GameState::default()
        };
        let mut l = Locks::default();
        assert!(l.answered(&lines(&["--- 2 locked ---", "Diadem", "Pearl Ring"])));
        (state, l)
    }

    #[test]
    fn a_name_carried_once_is_sure_and_one_carried_twice_is_not() {
        let (state, l) = packs();
        let locked = |id| l.locked(&state, ObjectId(id));
        assert_eq!(locked(1), Some(true), "its material stands before the name");
        assert_eq!((locked(2), locked(3)), (None, None));
        assert_eq!(locked(4), Some(false));
        assert_eq!(Locks::default().locked(&state, ObjectId(1)), None);
    }

    #[test]
    fn the_server_s_word_on_one_of_two_settles_the_other() {
        let (state, mut l) = packs();
        assert_eq!(l.send(ObjectId(2), false, 10.0), "/unlockitem 0x00000002");
        l.hear("Pearl Ring is already unlocked.", 10.2);
        assert_eq!(l.locked(&state, ObjectId(2)), Some(false));
        assert_eq!(l.locked(&state, ObjectId(3)), Some(true));
        l.send(ObjectId(3), false, 11.0);
        l.hear("Pearl Ring is unlocked.", 11.2);
        assert_eq!(l.locked(&state, ObjectId(3)), Some(false));
        assert_eq!(l.read.as_ref().map(|r| r.total), Some(1));
        assert_eq!(l.send(ObjectId(4), true, 12.0), "/lockitem 0x00000004");
        l.hear(
            "Atlan Sword is locked: it can't be dropped, given away, salvaged, sold or drained. @unlockitem to undo.",
            12.2,
        );
        assert_eq!(l.locked(&state, ObjectId(4)), Some(true));
        assert_eq!(l.read.as_ref().map(|r| r.total), Some(2));
        l.send(ObjectId(7), true, 13.0);
        l.hear("You have nothing called \"0x00000007\".", 13.2);
        assert!(l.refused.is_some());
        assert_eq!(l.known.get(&ObjectId(7)), None);
    }

    #[test]
    fn a_list_cut_at_forty_leaves_the_unnamed_open() {
        let (state, mut l) = packs();
        if let Some(read) = &mut l.read {
            read.total = 55;
        }
        assert_eq!(l.locked(&state, ObjectId(4)), None);
    }
}
