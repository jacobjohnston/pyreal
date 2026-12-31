//! Keep and Junk marks on the character's items, and the question before a Keep item leaves.
//!
//! Marks are kept per world and character in a small text file in the client's settings folder
//! ([`file_name`]): one line per item, `junk 80000011 2426 Black Opal`, by the item's id, class
//! and name. A mark holds only while all three match, since the server gives a destroyed item's
//! id to a new one. A Keep item (or a pack holding one) asks before it is sold, salvaged, traded,
//! given or dropped ([`guarded`]), and so does a piece of a saved equipment set; Junk items are what a vendor's Add Junk puts on the sell list,
//! less those it keeps back ([`kept_back`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pyreal_client_contract::panels::salvage::SalvageAction;
use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use super::Windows;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::Outcome;

/// The mark a Mark as Keep or Mark as Junk key puts on.
#[must_use]
pub fn mark_for_action(action: u32) -> Option<Mark> {
    [Mark::Keep, Mark::Junk]
        .into_iter()
        .find(|m| m.action() == action)
}

/// A mark the player put on an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Keep,
    Junk,
}

impl Mark {
    /// The mark's name, as its buttons and keys say it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Junk => "Junk",
        }
    }

    /// The key action that puts this mark on.
    #[must_use]
    pub const fn action(self) -> u32 {
        match self {
            Self::Keep => pyreal_client_contract::actions::pyreal::MARK_KEEP.0,
            Self::Junk => pyreal_client_contract::actions::pyreal::MARK_JUNK.0,
        }
    }

    /// The mark as the file writes it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Junk => "junk",
        }
    }
}

/// A mark and the item it was put on. A class of `0` and no name is a line from before marks
/// named their item: the item has not been seen since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    pub mark: Mark,
    pub wcid: u32,
    pub name: String,
}

impl Marked {
    /// The mark from an older file, which named only the id.
    #[must_use]
    pub const fn is_old(&self) -> bool {
        self.wcid == 0 && self.name.is_empty()
    }

    /// Whether this mark was put on `item`: same class and name.
    #[must_use]
    pub fn fits(&self, item: &Item) -> bool {
        self.wcid == item.wcid && self.name == item.name
    }
}

/// The question about an old Junk mark: the item, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JunkAsked {
    pub id: ObjectId,
    pub wcid: u32,
    pub name: String,
}

/// The marks of the character in the world, and the file they are kept in.
#[derive(Debug, Default)]
pub struct Marks {
    marks: BTreeMap<ObjectId, Marked>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// The marks of items not carried have been dropped since the character came in.
    pruned: bool,
    /// Old Junk marks waiting for the player to say they still hold, and those already asked.
    pub junk_asked: Vec<JunkAsked>,
    asked: BTreeSet<ObjectId>,
}

/// How long after entering the world the character's items are taken to have all come, in
/// seconds: from then a mark on an item not carried is dropped.
pub const SETTLE_SECONDS: f64 = 10.0;

/// How long Add Junk waits between asking for appraisals of Junk items, in seconds.
pub const JUNK_ASK_GAP: f64 = 0.25;

/// How many kept-back items Add Junk's tooltip names.
const TIP_NAMES: usize = 8;

/// The file, in the settings folder, a character's marks are kept in: by its world's address
/// and its name. Anything a file name cannot hold is made an underscore.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-marks-{}-{}.txt", safe(address), safe(name))
}

/// The marks in a file's text; a line it cannot read is passed over. A line with only an id is
/// an old mark ([`Marked::is_old`]).
#[must_use]
pub fn parse(text: &str) -> BTreeMap<ObjectId, Marked> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.trim().splitn(4, ' ').filter(|w| !w.is_empty());
            let mark = match words.next()? {
                "keep" => Mark::Keep,
                "junk" => Mark::Junk,
                _ => return None,
            };
            let id = u32::from_str_radix(words.next()?, 16).ok()?;
            let (wcid, name) = match words.next() {
                Some(w) => (w.parse().ok()?, words.next()?.trim().to_owned()),
                None => (0, String::new()),
            };
            Some((ObjectId(id), Marked { mark, wcid, name }))
        })
        .collect()
}

/// The marks as the file keeps them.
#[must_use]
pub fn to_text(marks: &BTreeMap<ObjectId, Marked>) -> String {
    marks
        .iter()
        .map(|(id, m)| {
            if m.is_old() {
                format!("{} {:08x}\n", m.mark.word(), id.0)
            } else {
                format!("{} {:08x} {} {}\n", m.mark.word(), id.0, m.wcid, m.name)
            }
        })
        .collect()
}

impl Marks {
    /// Read the marks kept for character `name` on the world at `address` in `dir`, once per
    /// character. With no folder, marks last only while the client runs.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.marks = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.loaded_for = Some(key);
        self.pruned = false;
        self.junk_asked.clear();
        self.asked.clear();
    }

    /// The character left the world: the marks are checked against its items again next time.
    pub fn left_world(&mut self) {
        self.pruned = false;
    }

    /// The mark on `item`, if it has one: a mark put on this id, class and name. An old Keep mark
    /// holds on the id alone, and an old Junk mark not at all until the player says it does.
    #[must_use]
    pub fn get(&self, item: &Item) -> Option<Mark> {
        let m = self.marks.get(&item.id)?;
        if m.fits(item) || (m.is_old() && m.mark == Mark::Keep) {
            Some(m.mark)
        } else {
            None
        }
    }

    /// Every mark, by id, as kept.
    #[must_use]
    pub const fn all(&self) -> &BTreeMap<ObjectId, Marked> {
        &self.marks
    }

    /// Mark `item` (or take its mark off, with `None`), and keep it.
    pub fn set(&mut self, item: &Item, mark: Option<Mark>) {
        self.set_all(std::slice::from_ref(item), mark);
    }

    /// Mark each of `items` (or take their marks off, with `None`), and keep them in one write.
    pub fn set_all(&mut self, items: &[Item], mark: Option<Mark>) {
        let mut changed = false;
        for item in items {
            changed |= self.put(item, mark);
        }
        if changed {
            self.save();
        }
    }

    /// Mark `item`, not yet kept; whether its mark changed.
    fn put(&mut self, item: &Item, mark: Option<Mark>) -> bool {
        let new = mark.map(|mark| Marked {
            mark,
            wcid: item.wcid,
            name: item.name.clone(),
        });
        let before = match new.clone() {
            Some(m) => self.marks.insert(item.id, m),
            None => self.marks.remove(&item.id),
        };
        self.junk_asked.retain(|q| q.id != item.id);
        before != new
    }

    /// Hold the marks to the items `carried`, worn ones among them. A mark whose id has come to
    /// a different item is dropped. An old Keep mark takes the item's class and name; an old Junk
    /// mark is asked about ([`Self::junk_asked`]). Once `settled` (the character's items have all
    /// come), the marks of items not carried are dropped, once per entry into the world.
    pub fn follow<'a>(&mut self, carried: impl IntoIterator<Item = &'a Item>, settled: bool) {
        let mut changed = false;
        let mut seen = BTreeSet::new();
        for item in carried {
            seen.insert(item.id);
            // Its description has not come yet.
            if item.wcid == 0 || item.name.is_empty() {
                continue;
            }
            let Some(m) = self.marks.get_mut(&item.id) else {
                continue;
            };
            if m.is_old() {
                if m.mark == Mark::Keep {
                    m.wcid = item.wcid;
                    m.name.clone_from(&item.name);
                    changed = true;
                } else if self.asked.insert(item.id) {
                    self.junk_asked.push(JunkAsked {
                        id: item.id,
                        wcid: item.wcid,
                        name: item.name.clone(),
                    });
                }
            } else if !m.fits(item) {
                self.marks.remove(&item.id);
                changed = true;
            }
        }
        if settled && !self.pruned {
            self.pruned = true;
            let before = self.marks.len();
            self.marks.retain(|id, _| seen.contains(id));
            changed |= self.marks.len() != before;
            self.junk_asked.retain(|q| seen.contains(&q.id));
        }
        if changed {
            self.save();
        }
    }

    /// The player's answer about the first old Junk mark waiting: yes keeps it on the item as it
    /// is now, no takes it off.
    pub fn answer_junk(&mut self, yes: bool) {
        if self.junk_asked.is_empty() {
            return;
        }
        let q = self.junk_asked.remove(0);
        if yes {
            self.marks.insert(
                q.id,
                Marked {
                    mark: Mark::Junk,
                    wcid: q.wcid,
                    name: q.name,
                },
            );
        } else {
            self.marks.remove(&q.id);
        }
        self.save();
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                pyreal_client_runtime::platform::files::write(path, to_text(&self.marks))
            });
        if let Err(e) = written {
            tracing::warn!("the item marks were not kept: {e}");
        }
    }
}

/// Why Add Junk leaves `item` off the sell list, or `None` to list it. Attuned, inscribed,
/// imbued, tinkered and can't-be-sold are known only from an appraisal, so an item not yet
/// appraised is kept back until it is.
#[must_use]
pub fn kept_back(item: &Item) -> Option<&'static str> {
    let s = &item.safety;
    if s.worn || item.worn != 0 {
        return Some("worn or wielded");
    }
    if s.rare {
        return Some("rare");
    }
    if s.retained {
        return Some("retained");
    }
    if s.value.unwrap_or(0) == 0 {
        return Some("no value");
    }
    match s.vendor_refusal {
        Some(0) | None => {}
        Some(1) => return Some("this vendor does not buy it"),
        Some(2) => return Some("no value"),
        Some(3) => return Some("too cheap for this vendor"),
        Some(_) => return Some("too valuable for this vendor"),
    }
    if !s.appraised {
        return Some("not appraised yet");
    }
    [
        (s.attuned, "attuned"),
        (s.inscribed, "inscribed"),
        (s.imbued, "imbued"),
        (s.tinkered, "tinkered"),
        (s.unsellable, "cannot be sold"),
    ]
    .into_iter()
    .find_map(|(held, why)| held.then_some(why))
}

/// The lines of Add Junk's tooltip: what it does, and each item it keeps back with why.
#[must_use]
pub fn junk_tip(kept: &[(ObjectId, String, &'static str)]) -> Vec<String> {
    let mut lines = vec!["Put every item marked Junk on the sell list.".to_owned()];
    lines.extend(
        kept.iter()
            .take(TIP_NAMES)
            .map(|(_, name, why)| format!("{name}. Kept back: {why}.")),
    );
    if kept.len() > TIP_NAMES {
        lines.push(format!("{} more kept back.", kept.len() - TIP_NAMES));
    }
    lines
}

/// What Add Junk does: the items it lists, and those it keeps back with why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JunkPlan {
    pub listed: Vec<UiRequest>,
    pub kept: Vec<(ObjectId, String, &'static str)>,
}

/// What `request` does with an item that a Keep mark asks about first, and the item: selling,
/// salvaging, trading, giving or dropping it. A drag onto the world gives it to whoever is under
/// the pointer, or drops it.
#[must_use]
pub fn guarded(request: &UiRequest) -> Option<(ObjectId, &'static str)> {
    match request {
        UiRequest::VendorAddToSell { item } | UiRequest::VendorSplitToSell { item, .. } => {
            Some((*item, "sell"))
        }
        UiRequest::SalvageList(SalvageAction::Add(item)) => Some((*item, "salvage")),
        UiRequest::TradeAddItem { item, .. } | UiRequest::TradeSplitItem { item, .. } => {
            Some((*item, "trade"))
        }
        UiRequest::GiveTo { item, .. } => Some((*item, "give")),
        UiRequest::PutInWorld(item) => Some((*item, "drop")),
        UiRequest::DragDrop {
            item,
            target: DropTarget::World,
        } => Some((*item, "give or drop")),
        UiRequest::DragDrop {
            item,
            target: DropTarget::Object(_),
        } => Some((*item, "give")),
        _ => None,
    }
}

/// Every item the character has: in the pack, the side packs and what they hold, and worn.
pub fn carried(state: &GameState) -> impl Iterator<Item = &Item> {
    state
        .pack
        .iter()
        .chain(state.side_packs.iter().map(|(p, _)| p))
        .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
        .chain(state.equipped.iter())
}

/// `item` when it passes `test`, else the first that does of what it holds as a side pack.
fn first_in(state: &GameState, item: ObjectId, test: impl Fn(&Item) -> bool) -> Option<&Item> {
    carried(state)
        .find(|i| i.id == item)
        .filter(|i| test(i))
        .or_else(|| {
            let (_, items) = state.side_packs.iter().find(|(pack, _)| pack.id == item)?;
            items.iter().find(|i| test(i))
        })
}

/// The name of the Keep item `item` is, or that it holds when it is a side pack.
#[must_use]
pub fn keep_in(state: &GameState, marks: &Marks, item: ObjectId) -> Option<String> {
    first_in(state, item, |i| marks.get(i) == Some(Mark::Keep)).map(|i| i.name.clone())
}

/// What a drag let go in the world lands on: the name it is over, else what the pointer is on.
fn dropped_on(state: &GameState, request: &UiRequest) -> Option<ObjectId> {
    match request {
        UiRequest::DragDrop {
            target: DropTarget::Object(onto),
            ..
        } => Some(*onto),
        r if is_world_drop(r) => state.pointed,
        _ => None,
    }
}

/// Whether `request` puts its item on a vendor's sell list, as a drop on the vendor does too.
fn sells(state: &GameState, request: &UiRequest) -> bool {
    matches!(
        request,
        UiRequest::VendorAddToSell { .. } | UiRequest::VendorSplitToSell { .. }
    ) || dropped_on(state, request)
        .and_then(|onto| state.blip_bits.get(&onto))
        .is_some_and(|b| b & crate::ui::awareness::bits::VENDOR != 0)
}

/// The sets an item is in, as the question names them.
fn in_sets(names: &[&str]) -> String {
    match names {
        [one] => format!("in the equipment set \"{one}\""),
        [one, two] => format!("in the equipment sets \"{one}\" and \"{two}\""),
        [one, two, rest @ ..] => format!(
            "in the equipment sets \"{one}\", \"{two}\" and {} more",
            rest.len()
        ),
        [] => String::new(),
    }
}

/// The question before a Keep item or a set's piece goes: the held request, the box's title and
/// words, and where the pointer was when the request was made, which a drop on the world picks
/// from on yes.
#[derive(Debug, Clone)]
pub struct KeepAsked {
    pub request: UiRequest,
    pub title: &'static str,
    pub text: String,
    pub at: (f32, f32),
    /// The Give Selected or Drop Selected key it was asked for, which a yes carries out in place
    /// of the request.
    pub key: Option<u32>,
}

/// Whether `request` drops an item on the world, to be picked for what is under the pointer.
fn is_world_drop(request: &UiRequest) -> bool {
    matches!(
        request,
        UiRequest::DragDrop {
            target: DropTarget::World,
            ..
        }
    )
}

impl Windows {
    /// Hold back this frame's requests that would sell, salvage, trade, give or drop a Keep item
    /// or a piece of an equipment set, each to be asked about in turn, and let through those the
    /// player said yes to. `at` is the
    /// pointer now; the result is where each drop on the world left in `requests` was let go.
    pub fn hold_keep(
        &mut self,
        state: &GameState,
        at: (f32, f32),
        requests: &mut Vec<UiRequest>,
    ) -> Vec<(f32, f32)> {
        let mut kept = Vec::with_capacity(requests.len());
        for r in requests.drain(..) {
            match self.keep_text(state, &r) {
                Some((title, text)) => self.keep_asked.push(KeepAsked {
                    request: r,
                    title,
                    text,
                    at,
                    key: None,
                }),
                None => kept.push((r, at)),
            }
        }
        kept.append(&mut self.keep_released);
        let drops_at = kept
            .iter()
            .filter(|(r, _)| is_world_drop(r))
            .map(|(_, at)| *at)
            .collect();
        *requests = kept.into_iter().map(|(r, _)| r).collect();
        drops_at
    }

    /// The title and words of the question `request` waits for, if it waits: one question for an
    /// item both marked Keep and in a set.
    fn keep_text(&self, state: &GameState, request: &UiRequest) -> Option<(&'static str, String)> {
        let (item, verb) = guarded(request)?;
        let marked = |i: &Item| self.marks.get(i) == Some(Mark::Keep);
        let sets = |i: &Item| self.sets_with(i);
        // The main pack dragged to the salvage window puts in what lies loose in it.
        let salvaged = matches!(request, UiRequest::SalvageList(_));
        let loose: &[Item] = if salvaged && state.player_id == Some(item) {
            &state.pack
        } else {
            &[]
        };
        let keep = first_in(state, item, marked).or_else(|| loose.iter().find(|i| marked(i)));
        // Of a pack's things, the Keep item is named for its set before another is.
        let piece = keep
            .filter(|i| !sets(i).is_empty())
            .or_else(|| self.piece_in(state, item))
            .or_else(|| loose.iter().find(|i| !sets(i).is_empty()));
        let own = |i: &Item| i.id == item;
        let what = match (keep, piece) {
            (None, None) => return None,
            (Some(k), None) if own(k) => format!("{} is marked Keep.", k.name),
            (Some(k), None) => format!("This pack holds {}, which is marked Keep.", k.name),
            (None, Some(s)) if own(s) => format!("{} is {}.", s.name, in_sets(&sets(s))),
            (None, Some(s)) => {
                format!(
                    "This pack holds {}, which is {}.",
                    s.name,
                    in_sets(&sets(s))
                )
            }
            (Some(k), Some(s)) if k.id == s.id => {
                let both = format!("is marked Keep and is {}", in_sets(&sets(s)));
                if own(k) {
                    format!("{} {both}.", k.name)
                } else {
                    format!("This pack holds {}, which {both}.", k.name)
                }
            }
            (Some(k), Some(s)) if own(k) => format!(
                "{} is marked Keep and holds {}, which is {}.",
                k.name,
                s.name,
                in_sets(&sets(s))
            ),
            (Some(k), Some(s)) => format!(
                "This pack holds {}, which is marked Keep, and {}, which is {}.",
                k.name,
                s.name,
                in_sets(&sets(s))
            ),
        };
        let act = match piece.filter(|_| sells(state, request)) {
            Some(_) if self.stores(state, request) => "put it on the mule".to_owned(),
            Some(_) => "sell it".to_owned(),
            None => format!("{verb} it"),
        };
        let title = if keep.is_some() {
            "Keep"
        } else {
            "Equipment Set"
        };
        Some((title, format!("{what} Do you still want to {act}?")))
    }

    /// The Give Selected or Drop Selected key `action`: the game's own, asked about first when the
    /// selection is a Keep item or a set's piece.
    pub fn give_or_drop_key(
        &mut self,
        state: &GameState,
        action: u32,
        at: (f32, f32),
        out: &mut Outcome,
    ) {
        let question = state.target.as_ref().and_then(|t| {
            let request = if action == crate::ui::hud::ACTION_GIVE {
                UiRequest::GiveTo {
                    item: t.id,
                    target: ObjectId(0),
                    amount: 1,
                }
            } else {
                UiRequest::PutInWorld(t.id)
            };
            let (title, text) = self.keep_text(state, &request)?;
            Some(KeepAsked {
                request,
                title,
                text,
                at,
                key: Some(action),
            })
        });
        match question {
            Some(asked) => self.keep_asked.push(asked),
            None => out.actions.push(action),
        }
    }

    /// Carry out the Give or Drop key said yes to, while its item is still the selection.
    pub fn follow_keep_key(&mut self, state: &GameState, out: &mut Outcome) {
        if let Some((action, item)) = self.keep_key_released.take() {
            if state.target.as_ref().is_some_and(|t| t.id == item) {
                out.actions.push(action);
            }
        }
    }

    /// The equipment set's piece `item` is, or that it holds when it is a side pack.
    pub(super) fn piece_in<'s>(&self, state: &'s GameState, item: ObjectId) -> Option<&'s Item> {
        first_in(state, item, |i| !self.sets_with(i).is_empty())
    }

    /// Whether the vendor `request` sells to is a DreamWeave mule, which stores what it is given.
    fn stores(&self, state: &GameState, request: &UiRequest) -> bool {
        let mule = &self.dreamweave.mule;
        let open = mule.open_id.filter(|_| mule.open.is_some());
        self.on_dreamweave
            && dropped_on(state, request)
                .or_else(|| state.shop.as_ref()?.vendor)
                .is_some_and(|v| open == Some(v.0) || state.mule_near == Some(v))
    }

    /// The question before a Keep item goes, over everything else; Yes lets its request through.
    /// With none waiting, the question about an old Junk mark.
    pub fn keep_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        let Some(asked) = self.keep_asked.first() else {
            self.junk_question(p, ctx);
            return;
        };
        let title = if self.keep_asked.len() > 1 {
            format!(
                "{} ({} more waiting)",
                asked.title,
                self.keep_asked.len() - 1
            )
        } else {
            asked.title.to_owned()
        };
        if let Some(b) =
            crate::ui::pregame::dialog_box(p, ctx, &title, &asked.text, &["Yes", "No"], true, 0)
        {
            let asked = self.keep_asked.remove(0);
            if b == 0 {
                match (asked.key, guarded(&asked.request)) {
                    (Some(key), Some((item, _))) => self.keep_key_released = Some((key, item)),
                    _ => self.keep_released.push((asked.request, asked.at)),
                }
            }
        }
    }

    /// Whether an old Junk mark still holds, asked the first time its item is seen.
    fn junk_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        let Some(q) = self.marks.junk_asked.first() else {
            return;
        };
        let text = format!(
            "{} was marked Junk by an older version of Pyreal. Keep it marked Junk?",
            q.name
        );
        if let Some(b) =
            crate::ui::pregame::dialog_box(p, ctx, "Junk", &text, &["Yes", "No"], true, 0)
        {
            self.marks.answer_junk(b == 0);
        }
    }

    /// What Add Junk does: every Junk item carried in the pack and side packs, and not yet on
    /// the sell list, goes on it unless [`kept_back`] says why not.
    #[must_use]
    pub fn junk_plan(&self, state: &GameState) -> JunkPlan {
        let listed = state
            .shop
            .as_ref()
            .map(|s| s.sell_list.iter().map(|r| r.item).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut plan = JunkPlan::default();
        for i in state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
            .filter(|i| self.marks.get(i) == Some(Mark::Junk) && !listed.contains(&i.id))
        {
            match kept_back(i) {
                Some(why) => plan.kept.push((i.id, i.name.clone(), why)),
                None => plan.listed.push(UiRequest::VendorAddToSell { item: i.id }),
            }
        }
        plan
    }

    /// Ask the game to appraise the next Junk item not yet appraised, one every [`JUNK_ASK_GAP`],
    /// so Add Junk can check what only an appraisal says.
    pub fn ask_junk_appraisals(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if now - self.junk_asked_at < JUNK_ASK_GAP {
            return;
        }
        let marks = &self.marks;
        let book = &mut self.appraisals;
        let next = state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
            .filter(|i| !i.safety.appraised && marks.get(i) == Some(Mark::Junk))
            .find(|i| book.want(i, None, now));
        if let Some(i) = next {
            self.junk_asked_at = now;
            out.requests.push(UiRequest::Appraise(i.id));
        }
    }

    /// The requests that put every Junk item carried, and not yet on the sell list, on it, less
    /// those kept back.
    #[must_use]
    pub fn add_junk(&self, state: &GameState) -> Vec<UiRequest> {
        self.junk_plan(state).listed
    }
}

/// What a Keep or Junk button's tooltip lists under its first line: what it marks, what another
/// press does, its key when it has one (`key`), and what the mark changes.
#[must_use]
pub fn mark_tip(mark: Mark, key: Option<&str>) -> Vec<String> {
    let name = mark.name();
    let mut entries = vec![
        "Marks the selected item, or every item in a group you picked.".to_owned(),
        format!("Pressing it again takes the {name} mark off."),
    ];
    if let Some(key) = key {
        entries.push(format!("{key} does the same."));
    }
    entries.extend(
        match mark {
            Mark::Keep => &[
                "A Keep item shows a green check on its tile.",
                "Pyreal asks before a Keep item is sold, salvaged, traded, given or dropped, and \
                 before a pack holding one is.",
                "Giving or dropping a group leaves its Keep items out.",
            ][..],
            Mark::Junk => &[
                "A Junk item shows a red trash can on its tile.",
                "In a shop, Add Junk puts every Junk item you carry on the sell list. It leaves \
                 out items that should not be sold, such as worn, rare, attuned or tinkered ones.",
                "Tidy Pack puts Junk items together at the end of the pack.",
            ][..],
        }
        .iter()
        .map(|e| (*e).to_owned()),
    );
    entries.push(format!(
        "Typing {} in the pack's search box finds them.",
        mark.word()
    ));
    entries
        .into_iter()
        .map(|e| format!("{}{e}", crate::ui::kit::TOOLTIP_BULLET))
        .collect()
}

/// A button over `r` with `mark`'s glyph on it. Whether it was pressed.
fn glyph_button(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: crate::draw::Rect,
    mark: Mark,
    enabled: bool,
    lit: bool,
) -> bool {
    let pressed = crate::ui::kit::button_lit(p, ctx, r, "", enabled, lit);
    let side = 14.0 * p.scale;
    let fade = p.fade;
    if !enabled {
        p.fade *= 0.4;
    }
    super::items::mark_glyph(
        p,
        crate::draw::Rect::new(
            r.x + (r.w - side) / 2.0,
            r.y + (r.h - side) / 2.0,
            side,
            side,
        ),
        mark,
    );
    p.fade = fade;
    pressed
}

impl Windows {
    /// The carried items the Keep and Junk buttons act on: the group, else the selection.
    #[must_use]
    pub fn mark_targets(&self, state: &GameState) -> Vec<Item> {
        let group = self.picked_items(state);
        if group.len() >= 2 {
            return group.into_iter().cloned().collect();
        }
        state
            .target
            .as_ref()
            .and_then(|t| carried(state).find(|i| i.id == t.id))
            .cloned()
            .into_iter()
            .collect()
    }

    /// Put `mark` on each of `items`, or take it off them all where each has it already.
    pub fn toggle_mark(&mut self, items: &[Item], mark: Mark) {
        let all = !items.is_empty() && items.iter().all(|i| self.marks.get(i) == Some(mark));
        self.marks.set_all(items, (!all).then_some(mark));
    }

    /// A Mark key: what the Keep and Junk buttons mark, the group or the selection, wherever the
    /// pointer rests. An item selected on the account's open mule is marked there; no other item
    /// not carried takes a mark.
    pub fn mark_key(&mut self, state: &GameState, mark: Mark) {
        if let Some(id) = state
            .target
            .as_ref()
            .and_then(|t| self.mule_row(state, t.id))
        {
            self.dreamweave.mule.toggle_mark(id, mark);
            return;
        }
        let items = self.mark_targets(state);
        self.toggle_mark(&items, mark);
    }

    /// `id` when it is an item of the account's own mule, open now, that can take a mark.
    fn mule_row(&self, state: &GameState, id: ObjectId) -> Option<u32> {
        let dw = &self.dreamweave;
        (self.on_dreamweave && super::dreamweave::account_storage(dw, state).is_some())
            .then(|| dw.mule.stored(id.0))?
            .filter(|it| it.wcid != 0 && !it.name.is_empty())
            .map(|it| it.id)
    }

    /// The mule's item the Shop window's Keep and Junk mark: the one selected, on the stock or
    /// on the shopping list, else the row last chosen.
    fn mule_target(&self, state: &GameState) -> Option<u32> {
        let selected = state.target.as_ref().map(|t| t.id);
        [selected, self.vendor_selected]
            .into_iter()
            .flatten()
            .find_map(|id| self.mule_row(state, id))
    }

    /// The Shop window's Keep or Junk button over `r`, for the mule's items.
    pub(super) fn mule_mark_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: crate::draw::Rect,
        mark: Mark,
    ) {
        let target = self.mule_target(state);
        let mule = &self.dreamweave.mule;
        let lit = target.is_some_and(|id| mule.marks.get(ObjectId(id)) == Some(mark));
        let item = target
            .and_then(|id| mule.stored(id))
            .map(|it| it.name.clone());
        if glyph_button(p, ctx, r, mark, target.is_some(), lit) {
            if let Some(id) = target {
                self.dreamweave.mule.toggle_mark(id, mark);
            }
        }
        if ctx.input.hover(&r) {
            let name = mark.name();
            let first = match item {
                None => format!("Select an item on your mule to mark it as {name}."),
                Some(item) if lit => format!("Takes the {name} mark off {item}."),
                Some(item) => format!("Marks {item} as {name}."),
            };
            let picture = match mark {
                Mark::Keep => "a green check",
                Mark::Junk => "a red trash can",
            };
            let key = crate::ui::hud::bound_key(state.key_bindings.as_ref(), mark.action());
            let entries = [
                (!lit).then(|| format!("Pressing it again takes the {name} mark off.")),
                key.map(|key| format!("{key} does the same.")),
                Some(format!("A {name} item shows {picture} on its picture.")),
                Some(format!(
                    "When you take the item from your mule, it is marked {name} in your pack."
                )),
            ];
            let mut lines = vec![first];
            lines.extend(
                entries
                    .into_iter()
                    .flatten()
                    .map(|e| format!("{}{e}", crate::ui::kit::TOOLTIP_BULLET)),
            );
            self.tip = Some((format!("Mark as {name}"), lines));
        }
    }

    /// A Keep or Junk button over `r`: lit while every item it acts on has the mark, and
    /// greyed with nothing carried selected.
    pub(super) fn mark_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: crate::draw::Rect,
        mark: Mark,
    ) {
        let items = self.mark_targets(state);
        let enabled = !items.is_empty();
        let lit = enabled && items.iter().all(|i| self.marks.get(i) == Some(mark));
        if glyph_button(p, ctx, r, mark, enabled, lit) {
            self.toggle_mark(&items, mark);
        }
        if ctx.input.hover(&r) {
            let name = mark.name();
            let what = match items.as_slice() {
                [] => String::new(),
                [one] => one.name.clone(),
                many => format!("the {} items in your group", many.len()),
            };
            let mut lines = vec![if !enabled {
                format!("Select an item you carry to mark it as {name}.")
            } else if lit {
                format!("Takes the {name} mark off {what}.")
            } else {
                format!("Marks {what} as {name}.")
            }];
            let key = crate::ui::hud::bound_key(state.key_bindings.as_ref(), mark.action());
            lines.extend(mark_tip(mark, key.as_deref()));
            self.tip = Some((format!("Mark as {name}"), lines));
        }
    }
}
