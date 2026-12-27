//! Writes the lists item tooltips use, into `pyreal/client/crates/horizon/pieces/`:
//! `turn-ins-<era>.tsv`, every item a person standing in that era's world takes for a reward and who
//! takes it, `takers-<era>.tsv`, where they stand, and `crafting-<era>.tsv`, the type of crafting
//! each item is used in ([`crafting`]).
//!
//! ```text
//! turn-in-lists <folder of world packs> <out folder>
//! ```
//!
//! The packs are the released Empyrean worlds named in [`WORLDS`], as `empyrean-import fetch`
//! caches them. A person takes an item by an emote set for its weenie class: a Give set takes it, a
//! Refuse set looks at it and may take it with TakeItems. The set, and every set its tests and
//! jumps can reach, is a turn-in when it can give another item, experience, luminance, a title, a
//! spell, skill credits or treasure, or when it keeps the item and moves a quest on.
//!
//! Left out: people who only talk, refuse, hand the item back or give a guide book
//! (`names.tsv`); what only casts a spell, sends the character somewhere or opens a door; things
//! that are no person (`NpcLooksLikeObject`); people the world never places or spawns; money; and
//! items taken only by talking (Use sets) or by a shop.
//!
//! A line is `<wcid>\t<item name>\t<taker>|<taker>...\t<classes>|<classes>...`, each taker with its
//! article, then the classes of person each stands for, commas between. A person named "Someone the
//! Collector" goes unnamed beside a plain Collector and is one of theirs, the takers with the most
//! places come first, and past [`MOST`] takers the last is `others`, with no classes.
//!
//! `takers-<era>.tsv` says where those people stand: `<wcid>\t<name>\t<cell> <x> <y>|...`, a spawned
//! one where what spawns it does.

mod crafting;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::ExitCode;

use empyrean_content::models::world::{
    Encounter, LandblockInstance, Weenie, WeeniePropertiesEmote, WeeniePropertiesEmoteAction,
};
use empyrean_content::pack::{Pack, TableId};

/// Each era's list and the released world it is written from.
const WORLDS: [(&str, &str, &str); 3] = [
    (
        "launch",
        "empyrean-world-cbaae6dd6fb882619c1764f133214f07.pack",
        "Launch: empyrean-world v0.1.2 (base). The AC1999 server's world has all of these too.",
    ),
    (
        "infiltration",
        "empyrean-world-6a289cbfce4fc3cde1def4f6442a3fec.pack",
        "February 2005: empyrean-world v0.1.2 (2005-02-infiltration), the same as ACE-World-16PY v0.8.8.",
    ),
    (
        "eor",
        "empyrean-world-f10e96940875087773a0ad68ff74bfa7.pack",
        "The end of retail: empyrean-world v0.1.2 (2014-05-may-patch), the same as ACE World Database v0.9.296.",
    ),
];

/// The most takers a line names; past it, one fewer and `others`.
const MOST: usize = 4;

/// `RegenLocationType`: OnTop, Scatter and Specific, the ways of spawning into the world.
const IN_THE_WORLD: u32 = 1 | 2 | 4;

const NAME: u16 = 1;
const ITEM_TYPE: u16 = 1;
/// `ItemType`: Money and PromissoryNote.
const MONEY: i32 = 0x40 | 0x4_0000;
const NPC_LOOKS_LIKE_OBJECT: u16 = 83;

const REFUSE: u32 = 1;
const GIVE_SET: u32 = 6;
/// The categories of the sets a test or a jump runs, each found by its name.
const NESTED: [u32; 14] = [12, 13, 22, 23, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36];

/// The emotes this reads, by ACE's `EmoteType`.
mod act {
    pub const GIVE: u32 = 3;
    pub const TAKE_ITEMS: u32 = 74;
    /// Experience, spells, skill gains, titles, credits, treasure and luminance.
    pub const REWARDS: [u32; 11] = [2, 27, 28, 29, 34, 47, 49, 50, 56, 62, 113];
    /// UpdateQuest, UpdateFellowQuest, UpdateMyQuest, Goto and every Inq test: they run another set.
    pub fn runs_another(t: u32) -> bool {
        matches!(t, 20 | 21 | 30 | 35..=46 | 51 | 58..=60 | 67 | 71 | 75 | 76)
            || matches!(t, 79 | 80 | 82 | 89 | 102..=105 | 114 | 121)
    }
    /// UpdateQuest, StampQuest, IncrementQuest, UpdateFellowQuest, StampFellowQuest,
    /// SetQuestCompletions, SetQuestBitsOn and AddContract.
    pub const QUEST_STEPS: [u32; 8] = [20, 22, 33, 60, 61, 70, 106, 119];
}

/// `names.tsv`.
struct Names {
    roles: HashSet<&'static str>,
    articles: HashMap<&'static str, &'static str>,
    leave: HashSet<&'static str>,
    /// Gifts that are no reward.
    guides: HashSet<&'static str>,
}

impl Names {
    fn read() -> Self {
        let mut n = Self {
            roles: HashSet::new(),
            articles: HashMap::new(),
            leave: HashSet::new(),
            guides: HashSet::new(),
        };
        for line in include_str!("../names.tsv").lines() {
            let mut f = line.split('\t');
            match (f.next(), f.next(), f.next()) {
                (Some("role"), Some(w), _) => {
                    n.roles.insert(w);
                }
                (Some("article"), Some(name), Some(a)) => {
                    n.articles.insert(name, a);
                }
                (Some("leave"), Some(name), _) => {
                    n.leave.insert(name);
                }
                (Some("guide"), Some(name), _) => {
                    n.guides.insert(name);
                }
                _ => {}
            }
        }
        n
    }

    /// Whether `name` is a role any number of people hold rather than one person's name.
    fn is_role(&self, name: &str) -> bool {
        let first = name.split(' ').next().unwrap_or_default();
        if name.contains(',')
            || name.contains(" the ") && !name.contains(" of the ")
            || first == "The"
            || first.ends_with("'s")
        {
            return false;
        }
        let head = name.split(" of ").next().unwrap_or(name);
        let last = head.rsplit(' ').next().unwrap_or(head).to_lowercase();
        self.roles.contains(last.as_str())
    }

    /// `name` with the article a sentence gives it.
    fn phrase(&self, name: &str) -> String {
        match self.articles.get(name) {
            Some(&"-") => name.to_owned(),
            Some(a) => format!("{a} {name}"),
            None if !self.is_role(name) => name.to_owned(),
            None if name.starts_with(['A', 'E', 'I', 'O', 'U']) => format!("an {name}"),
            None => format!("a {name}"),
        }
    }
}

fn string(w: &Weenie, property: u16) -> Option<&str> {
    w.weenie_properties_string
        .iter()
        .find(|s| s.r#type == property)
        .map(|s| s.value.trim())
}

fn int(w: &Weenie, property: u16) -> Option<i32> {
    w.weenie_properties_int
        .iter()
        .find(|i| i.r#type == property)
        .map(|i| i.value)
}

fn name(w: &Weenie) -> Option<&str> {
    string(w, NAME).filter(|s| !s.is_empty())
}

/// The sets `set` can run, itself first.
fn reachable<'a>(w: &'a Weenie, set: &'a WeeniePropertiesEmote) -> Vec<&'a WeeniePropertiesEmote> {
    let mut out: Vec<&WeeniePropertiesEmote> = vec![set];
    let mut at = 0;
    while let Some(s) = out.get(at).copied() {
        at += 1;
        for a in &s.weenie_properties_emote_action {
            if !act::runs_another(a.r#type) {
                continue;
            }
            let Some(m) = a.message.as_deref().filter(|m| !m.is_empty()) else {
                continue;
            };
            for next in &w.weenie_properties_emote {
                let named = next
                    .quest
                    .as_deref()
                    .is_some_and(|q| q.eq_ignore_ascii_case(m));
                if named
                    && NESTED.contains(&next.category)
                    && !out.iter().any(|o| std::ptr::eq(*o, next))
                {
                    out.push(next);
                }
            }
        }
    }
    out
}

/// Whether handing `item` over by `set` can give the player something, `guides` aside.
fn rewards(w: &Weenie, set: &WeeniePropertiesEmote, item: u32, guides: &HashSet<u32>) -> bool {
    let sets = reachable(w, set);
    let any = |s: &WeeniePropertiesEmote, f: &dyn Fn(&WeeniePropertiesEmoteAction) -> bool| {
        s.weenie_properties_emote_action.iter().any(f)
    };
    let gives = |a: &WeeniePropertiesEmoteAction, back: bool| {
        a.r#type == act::GIVE
            && a.weenie_class_id
                .is_some_and(|g| g != 0 && !guides.contains(&g) && (g == item) == back)
    };
    if sets
        .iter()
        .any(|s| any(s, &|a| gives(a, false) || act::REWARDS.contains(&a.r#type)))
    {
        return true;
    }
    let kept = set.category == GIVE_SET
        || sets.iter().any(|s| {
            any(s, &|a| {
                a.r#type == act::TAKE_ITEMS && a.weenie_class_id == Some(item)
            })
        });
    kept && sets
        .iter()
        .any(|s| any(s, &|a| act::QUEST_STEPS.contains(&a.r#type)) && !any(s, &|a| gives(a, true)))
}

/// How many times the world places each weenie, with what those spawn or carry at 0.
fn standing(pack: &Pack, weenies: &BTreeMap<u32, Weenie>) -> Result<HashMap<u32, usize>, String> {
    let mut at: HashMap<u32, usize> = HashMap::new();
    let err = |e: empyrean_content::error::PackError| e.to_string();
    for (_, block) in pack
        .all::<Vec<LandblockInstance>>(TableId::LANDBLOCK_INSTANCE)
        .map_err(err)?
    {
        for i in block {
            *at.entry(i.weenie_class_id).or_default() += 1;
        }
    }
    for (_, block) in pack
        .all::<Vec<Encounter>>(TableId::ENCOUNTER)
        .map_err(err)?
    {
        for i in block {
            *at.entry(i.weenie_class_id).or_default() += 1;
        }
    }
    let mut todo: Vec<u32> = at.keys().copied().collect();
    while let Some(id) = todo.pop() {
        let Some(w) = weenies.get(&id) else {
            continue;
        };
        let made = w
            .weenie_properties_generator
            .iter()
            .map(|g| g.weenie_class_id);
        let held = w
            .weenie_properties_create_list
            .iter()
            .map(|c| c.weenie_class_id);
        for id in made.chain(held) {
            at.entry(id).or_insert_with(|| {
                todo.push(id);
                0
            });
        }
    }
    Ok(at)
}

/// A cell and the metres into its landblock.
type Spot = (u32, i32, i32);

/// Where each class of person stands: placed there, or spawned by something placed there.
struct Spots {
    placed: HashMap<u32, BTreeSet<Spot>>,
    /// What spawns each class, and where when it says.
    spawned: HashMap<u32, Vec<(u32, Option<Spot>)>>,
}

impl Spots {
    fn read(pack: &Pack, weenies: &BTreeMap<u32, Weenie>) -> Result<Self, String> {
        #[allow(clippy::cast_possible_truncation)]
        let metres = |v: f32| v.round() as i32; // LINT-OK: metres into a landblock.
        let spot = |cell: u32, x: f32, y: f32| (cell, metres(x), metres(y));
        let mut placed: HashMap<u32, BTreeSet<Spot>> = HashMap::new();
        for (_, block) in pack
            .all::<Vec<LandblockInstance>>(TableId::LANDBLOCK_INSTANCE)
            .map_err(|e| e.to_string())?
        {
            for i in block {
                let at = spot(i.obj_cell_id, i.origin_x, i.origin_y);
                placed.entry(i.weenie_class_id).or_default().insert(at);
            }
        }
        let mut spawned: HashMap<u32, Vec<(u32, Option<Spot>)>> = HashMap::new();
        for w in weenies.values() {
            for g in &w.weenie_properties_generator {
                if g.where_create & IN_THE_WORLD == 0 {
                    continue;
                }
                let own = g
                    .obj_cell_id
                    .filter(|c| *c != 0)
                    .map(|c| spot(c, g.origin_x.unwrap_or(0.0), g.origin_y.unwrap_or(0.0)));
                let by = spawned.entry(g.weenie_class_id).or_default();
                by.push((w.class_id, own));
            }
        }
        Ok(Self { placed, spawned })
    }

    fn of(&self, class: u32) -> BTreeSet<Spot> {
        let mut out = BTreeSet::new();
        let (mut seen, mut todo) = (HashSet::from([class]), vec![class]);
        while let Some(id) = todo.pop() {
            out.extend(self.placed.get(&id).into_iter().flatten());
            for &(by, own) in self.spawned.get(&id).into_iter().flatten() {
                match own {
                    Some(at) => {
                        out.insert(at);
                    }
                    None if seen.insert(by) => todo.push(by),
                    None => {}
                }
            }
        }
        out
    }
}

/// The people who take an item: each name, how often it stands and its classes.
type Takers<'a> = BTreeMap<&'a str, (usize, BTreeSet<u32>)>;

/// The role of "Someone the Role", when a taker is called by the role alone.
fn role_of<'a>(names: &Names, takers: &Takers<'_>, who: &'a str) -> Option<&'a str> {
    let (_, role) = who.split_once(" the ")?;
    (names.is_role(role) && takers.contains_key(role)).then_some(role)
}

/// The list's takers for one item, and the classes each stands for.
fn line(names: &Names, takers: &Takers<'_>) -> (String, Vec<BTreeSet<u32>>) {
    let mut kept: Vec<(&str, usize, BTreeSet<u32>)> = takers
        .iter()
        .filter(|(n, _)| role_of(names, takers, n).is_none())
        .map(|(n, (count, classes))| {
            let folded = takers
                .iter()
                .filter(|(who, _)| role_of(names, takers, who) == Some(*n));
            let theirs = folded.flat_map(|(_, (_, c))| c);
            (*n, *count, classes.iter().chain(theirs).copied().collect())
        })
        .collect();
    kept.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let more = kept.len() > MOST;
    if more {
        kept.truncate(MOST - 1);
    }
    let mut out: Vec<String> = kept.iter().map(|(n, ..)| names.phrase(n)).collect();
    if more {
        out.push("others".to_owned());
    }
    (out.join("|"), kept.into_iter().map(|(.., c)| c).collect())
}

fn write(names: &Names, pack: &Path, source: &str, era: &str, out: &Path) -> Result<(), String> {
    let p = Pack::open(pack).map_err(|e| format!("{}: {e}", pack.display()))?;
    let weenies: BTreeMap<u32, Weenie> = p
        .all::<Weenie>(TableId::WEENIE)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|(_, w)| (w.class_id, w))
        .collect();
    let guides: HashSet<u32> = weenies
        .values()
        .filter(|w| name(w).is_some_and(|n| names.guides.contains(n)))
        .map(|w| w.class_id)
        .collect();
    let standing = standing(&p, &weenies)?;
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    let mut takes: BTreeMap<u32, BTreeMap<&str, BTreeSet<u32>>> = BTreeMap::new();
    for w in weenies.values() {
        let (Some(who), Some(&count)) = (name(w), standing.get(&w.class_id)) else {
            continue;
        };
        let object = w
            .weenie_properties_bool
            .iter()
            .any(|b| b.r#type == NPC_LOOKS_LIKE_OBJECT && b.value);
        if object || names.leave.contains(who) {
            continue;
        }
        *places.entry(who).or_default() += count;
        for set in &w.weenie_properties_emote {
            let Some(item) = set.weenie_class_id.filter(|i| weenies.contains_key(i)) else {
                continue;
            };
            if [REFUSE, GIVE_SET].contains(&set.category) && rewards(w, set, item, &guides) {
                let by = takes.entry(item).or_default().entry(who).or_default();
                by.insert(w.class_id);
            }
        }
    }
    let people: BTreeSet<&str> = takes.values().flat_map(BTreeMap::keys).copied().collect();
    let spots = Spots::read(&p, &weenies)?;
    let mut named: BTreeSet<u32> = BTreeSet::new();
    let mut lines = String::new();
    let mut items = 0;
    for (id, who) in &takes {
        let w = &weenies[id];
        let money = int(w, ITEM_TYPE).is_some_and(|t| t & MONEY != 0);
        let Some(item) = name(w).filter(|_| !money) else {
            continue;
        };
        let takers = who
            .iter()
            .map(|(n, classes)| (*n, (places[n], classes.clone())))
            .collect();
        let (takers, classes) = line(names, &takers);
        named.extend(classes.iter().flatten());
        let classes: Vec<String> = classes.iter().map(|c| joined(c, ",")).collect();
        lines += &format!("{id}\t{item}\t{takers}\t{}\n", classes.join("|"));
        items += 1;
    }
    let text = format!(
        "# {source}\n# Items people take for a reward: {items} items, {} people. Written by tools/turn-in-lists; do not edit.\n# wcid\titem\ttakers\ttheir wcids\n{lines}",
        people.len()
    );
    save(&out.join(format!("turn-ins-{era}.tsv")), &text)?;
    println!("{era}: {items} items taken by {} people", people.len());
    let mut lines = String::new();
    let mut count = 0;
    for id in named {
        let at: Vec<String> = spots
            .of(id)
            .iter()
            .map(|(cell, x, y)| format!("{cell:08X} {x} {y}"))
            .collect();
        let who = name(&weenies[&id]).filter(|_| !at.is_empty());
        if let Some(who) = who {
            lines += &format!("{id}\t{who}\t{}\n", at.join("|"));
            count += 1;
        }
    }
    let text = format!(
        "# {source}\n# Where the people of turn-ins-{era}.tsv stand: {count} people. Written by tools/turn-in-lists; do not edit.\n# wcid\tname\tcell x y, | between\n{lines}"
    );
    save(&out.join(format!("takers-{era}.tsv")), &text)?;
    println!("{era}: {count} of them stand somewhere");
    let (lines, items) = crafting::lines(&p, &weenies)?;
    let text = format!(
        "# {source}\n# The type of crafting items are used in: {items} items. Written by tools/turn-in-lists; do not edit.\n# wcid\titem\ttypes, | between\n{lines}"
    );
    save(&out.join(format!("crafting-{era}.tsv")), &text)?;
    println!("{era}: {items} items used in crafting");
    Ok(())
}

fn joined(ids: &BTreeSet<u32>, by: &str) -> String {
    let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
    ids.join(by)
}

fn save(to: &Path, text: &str) -> Result<(), String> {
    std::fs::write(to, text).map_err(|e| format!("{}: {e}", to.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [packs, out] = args.as_slice() else {
        eprintln!("usage: turn-in-lists <folder of world packs> <out folder>");
        return ExitCode::FAILURE;
    };
    let names = Names::read();
    for (era, pack, source) in WORLDS {
        if let Err(e) = write(
            &names,
            &Path::new(packs).join(pack),
            source,
            era,
            Path::new(out),
        ) {
            eprintln!("turn-in-lists: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
