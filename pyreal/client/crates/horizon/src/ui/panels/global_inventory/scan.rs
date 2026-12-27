//! Recording the character in the world (RynthInventory's `InventoryScanner` and
//! `ScanScheduler`): what it carries and wears, from what the client already has and never by
//! asking the server, and the storage it opens. A cheap look each second sees a change; the
//! full record follows once the change holds still, and the file is written only when what it
//! holds changed, after a quiet spell, so a loot run writes about twice a minute.

use std::hash::{Hash as _, Hasher as _};

use super::record::{ItemRecord, Place, Snapshot, StorageRecord};
use crate::ui::game::{GameState, Item};

/// Seconds between the cheap looks.
pub const POLL: f64 = 1.0;
/// A change is recorded once it has held still this long, or after the longest wait.
pub const SETTLE: f64 = 2.0;
pub const MAX_SETTLE: f64 = 10.0;
/// A full record this often, for details that come without a visible change.
pub const PERIODIC: f64 = 60.0;
/// The file is written this long after the last change, or at most this long after the first.
pub const WRITE_QUIET: f64 = 5.0;
pub const WRITE_MAX: f64 = 30.0;
/// The full records after login, while the client settles.
pub const LOGIN: [f64; 3] = [3.0, 12.0, 40.0];
/// Seconds between records of an open storage container.
pub const STORAGE_EVERY: f64 = 3.0;

/// When to look, record and write. Times in seconds.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    since: f64,
    next_poll: f64,
    fingerprint: Option<u64>,
    change: Option<(f64, f64)>,
    activity: f64,
    next_periodic: f64,
    login_done: usize,
    wanted: bool,
    saved: Option<u64>,
    dirty: Option<(u64, f64, f64)>,
}

impl Schedule {
    /// A character came into the world at `now`.
    #[must_use]
    pub fn login(now: f64) -> Self {
        Self {
            since: now,
            next_poll: now + LOGIN[0],
            next_periodic: f64::INFINITY,
            activity: f64::NEG_INFINITY,
            ..Self::default()
        }
    }

    /// The file already holds content with this hash.
    pub fn known_saved(&mut self, hash: u64) {
        self.saved = Some(hash);
    }

    /// A full record at the next look (`/ra ginv scan`).
    pub fn want_full(&mut self) {
        self.wanted = true;
    }

    #[must_use]
    pub fn should_poll(&self, now: f64) -> bool {
        now >= self.next_poll
    }

    pub fn polled(&mut self, now: f64, fingerprint: u64) {
        self.next_poll = now + POLL;
        match self.fingerprint {
            None => self.fingerprint = Some(fingerprint),
            Some(f) if f == fingerprint => {}
            Some(_) => {
                self.fingerprint = Some(fingerprint);
                let first = self.change.map_or(now, |(f, _)| f);
                self.change = Some((first, now));
                self.activity = now;
            }
        }
    }

    #[must_use]
    pub fn should_record(&self, now: f64) -> bool {
        self.wanted
            || LOGIN
                .get(self.login_done)
                .is_some_and(|at| now >= self.since + at)
            || self
                .change
                .is_some_and(|(first, last)| now - last >= SETTLE || now - first >= MAX_SETTLE)
            || now >= self.next_periodic
    }

    /// A full record was made with this content hash and fingerprint.
    pub fn recorded(&mut self, now: f64, hash: u64, fingerprint: u64) {
        self.wanted = false;
        while LOGIN
            .get(self.login_done)
            .is_some_and(|at| now >= self.since + at)
        {
            self.login_done += 1;
        }
        self.change = None;
        self.fingerprint = Some(fingerprint);
        self.next_periodic = now + PERIODIC;
        self.next_poll = self.next_poll.max(now + POLL);
        self.changed(now, hash);
    }

    /// What the file should hold changed (a storage container was recorded).
    pub fn changed(&mut self, now: f64, hash: u64) {
        if self.saved == Some(hash) {
            self.dirty = None;
            return;
        }
        match &mut self.dirty {
            Some((h, _, _)) if *h == hash => {}
            Some((h, _, last)) => {
                *h = hash;
                *last = now;
            }
            None => self.dirty = Some((hash, now, now)),
        }
    }

    #[must_use]
    pub fn should_write(&self, now: f64) -> bool {
        self.dirty.is_some_and(|(_, first, last)| {
            now - last.max(self.activity) >= WRITE_QUIET || now - first >= WRITE_MAX
        })
    }

    pub fn written(&mut self, hash: u64) {
        self.saved = Some(hash);
        self.dirty = None;
    }

    /// A write failed: try again after the quiet spell.
    pub fn write_failed(&mut self, now: f64) {
        if let Some((_, first, last)) = &mut self.dirty {
            *first = now;
            *last = now;
        }
    }

    #[must_use]
    pub const fn dirty(&self) -> bool {
        self.dirty.is_some()
    }
}

/// A cheap hash of what the character carries: ids, places and stacks.
#[must_use]
pub fn fingerprint(state: &GameState) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut add = |i: &Item, at: u32| {
        (i.id.0, at, i.stack, i.worn).hash(&mut h);
    };
    for i in &state.pack {
        add(i, 0);
    }
    for (n, (pack, items)) in state.side_packs.iter().enumerate() {
        let n = u32::try_from(n + 1).unwrap_or(u32::MAX);
        add(pack, n);
        for i in items {
            add(i, n);
        }
    }
    for i in &state.equipped {
        add(i, u32::MAX);
    }
    h.finish()
}

/// One item as recorded, with what its assessment says where the client has one.
#[must_use]
pub fn record(state: &GameState, i: &Item, place: Place, path: &[String]) -> ItemRecord {
    let d = i.decoration.as_ref();
    let mut r = ItemRecord {
        id: i.id.0,
        wcid: i.wcid,
        name: i.name.trim().to_owned(),
        icon: i.ac_icon.unwrap_or(0),
        underlay: i.underlay.unwrap_or(0),
        overlay: i.overlay.unwrap_or(0),
        stack: i.stack.unwrap_or(1).max(1),
        item_type: d.map_or(0, |d| d.obj_type),
        place,
        path: path.to_vec(),
        slot: if place == Place::Equipped { i.worn } else { 0 },
        uses: d.map_or(0, |d| d.structure),
        max_uses: d.map_or(0, |d| d.max_structure),
        ..ItemRecord::default()
    };
    if r.max_uses == 0 {
        r.uses = 0;
    }
    if let Some(a) = state.appraised.iter().find(|a| a.id == i.id && a.success) {
        let s = &a.summary;
        r.identified = true;
        r.material = s.material.clone().unwrap_or_default();
        r.workmanship = s.workmanship;
        r.armor_level = s.armor_level;
        r.spells.clone_from(&s.spells);
        r.ratings.clone_from(&a.ratings);
        r.value = a.value;
        r.burden = a.burden;
        if crate::ui::panels::dreamweave::on_dreamweave(state) {
            let mods = a.mods.iter().filter(|l| l.is_mod());
            r.mods = mods
                .map(|l| {
                    let roll = l.roll.map(|r| format!(" [{r}%]")).unwrap_or_default();
                    format!("{}{roll}: {}", l.name, l.effect)
                })
                .collect();
        }
    }
    r
}

/// Labels for packs among `packs`, numbered where names repeat: "Sack", "Sack 2".
fn pack_labels<'a>(packs: impl Iterator<Item = &'a Item>) -> Vec<String> {
    let mut seen: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    packs
        .map(|p| {
            let n = seen.entry(p.name.to_lowercase()).or_insert(0);
            *n += 1;
            if *n == 1 {
                p.name.clone()
            } else {
                format!("{} {n}", p.name)
            }
        })
        .collect()
}

/// Everything the character carries and wears.
#[must_use]
pub fn carried(state: &GameState) -> Vec<ItemRecord> {
    let main = ["Main pack".to_owned()];
    let mut out: Vec<ItemRecord> = state
        .equipped
        .iter()
        .map(|i| record(state, i, Place::Equipped, &[]))
        .collect();
    out.extend(
        state
            .pack
            .iter()
            .map(|i| record(state, i, Place::Pack, &main)),
    );
    let labels = pack_labels(state.side_packs.iter().map(|(p, _)| p));
    for ((pack, items), label) in state.side_packs.iter().zip(labels) {
        out.push(record(state, pack, Place::Pack, &main));
        let path = [main[0].clone(), label];
        out.extend(items.iter().map(|i| record(state, i, Place::Pack, &path)));
    }
    out.retain(|r| !r.name.is_empty());
    out
}

/// Whether the open container counts as storage worth recording, and why.
pub fn is_storage(name: &str, words: &[String], kept: bool) -> Result<&'static str, &'static str> {
    let lower = name.to_lowercase();
    if name.trim().is_empty() {
        Err("it has no name")
    } else if lower.starts_with("corpse of ") {
        Err("it is a corpse")
    } else if kept {
        Ok("it was added with /ra ginv keep")
    } else if words.iter().any(|w| lower.contains(w.as_str())) {
        Ok("its name matches a storage keyword")
    } else {
        Err("it is not recognized as storage. Open it and enter /ra ginv keep to track it")
    }
}

/// The open container's items and the packs inside it, as storage seen at `seen`.
#[must_use]
pub fn storage(state: &GameState, seen: u64) -> Option<StorageRecord> {
    let (id, name, items) = state.loot.as_ref()?;
    let mut out: Vec<ItemRecord> = items
        .iter()
        .map(|i| record(state, i, Place::Storage, &[]))
        .collect();
    let labels = pack_labels(state.loot_packs.iter().map(|(p, _)| p));
    for ((pack, inside), label) in state.loot_packs.iter().zip(labels) {
        if !out.iter().any(|r| r.id == pack.id.0) {
            out.push(record(state, pack, Place::Storage, &[]));
        }
        let path = [label];
        out.extend(
            inside
                .iter()
                .map(|i| record(state, i, Place::Storage, &path)),
        );
    }
    out.retain(|r| !r.name.is_empty());
    let label = match state.coords {
        Some((ns, ew)) => format!(
            "{} near {}, {}",
            name.trim(),
            coord(ns, 'N', 'S'),
            coord(ew, 'E', 'W')
        ),
        None => name.trim().to_owned(),
    };
    Some(StorageRecord {
        id: id.0,
        name: name.trim().to_owned(),
        label,
        seen,
        items: out,
    })
}

fn coord(v: f32, pos: char, neg: char) -> String {
    format!("{:.1}{}", v.abs(), if v >= 0.0 { pos } else { neg })
}

/// A new record of the character from `state`, keeping the storage `storage`.
#[must_use]
pub fn snapshot(state: &GameState, scanned: u64, storage: Vec<StorageRecord>) -> Snapshot {
    Snapshot {
        format: super::record::FORMAT,
        server: state
            .world
            .clone()
            .filter(|w| !w.trim().is_empty())
            .unwrap_or_else(|| state.address.clone()),
        address: state.address.clone(),
        account: state.account.clone(),
        character: state.name.clone(),
        scanned,
        items: carried(state),
        storage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::ObjectId;

    fn it(id: u32, name: &str) -> Item {
        Item {
            id: ObjectId(id),
            name: name.into(),
            stack: Some(2),
            ..Item::default()
        }
    }

    #[test]
    fn a_change_is_recorded_once_it_settles_and_written_after_a_quiet_spell() {
        let mut s = Schedule::login(0.0);
        assert!(!s.should_poll(1.0) && s.should_poll(3.0));
        assert!(s.should_record(3.0), "the first login record");
        s.recorded(3.0, 1, 10);
        assert!(s.dirty() && !s.should_write(4.0) && s.should_write(8.0));
        s.written(1);
        s.polled(5.0, 11);
        assert!(!s.should_record(6.0) && s.should_record(7.0));
        s.recorded(7.0, 1, 11);
        assert!(!s.dirty(), "back to what the file holds");
        s.recorded(12.0, 2, 11);
        // A loot run keeps the poll busy: the write waits for it, but no longer than the most.
        for n in 0..40 {
            s.polled(12.0 + f64::from(n), 100 + u64::try_from(n).unwrap());
        }
        assert!(s.should_write(42.0));
    }

    #[test]
    fn an_assessed_item_s_mods_are_recorded_on_dreamweave_only() {
        use crate::ui::appraisals::Appraised;
        let bow = it(7, "Yew Bow");
        let mut state = GameState {
            name: "Bob".into(),
            appraised: vec![Appraised {
                id: bow.id,
                success: true,
                mods: pyreal_presentation::item_mods::read(
                    "Weapon Mods:\n- Heft [70%]: +15.4 damage\n- Tinkers: 4 Iron",
                ),
                ..Appraised::default()
            }],
            ..GameState::default()
        };
        assert!(record(&state, &bow, Place::Pack, &[]).mods.is_empty());
        state.server_id = Some(crate::ui::panels::dreamweave::ID.to_owned());
        let r = record(&state, &bow, Place::Pack, &[]);
        assert_eq!(r.mods, ["Heft [70%]: +15.4 damage"]);
        assert_eq!(super::super::record::mod_name(&r.mods[0]), "Heft");
        // An item with no mod is written as it always was.
        let plain = serde_json::to_string(&ItemRecord::default()).unwrap();
        assert!(!plain.contains("mods"));
    }

    #[test]
    fn the_character_is_recorded_with_its_packs_and_storage_with_its_label() {
        let state = GameState {
            name: "Bob".into(),
            world: Some("Thistledown".into()),
            pack: vec![it(1, "Pyreal")],
            side_packs: vec![
                (it(2, "Sack"), vec![it(3, "Salvage")]),
                (it(4, "Sack"), vec![it(5, "Gem")]),
            ],
            equipped: vec![Item {
                worn: 1,
                ..it(6, "Helm")
            }],
            loot: Some((ObjectId(9), "Storage".into(), vec![it(10, "Sword")])),
            coords: Some((42.1, -33.6)),
            ..GameState::default()
        };
        let snap = snapshot(&state, 5, Vec::new());
        assert_eq!(snap.server, "Thistledown");
        let gem = snap.items.iter().find(|r| r.name == "Gem").unwrap();
        assert_eq!(gem.path, ["Main pack", "Sack 2"]);
        let helm = snap.items.iter().find(|r| r.name == "Helm").unwrap();
        assert_eq!((helm.place, helm.slot), (Place::Equipped, 1));
        let st = storage(&state, 7).unwrap();
        assert_eq!(st.label, "Storage near 42.1N, 33.6W");
        assert_eq!(st.items[0].place, Place::Storage);
        let words = super::super::store::Settings::default().words();
        assert!(is_storage("Storage", &words, false).is_ok());
        assert!(is_storage("Corpse of Drudge", &words, true).is_err());
        assert!(is_storage("Chest", &words, false).is_err());
        assert!(is_storage("Chest", &words, true).is_ok());
        assert_ne!(fingerprint(&state), fingerprint(&GameState::default()));
    }
}
