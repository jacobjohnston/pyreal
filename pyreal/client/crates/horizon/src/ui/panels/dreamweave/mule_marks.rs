//! Keep and Junk marks on what the account's mule holds, put on in the Shop window or by an
//! outside tool, which share one file ([`file_name`]; docs/mule-marks.md is written for the
//! tools' authors). A mark there does nothing but show, until its item is bought from the mule:
//! the item is then marked as [`crate::ui::panels::marks`] marks it.
//!
//! DreamWeave gives the mule's rows new ids when it has not been used for some minutes, so a
//! marked item is known again by its class, name and assessment ([`look`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pyreal_primitives::ObjectId;
use pyreal_rules::vendor::split_vault_count;

use super::mule::{Detail, Stored};
use crate::ui::game::{GameState, Item};
use crate::ui::panels::marks::{self, Mark, Marked, Marks};

/// How often the file is looked at for a change, in seconds.
pub const EVERY: u64 = 2;

/// The largest file read, in bytes.
pub const MOST_BYTES: u64 = 1 << 20;

/// The file an account's mule's marks are read from, beside [`super::cache::mule_file_name`]'s.
#[must_use]
pub fn file_name(address: &str, account: &str) -> String {
    super::cache::mule_file_name(address, account)
        .replacen(
            "horizon-dreamweave-mule-",
            "horizon-dreamweave-mule-marks-",
            1,
        )
        .replacen(".json", ".txt", 1)
}

/// A row's name without the count DreamWeave writes in it.
fn bare(name: &str) -> &str {
    split_vault_count(name)
        .map_or(name, |(base, _)| base)
        .trim()
}

/// Whether the mark `m` was put on an item of `it`'s class and name.
fn same(m: &Marked, it: &Stored) -> bool {
    m.wcid == it.wcid && bare(&m.name) == bare(&it.name)
}

/// The row `it`'s [`look`], when the `detail` kept for its id is its own.
fn seen(it: &Stored, detail: Option<&Detail>) -> Option<u64> {
    let d = detail?;
    (bare(&d.name) == bare(&it.name)).then(|| look(d))
}

/// The file's size and time, which tell of a change.
fn stamp_of(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    let time = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    Some((meta.len(), time))
}

/// What an item's assessment says of it, as one number that stays the same from one login and
/// one Pyreal to the next. Its value and burden go with a stack's count and are left out.
#[must_use]
pub fn look(d: &Detail) -> u64 {
    let lines = d.lines.iter().map(|(l, _)| l.as_str());
    let kept = lines.filter(|l| !l.starts_with("Value:") && !l.starts_with("Burden:"));
    // FNV-1a.
    kept.flat_map(|l| l.bytes().chain(*b"\n"))
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// The mark one line of the file puts on.
fn parse_line(line: &str) -> Option<(ObjectId, Marked)> {
    marks::parse(line.trim_start_matches('\u{feff}'))
        .pop_first()
        .filter(|(_, m)| m.wcid != 0 && !m.name.is_empty())
}

/// The marks in a file's text, each with its line's number, and how many lines could not be read.
/// Empty lines and lines that start with `#` are passed over; a later line for an id counts.
#[must_use]
pub fn parse(text: &str) -> (BTreeMap<ObjectId, (usize, Marked)>, usize) {
    let mut found = BTreeMap::new();
    let mut unread = 0;
    for (at, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line) {
            Some((id, m)) => {
                found.insert(id, (at, m));
            }
            None => unread += 1,
        }
    }
    (found, unread)
}

/// The file's bytes at `path`; none when there is no file.
fn bytes_of(path: &Path) -> Result<Vec<u8>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() {
        return Err("it is not a file".to_owned());
    }
    let large = || "it is larger than 1 MB".to_owned();
    if meta.len() > MOST_BYTES {
        return Err(large());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MOST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(large());
    }
    Ok(bytes)
}

/// A line's number, its item's [`look`] and its mark.
type Known = (usize, u64, Mark);

/// The marks on the account's mule, as the file last had them.
#[derive(Debug, Clone, Default)]
pub struct MuleMarks {
    path: Option<PathBuf>,
    /// The file's size and time when it was last read.
    stamp: Option<(u64, SystemTime)>,
    checked: u64,
    /// The log has been told the file cannot all be read.
    warned: bool,
    /// What the file held, for the marks to last while the client runs without one.
    text: Vec<u8>,
    marks: BTreeMap<ObjectId, (usize, Marked)>,
    /// What each marked item's assessment said ([`look`]), by the id in the file. Kept with the
    /// mule's own file.
    pub looks: BTreeMap<u32, u64>,
    /// The rows marked, those bought since among them.
    rows: BTreeMap<u32, Mark>,
    /// The purchases seen, and the items bought from marked rows not in a pack yet.
    bought: Vec<(ObjectId, ObjectId)>,
    waiting: BTreeMap<ObjectId, Mark>,
}

impl MuleMarks {
    /// Read the marks kept at `path`, with the `looks` kept from before.
    pub fn load(&mut self, path: Option<PathBuf>, looks: BTreeMap<u32, u64>) {
        *self = Self {
            path,
            looks,
            ..Self::default()
        };
        if self.read() {
            let marks = &self.marks;
            self.looks
                .retain(|id, _| marks.contains_key(&ObjectId(*id)));
        }
    }

    /// Look at the file again at `wall`, at most every [`EVERY`] seconds unless `now`. Whether
    /// the marks were read again.
    pub fn check(&mut self, wall: u64, now: bool) -> bool {
        if !now && wall.abs_diff(self.checked) < EVERY {
            return false;
        }
        self.checked = wall;
        if now {
            // A write in the same tick of a coarse clock looks like no change.
            self.stamp = None;
        }
        self.read()
    }

    /// Read the file when it changed. One that cannot be read changes nothing; one that is gone
    /// has no marks.
    fn read(&mut self) -> bool {
        let Some(path) = self.path.clone() else {
            return false;
        };
        let stamp = stamp_of(&path);
        if stamp.is_some() && self.stamp == stamp {
            return false;
        }
        match bytes_of(&path) {
            Ok(bytes) => {
                let changed = stamp.is_some() || !self.marks.is_empty();
                self.stamp = stamp;
                self.take(bytes);
                changed
            }
            Err(why) => {
                self.stamp = None;
                self.refuse(&why);
                false
            }
        }
    }

    /// Hold the marks in the file's `bytes`.
    fn take(&mut self, bytes: Vec<u8>) {
        let (marks, unread) = parse(&String::from_utf8_lossy(&bytes));
        self.marks = marks;
        self.text = bytes;
        if unread > 0 {
            self.refuse(&format!("{unread} of its lines are not marks"));
        } else {
            self.warned = false;
        }
    }

    /// Put `mark` on the mule's row `it`, or take its mark off, and keep it. The file is read
    /// again first, and only the lines about this item change in it. Whether that was done.
    pub fn put(&mut self, it: &Stored, detail: Option<&Detail>, mark: Option<Mark>) -> bool {
        let bytes = match self.path.as_deref().map(bytes_of) {
            None => std::mem::take(&mut self.text),
            Some(Ok(bytes)) => bytes,
            Some(Err(why)) => {
                self.refuse(&why);
                return false;
            }
        };
        let now = seen(it, detail);
        let about = |id: ObjectId, m: &Marked| {
            id.0 == it.id || (same(m, it) && now.is_some() && self.looks.get(&id.0).copied() == now)
        };
        let mut text = Vec::with_capacity(bytes.len() + 64);
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            let read = std::str::from_utf8(line).ok().and_then(parse_line);
            if !read.is_some_and(|(id, m)| about(id, &m)) {
                text.extend_from_slice(line);
            }
        }
        if let Some(mark) = mark {
            if text.last().is_some_and(|b| *b != b'\n') {
                text.push(b'\n');
            }
            let marked = Marked {
                mark,
                wcid: it.wcid,
                name: bare(&it.name).to_owned(),
            };
            let line = marks::to_text(&BTreeMap::from([(ObjectId(it.id), marked)]));
            text.extend_from_slice(line.as_bytes());
        }
        if let Some(path) = self.path.clone() {
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| pyreal_client_runtime::platform::files::write(&path, &text));
            if let Err(e) = written {
                tracing::warn!("the mark on the mule's item was not kept: {e}");
                return false;
            }
            self.stamp = stamp_of(&path);
        }
        self.take(text);
        true
    }

    /// Tell the log once why the file, or part of it, was passed over.
    fn refuse(&mut self, why: &str) {
        if !std::mem::replace(&mut self.warned, true) {
            let name = self.path.as_deref().and_then(Path::file_name);
            let name = name.unwrap_or_default().to_string_lossy();
            tracing::warn!("the mule's marks in {name} were not all read: {why}");
        }
    }

    /// Work out which of the mule's `items` are marked: by id, class and name, else as the same
    /// item under a new id, by class, name and what its assessment says. Returns the rows that may
    /// yet turn out to be, once assessed.
    pub fn settle(&mut self, items: &[Stored], details: &BTreeMap<u32, Detail>) -> BTreeSet<u32> {
        if self.marks.is_empty() {
            self.rows.clear();
            return BTreeSet::new();
        }
        let by_id = |marks: &BTreeMap<ObjectId, (usize, Marked)>, it: &Stored| {
            let (_, m) = marks.get(&ObjectId(it.id))?;
            same(m, it).then_some(m.mark)
        };
        for it in items.iter().filter(|it| by_id(&self.marks, it).is_some()) {
            if let Some(l) = seen(it, details.get(&it.id)) {
                self.looks.insert(it.id, l);
            }
        }
        let mut kinds: BTreeMap<(u32, &str), Vec<Known>> = BTreeMap::new();
        for (id, (at, m)) in &self.marks {
            if let Some(l) = self.looks.get(&id.0) {
                let kind = kinds.entry((m.wcid, bare(&m.name))).or_default();
                kind.push((*at, *l, m.mark));
            }
        }
        let mut unsure = BTreeSet::new();
        for it in items {
            let mut mark = by_id(&self.marks, it);
            if let Some(kind) = kinds
                .get(&(it.wcid, bare(&it.name)))
                .filter(|_| mark.is_none())
            {
                match seen(it, details.get(&it.id)) {
                    // The latest line about the item counts.
                    Some(l) => {
                        let lines = kind.iter().filter(|(_, look, _)| *look == l);
                        mark = lines.max_by_key(|(at, ..)| *at).map(|(.., m)| *m);
                    }
                    None => {
                        unsure.insert(it.id);
                    }
                }
            }
            match mark {
                Some(mark) => self.rows.insert(it.id, mark),
                None => self.rows.remove(&it.id),
            };
        }
        unsure
    }

    /// The mark on the mule's row `id`.
    #[must_use]
    pub fn get(&self, id: ObjectId) -> Option<Mark> {
        self.rows.get(&id.0).copied()
    }

    /// Mark what was bought from marked rows as its row was, once it is in a pack: once an item,
    /// so a mark the player takes off stays off. An item marked already keeps its mark.
    pub fn carry_over(&mut self, state: &GameState, marks: &mut Marks) {
        if state.bought != self.bought {
            for (row, item) in &state.bought {
                if let Some(mark) = self.get(*row) {
                    if !self.bought.contains(&(*row, *item)) {
                        self.waiting.insert(*item, mark);
                    }
                }
            }
            self.bought.clone_from(&state.bought);
        }
        if self.waiting.is_empty() {
            return;
        }
        for mark in [Mark::Keep, Mark::Junk] {
            let here: Vec<Item> = marks::carried(state)
                .filter(|i| i.wcid != 0 && !i.name.is_empty())
                .filter(|i| self.waiting.get(&i.id) == Some(&mark))
                .cloned()
                .collect();
            self.waiting
                .retain(|id, _| !here.iter().any(|i| i.id == *id));
            let unmarked: Vec<Item> = here
                .into_iter()
                .filter(|i| marks.get(i).is_none())
                .collect();
            marks.set_all(&unmarked, Some(mark));
        }
    }
}
