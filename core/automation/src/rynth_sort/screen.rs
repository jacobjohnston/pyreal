//! What the RynthSort window shows, built from the sorter whole and never changed after: the packs
//! as last read, the rules as chips, what a sort would move now, what is left alone and why.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::controller::{capital, counted, items, no_fit_lines, Sorter, Status};
use super::data::SortSettings;
use super::edits::{Entry, Session, Toast};
use super::jobs::{job_on, JobAnswer, JobKind, JobPlan};
use super::kinds::{self, Class};
use super::layouts::{self, Layout, LAYOUTS};
use super::packs::{Packs, SortItem, MAIN_NAME};
use super::plan::{MoveKind, Options, PlanView, Scope, SortMove};
use super::preview::Preview;
use super::rules::{cmp_listed, holds, rule_for, same_text, SortRule};

/// The most Next moves and Left alone rows listed.
pub const MAX_ROWS: usize = 30;

/// The status pill's color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    /// Auto-sort is off.
    #[default]
    Off,
    Moving,
    /// Something waits: settling, paused, stuck, no rules.
    Waiting,
    Tidy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusLine {
    pub text: String,
    pub pill: &'static str,
    pub tone: Tone,
}

/// Where the rules send an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// No rule names it.
    Nowhere,
    /// A rule sends it to this side pack.
    Rule(usize),
    /// Its rule names a pack that is not carried.
    Missing,
    /// This side pack's job picks it.
    Job(usize),
}

/// One item in a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Tile {
    pub id: u32,
    pub name: Arc<str>,
    pub class: Class,
    pub stack: u32,
    /// The pack it is in; 0 is the main pack.
    pub pack: usize,
    pub goes: Goes,
    /// The rule entry or job it follows, as a chip says it.
    pub by: String,
    pub by_name: bool,
    /// Why it is left alone ("You selected it just now").
    pub held: Option<String>,
    /// A sort would move it to another pack now.
    pub outgoing: bool,
    /// It is being moved, or the sort running now is about to.
    pub moving: bool,
    /// New in the main pack and still settling.
    pub settling: bool,
}

/// One entry of a pack's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    /// The rule's [`SortRule::uid`]; 0 for a chip that is no rule's.
    pub rule: u32,
    pub entry: Entry,
    pub label: String,
    /// The rule is turned off.
    pub off: bool,
    /// Its pack takes these when another is full.
    pub overflow: bool,
    pub tip: String,
}

/// A side pack's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub kind: JobKind,
    pub mule: String,
    /// "Salvage", "Mule: Name".
    pub label: String,
    /// What it takes, or why it can't work now.
    pub line: String,
    pub problem: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackCard {
    /// From 1, the top pack first.
    pub number: usize,
    pub id: u32,
    pub name: String,
    /// The name, with its number when two packs share it.
    pub label: String,
    /// "Top of your pack column".
    pub place: String,
    pub capacity: usize,
    pub tiles: Vec<Tile>,
    /// Items a sort would bring, each with a line that says so.
    pub coming: Vec<(u32, String)>,
    pub chips: Vec<Chip>,
    pub warnings: Vec<String>,
    pub tip: String,
    pub job: Option<Job>,
    pub folded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MainCard {
    pub capacity: usize,
    pub tiles: Vec<Tile>,
    /// "Handy at the front: healing kits and food." while that is on.
    pub handy: String,
    pub folded: bool,
}

/// A row of Next moves, Left alone or the activity list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The item, or 0.
    pub item: u32,
    pub text: String,
    pub sub: String,
    /// Where it goes, or when it happened.
    pub right: String,
    pub tip: String,
}

/// A kind the picker offers, and the side pack that has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindChoice {
    pub class: Class,
    pub label: String,
    pub has: Has,
}

/// Which pack's rules have a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    NoPack,
    Pack(usize),
    /// A pack that is not carried.
    Missing,
}

/// A starter layout fitted to the packs carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutCard {
    pub layout: &'static Layout,
    /// "5 would move", "nothing to move".
    pub moves: String,
    /// Each side pack's name and the kinds it would get; none for a pack left free.
    pub packs: Vec<(String, Vec<Class>)>,
    /// What stays in the main pack.
    pub left: String,
    /// Said when the character has rules.
    pub replaces: &'static str,
}

/// The whole window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    /// What to say instead of the packs.
    pub not_ready: Option<&'static str>,
    pub character: String,
    pub server: String,
    pub status: StatusLine,
    pub settings: SortSettings,
    /// A sort is running.
    pub busy: bool,
    /// How many items Put back would move.
    pub put_back: usize,
    pub warnings: Vec<String>,
    /// For each full pack, the items that did not fit.
    pub no_fit: Vec<String>,
    /// The main pack's object id.
    pub main_id: u32,
    pub main: MainCard,
    pub packs: Vec<PackCard>,
    pub moves: Vec<Row>,
    pub moves_count: usize,
    pub moves_hint: &'static str,
    pub order_hint: String,
    pub held: Vec<Row>,
    pub feed: Vec<Row>,
    /// Entries of rules whose pack is not carried.
    pub orphans: Vec<Chip>,
    pub kinds: Vec<KindChoice>,
    /// Filled while the Layouts sheet is open.
    pub layouts: Vec<LayoutCard>,
    pub handy_chips: Vec<Chip>,
    pub toast: Option<Toast>,
    pub no_rules: bool,
}

/// What the window needs besides the sorter.
#[derive(Debug, Clone, Default)]
pub struct ScreenInputs<'a> {
    pub character: &'a str,
    pub server: &'a str,
    pub warnings: &'a [String],
    /// The Layouts sheet is open.
    pub layouts: bool,
}

/// What the player asks of the sorter from its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenAsk {
    Auto(bool),
    Sort(Scope),
    /// All of a kind to pack n, or only when the pack that has it is full.
    SendKind {
        pack: usize,
        class: Class,
        overflow: bool,
    },
    /// Items with this in their name to pack n, or only when the pack that has them is full.
    SendName {
        pack: usize,
        text: String,
        overflow: bool,
    },
    /// Items called what this one is to pack n.
    SendItem {
        pack: usize,
        item: u32,
    },
    /// This one item to pack n (0 is the main pack), with no rule.
    MoveOnce {
        pack: usize,
        item: u32,
    },
    /// The item selected in the game to pack n's rules.
    AddSelected(usize),
    SetJob {
        pack: usize,
        kind: Option<JobKind>,
        mule: String,
    },
    RemoveChip {
        rule: u32,
        entry: Entry,
    },
    TurnOn(u32),
    Hold(u32),
    /// Lets the item be sorted again, and says so when `say`.
    Release {
        item: u32,
        say: bool,
    },
    /// Uses a starter layout, by its name.
    UseLayout(&'static str),
    Undo,
    DismissToast,
    SettleSecs(u32),
    HoldMins(u32),
    GapMs(u32),
    SortInCombat(bool),
    OrderInPacks(bool),
    KindFirst(bool),
    HandyFront(bool),
    /// An entry added to, or taken off, the handy list.
    Handy {
        entry: Entry,
        add: bool,
    },
    Fold {
        /// The side pack's object id; 0 is the main pack.
        pack: u32,
        folded: bool,
    },
    FoldAll(bool),
    /// The Layouts sheet is open.
    WantLayouts(bool),
    /// The player drags an item, or let one go somewhere.
    Dragged(u32),
    Dropped(u32),
}

/// What a piece of text says about when: "just now", "3 min ago".
#[must_use]
pub fn ago(ms: i64) -> String {
    match ms / 60_000 {
        0 => "just now".to_owned(),
        n => format!("{n} min ago"),
    }
}

/// Why it is paused, as a player would say it.
#[must_use]
pub fn paused_words(why: &'static str) -> &'static str {
    match why {
        "portal space" => "in portal space",
        "looting" => "a corpse or chest is open",
        "vendor open" => "a vendor is open",
        "trading" => "a trade is open",
        "busy" => "you are casting or using something",
        _ => why,
    }
}

/// 1st, 2nd, 3rd, 4th, 11th, 21st.
#[must_use]
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// What Auto-sort's switch and the status line say when hovered.
pub const AUTO_TIP: &str = "On: RynthSort keeps your packs tidy by itself. New items go to their pack once they have sat in the main pack for the settle time, items in the wrong pack move to theirs, stacks are joined and items are put in order. It waits while you loot, trade, use a vendor or cast, and leaves items you used lately alone. Off: nothing moves unless you press Sort now.";

impl Screen {
    /// The window as the sorter stands; `None` for no character.
    #[must_use]
    pub fn build(c: &Sorter, session: &Session, input: &ScreenInputs<'_>) -> Self {
        let mut s = Self {
            character: input.character.to_owned(),
            server: input.server.to_owned(),
            settings: c.data.settings.clone(),
            toast: session.toast.clone(),
            ..Self::default()
        };
        if input.character.is_empty() {
            s.not_ready = Some("Log in to sort your packs.");
            return s;
        }
        let Some(packs) = c.packs.clone() else {
            s.not_ready = Some("Reading your packs...");
            return s;
        };
        let b = Builder::new(c, &packs);
        s.main_id = packs.main.id;
        s.busy = c.busy();
        s.put_back = c.put_back_count();
        s.no_rules = c.data.rules.is_empty();
        s.main = b.main();
        s.packs = b.side_packs(&mut s.orphans);
        b.rows(&mut s);
        s.kinds = b.kinds();
        s.status = b.status();
        s.warnings = input.warnings.to_vec();
        if c.planner.view.main_full {
            s.warnings.push("The main pack is full.".to_owned());
        }
        s.no_fit = no_fit_lines(&b.view().no_fit, &packs);
        s.handy_chips = handy_chips(&c.data.settings);
        if input.layouts {
            s.layouts = b.layouts();
        }
        s
    }

    /// Side pack `number`, from 1.
    #[must_use]
    pub fn pack(&self, number: usize) -> Option<&PackCard> {
        self.packs.get(number.checked_sub(1)?)
    }

    /// What a sentence calls pack `number`.
    #[must_use]
    pub fn pack_name(&self, number: usize) -> String {
        match self.pack(number) {
            _ if number == 0 => MAIN_NAME.to_owned(),
            Some(p) => p.label.clone(),
            None => format!("pack {number}"),
        }
    }

    /// Each tile, the main pack's first.
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.main
            .tiles
            .iter()
            .chain(self.packs.iter().flat_map(|p| &p.tiles))
    }

    #[must_use]
    pub fn tile(&self, id: u32) -> Option<&Tile> {
        self.tiles().find(|t| t.id == id)
    }

    /// Why the item is where it is: pieces of text, the ones that stand out marked.
    #[must_use]
    pub fn why(&self, t: &Tile) -> Vec<(String, bool)> {
        let plain = |s: &str| (s.to_owned(), false);
        let name = |n| (self.pack_name(n), true);
        let by = || (t.by.clone(), true);
        let later = |then: &str| {
            plain(if t.held.is_some() {
                ", once it's no longer left alone."
            } else {
                then
            })
        };
        match t.goes {
            Goes::Rule(n) if n == t.pack => vec![
                plain("In its pack: "),
                name(n),
                plain(", by the rule "),
                by(),
                plain("."),
            ],
            Goes::Rule(n) => vec![
                plain("Goes to "),
                name(n),
                plain(" by the rule "),
                by(),
                later("."),
            ],
            Goes::Job(n) if n == t.pack => vec![
                plain("In its pack: "),
                name(n),
                plain(", by its job "),
                by(),
                plain("."),
            ],
            Goes::Job(n) => vec![
                plain("Goes to "),
                name(n),
                plain(": its job is "),
                by(),
                later(", and RynthAi says this item is one."),
            ],
            Goes::Missing => vec![
                plain("Its rule "),
                by(),
                plain(" names a pack you don't carry, so it stays where it is."),
            ],
            Goes::Nowhere if t.pack == 0 => {
                vec![plain("No rule names it, so it stays in the main pack.")]
            }
            Goes::Nowhere => vec![
                plain("No rule names it. It stays in "),
                name(t.pack),
                plain("; Clean sends it back to the main pack."),
            ],
        }
    }
}

/// Whether Find an item marks the tile.
#[must_use]
pub fn found(t: &Tile, query: &str) -> bool {
    holds(&t.name, query.trim())
}

/// The chip for one entry of the handy list.
fn handy_chips(s: &SortSettings) -> Vec<Chip> {
    let chip = |entry, label: String, tip| Chip {
        rule: 0,
        entry,
        label,
        off: false,
        overflow: false,
        tip,
    };
    let kinds = s.handy.classes.iter().map(|c| {
        let label = kinds::chip(*c);
        let tip = format!(
            "{label} sit at the front of the main pack. The x takes the kind off the list."
        );
        chip(Entry::Kind(*c), label, tip)
    });
    let names = s.handy.names.iter().map(|n| {
        let tip = format!("Items with \"{n}\" in their name sit at the front of the main pack, whatever their kind. The x takes it off the list.");
        chip(Entry::Name(n.clone()), kinds::name_chip(n), tip)
    });
    kinds.chain(names).collect()
}

struct Builder<'a> {
    c: &'a Sorter,
    packs: &'a Packs,
    options: Options<'a>,
    preview: Preview,
    outgoing: BTreeSet<u32>,
}

impl<'a> Builder<'a> {
    fn new(c: &'a Sorter, packs: &'a Packs) -> Self {
        let options = c.options();
        let clean = c.job() == Some(Scope::Clean);
        let preview = Preview::new(packs, &c.data.rules, options, &|id| c.held(id), clean);
        Self {
            c,
            packs,
            options,
            outgoing: preview.moves.iter().map(|m| m.item.id).collect(),
            preview,
        }
    }

    const fn view(&self) -> &PlanView {
        &self.preview.view
    }

    fn shown_pack(&self, r: &SortRule) -> usize {
        r.resolve(self.packs).0
    }

    /// The pack whose job takes the item: a name rule comes before a job.
    fn job_pack(&self, it: &SortItem, rule: Option<&SortRule>) -> Option<(usize, JobKind)> {
        if rule.is_some_and(|r| r.matches_name(it)) {
            return None;
        }
        self.c
            .jobs
            .as_ref()
            .and_then(|j: &JobPlan| j.packs_for(it).next())
    }

    /// Where an item belongs, and the entry that says so.
    fn goes(&self, it: &SortItem) -> (Goes, String, bool) {
        let rule = rule_for(&self.c.data.rules, it);
        if let Some((n, kind)) = self.job_pack(it, rule) {
            return (Goes::Job(n), kind.label().to_owned(), false);
        }
        let Some(r) = rule else {
            return (Goes::Nowhere, String::new(), false);
        };
        let goes = match self.shown_pack(r) {
            0 => Goes::Missing,
            n => Goes::Rule(n),
        };
        match r.matched_name(it) {
            Some(n) => (goes, kinds::name_chip(n), true),
            None => (goes, kinds::chip(it.class), false),
        }
    }

    fn tile(&self, it: &SortItem, pack: usize) -> Tile {
        let c = self.c;
        let (goes, by, by_name) = self.goes(it);
        let outgoing = self.outgoing.contains(&it.id);
        Tile {
            id: it.id,
            name: if it.name.is_empty() {
                "(not known yet)".into()
            } else {
                it.name.clone()
            },
            class: it.class,
            stack: it.stack.max(1),
            pack,
            goes,
            by,
            by_name,
            held: c
                .touch
                .held(it.id, c.now(), c.hold_ms())
                .map(|(at, how)| format!("{} {}", capital(how.words()), ago(c.now() - at))),
            outgoing,
            moving: c.moving() == it.id || (outgoing && c.busy()),
            settling: c.planner.view.settling.contains(&it.id),
        }
    }

    fn tiles(&self, pack: usize) -> Vec<Tile> {
        self.packs
            .pack(pack)
            .into_iter()
            .flat_map(|p| &p.items)
            .map(|i| self.tile(i, pack))
            .collect()
    }

    fn main(&self) -> MainCard {
        let s = &self.c.data.settings;
        MainCard {
            capacity: self.packs.capacity(0),
            tiles: self.tiles(0),
            handy: if s.handy_front {
                format!("Handy at the front: {}.", s.handy.describe())
            } else {
                String::new()
            },
            folded: s.main_collapsed,
        }
    }

    fn side_packs(&self, orphans: &mut Vec<Chip>) -> Vec<PackCard> {
        let mut chips = self.chips();
        *orphans = std::mem::take(&mut chips[0]);
        self.packs
            .sides
            .iter()
            .zip(chips.into_iter().skip(1))
            .enumerate()
            .map(|(i, (p, chips))| {
                let number = i + 1;
                PackCard {
                    number,
                    id: p.id,
                    name: if p.name.is_empty() {
                        format!("Pack {number}")
                    } else {
                        p.name.to_string()
                    },
                    label: self.packs.label(number),
                    place: self.place(number),
                    capacity: self.packs.capacity(number),
                    tiles: self.tiles(number),
                    coming: self
                        .preview
                        .moves
                        .iter()
                        .filter(|m| m.dest == number)
                        .map(|m| (m.item.id, format!("{} is coming here", m.item.called())))
                        .collect(),
                    chips,
                    warnings: self.pack_warnings(number),
                    tip: self.pack_tip(number),
                    job: self.job(number),
                    folded: self.c.data.settings.collapsed.contains(&p.id),
                }
            })
            .collect()
    }

    fn place(&self, number: usize) -> String {
        match self.packs.sides.len() {
            1 => "Your only side pack".to_owned(),
            _ if number == 1 => "Top of your pack column".to_owned(),
            n if n == number => "Bottom of your pack column".to_owned(),
            _ => format!("Pack {number} from the top"),
        }
    }

    fn pack_tip(&self, number: usize) -> String {
        let Some(p) = self.packs.pack(number) else {
            return String::new();
        };
        let aside = match p.column.saturating_sub(number) {
            0 => String::new(),
            foci => format!(
                " (the inventory also shows the {} above it, so there it is the {} entry)",
                if foci == 1 {
                    "focus".to_owned()
                } else {
                    format!("{foci} foci")
                },
                ordinal(p.column)
            ),
        };
        format!(
            "Your {}: {} of {} items ({}). It is the {} pack from the top of your inventory's pack column{aside}. Click its number to see it picked out in the game.\n\nA rule remembers the pack itself, so moving, adding or emptying packs never sends items to the wrong one.",
            p.called(),
            p.items.len(),
            self.packs.capacity(number),
            p.summary(),
            ordinal(number)
        )
    }

    fn pack_warnings(&self, number: usize) -> Vec<String> {
        let view = self.view();
        let mut out = Vec::new();
        let waiting = view.no_fit.iter().filter(|s| s.to == number).count();
        if waiting > 0 {
            let stay = if waiting == 1 {
                "waits where it is"
            } else {
                "wait where they are"
            };
            out.push(format!("Full: {} for it {stay}.", items(waiting)));
        } else if view.full.contains(&number) || self.c.planner.view.full.contains(&number) {
            out.push("Full: the next pack with the same rule takes the rest.".to_owned());
        }
        for i in view.issues.iter().filter(|i| i.used == number) {
            let its = match i.rule.pack_note.as_str() {
                "" => "its pack".to_owned(),
                note => format!("its pack ({note})"),
            };
            out.push(format!(
                "{}: {its} isn't carried, so this one is used",
                i.rule.describe()
            ));
        }
        out
    }

    fn job(&self, number: usize) -> Option<Job> {
        let job = job_on(&self.c.data.jobs, self.packs, number)?;
        let what = job.kind.label();
        let answer = self.c.jobs.as_ref().and_then(|j| j.answers.get(&job.kind));
        let line = match answer {
            None => "Checking which items belong here...".to_owned(),
            Some(JobAnswer::Unknown(why)) => format!(
                "{what} can't work now: {why}. What is in this pack stays put until it can."
            ),
            Some(JobAnswer::Picks { by, .. }) => {
                let by = if by.is_empty() {
                    String::new()
                } else {
                    format!(" ({by})")
                };
                match job.kind {
                    JobKind::Salvage => {
                        format!("Takes what RynthAi's loot profile{by} marks Salvage.")
                    }
                    JobKind::Sell => format!("Takes what RynthAi's AutoVendor would sell{by}."),
                    JobKind::Mule => format!(
                        "Takes what RynthAi's AutoTrade would give {}{by}.",
                        if job.mule.is_empty() {
                            "a mule"
                        } else {
                            &job.mule
                        }
                    ),
                }
            }
        };
        Some(Job {
            kind: job.kind,
            label: if job.mule.is_empty() {
                what.to_owned()
            } else {
                format!("{what}: {}", job.mule)
            },
            mule: job.mule.clone(),
            line,
            problem: matches!(answer, Some(JobAnswer::Unknown(_))),
        })
    }

    /// Each pack's chips, rule by rule; the first list holds those of packs not carried.
    fn chips(&self) -> Vec<Vec<Chip>> {
        let rules = &self.c.data.rules;
        let mut by_pack = vec![Vec::new(); self.packs.sides.len() + 1];
        let mut listed: Vec<&SortRule> = rules.iter().collect();
        listed.sort_by(|a, b| cmp_listed(a, b));
        for r in listed {
            let n = self.shown_pack(r);
            // The rule that is on and has the entry first; another pack's is an overflow.
            let overflow = |has: &dyn Fn(&SortRule) -> bool| {
                let first = rules.iter().find(|o| o.on && has(o))?;
                let at = self.shown_pack(first);
                (r.on && n > 0 && first.uid != r.uid && at > 0 && at != n).then_some(at)
            };
            let missing = || {
                if r.pack_note.is_empty() {
                    format!("pack {}", r.pack)
                } else {
                    r.pack_note.clone()
                }
            };
            for class in r.sorted_classes() {
                let label = kinds::chip(class);
                let over = overflow(&|o| o.has_class(class));
                let tip = match over {
                    _ if !r.on => OFF_TIP.to_owned(),
                    Some(at) => format!("{label} come here when {} is full. The x takes it out (Undo brings it back).", self.packs.label(at)),
                    None if n > 0 => format!("{label} go here. The x takes it out (Undo brings it back)."),
                    None => format!("{label}: its pack ({}) isn't carried, so these stay where they are.", missing()),
                };
                by_pack[n].push(chip(r, Entry::Kind(class), label, over.is_some(), tip));
            }
            for name in r.sorted_names() {
                let over = overflow(&|o| o.names.iter().any(|x| same_text(x, name)));
                let tip = match over {
                    _ if !r.on => OFF_TIP.to_owned(),
                    Some(at) => format!("Items with \"{name}\" in their name come here when {} is full. The x takes it out (Undo brings it back).", self.packs.label(at)),
                    None if n > 0 => format!("Items with \"{name}\" in their name go here, whatever their kind (a name beats a kind)."),
                    None => format!("\"{name}\": its pack ({}) isn't carried, so these stay where they are.", missing()),
                };
                let label = kinds::name_chip(name);
                by_pack[n].push(chip(
                    r,
                    Entry::Name(name.to_owned()),
                    label,
                    over.is_some(),
                    tip,
                ));
            }
        }
        by_pack
    }

    fn rows(&self, s: &mut Screen) {
        let c = self.c;
        let moves = &self.preview.moves;
        s.moves_count = moves.len();
        s.moves = moves
            .iter()
            .take(MAX_ROWS)
            .map(|m| self.move_row(m))
            .collect();
        if !moves.is_empty() && !c.data.settings.auto && c.job().is_none() {
            s.moves_hint = "Nothing moves until you press Sort now or turn on Auto-sort.";
        }
        let view = self.view();
        s.order_hint = match (view.to_order, moves.is_empty(), view.only_handy) {
            (0, ..) => String::new(),
            (_, false, true) => "Then handy items go to the front of the main pack.".to_owned(),
            (n, true, true) => format!(
                "{} still to go to the front of the main pack.",
                counted(n, "handy item")
            ),
            (_, false, false) => {
                "Then stacks are joined and items put in order inside each pack.".to_owned()
            }
            (n, true, false) => format!("{} still to put in order inside packs.", items(n)),
        };
        s.held = view
            .held
            .iter()
            .take(MAX_ROWS)
            .map(|h| {
                let why = c
                    .touch
                    .held(h.item.id, c.now(), c.hold_ms())
                    .map_or_else(
                        || "You used it".to_owned(),
                        |(at, how)| format!("{} {}", capital(how.words()), ago(c.now() - at)),
                    );
                let to = match h.to {
                    0 => "the main pack".to_owned(),
                    n => self.packs.label(n),
                };
                Row {
                    item: h.item.id,
                    text: h.item.called(),
                    sub: format!("{why}, would go to {to}"),
                    right: String::new(),
                    tip: "Left alone: a sort doesn't move it until the time is up. Sort it lets RynthSort move it now.".to_owned(),
                }
            })
            .collect();
        s.feed = c
            .feed
            .iter()
            .map(|f| Row {
                item: f.item,
                text: f.text.clone(),
                sub: String::new(),
                right: f.time.to_string(),
                tip: String::new(),
            })
            .collect();
    }

    fn move_row(&self, m: &SortMove) -> Row {
        debug_assert_eq!(m.kind, MoveKind::Route);
        let rule = rule_for(&self.c.data.rules, &m.item);
        let sub = match (self.job_pack(&m.item, rule), rule) {
            (Some((_, kind)), _) => format!("Job: {}", kind.label()),
            (None, None) => "No rule: back to the main pack".to_owned(),
            (None, Some(_)) => format!("Rule: {}", self.goes(&m.item).1),
        };
        let the = |n| match n {
            0 => "the main pack".to_owned(),
            n => self.packs.label(n),
        };
        Row {
            item: m.item.id,
            text: m.item.called(),
            sub,
            right: self.packs.label(m.dest),
            tip: format!(
                "{} goes from {} to {}.",
                m.item.called(),
                the(m.from),
                the(m.dest)
            ),
        }
    }

    fn kinds(&self) -> Vec<KindChoice> {
        kinds::CHOICES
            .iter()
            .map(|class| KindChoice {
                class: *class,
                label: kinds::chip(*class),
                has: self
                    .c
                    .data
                    .rules
                    .iter()
                    .find(|r| r.on && r.has_class(*class))
                    .map_or(Has::NoPack, |r| match self.shown_pack(r) {
                        0 => Has::Missing,
                        n => Has::Pack(n),
                    }),
            })
            .collect()
    }

    fn status(&self) -> StatusLine {
        let c = self.c;
        let v = &c.planner.view;
        let auto = c.data.settings.auto;
        let moves = self.preview.moves.len();
        let stuck = v.wait_full + v.wait_no_pack + v.wait_main_full;
        let out = c.moving() != 0;
        let (tone, pill, mut text) = if let Status::Paused(why) = c.status {
            (
                Tone::Waiting,
                "Waiting",
                format!("Paused: {}.", paused_words(why)),
            )
        } else if let Some(job) = c.job() {
            let line = match job {
                Scope::Unpack(_) => "Emptying side packs...",
                Scope::PutBack => "Putting items back...",
                Scope::Clean => "Cleaning packs...",
                Scope::Main | Scope::All => "Moving items to their packs...",
            };
            (Tone::Moving, "Moving", line.to_owned())
        } else if c.sending() || (out && !auto) {
            (
                Tone::Moving,
                "Moving",
                "Moving the item you sent...".to_owned(),
            )
        } else if !auto {
            let line = match moves {
                0 => "Nothing moves by itself.".to_owned(),
                n => format!("Nothing moves by itself. A sort would move {}.", items(n)),
            };
            (Tone::Off, "Off", line)
        } else if c.status == Status::Sorting || out {
            (
                Tone::Moving,
                "Moving",
                "Moving items to their packs...".to_owned(),
            )
        } else if matches!(
            c.status,
            Status::Starting | Status::ReadingPacks | Status::WaitingForPacks
        ) {
            (Tone::Waiting, "Reading", "Reading your packs...".to_owned())
        } else if stuck > 0 {
            let why: Vec<&str> = [
                (v.wait_full, "a pack is full"),
                (v.wait_no_pack, "a rule's pack isn't carried"),
                (v.wait_main_full, "the main pack is full"),
            ]
            .into_iter()
            .filter_map(|(n, why)| (n > 0).then_some(why))
            .collect();
            (
                Tone::Waiting,
                "Waiting",
                format!("{} can't move: {}.", items(stuck), why.join(", ")),
            )
        } else if v.wait_settle > 0 {
            let line = match v.wait_settle {
                1 => "1 new item settling, then it goes to its pack.".to_owned(),
                n => format!("{n} new items settling, then they go to their packs."),
            };
            (Tone::Waiting, "Waiting", line)
        } else if c.data.rules.is_empty() {
            (
                Tone::Waiting,
                "No rules",
                "No rules yet: pick a layout, or add a kind to a pack.".to_owned(),
            )
        } else if moves > 0 {
            (Tone::Waiting, "On", format!("{moves} to move."))
        } else {
            (
                Tone::Tidy,
                "All tidy",
                format!(
                    "New loot goes to its pack {} s after it lands.",
                    c.data.settings.settle_secs
                ),
            )
        };
        let held = self.view().held.len();
        if held > 0 && !c.busy() {
            text += &format!(" {held} left alone.");
        }
        StatusLine { text, pill, tone }
    }

    fn layouts(&self) -> Vec<LayoutCard> {
        if self.packs.sides.is_empty() {
            return Vec::new();
        }
        let mut carried: Vec<Class> = Vec::new();
        for (_, p) in self.packs.all() {
            for it in p.items.iter().filter(|i| i.sortable()) {
                if !carried.contains(&it.class) {
                    carried.push(it.class);
                }
            }
        }
        LAYOUTS
            .iter()
            .map(|layout| {
                let given = layouts::fit(layout, self.packs);
                let rules = layouts::rules(layout, self.packs);
                let c = self.c;
                let held = |id| c.held(id);
                let moves = Preview::new(self.packs, &rules, self.options, &held, false)
                    .moves
                    .len();
                let mut left: Vec<String> = Vec::new();
                for class in &carried {
                    let label = kinds::chip(*class).to_lowercase();
                    if !given.iter().flatten().any(|g| g.contains(class)) && !left.contains(&label)
                    {
                        left.push(label);
                    }
                }
                LayoutCard {
                    layout,
                    moves: match moves {
                        0 => "nothing to move".to_owned(),
                        n => format!("{n} would move"),
                    },
                    packs: self
                        .packs
                        .sides
                        .iter()
                        .zip(given)
                        .enumerate()
                        .map(|(i, (p, g))| {
                            let name = if p.name.is_empty() {
                                format!("Pack {}", i + 1)
                            } else {
                                p.name.to_string()
                            };
                            (name, g.unwrap_or_default().to_vec())
                        })
                        .collect(),
                    left: if left.is_empty() {
                        "Each kind you carry has a pack.".to_owned()
                    } else {
                        format!("Stay in the main pack: {}.", left.join(", "))
                    },
                    replaces: if c.data.rules.is_empty() {
                        ""
                    } else {
                        "This replaces your rules; Undo brings them back."
                    },
                }
            })
            .collect()
    }
}

const OFF_TIP: &str = "This rule is turned off: click to turn it on. The x takes it out.";

fn chip(r: &SortRule, entry: Entry, label: String, overflow: bool, tip: String) -> Chip {
    Chip {
        rule: r.uid,
        entry,
        label: if overflow {
            format!("{label} (overflow)")
        } else {
            label
        },
        off: !r.on,
        overflow,
        tip,
    }
}

/// Which tiles just came to another pack, for the window's pop.
#[derive(Debug, Clone, Default)]
pub struct Arrivals {
    pack_of: BTreeMap<u32, usize>,
    arrived: BTreeMap<u32, f64>,
    who: String,
}

impl Arrivals {
    /// How long the pop lasts, in seconds.
    pub const POP_SECS: f64 = 0.6;

    /// Compares a new view with the last one; a character's first arrives nothing.
    pub fn update(&mut self, s: &Screen, now: f64) {
        if s.not_ready.is_some() {
            return;
        }
        let who = format!("{}|{}", s.server, s.character);
        let first = who != self.who;
        self.who = who;
        self.arrived.retain(|_, at| now - *at < Self::POP_SECS);
        let now_in: BTreeMap<u32, usize> = s.tiles().map(|t| (t.id, t.pack)).collect();
        if !first {
            for (id, pack) in &now_in {
                if self.pack_of.get(id).is_some_and(|was| was != pack) {
                    self.arrived.insert(*id, now);
                }
            }
        }
        self.pack_of = now_in;
    }

    /// How far the item's pop is: 0 just arrived, 1 done.
    #[must_use]
    pub fn progress(&self, id: u32, now: f64) -> f64 {
        self.arrived
            .get(&id)
            .map_or(1.0, |at| ((now - at) / Self::POP_SECS).clamp(0.0, 1.0))
    }
}
