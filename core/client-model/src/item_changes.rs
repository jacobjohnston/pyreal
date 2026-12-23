//! Changes to the character's items that no message about the item tells of: the server says them
//! in a line of chat, or only ends the use that made them. An answer about such an item is marked
//! out of date, so it is asked about again.

use pyreal_primitives::ObjectId;

use crate::world::World;

/// `ItemCurMana`, the mana an item has left.
const ITEM_CUR_MANA: u32 = 0x6B;
/// `ItemMaxMana`, the mana it can hold.
const ITEM_MAX_MANA: u32 = 0x6C;
/// The item type of mana stones and mana charges.
const MANA_STONE: u32 = 0x0008_0000;

/// The items a server's line of chat says were changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told<'a> {
    /// The one of this name.
    Named(&'a str),
    /// What the character wears that holds mana.
    WornWithMana,
}

/// The items a line of the server's says were changed: a spell cast on one or run out on it, its
/// mana low, gone or given by a mana stone, or a level it gained.
#[must_use]
pub fn told(line: &str) -> Option<Told<'_>> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("The spell ") {
        let (_, name) = rest.strip_suffix(" has expired.")?.split_once(" on ")?;
        return Some(Told::Named(name));
    }
    if let Some(rest) = line.strip_prefix("Your ") {
        let told = [
            rest.strip_suffix(" is low on Mana."),
            rest.strip_suffix(" is out of Mana."),
            rest.split_once(" has increased in power to level ")
                .map(|(name, _)| name),
        ];
        if let Some(name) = told.into_iter().flatten().next() {
            return Some(Told::Named(name));
        }
    }
    if let Some((_, to)) = line.split_once(" points of mana to the ") {
        return Some(if to.starts_with("following items: ") {
            Told::WornWithMana
        } else {
            Told::Named(to.strip_suffix('.').unwrap_or(to))
        });
    }
    // "You cast Impenetrability VI on Breastplate, refreshing Impenetrability VI"
    let (_, on) = line.split_once(" cast ")?.1.split_once(" on ")?;
    let stacked = [
        ", surpassing ",
        ", refreshing ",
        ", but it is surpassed by ",
    ];
    let end = stacked.iter().filter_map(|s| on.find(s)).min();
    let name = &on[..end.unwrap_or(on.len())];
    let name = name.strip_prefix("your ").unwrap_or(name);
    (!matches!(name, "you" | "yourself")).then_some(Told::Named(name))
}

impl World {
    /// A line of chat came from the server: the character's items it says were changed are marked.
    pub fn follow_item_line(&mut self, text: &str) {
        for line in text.lines() {
            match told(line) {
                Some(Told::Named(name)) => {
                    for id in self.answered_items(|w, id| w.goes_by(id, name)) {
                        self.appraised_object_changed(id);
                    }
                }
                Some(Told::WornWithMana) => self.worn_mana_changed(),
                None => {}
            }
        }
    }

    /// `object` is being used, on `target` if any: what the use may change with no word of it is
    /// marked once the server ends the use.
    pub(crate) fn note_item_use(&mut self, object: ObjectId, target: Option<ObjectId>) {
        for id in std::iter::once(object).chain(target) {
            if !self.magic.in_use.contains(&(object, id)) {
                self.magic.in_use.push((object, id));
            }
        }
    }

    /// The server ended a use. With several out it does not say which, so all are marked until
    /// the last one ends.
    pub(crate) fn item_use_ended(&mut self) {
        let uses = std::mem::take(&mut self.magic.in_use);
        for &(tool, id) in &uses {
            if Some(id) == self.player {
                let stone = self.tables.weenies.get(tool);
                if stone.is_some_and(|w| w.pwd.obj_type & MANA_STONE != 0) {
                    self.worn_mana_changed();
                }
            } else if self.is_owned_by_player(id) && (id != tool || self.answered_mana(id)) {
                // The item used changes unseen only in the mana its own spell takes.
                self.appraised_object_changed(id);
            }
        }
        if self.magic.busy_count > 0 {
            self.magic.in_use = uses;
        }
    }

    fn worn_mana_changed(&mut self) {
        for id in self.answered_items(|w, id| w.is_worn(id) && w.answered_mana(id)) {
            self.appraised_object_changed(id);
        }
    }

    /// The items the character carries or wears whose answers are out of date and worth asking
    /// about before they are looked at. A pack's changes with all it holds, and waits for a look.
    #[must_use]
    pub fn items_to_ask_again(&self) -> Vec<ObjectId> {
        let due = self.appraisal.settled_out_of_date();
        due.filter(|id| {
            let w = self.tables.weenies.get(*id);
            w.is_some_and(|w| !w.is_container()) && self.is_owned_by_player(*id)
        })
        .collect()
    }

    /// The items the character carries or wears that have an answer and pass `keep`.
    pub(crate) fn answered_items(&self, keep: impl Fn(&Self, ObjectId) -> bool) -> Vec<ObjectId> {
        let answered = self.appraisal.answered();
        answered
            .filter(|id| self.is_owned_by_player(*id) && keep(self, *id))
            .collect()
    }

    pub(crate) fn is_worn(&self, id: ObjectId) -> bool {
        let w = self.tables.weenies.get(id);
        w.is_some_and(|w| w.pwd.wielder_id.is_some() && w.pwd.wielder_id == self.player)
    }

    /// Whether the server adds the wielder's spells to `id`'s answer: a weapon, a caster or
    /// ammunition, and no shield.
    pub(crate) fn takes_wielder_spells(&self, id: ObjectId) -> bool {
        use crate::appraisal_model::equip::{ANY_WEAPON, SHIELD};
        let w = self.tables.weenies.get(id);
        w.is_some_and(|w| w.pwd.valid_locations.unwrap_or(0) & ANY_WEAPON & !SHIELD != 0)
    }

    /// `id` was wielded or put away: its answer has the spells on the player or lacks them.
    pub(crate) fn item_wielded_or_not(&mut self, id: ObjectId) {
        if self.takes_wielder_spells(id) && self.alters_weapons(|_| true) {
            self.appraisal.doubt(id);
        }
    }

    /// What `pack` holds changed, and with it the pack's burden and value.
    pub(crate) fn pack_contents_changed(&mut self, pack: ObjectId) {
        if Some(pack) != self.player {
            self.appraisal.doubt(pack);
        }
    }

    /// The server said `share` of `id`'s mana is left, as it answers a selection: its answer says
    /// so from now on.
    pub(crate) fn follow_item_mana(&mut self, id: ObjectId, share: f32) {
        let answer = self.appraisal.get(id);
        let max = answer.and_then(|p| crate::appraisal_model::inq::int(p, ITEM_MAX_MANA));
        if let Some(max) = max.filter(|_| (0.0..=1.0).contains(&share)) {
            let mana =
                pyreal_primitives::num::to_i32_f64((f64::from(max) * f64::from(share)).round());
            self.appraisal.counted_down(id, ITEM_CUR_MANA, mana);
        }
    }

    /// Whether `id`'s answer tells of mana in it.
    fn answered_mana(&self, id: ObjectId) -> bool {
        let answer = self.appraisal.get(id);
        answer.is_some_and(|p| crate::appraisal_model::inq::int(p, ITEM_CUR_MANA).is_some())
    }

    /// Whether the server may call `id` `name`: its name, alone or after its material.
    fn goes_by(&self, id: ObjectId, name: &str) -> bool {
        self.tables.weenies.get(id).is_some_and(|w| {
            let own = w.pwd.name.as_str();
            let before = name.strip_suffix(own).filter(|_| !own.is_empty());
            before.is_some_and(|b| b.is_empty() || b.ends_with(' '))
        })
    }
}

#[cfg(test)]
mod tests;
