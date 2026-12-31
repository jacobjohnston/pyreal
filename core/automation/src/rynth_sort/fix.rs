//! Ties rules to their packs' object ids. Older files only have a pack's number, and the first
//! script's numbers counted foci as packs, so its rules are read through the full list of slots.

use super::packs::{Packs, SortSlot};
use super::rules::SortRule;

/// Whether a focus and a pack can be told apart yet.
#[must_use]
pub fn ready(packs: &Packs) -> bool {
    packs.slots.iter().all(|s| s.capacity.is_some())
}

/// Fixes the rules with no pack id, once a character: how many it changed, of how many. For
/// rules from the older script (`imported`), `script` holds them as its file has them; a rule
/// changed since is numbered as RynthSort numbers packs.
pub fn apply(
    rules: &mut [SortRule],
    packs: &Packs,
    imported: bool,
    script: Option<&[SortRule]>,
) -> (usize, usize) {
    let (mut changed, mut looked) = (0, 0);
    for r in rules.iter_mut().filter(|r| r.pack_id == 0) {
        looked += 1;
        let from_script = imported && script.is_none_or(|s| s.iter().any(|o| o.same_as(r)));
        let number = if from_script {
            r.pack
                .checked_sub(1)
                .and_then(|i| packs.slots.get(i))
                .filter(|s: &&SortSlot| s.is_pack())
                .map_or(0, |s| packs.number_of(s.id))
        } else {
            r.pack
        };
        if number == 0 {
            continue;
        }
        if let Some(p) = packs.pack(number) {
            r.pack = number;
            r.pack_id = p.id;
            r.pack_note = p.note();
            changed += 1;
        }
    }
    (changed, looked)
}

/// Keeps each rule's number on its pack as packs come and go; `true` when one changed.
pub fn sync(rules: &mut [SortRule], packs: &Packs) -> bool {
    let mut any = false;
    for r in rules {
        let n = packs.number_of(r.pack_id);
        if n != 0 && (r.pack != n || r.pack_note.is_empty()) {
            r.pack = n;
            r.pack_note = packs.sides[n - 1].note();
            any = true;
        }
    }
    any
}
