//! Writes one server type's full portal list for `core/navigation/data/portals-<server>.tsv`:
//! every portal its world places or its spawners make, as Empyrean's own `/portals` table lists
//! them (`dereth-world-places`), each with what it is beyond its levels and rules.
//!
//! ```text
//! portal-lists <world.pack> <out.tsv> <source line>
//! ```
//!
//! The pack is the server type's world (`empyrean-import fetch ... --pack`, or `empyrean-import
//! ac1999 ... --target source`). The list is the navigation store's text at version 4: the portal
//! table's columns, its last (the portal's body) replaced by the portal's traits, `;` between them:
//!
//! - `hidden`: its weenie hides it from the interface.
//! - `spawned`: a spawner makes it, so it may not be standing.
//! - `no-recall`: its bitmask says Portal Recall does not return to it.
//! - `stands-among-monsters <low> <high>`, `leads-among-monsters <low> <high>`: it stands in, or
//!   leads into, a dungeon where creatures anyone may fight are placed or spawned, with the lowest
//!   and highest of their levels (0 when none is known).
//!
//! A dungeon is a landblock's interior cells where nothing is placed on its land; a building's
//! rooms are in a landblock with something on its land, as the map marks tell them without the
//! cell file.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::ExitCode;

use dereth_world_places::content::id;
use dereth_world_places::documents::Standing;
use dereth_world_places::requirement::write_field;
use dereth_world_places::text::{field, position};
use dereth_world_places::{Spot, Weenie, WorldPlaces, WorldSource};
use empyrean_content::places::ServerContent;
use empyrean_content::PackContent;

/// How deep spawners that make spawners are followed, as the map marks follow them.
const SPAWN_DEPTH: u32 = 4;

/// `PortalBitmask`'s flag for a portal Portal Recall does not return to.
const NO_RECALL: i32 = 0x20;

/// The creatures in one dungeon: how many, and their lowest and highest levels.
#[derive(Debug, Default, Clone, Copy)]
struct Monsters {
    count: u32,
    low: Option<i32>,
    high: Option<i32>,
}

impl Monsters {
    fn add(&mut self, level: Option<i32>) {
        self.count += 1;
        if let Some(l) = level {
            self.low = Some(self.low.map_or(l, |o| o.min(l)));
            self.high = Some(self.high.map_or(l, |o| o.max(l)));
        }
    }

    fn term(&self, word: &str) -> String {
        format!(
            "{word} {} {}",
            self.low.unwrap_or(0),
            self.high.unwrap_or(0)
        )
    }
}

/// The creatures anyone may fight that a weenie stands for: itself, or what it spawns, followed
/// through spawners of spawners; each with its level.
struct Creatures<'a> {
    content: &'a dyn WorldSource,
    known: HashMap<u32, Vec<Option<i32>>>,
}

impl Creatures<'_> {
    fn of(&mut self, wcid: u32, depth: u32) -> Vec<Option<i32>> {
        if let Some(found) = self.known.get(&wcid) {
            return found.clone();
        }
        let out = self
            .content
            .weenie(wcid)
            .map(|w| self.of_weenie(&w, depth))
            .unwrap_or_default();
        self.known.insert(wcid, out.clone());
        out
    }

    fn of_weenie(&mut self, w: &Weenie, depth: u32) -> Vec<Option<i32>> {
        if w.weenie_type == id::kind::CREATURE {
            return if w.flag(id::bool::ATTACKABLE) == Some(false) {
                Vec::new()
            } else {
                vec![w.int(id::int::LEVEL)]
            };
        }
        let mut out = Vec::new();
        if depth < SPAWN_DEPTH {
            for s in w.spawns.iter().filter(|s| s.wcid != w.class_id) {
                out.extend(self.of(s.wcid, depth + 1));
            }
        }
        out
    }
}

/// The dungeons with creatures in them, by landblock.
fn dungeons(content: &dyn WorldSource) -> BTreeMap<u32, Monsters> {
    let placements = content.placements();
    let on_land: HashSet<u32> = placements
        .iter()
        .filter(|p| !p.at.indoors())
        .map(|p| p.at.landblock())
        .collect();
    let mut creatures = Creatures {
        content,
        known: HashMap::new(),
    };
    let mut out: BTreeMap<u32, Monsters> = BTreeMap::new();
    for p in placements
        .iter()
        .filter(|p| p.at.indoors() && !on_land.contains(&p.at.landblock()))
    {
        for level in creatures.of(p.wcid, 0) {
            out.entry(p.at.landblock()).or_default().add(level);
        }
    }
    out
}

/// The dungeon `at` is in, when it is one with creatures.
fn among<'a>(dungeons: &'a BTreeMap<u32, Monsters>, at: &Spot) -> Option<&'a Monsters> {
    at.indoors().then(|| dungeons.get(&at.landblock())).flatten()
}

fn run(pack: &str, out: &str, source: &str) -> Result<String, String> {
    let db = PackContent::open(Path::new(pack)).map_err(|e| format!("{pack}: {e}"))?;
    let content = ServerContent::new(&db);
    let places = WorldPlaces::of(&content);
    let dungeons = dungeons(&content);
    let mut text = String::from("dereth-navigation-store\t4\n");
    text.push_str(&format!("# {source}\n"));
    text.push_str(
        "# Written by tools/portal-lists; the last column is each portal's traits.\n",
    );
    let level = |v: Option<i32>| v.map_or_else(|| "-".to_owned(), |v| v.to_string());
    let mut kept = HashSet::new();
    let (mut hidden, mut among_monsters) = (0, 0);
    for p in &places.portals {
        let mut traits = Vec::new();
        if p.hidden {
            traits.push("hidden".to_owned());
            hidden += 1;
        }
        if matches!(p.standing, Standing::Spawned(_)) {
            traits.push("spawned".to_owned());
        }
        let bitmask = content
            .weenie(p.wcid)
            .and_then(|w| w.int(id::int::PORTAL_BITMASK));
        if bitmask.is_some_and(|b| b & NO_RECALL != 0) {
            traits.push("no-recall".to_owned());
        }
        if let Some(m) = among(&dungeons, &p.from) {
            traits.push(m.term("stands-among-monsters"));
        }
        if let Some(m) = among(&dungeons, &p.to) {
            traits.push(m.term("leads-among-monsters"));
        }
        if traits.iter().any(|t| t.contains("monsters")) {
            among_monsters += 1;
        }
        let line = format!(
            "portal\thint\t{}\t{}\t{}\t{}\t0\t0\t0\t{}\t{}\t-\t{}\t{}\n",
            p.wcid,
            field(&p.name),
            position(&p.from),
            position(&p.to),
            level(p.min_level),
            level(p.max_level),
            field(&write_field(&p.requires)),
            if traits.is_empty() {
                "-".to_owned()
            } else {
                field(&traits.join(";"))
            },
        );
        // The database places a few portals twice at one spot.
        if kept.insert(line.clone()) {
            text.push_str(&line);
        }
    }
    std::fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    Ok(format!(
        "{} portals ({hidden} hidden, {among_monsters} among monsters), {} dungeons with creatures, into {out}",
        kept.len(),
        dungeons.len()
    ))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pack, out, source] = &args[..] else {
        eprintln!("usage: portal-lists <world.pack> <out.tsv> <source line>");
        return ExitCode::from(2);
    };
    match run(pack, out, source) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
