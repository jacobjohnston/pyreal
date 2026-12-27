//! A save of a file's answers, copied a few a frame, so no frame waits for the whole of it. What
//! is copied is put into the file's bytes and written by the runtime, on a thread of its own.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

use pyreal_primitives::ObjectId;

use super::{to_bytes, AppraisalStore, Kept, Place, Stamp, MAX_ENTRIES};
use crate::world::World;

/// The most answers a save handles in one frame.
pub const SAVED_A_FRAME: usize = 64;

/// Whose answers a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Character,
    /// The account's own storage's.
    Account,
}

/// A file's answers, to be written over it.
#[derive(Debug, Clone, PartialEq)]
pub struct Save {
    pub file: std::path::PathBuf,
    pub entries: BTreeMap<ObjectId, Kept>,
}

impl Save {
    /// The file's bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        to_bytes(&self.entries)
    }
}

/// A save under way.
#[derive(Debug, Clone, Default)]
pub struct Saving {
    /// How much of the open storage's stock has been looked at for answers to keep.
    stock: usize,
    /// The last answer handled, and whether any was.
    last: Option<ObjectId>,
    entries: BTreeMap<ObjectId, Kept>,
    by_seen: Vec<(Place, u64, ObjectId)>,
}

impl World {
    pub(super) fn answers(&mut self, owner: Owner) -> &mut AppraisalStore {
        match owner {
            Owner::Character => &mut self.appraisal.kept,
            Owner::Account => &mut self.appraisal.account,
        }
    }

    /// One frame's part of `owner`'s save, begun with the first: the objects in view are marked
    /// seen, the answers past their time dropped and the rest copied, at most [`SAVED_A_FRAME`] of
    /// them. The copy is left as the store's `pending` once it is whole. An answer that changes
    /// after it was copied owes the file another save. How many answers were handled.
    pub fn save_appraisals(&mut self, owner: Owner) -> usize {
        let mut saving = self.answers(owner).saving.take().unwrap_or_default();
        let mut handled = 0;
        if owner == Owner::Account && saving.last.is_none() {
            while handled < SAVED_A_FRAME && self.gather_stored_answer(saving.stock) {
                saving.stock += 1;
                handled += 1;
            }
            if handled == SAVED_A_FRAME {
                self.answers(owner).saving = Some(saving);
                return handled;
            }
        }
        if saving.last.is_none() {
            self.answers(owner).unsaved_since = None;
        }
        let from = saving.last.map_or(Unbounded, Excluded);
        let next = self.answers(owner).entries.range((from, Unbounded));
        let ids: Vec<ObjectId> = next
            .map(|(id, _)| *id)
            .take(SAVED_A_FRAME - handled)
            .collect();
        for id in &ids {
            saving.last = Some(*id);
            if let Some(k) = self.mark_seen(owner, *id) {
                saving.by_seen.push((k.place, k.seen, *id));
                saving.entries.insert(*id, k.clone());
            }
        }
        handled += ids.len();
        let store = self.answers(owner);
        if handled == SAVED_A_FRAME {
            store.saving = Some(saving);
            return handled;
        }
        for (_, seen, id) in too_many(&mut saving.by_seen) {
            // One seen again since it was copied stays.
            if store.entries.get(id).is_some_and(|k| k.seen == *seen) {
                store.entries.remove(id);
            }
            saving.entries.remove(id);
        }
        store.pending = store.file.clone().map(|file| Save {
            file,
            entries: saving.entries,
        });
        handled
    }

    /// `owner`'s answers are no longer kept: all of them left to be written, with the objects in
    /// view marked seen, and nothing more kept until the next file is read.
    pub fn close_appraisals(&mut self, owner: Owner) {
        self.answers(owner).saving = None;
        let Some(file) = self.answers(owner).file.clone() else {
            return;
        };
        if owner == Owner::Account {
            self.gather_account_answers();
        }
        let ids: Vec<ObjectId> = self.answers(owner).entries.keys().copied().collect();
        let mut by_seen = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(k) = self.mark_seen(owner, id) {
                by_seen.push((k.place, k.seen, id));
            }
        }
        let store = self.answers(owner);
        for (_, _, id) in too_many(&mut by_seen) {
            store.entries.remove(id);
        }
        store.unsaved_since = None;
        store.file = None;
        store.pending = Some(Save {
            file,
            entries: std::mem::take(&mut store.entries),
        });
    }

    /// `id`'s answer, marked seen now where it is when its object is in view; one past its time is
    /// dropped instead.
    fn mark_seen(&mut self, owner: Owner, id: ObjectId) -> Option<&Kept> {
        let in_view = self.tables.weenies.contains_key(id);
        let place = (in_view && owner == Owner::Character).then(|| self.keeping_place(id));
        let store = self.answers(owner);
        let wall = store.wall;
        let k = store.entries.get_mut(&id)?;
        if in_view {
            k.seen = wall;
        }
        if let Some(place) = place {
            k.place = place;
        }
        if wall.saturating_sub(k.seen) >= k.place.keep_for() {
            store.entries.remove(&id);
            return None;
        }
        store.entries.get(&id)
    }

    /// This session's answers about the storage's stock (one stored since it came, say) kept
    /// with the account's.
    pub(crate) fn gather_account_answers(&mut self) {
        let mut at = 0;
        while self.gather_stored_answer(at) {
            at += 1;
        }
    }

    /// The same for the stock's item at `at`; false past the last, and with the storage not open.
    fn gather_stored_answer(&mut self, at: usize) -> bool {
        let a = &self.appraisal;
        let open = a.account_kept
            && a.account_storage.is_some()
            && a.account_storage == self.shop.vendor_id;
        if a.account.file.is_none() || !open {
            return false;
        }
        let Some(id) = self.shop.stock.get(at).map(|s| s.iid) else {
            return false;
        };
        let Some(origin) = a.origin(id).filter(|o| !o.changed) else {
            return true;
        };
        let known = a.account.entries.get(&id);
        if known.is_some_and(|k| k.assessed >= origin.assessed) {
            return true;
        }
        let (Some(p), Some(w)) = (a.get(id), self.tables.weenies.get(id)) else {
            return true;
        };
        let (p, stamp) = (p.clone(), Stamp::of(&w.pwd));
        self.appraisal.account.keep(id, stamp, Place::Carried, &p);
        if let Some(k) = self.appraisal.account.entries.get_mut(&id) {
            k.assessed = origin.assessed;
        }
        true
    }
}

/// Of all a file's answers, those past [`MAX_ENTRIES`]: passing things first, then the least
/// recently seen.
pub(super) fn too_many(by_seen: &mut [(Place, u64, ObjectId)]) -> &[(Place, u64, ObjectId)] {
    let extra = by_seen.len().saturating_sub(MAX_ENTRIES);
    if extra > 0 {
        by_seen.select_nth_unstable(extra - 1);
    }
    &by_seen[..extra]
}
