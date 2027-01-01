//! What this client knows about one world's portals and its characters' recalls: learned by using
//! them, published by the server, or seeded as hints, and never assumed permanent.
//!
//! A world's portals are not fixed: each server has its own, and they change over time. So the
//! store is kept per world (and by the client, per account), every edge says where it came from
//! and when it was last confirmed, and what the character sees overrides what it was told:
//!
//! | Source | Confidence | Replaced by |
//! |---|---|---|
//! | [`EdgeSource::Learned`]: the character used it and arrived | highest | a later use |
//! | [`EdgeSource::Published`]: the server's own table | middle | anything learned |
//! | [`EdgeSource::Hint`]: a seeded table for a known content version | lowest | anything else |
//!
//! A use that lands somewhere else updates the edge to where it landed; a use that is refused
//! retires it, with the reason, until a later use succeeds. Recalls are kept per character, and
//! only ever learned: where a recall sends a character is the server's business.
//!
//! The store is text, one record a line, so it diffs and survives being edited by hand; see
//! [`PortalStore::to_text`].

use std::collections::HashMap;
use std::fmt::Write as _;

use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use crate::hubs::Hub;
use crate::path::global_distance;
use crate::requirement::{self, PkStatus, Requirement};
use crate::traits::{self, Trait};

mod ties;
pub use ties::{portal_place, RecallPlace, RecallTie};

/// The store's format version, the first line's second field. Version 1 had no `requires` field;
/// a version 3 line's last field is the portal's body (the server's published table), read past;
/// version 4's is its traits ([`crate::traits`]).
pub const STORE_VERSION: u32 = 4;
/// The newest version this reader takes.
const READ_VERSION: u32 = 4;

/// Where an edge came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeSource {
    /// A seeded table for a known content version: least trusted.
    Hint,
    /// The server's own table.
    Published,
    /// The character used it and arrived: most trusted.
    Learned,
}

impl EdgeSource {
    /// The source as one word: `hint`, `published` or `learned`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Hint => "hint",
            Self::Published => "published",
            Self::Learned => "learned",
        }
    }

    pub(crate) fn parse(w: &str) -> Option<Self> {
        match w {
            "hint" => Some(Self::Hint),
            "published" => Some(Self::Published),
            "learned" => Some(Self::Learned),
            _ => None,
        }
    }

    /// How far a route trusts an edge from this source, 0 to 1.
    #[must_use]
    pub const fn confidence(self) -> f32 {
        match self {
            Self::Hint => 0.5,
            Self::Published => 0.9,
            Self::Learned => 1.0,
        }
    }
}

/// A portal as the character sees it standing in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct PortalSighting {
    /// The portal's weenie class, when known.
    pub wcid: Option<u32>,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub position: Position,
}

/// One portal: where it stands, where it sends, and what is known about it.
#[derive(Debug, Clone, PartialEq)]
pub struct PortalEdge {
    /// Where this knowledge came from.
    pub source: EdgeSource,
    /// The portal's weenie class, when known.
    pub wcid: Option<u32>,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub from: Position,
    /// Where it sends, when known.
    pub to: Option<Position>,
    /// When it was last confirmed, in seconds since 1970; `0` for never.
    pub verified: u64,
    /// Uses that arrived.
    pub uses: u32,
    /// Uses that were refused or landed elsewhere.
    pub failures: u32,
    /// The lowest and highest character level it admits, when known.
    pub levels: (Option<i32>, Option<i32>),
    /// Why it is not used, when it is retired: the last refusal.
    pub retired: Option<String>,
    /// What else it asks, of the character who uses it or of the world for it to stand there.
    pub requires: Vec<Requirement>,
    /// What it is beyond that: hidden, made by a spawner, among monsters.
    pub traits: Vec<Trait>,
}

impl PortalEdge {
    /// Whether `other` is the same portal: the same class (when both know it) standing within
    /// three metres.
    #[must_use]
    pub fn same_portal(&self, wcid: Option<u32>, at: &Position) -> bool {
        let class = match (self.wcid, wcid) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        class && global_distance(&self.from, at) < 3.0
    }

    /// Whether a character of `level` may use it, as far as is known.
    #[must_use]
    pub fn admits(&self, level: Option<i32>) -> bool {
        let Some(l) = level else { return true };
        self.levels.0.is_none_or(|min| l >= min) && self.levels.1.is_none_or(|max| l <= max)
    }

    /// Whether it lets in a character of player-killer status `pk`, as far as is known.
    #[must_use]
    pub fn admits_status(&self, pk: Option<PkStatus>) -> bool {
        pk.is_none_or(|k| !self.requires.iter().any(|r| r.refuses(k)))
    }

    /// Whether it admits nobody or may not be standing: `closed` or `temporary`.
    #[must_use]
    pub fn shut(&self) -> bool {
        self.requires
            .iter()
            .any(|r| matches!(r, Requirement::Closed | Requirement::Temporary))
    }

    /// Whether it stands past a locked door from where its dungeon is entered.
    #[must_use]
    pub fn past_lock(&self) -> bool {
        self.requires.contains(&Requirement::PastLock)
    }

    /// Whether a journey from landblock `start` to landblock `goal`, by a character of
    /// player-killer status `pk`, keeps off it unless nothing else leads on: it asks what the
    /// character may not meet ([`Requirement::avoided`]), is hidden, is made by a spawner (so may
    /// not be standing), or stands in or leads into a dungeon with monsters that is neither the
    /// start's nor the goal's.
    #[must_use]
    pub fn avoided(&self, start: u32, goal: u32, pk: Option<PkStatus>) -> bool {
        let elsewhere = |p: &Position| {
            let block = p.cell.0 >> 16;
            block != start && block != goal
        };
        self.requires.iter().any(|r| r.avoided(pk))
            || self.traits.iter().any(|t| match t {
                Trait::Hidden | Trait::Spawned => true,
                Trait::StandsAmongMonsters { .. } => elsewhere(&self.from),
                Trait::LeadsAmongMonsters { .. } => self.to.as_ref().is_some_and(elsewhere),
                Trait::NoRecall
                | Trait::Sender
                | Trait::StandsInCopy(_)
                | Trait::LeadsToCopy(_)
                | Trait::Other(_) => false,
            })
    }

    /// Whether it is a person, or a thing used like one, that sends the character on when talked
    /// to ([`Trait::Sender`]).
    #[must_use]
    pub fn is_sender(&self) -> bool {
        self.traits.contains(&Trait::Sender)
    }

    /// The copies of the world it stands in and leads to; `0` for the ordinary one.
    #[must_use]
    pub fn copies(&self) -> (u32, u32) {
        let of = |f: fn(&Trait) -> Option<u32>| self.traits.iter().find_map(f).unwrap_or(0);
        (
            of(|t| match t {
                Trait::StandsInCopy(c) => Some(*c),
                _ => None,
            }),
            of(|t| match t {
                Trait::LeadsToCopy(c) => Some(*c),
                _ => None,
            }),
        )
    }
}

/// A recall: a spell (cast, or cast by an item), or one every character has by command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Recall {
    /// A recall spell; an item that casts it recalls to the same place.
    Spell(u32),
    /// The command that sends a character to the lifestone it last used.
    Lifestone,
    /// The command that sends a character to the marketplace.
    Marketplace,
    /// `DreamWeave`'s gem to the allegiance's mansion or villa.
    Mansion,
    /// `DreamWeave`'s way to one of its hubs, by gem or command.
    Hub(Hub),
}

impl Recall {
    /// The recall as one store field: `spell <id>`, `lifestone`, `marketplace`, `mansion` or `hub <name>`.
    #[must_use]
    pub fn word(self) -> String {
        match self {
            Self::Spell(s) => format!("spell {s}"),
            Self::Lifestone => String::from("lifestone"),
            Self::Marketplace => String::from("marketplace"),
            Self::Mansion => String::from("mansion"),
            Self::Hub(h) => format!("hub {}", h.word()),
        }
    }

    /// The line that recalls so, for one with a command.
    #[must_use]
    pub const fn command(self) -> Option<&'static str> {
        match self {
            Self::Lifestone => Some("/lifestone"),
            Self::Marketplace => Some("/marketplace"),
            Self::Hub(Hub::TownNetwork) => Some("/tn"),
            Self::Hub(Hub::DriftNetwork) => Some("/dn"),
            Self::Spell(_) | Self::Mansion | Self::Hub(Hub::AbandonedMines | Hub::Plateau) => None,
        }
    }

    /// The recall the typed `line` is the command of.
    #[must_use]
    pub fn of_command(line: &str) -> Option<Self> {
        let line = line.trim();
        let word = line.strip_prefix(['/', '@'])?;
        [
            Self::Lifestone,
            Self::Marketplace,
            Self::Hub(Hub::TownNetwork),
            Self::Hub(Hub::DriftNetwork),
        ]
        .into_iter()
        .find(|r| {
            r.command()
                .is_some_and(|c| c[1..].eq_ignore_ascii_case(word))
        })
    }

    /// Read [`Self::word`].
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "lifestone" => Some(Self::Lifestone),
            "marketplace" => Some(Self::Marketplace),
            "mansion" => Some(Self::Mansion),
            _ => match s.strip_prefix("hub ") {
                Some(h) => Hub::parse(h).map(Self::Hub),
                None => s.strip_prefix("spell ")?.parse().ok().map(Self::Spell),
            },
        }
    }
}

/// Where a character's recall sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct RecallEdge {
    /// The character.
    pub character: String,
    /// The recall.
    pub recall: Recall,
    /// Where it sent the character, the last time.
    pub to: Position,
    /// Which copy of the world that is in; `0` for the ordinary one ([`Trait::StandsInCopy`]).
    pub copy: u32,
    /// When, in seconds since 1970.
    pub verified: u64,
    /// Times it was used.
    pub uses: u32,
}

/// Why a store could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The first line is not this format.
    #[error("not a navigation store")]
    NotAStore,
    /// A later format version.
    #[error("store version {0} is newer than this client's {READ_VERSION}")]
    Version(u32),
    /// A line that does not read.
    #[error("line {0}: {1}")]
    Line(usize, String),
}

/// One world's portal and recall knowledge.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PortalStore {
    /// The world this knowledge is about: the server's own identity, never mixed with another's.
    pub world: String,
    portals: Vec<PortalEdge>,
    recalls: Vec<RecallEdge>,
    /// What set each recall last.
    ties: Vec<RecallTie>,
    /// Counts the changes, so a reader can tell when to read again.
    revision: Revision,
}

/// A store's count of changes: never part of what the store holds, so two stores of the same
/// edges are equal whatever their histories.
#[derive(Debug, Clone, Copy, Default)]
struct Revision(u64);

impl PartialEq for Revision {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A position as one field: `0xCELLID x y z`.
pub(crate) fn write_position(p: &Position) -> String {
    let o = p.frame.origin;
    format!("0x{:08X} {:.3} {:.3} {:.3}", p.cell.0, o.x, o.y, o.z)
}

/// [`write_position`], then the rotation (`w x y z`) when it is not the identity.
pub(crate) fn write_position_facing(p: &Position) -> String {
    let mut out = write_position(p);
    let q = p.frame.rotation;
    if q != Quat::IDENTITY {
        let _ = write!(out, " {:.6} {:.6} {:.6} {:.6}", q.w, q.x, q.y, q.z);
    }
    out
}

/// A position written by [`write_position`] or [`write_position_facing`]; without all four of a
/// rotation's numbers it is unrotated.
pub(crate) fn read_position(s: &str) -> Option<Position> {
    let mut w = s.split(' ');
    let cell = u32::from_str_radix(w.next()?.trim_start_matches("0x"), 16).ok()?;
    let x = w.next()?.parse().ok()?;
    let y = w.next()?.parse().ok()?;
    let z = w.next()?.parse().ok()?;
    let q: Vec<f32> = w.filter_map(|v| v.parse().ok()).collect();
    let rotation = match q[..] {
        [qw, qx, qy, qz] => Quat::new(qw, qx, qy, qz),
        _ => Quat::IDENTITY,
    };
    Some(Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x, y, z), rotation),
    ))
}

/// A free-text field with its tabs and line breaks escaped.
pub(crate) fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

pub(crate) fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| String::from("-"), |v| v.to_string())
}

pub(crate) fn read_opt<T: std::str::FromStr>(s: &str) -> Result<Option<T>, ()> {
    if s == "-" {
        Ok(None)
    } else {
        s.parse().map(Some).map_err(|_| ())
    }
}

impl PortalStore {
    /// An empty store for `world`.
    #[must_use]
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
            portals: Vec::new(),
            recalls: Vec::new(),
            ties: Vec::new(),
            revision: Revision::default(),
        }
    }

    /// Counts the changes: a reader that kept what it read at one revision reads again at another.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision.0
    }

    /// Every portal edge, every source, retired ones included.
    #[must_use]
    pub fn portals(&self) -> &[PortalEdge] {
        &self.portals
    }

    /// Every recall edge.
    #[must_use]
    pub fn recalls(&self) -> &[RecallEdge] {
        &self.recalls
    }

    /// The store less the edges of one source: what to keep for a world when that source's
    /// table is kept apart (hints, taken in afresh from their own file each time).
    #[must_use]
    pub fn without(&self, source: EdgeSource) -> Self {
        Self {
            world: self.world.clone(),
            portals: self
                .portals
                .iter()
                .filter(|e| e.source != source)
                .cloned()
                .collect(),
            recalls: self.recalls.clone(),
            ties: self.ties.clone(),
            revision: self.revision,
        }
    }

    /// Keep only the edges `keep` says to.
    pub fn retain(&mut self, keep: impl Fn(&PortalEdge) -> bool) {
        self.revision.0 += 1;
        self.portals.retain(|e| keep(e));
    }

    fn find_mut(
        &mut self,
        source: EdgeSource,
        wcid: Option<u32>,
        at: &Position,
    ) -> Option<&mut PortalEdge> {
        self.portals
            .iter_mut()
            .find(|e| e.source == source && e.same_portal(wcid, at))
    }

    /// The character used `portal` at `now` and arrived at `arrival`: the learned edge is
    /// confirmed, or corrected to where it really sends, or made.
    pub fn learn_use(&mut self, portal: &PortalSighting, arrival: &Position, now: u64) {
        self.revision.0 += 1;
        // A use that succeeds lifts a refusal from every edge of the portal, not only the learned.
        for e in &mut self.portals {
            if e.same_portal(portal.wcid, &portal.position) {
                e.retired = None;
            }
        }
        if let Some(e) = self.find_mut(EdgeSource::Learned, portal.wcid, &portal.position) {
            let moved = e.to.is_none_or(|t| global_distance(&t, arrival) > 10.0);
            if moved {
                e.failures += u32::from(e.to.is_some());
                e.to = Some(*arrival);
            }
            e.uses += 1;
            e.verified = now;
            e.name.clone_from(&portal.name);
            return;
        }
        self.portals.push(PortalEdge {
            source: EdgeSource::Learned,
            wcid: portal.wcid,
            name: portal.name.clone(),
            from: portal.position,
            to: Some(*arrival),
            verified: now,
            uses: 1,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        });
        self.fill_known(&[]);
    }

    /// The learned edge of `portal` stands in and leads to these copies of the world.
    pub fn set_copies(&mut self, portal: &PortalSighting, stands: u32, leads: u32) {
        let Some(e) = self.find_mut(EdgeSource::Learned, portal.wcid, &portal.position) else {
            return;
        };
        if e.copies() == (stands, leads) {
            return;
        }
        e.traits
            .retain(|t| !matches!(t, Trait::StandsInCopy(_) | Trait::LeadsToCopy(_)));
        if stands != 0 {
            e.traits.push(Trait::StandsInCopy(stands));
        }
        if leads != 0 {
            e.traits.push(Trait::LeadsToCopy(leads));
        }
        self.revision.0 += 1;
    }

    /// `character`'s `recall` lands in this copy of the world.
    pub fn set_recall_copy(&mut self, character: &str, recall: Recall, copy: u32) {
        let known = |r: &&mut RecallEdge| r.character == character && r.recall == recall;
        if let Some(r) = self.recalls.iter_mut().find(known) {
            if r.copy != copy {
                r.copy = copy;
                self.revision.0 += 1;
            }
        }
    }

    /// The character used `portal` at `now` and it refused (`reason`): every edge for that
    /// portal is retired until a use succeeds, so routes stop counting on it.
    pub fn learn_refusal(&mut self, portal: &PortalSighting, reason: &str, now: u64) {
        self.revision.0 += 1;
        let mut learned = false;
        for e in &mut self.portals {
            if e.same_portal(portal.wcid, &portal.position) {
                e.failures += 1;
                e.retired = Some(reason.to_owned());
                e.verified = now;
                learned |= e.source == EdgeSource::Learned;
            }
        }
        // The refusal is the character's own knowledge, kept even where only a hint or the
        // server's table spoke of the portal before.
        if !learned {
            self.portals.push(PortalEdge {
                source: EdgeSource::Learned,
                wcid: portal.wcid,
                name: portal.name.clone(),
                from: portal.position,
                to: None,
                verified: now,
                uses: 0,
                failures: 1,
                levels: (None, None),
                retired: Some(reason.to_owned()),
                requires: Vec::new(),
                traits: Vec::new(),
            });
            self.fill_known(&[]);
        }
    }

    /// Fill in what each edge does not say, from `reference` (the world's portal list) and the
    /// store's own edges: a learned edge's levels and requirements from another edge of the same
    /// portal; whether it is hidden, spawned, a sender or not recalled to likewise; and whether it
    /// stands in or leads into a dungeon with monsters, from the dungeons any edge says have them.
    pub fn fill_known(&mut self, reference: &[PortalEdge]) {
        self.revision.0 += 1;
        let others: Vec<PortalEdge> = reference.iter().chain(&self.portals).cloned().collect();
        let mut by_class: HashMap<u32, Vec<usize>> = HashMap::new();
        // The dungeons with monsters, by landblock: their creatures' lowest and highest levels.
        let mut dungeons: HashMap<u32, (i32, i32)> = HashMap::new();
        for (i, e) in others.iter().enumerate() {
            if let Some(w) = e.wcid {
                by_class.entry(w).or_default().push(i);
            }
            for t in &e.traits {
                let (at, levels) = match t {
                    Trait::StandsAmongMonsters { low, high } => (Some(e.from), (*low, *high)),
                    Trait::LeadsAmongMonsters { low, high } => (e.to, (*low, *high)),
                    _ => continue,
                };
                if let Some(at) = at {
                    dungeons.insert(at.cell.0 >> 16, levels);
                }
            }
        }
        let monsters = |at: &Position| {
            (at.cell.0 & 0xFFFF >= 0x0100)
                .then(|| dungeons.get(&(at.cell.0 >> 16)).copied())
                .flatten()
        };
        for e in &mut self.portals {
            let same = e
                .wcid
                .and_then(|w| by_class.get(&w))
                .map_or(&[][..], Vec::as_slice);
            let other = same
                .iter()
                .map(|&i| &others[i])
                .filter(|o| o.source != e.source && o.same_portal(e.wcid, &e.from))
                .max_by_key(|o| o.source);
            if let Some(o) = other {
                if e.source == EdgeSource::Learned
                    && e.requires.is_empty()
                    && e.levels == (None, None)
                {
                    e.requires.clone_from(&o.requires);
                    e.levels = o.levels;
                }
                for t in [
                    Trait::Hidden,
                    Trait::Spawned,
                    Trait::NoRecall,
                    Trait::Sender,
                ] {
                    if o.traits.contains(&t) && !e.traits.contains(&t) {
                        e.traits.push(t);
                    }
                }
            }
            let stands = e
                .traits
                .iter()
                .any(|t| matches!(t, Trait::StandsAmongMonsters { .. }));
            let leads = e
                .traits
                .iter()
                .any(|t| matches!(t, Trait::LeadsAmongMonsters { .. }));
            if let Some((low, high)) = monsters(&e.from).filter(|_| !stands) {
                e.traits.push(Trait::StandsAmongMonsters { low, high });
            }
            if let Some((low, high)) = e.to.as_ref().and_then(monsters).filter(|_| !leads) {
                e.traits.push(Trait::LeadsAmongMonsters { low, high });
            }
        }
    }

    /// Take in `other`, another copy of this world's store (as another client saved it), so this
    /// one holds what both know. An edge or recall only `other` knows is added; of one both know,
    /// the one learned last is kept (its `verified`), this store's on a tie.
    pub fn take_in(&mut self, other: &Self) {
        self.revision.0 += 1;
        for e in &other.portals {
            match self.find_mut(e.source, e.wcid, &e.from) {
                Some(o) if e.verified > o.verified => *o = e.clone(),
                Some(_) => {}
                None => self.portals.push(e.clone()),
            }
        }
        for r in &other.recalls {
            match self
                .recalls
                .iter_mut()
                .find(|o| o.character == r.character && o.recall == r.recall)
            {
                Some(o) if r.verified > o.verified => *o = r.clone(),
                Some(_) => {}
                None => self.recalls.push(r.clone()),
            }
        }
        self.take_in_ties(other);
    }

    /// Take in published or seeded edges. An edge replaces one of the same source for the same
    /// portal; it never replaces a more trusted one, which stays beside it and wins at routing.
    pub fn merge(&mut self, edges: impl IntoIterator<Item = PortalEdge>) {
        self.revision.0 += 1;
        for e in edges {
            if let Some(old) = self.find_mut(e.source, e.wcid, &e.from) {
                *old = e;
            } else {
                self.portals.push(e);
            }
        }
    }

    /// The edges a route may use: per portal the most trusted edge that knows a destination,
    /// unless that portal is retired by any of its edges, or does not admit `level`.
    #[must_use]
    pub fn routable(&self, level: Option<i32>) -> Vec<&PortalEdge> {
        self.routable_for(level, None)
    }

    /// [`Self::routable`] for a character of player-killer status `pk` too: a portal that turns
    /// that status away is left out.
    #[must_use]
    pub fn routable_for(&self, level: Option<i32>, pk: Option<PkStatus>) -> Vec<&PortalEdge> {
        let mut out: Vec<&PortalEdge> = Vec::new();
        for e in &self.portals {
            let same: Vec<&PortalEdge> = self
                .portals
                .iter()
                .filter(|o| o.same_portal(e.wcid, &e.from))
                .collect();
            if same.iter().any(|o| o.retired.is_some()) {
                continue;
            }
            let Some(best) = same
                .iter()
                .filter(|o| o.to.is_some())
                .max_by_key(|o| (o.source, o.verified))
            else {
                continue;
            };
            if !std::ptr::eq(*best, e)
                || !best.admits(level)
                || !best.admits_status(pk)
                || best.shut()
            {
                continue;
            }
            out.push(e);
        }
        out
    }

    /// Where `character`'s `recall` sent it last.
    #[must_use]
    pub fn recall_destination(&self, character: &str, recall: Recall) -> Option<Position> {
        self.recall_landing(character, recall).map(|(to, _)| to)
    }

    /// Where `character`'s `recall` sent it last, and in which copy of the world.
    #[must_use]
    pub fn recall_landing(&self, character: &str, recall: Recall) -> Option<(Position, u32)> {
        self.recalls
            .iter()
            .find(|r| r.character == character && r.recall == recall)
            .map(|r| (r.to, r.copy))
    }

    /// The store as text:
    ///
    /// ```text
    /// dereth-navigation-store<TAB>4
    /// world<TAB><identity>
    /// portal<TAB>source<TAB>wcid<TAB>name<TAB>from<TAB>to<TAB>verified<TAB>uses<TAB>failures<TAB>min<TAB>max<TAB>retired<TAB>requires<TAB>traits
    /// recall<TAB>character<TAB>recall<TAB>to<TAB>verified<TAB>uses
    /// #recall<TAB>character<TAB>recall<TAB>to<TAB>verified<TAB>uses<TAB>copy
    /// #tie<TAB>character<TAB>recall<TAB>portal<TAB>since
    /// ```
    ///
    /// A `#` line is a comment to a client from before ties, which reads the rest. A `#recall` is
    /// to a hub, or lands in another copy of the world.
    ///
    /// A position is `0xCELLID x y z`; an absent value is `-`; names and reasons have their tabs,
    /// line breaks and backslashes escaped.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "dereth-navigation-store\t{STORE_VERSION}\nworld\t{}\n",
            escape(&self.world)
        );
        for e in &self.portals {
            let _ = writeln!(
                out,
                "portal\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                e.source.word(),
                opt(e.wcid),
                escape(&e.name),
                write_position(&e.from),
                e.to.as_ref()
                    .map_or_else(|| String::from("-"), write_position),
                e.verified,
                e.uses,
                e.failures,
                opt(e.levels.0),
                opt(e.levels.1),
                e.retired
                    .as_deref()
                    .map_or_else(|| String::from("-"), escape),
                escape(&requirement::write_field(&e.requires)),
                traits::write_field(&e.traits),
            );
        }
        for r in &self.recalls {
            if r.copy != 0 || matches!(r.recall, Recall::Hub(_)) {
                let _ = writeln!(
                    out,
                    "#recall\t{}\t{}\t{}\t{}\t{}\t{}",
                    escape(&r.character),
                    r.recall.word(),
                    write_position(&r.to),
                    r.verified,
                    r.uses,
                    r.copy
                );
                continue;
            }
            let _ = writeln!(
                out,
                "recall\t{}\t{}\t{}\t{}\t{}",
                escape(&r.character),
                r.recall.word(),
                write_position(&r.to),
                r.verified,
                r.uses
            );
        }
        for t in &self.ties {
            let _ = writeln!(
                out,
                "#tie\t{}\t{}\t{}\t{}",
                escape(&t.character),
                t.recall.word(),
                t.portal
                    .as_deref()
                    .map_or_else(|| String::from("-"), escape),
                t.since
            );
        }
        out
    }

    /// Read a store written by [`Self::to_text`].
    ///
    /// # Errors
    /// [`StoreError`] for text that is not a store, a newer version, or a line that does not read.
    pub fn from_text(text: &str) -> Result<Self, StoreError> {
        let mut lines = text.lines().enumerate();
        let (_, first) = lines.next().ok_or(StoreError::NotAStore)?;
        let mut head = first.split('\t');
        if head.next() != Some("dereth-navigation-store") {
            return Err(StoreError::NotAStore);
        }
        let version: u32 = head
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or(StoreError::NotAStore)?;
        if version > READ_VERSION {
            return Err(StoreError::Version(version));
        }
        let mut store = Self::default();
        for (n, line) in lines {
            if let Some(tie) = line.strip_prefix("#tie\t").and_then(read_tie) {
                store.ties.push(tie);
                continue;
            }
            if let Some(recall) = line.strip_prefix("#recall\t").and_then(read_recall) {
                store.recalls.push(recall);
                continue;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            let bad = |what: &str| StoreError::Line(n + 1, what.to_owned());
            match f.first().copied() {
                Some("world") => {
                    store.world = unescape(f.get(1).copied().unwrap_or(""));
                }
                Some("portal")
                    if f.len() == 12
                        || (version >= 2 && f.len() == 13)
                        || (version >= 3 && f.len() == 14) =>
                {
                    let e = PortalEdge {
                        source: EdgeSource::parse(f[1]).ok_or_else(|| bad("source"))?,
                        wcid: read_opt(f[2]).map_err(|()| bad("wcid"))?,
                        name: unescape(f[3]),
                        from: read_position(f[4]).ok_or_else(|| bad("from"))?,
                        to: if f[5] == "-" {
                            None
                        } else {
                            Some(read_position(f[5]).ok_or_else(|| bad("to"))?)
                        },
                        verified: f[6].parse().map_err(|_| bad("verified"))?,
                        uses: f[7].parse().map_err(|_| bad("uses"))?,
                        failures: f[8].parse().map_err(|_| bad("failures"))?,
                        levels: (
                            read_opt(f[9]).map_err(|()| bad("min level"))?,
                            read_opt(f[10]).map_err(|()| bad("max level"))?,
                        ),
                        retired: (f[11] != "-").then(|| unescape(f[11])),
                        requires: f
                            .get(12)
                            .map(|r| requirement::read_field(&unescape(r)))
                            .unwrap_or_default(),
                        // Version 3's last field is the portal's body.
                        traits: f
                            .get(13)
                            .filter(|_| version >= 4)
                            .map(|t| traits::read_field(t))
                            .unwrap_or_default(),
                    };
                    store.portals.push(e);
                }
                Some("recall") if f.len() == 6 => {
                    store.recalls.push(RecallEdge {
                        character: unescape(f[1]),
                        recall: Recall::parse(f[2]).ok_or_else(|| bad("recall"))?,
                        to: read_position(f[3]).ok_or_else(|| bad("to"))?,
                        verified: f[4].parse().map_err(|_| bad("verified"))?,
                        uses: f[5].parse().map_err(|_| bad("uses"))?,
                        copy: 0,
                    });
                }
                _ => return Err(bad("unknown record")),
            }
        }
        // A client from before ties may have kept a landing its tie was moved from.
        store.drop_doubted();
        Ok(store)
    }
}

/// A `#tie` line's fields after the first; `None` for one that does not read.
fn read_tie(line: &str) -> Option<RecallTie> {
    let f: Vec<&str> = line.split('\t').collect();
    let [character, recall, portal, since] = f[..] else {
        return None;
    };
    Some(RecallTie {
        character: unescape(character),
        recall: Recall::parse(recall)?,
        portal: (portal != "-").then(|| unescape(portal)),
        since: since.parse().ok()?,
    })
}

/// A `#recall` line's fields after the first; `None` for one that does not read.
fn read_recall(line: &str) -> Option<RecallEdge> {
    let f: Vec<&str> = line.split('\t').collect();
    let [character, recall, to, verified, uses, copy] = f[..] else {
        return None;
    };
    Some(RecallEdge {
        character: unescape(character),
        recall: Recall::parse(recall)?,
        to: read_position(to)?,
        copy: copy.parse().ok()?,
        verified: verified.parse().ok()?,
        uses: uses.parse().ok()?,
    })
}

/// What the frames after a portal or recall is used show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TeleportOutcome {
    /// Nothing yet.
    Waiting,
    /// The body is out of portal space, here, far from where it was used.
    Landed(Position),
    /// The wait ran out with the body where it was: the use was refused.
    Refused,
}

/// Watches the frames after a portal or recall is used, for where it landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeleportWatch {
    /// Where the body stood when it used it.
    pub before: Position,
    /// When it was used, in seconds.
    pub since: f64,
    /// How long to wait before taking it for refused.
    pub wait: f64,
}

impl TeleportWatch {
    /// How far the body must have moved, in metres, for a teleport to have taken it.
    pub const MOVED: f32 = 15.0;

    /// The outcome given the body at `at` at `now`, and whether it is out of portal space
    /// (`idle`). The new position arrives before portal space ends; only both together are a
    /// landing. A trip under way when the wait runs out is given longer.
    #[must_use]
    pub fn update(&self, at: &Position, idle: bool, now: f64) -> TeleportOutcome {
        let waited = now - self.since;
        if idle && global_distance(at, &self.before) > Self::MOVED {
            TeleportOutcome::Landed(*at)
        } else if (idle && waited > self.wait) || waited > 4.0 * self.wait {
            TeleportOutcome::Refused
        } else {
            TeleportOutcome::Waiting
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cell: u32, x: f32, y: f32) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, y, 10.0), Quat::IDENTITY),
        )
    }

    fn sighting(x: f32) -> PortalSighting {
        PortalSighting {
            wcid: Some(1234),
            name: String::from("Portal to Somewhere"),
            position: at(0xA9B4_0011, x, 20.0),
        }
    }

    #[test]
    fn a_store_takes_in_another_copy_keeping_what_was_learned_last() {
        let far = |x: f32| PortalSighting {
            wcid: Some(77),
            ..sighting(x)
        };
        let mut here = PortalStore::new("W");
        here.learn_use(&sighting(10.0), &at(0x0106_0104, 8.0, -60.0), 100);
        here.learn_recall("+Here", Recall::Lifestone, &at(0xA9B4_0021, 1.0, 1.0), 100);
        let mut there = here.clone();
        // Each copy learns on its own: the other uses the first portal again later, and learns
        // another portal and another character's recall.
        there.learn_use(&sighting(10.0), &at(0x0106_0104, 9.0, -60.0), 300);
        there.learn_use(&far(50.0), &at(0x0107_0104, 8.0, -60.0), 300);
        there.learn_recall("+There", Recall::Lifestone, &at(0xA9B4_0022, 1.0, 1.0), 300);
        here.learn_refusal(&far(90.0), "Not now.", 200);
        here.take_in(&there);
        assert_eq!(here.portals().len(), 3, "{:?}", here.portals());
        assert_eq!(
            here.portals()[0].verified,
            300,
            "the later use of the same portal"
        );
        assert_eq!(here.recalls().len(), 2);
        // Taking in the same copy again changes nothing, and an older copy takes nothing back.
        let before = here.clone();
        here.take_in(&there);
        let mut older = PortalStore::new("W");
        older.learn_use(&sighting(10.0), &at(0x0106_0104, 7.0, -60.0), 50);
        here.take_in(&older);
        assert_eq!(here, before);
    }

    #[test]
    fn a_portal_used_is_learned_and_a_second_use_confirms_it() {
        let mut s = PortalStore::new("loopback");
        s.learn_use(&sighting(10.0), &at(0x0106_0104, 8.0, -60.0), 100);
        s.learn_use(&sighting(10.5), &at(0x0106_0104, 8.5, -60.0), 200);
        assert_eq!(
            s.portals().len(),
            1,
            "the same portal, seen half a metre apart"
        );
        let e = &s.portals()[0];
        assert_eq!((e.uses, e.failures, e.verified), (2, 0, 200));
        assert_eq!(s.routable(None).len(), 1);
    }

    #[test]
    fn a_refused_portal_routes_again_after_a_use_succeeds() {
        let mut s = PortalStore::new("loopback");
        let dest = at(0x0106_0104, 8.0, -60.0);
        s.merge([PortalEdge {
            source: EdgeSource::Published,
            wcid: Some(1234),
            name: String::from("Portal to Somewhere"),
            from: sighting(10.0).position,
            to: Some(dest),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        }]);
        s.learn_refusal(&sighting(10.0), "Busy", 100);
        assert!(s.routable(None).is_empty(), "premise: refused, retired");
        s.learn_use(&sighting(10.0), &dest, 200);
        assert_eq!(s.routable(None).len(), 1, "a use succeeded");
    }

    #[test]
    fn a_portal_that_lands_elsewhere_is_corrected_and_a_refused_one_retired() {
        let mut s = PortalStore::new("loopback");
        s.learn_use(&sighting(10.0), &at(0x0106_0104, 8.0, -60.0), 100);
        s.learn_use(&sighting(10.0), &at(0x8602_0100, 150.0, -230.0), 200);
        let e = &s.portals()[0];
        assert_eq!(e.to.map(|t| t.cell), Some(CellId(0x8602_0100)));
        assert_eq!(e.failures, 1);
        s.learn_refusal(&sighting(10.0), "You are not powerful enough", 300);
        assert!(
            s.routable(None).is_empty(),
            "a refused portal is not routed through"
        );
        s.learn_use(&sighting(10.0), &at(0x8602_0100, 150.0, -230.0), 400);
        assert_eq!(s.routable(None).len(), 1, "a later use brings it back");
    }

    /// A frame of a recorded run: seconds since the use, the body, and whether it is out of
    /// portal space.
    type Frame3 = (f64, Position, bool);

    /// Feed recorded frames to a watch and learn from its outcome as the follower does.
    fn replay(
        store: &mut PortalStore,
        portal: &PortalSighting,
        frames: &[Frame3],
    ) -> TeleportOutcome {
        let watch = TeleportWatch {
            before: frames[0].1,
            since: 0.0,
            wait: 15.0,
        };
        for (t, at, idle) in frames {
            match watch.update(at, *idle, *t) {
                TeleportOutcome::Waiting => {}
                TeleportOutcome::Landed(p) => {
                    store.learn_use(portal, &p, 1);
                    return TeleportOutcome::Landed(p);
                }
                TeleportOutcome::Refused => {
                    store.learn_refusal(portal, "no teleport", 1);
                    return TeleportOutcome::Refused;
                }
            }
        }
        TeleportOutcome::Waiting
    }

    #[test]
    fn a_recorded_portal_trip_is_learned_where_it_landed_and_a_recorded_refusal_retires_the_portal()
    {
        // The frames of a live run through Holtburg's Drudge Hideout portal: standing at it,
        // then in portal space, where the new position arrives before portal space ends, then
        // out of it in the dungeon.
        let at_portal = Position::new(
            CellId(0xA9B3_0002),
            Frame::new(Vec3::new(5.54, 29.59, 94.005), Quat::IDENTITY),
        );
        let landed = Position::new(
            CellId(0x019E_0114),
            Frame::new(Vec3::new(10.0, -40.0, 0.005), Quat::IDENTITY),
        );
        let portal = PortalSighting {
            wcid: Some(2068),
            name: String::from("Drudge Hideout"),
            position: at_portal,
        };
        let trip = [
            (0.0, at_portal, true),
            (0.5, at_portal, true),
            (1.2, at_portal, false),
            (3.9, landed, false),
            (4.4, landed, true),
        ];
        let mut store = PortalStore::new("loopback");
        assert_eq!(
            replay(&mut store, &portal, &trip),
            TeleportOutcome::Landed(landed)
        );
        let e = &store.routable(None)[0];
        assert_eq!(
            (e.source, e.to, e.uses),
            (EdgeSource::Learned, Some(landed), 1)
        );
        // A use the server refuses: the body never leaves.
        let refused = [
            (0.0, at_portal, true),
            (8.0, at_portal, true),
            (15.5, at_portal, true),
        ];
        assert_eq!(
            replay(&mut store, &portal, &refused),
            TeleportOutcome::Refused
        );
        assert!(store.routable(None).is_empty());
        // A trip still in portal space when the wait runs out is not taken for a refusal.
        let slow = [(0.0, at_portal, true), (16.0, at_portal, false)];
        assert_eq!(replay(&mut store, &portal, &slow), TeleportOutcome::Waiting);
    }

    #[test]
    fn a_refused_hint_is_remembered_apart_from_the_hints_it_contradicts() {
        let mut s = PortalStore::new("loopback");
        s.merge([PortalEdge {
            source: EdgeSource::Hint,
            wcid: Some(1234),
            name: String::from("Portal to Somewhere"),
            from: sighting(10.0).position,
            to: Some(at(0x0106_0104, 0.0, 0.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        }]);
        assert_eq!(s.routable(None).len(), 1);
        s.learn_refusal(&sighting(10.0), "You are not powerful enough", 300);
        // What is kept for the world leaves the hints out; read back with the hints taken in
        // again, the portal stays out of routes.
        let mut kept =
            PortalStore::from_text(&s.without(EdgeSource::Hint).to_text()).expect("reads back");
        assert_eq!(kept.portals().len(), 1);
        assert_eq!(kept.portals()[0].source, EdgeSource::Learned);
        kept.merge(
            s.portals()
                .iter()
                .filter(|e| e.source == EdgeSource::Hint)
                .map(|e| PortalEdge {
                    retired: None,
                    ..e.clone()
                }),
        );
        assert!(kept.routable(None).is_empty());
    }

    #[test]
    fn learned_knowledge_wins_over_published_and_hints_and_levels_are_respected() {
        let mut s = PortalStore::new("loopback");
        let hint = PortalEdge {
            source: EdgeSource::Hint,
            wcid: Some(1234),
            name: String::from("Portal to Somewhere"),
            from: at(0xA9B4_0011, 10.0, 20.0),
            to: Some(at(0x0106_0104, 0.0, 0.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (Some(10), None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        };
        s.merge([hint.clone()]);
        assert!(
            s.routable(Some(5)).is_empty(),
            "level 5 is below the hint's minimum"
        );
        assert_eq!(s.routable(Some(20))[0].source, EdgeSource::Hint);
        s.merge([PortalEdge {
            source: EdgeSource::Published,
            levels: (None, None),
            ..hint.clone()
        }]);
        assert_eq!(s.routable(Some(5))[0].source, EdgeSource::Published);
        s.learn_use(&sighting(10.0), &at(0x0106_0104, 8.0, -60.0), 100);
        let best = s.routable(Some(5));
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].source, EdgeSource::Learned);
        assert_eq!(s.portals().len(), 3, "the others are kept beside it");
    }

    #[test]
    fn the_store_reads_back_what_it_writes() {
        let mut s = PortalStore::new("loopback\tworld");
        s.learn_use(&sighting(10.0), &at(0x0106_0104, 8.0, -60.0), 100);
        s.learn_refusal(
            &PortalSighting {
                wcid: None,
                name: String::from("Odd\\name"),
                position: at(0xA9B3_0001, 1.0, 1.0),
            },
            "level\trange",
            5,
        );
        s.learn_recall(
            "+Navtwo",
            Recall::Spell(1635),
            &at(0xA9B4_0021, 50.0, 50.0),
            300,
        );
        let text = s.to_text();
        assert!(text.starts_with("dereth-navigation-store\t4\n"), "{text}");
        assert_eq!(PortalStore::from_text(&text), Ok(s));
        assert_eq!(
            PortalStore::from_text("dereth-navigation-store\t9\n"),
            Err(StoreError::Version(9))
        );
        assert_eq!(PortalStore::from_text("hello"), Err(StoreError::NotAStore));
    }

    #[test]
    fn the_servers_version_3_table_reads_its_requirements_and_a_closed_portal_does_not_route() {
        let line = |name: &str, x: f32, requires: &str| {
            format!(
                "portal\tpublished\t1234\t{name}\t{}\t{}\t0\t0\t0\t-\t-\t-\t{requires}\t0x020001B3 1\n",
                write_position(&at(0xA9B4_0011, x, 20.0)),
                write_position(&at(0x0106_0104, 8.0, -60.0)),
            )
        };
        let text = format!(
            "dereth-navigation-store\t3\nworld\tServer\n{}{}",
            line("Open", 10.0, "-"),
            line("Shut", 40.0, "closed;quest Gharu'n"),
        );
        let s = PortalStore::from_text(&text).expect("a version 3 table reads");
        assert_eq!(s.portals.len(), 2);
        assert_eq!(
            s.portals[1].requires,
            vec![Requirement::Closed, Requirement::Quest("Gharu'n".into())]
        );
        let routes: Vec<&str> = s
            .routable(Some(50))
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(routes, ["Open"]);
        assert!(
            s.portals.iter().all(|e| e.traits.is_empty()),
            "a body is no trait"
        );
        assert_eq!(PortalStore::from_text(&s.to_text()), Ok(s));
        assert_eq!(
            PortalStore::from_text("dereth-navigation-store\t5\n"),
            Err(StoreError::Version(5))
        );
    }

    /// A portal the character learns is told what it asks and is by the list's edge for it, and
    /// one into a dungeon the list says holds monsters is said to lead among them.
    #[test]
    fn a_learned_portal_takes_what_the_list_says_of_it() {
        let list = PortalEdge {
            source: EdgeSource::Hint,
            wcid: Some(7),
            name: "Into the Warren".into(),
            from: at(0xA9B4_0011, 50.0, 20.0),
            to: Some(at(0x0106_0104, 8.0, -60.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (Some(20), None),
            retired: None,
            requires: vec![Requirement::Quest("Warren".into())],
            traits: vec![
                Trait::Hidden,
                Trait::LeadsAmongMonsters { low: 10, high: 30 },
            ],
        };
        let mut s = PortalStore::new("W");
        s.fill_known(std::slice::from_ref(&list));
        let warren = PortalSighting {
            wcid: Some(7),
            name: "Into the Warren".into(),
            position: list.from,
        };
        s.merge([list.clone()]);
        s.learn_use(&warren, &at(0x0106_0110, 20.0, -50.0), 100);
        let learned = s
            .portals()
            .iter()
            .find(|e| e.source == EdgeSource::Learned)
            .expect("learned");
        assert_eq!(learned.levels, (Some(20), None));
        assert_eq!(learned.requires, list.requires);
        assert_eq!(
            learned.traits,
            [
                Trait::Hidden,
                Trait::LeadsAmongMonsters { low: 10, high: 30 }
            ]
        );
        assert!(learned.avoided(0xA9B4, 0x0201, None));
        let text = s.to_text();
        assert_eq!(
            PortalStore::from_text(&text).expect("reads").portals(),
            s.portals()
        );
    }

    #[test]
    fn a_hub_s_landing_and_the_copies_of_the_world_read_back() {
        let drift = Recall::Hub(Hub::DriftNetwork);
        let mut s = PortalStore::new("w");
        s.learn_recall("me", drift, &at(0x0007_0145, 70.0, -85.0), 5);
        s.set_recall_copy("me", drift, 1);
        s.learn_recall("me", Recall::Lifestone, &at(0xA9B4_0021, 1.0, 1.0), 5);
        s.learn_use(&sighting(10.0), &at(0x0007_0145, 70.0, -85.0), 5);
        s.set_copies(&sighting(10.0), 0, 1);
        let text = s.to_text();
        // A client from before hubs passes the line over.
        assert!(text.lines().any(|l| l.starts_with("#recall\tme\thub")));
        let back = PortalStore::from_text(&text).expect("reads");
        assert_eq!(back.recall_landing("me", drift).map(|(_, c)| c), Some(1));
        assert_eq!(
            back.recall_landing("me", Recall::Lifestone).map(|(_, c)| c),
            Some(0)
        );
        assert_eq!(back.portals()[0].copies(), (0, 1));
        // The same landing keeps its copy; another place is in the ordinary world until told.
        let mut s = back;
        s.learn_recall("me", drift, &at(0x0007_0145, 71.0, -85.0), 6);
        assert_eq!(s.recall_landing("me", drift).map(|(_, c)| c), Some(1));
        s.learn_recall("me", drift, &at(0xA9B4_0021, 1.0, 1.0), 7);
        assert_eq!(s.recall_landing("me", drift).map(|(_, c)| c), Some(0));
    }
}
