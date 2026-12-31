//! The quest list: Oracle of Dereth's master list of the retail quests (or a newer download of it),
//! with the server's own pack over it, and the flags the character holds that no list knows.

use std::collections::{HashMap, HashSet};

use crate::csv;
use crate::flags::FlagStore;
use crate::time;

/// The master list that comes with the client.
const BUNDLED: &str = include_str!("../data/quests.csv");
/// A list with fewer rows than this is not the master list.
const LEAST_ROWS: usize = 1000;

/// One quest: a row of the master list, a row of the server's pack, or a held flag no list knows.
#[derive(Debug, Clone, Default)]
pub struct Quest {
    /// Its flag, in lower case.
    pub flag: String,
    /// Empty for a retail quest, else the pack's name.
    pub server: String,
    pub name: String,
    pub url: String,
    pub info: String,
    pub hint: String,
    pub repeatable: bool,
    /// A held flag no list knows.
    pub is_new: bool,
    /// From a pack: the repeat timer in seconds.
    pub min_delta: Option<i64>,
    /// From a pack: the solve limit.
    pub max_solves: Option<i32>,
    /// From a pack: who sets the flag.
    pub source: String,
    has_repeatable: bool,
    not_on_server: bool,
    name_shared: bool,
}

impl Quest {
    /// A row for a flag no list knows.
    pub fn unknown(flag: &str) -> Self {
        Self {
            flag: flag.to_lowercase(),
            is_new: true,
            ..Self::default()
        }
    }

    /// The name, else its info, else "Unknown quest".
    pub fn display_name(&self) -> &str {
        [&self.name, &self.info]
            .into_iter()
            .find(|s| !s.is_empty())
            .map_or("Unknown quest", String::as_str)
    }

    /// What sets it apart from the others of its name.
    fn detail(&self) -> Option<String> {
        let shared = !self.is_new && self.name_shared && !self.name.is_empty();
        shared
            .then(|| detail_of(&self.info))
            .filter(|d| !d.is_empty())
    }

    /// The list's label.
    pub fn label(&self) -> String {
        if self.is_new {
            let name = if self.name.is_empty() {
                &self.flag
            } else {
                &self.name
            };
            return format!("(new) {name}");
        }
        match self.detail() {
            Some(detail) => format!("{}: {detail}", self.name),
            None => self.display_name().into(),
        }
    }

    /// The Quest Timers window's label: the detail alone when the name is shared.
    pub fn short_label(&self) -> String {
        self.detail().unwrap_or_else(|| self.label())
    }

    /// The server's word where the flag is held, else the list's.
    pub fn is_repeatable(&self, flags: &FlagStore) -> bool {
        flags
            .get(&self.flag)
            .map_or(self.repeatable, |f| f.repeat != 0)
    }

    /// `/myquests` reports only flags the character earned.
    pub fn is_complete(&self, flags: &FlagStore) -> bool {
        flags.get(&self.flag).is_some()
    }

    /// "ready", "completed", "maxed" or the countdown.
    pub fn status(&self, flags: &FlagStore, now: i64) -> String {
        match flags.get(&self.flag) {
            None => "ready".into(),
            Some(_) if !self.is_repeatable(flags) => "completed".into(),
            Some(f) if f.at_limit() => "maxed".into(),
            Some(f) => f.next_available(now),
        }
    }

    /// The solves of a held repeatable quest.
    pub fn solves(&self, flags: &FlagStore) -> Option<i32> {
        flags
            .get(&self.flag)
            .filter(|_| self.is_repeatable(flags))
            .map(|f| f.solves)
    }

    /// The info, the walkthrough, and who sets it and its timer from a pack, as one line.
    pub fn details(&self) -> String {
        let mut text = if self.info.is_empty() {
            self.hint.clone()
        } else if self.hint.is_empty() || self.info.eq_ignore_ascii_case(&self.hint) {
            self.info.clone()
        } else {
            format!("{} {}", self.info, self.hint)
        };
        let mut extra = Vec::new();
        if !self.source.is_empty() {
            extra.push(self.source.clone());
        }
        if let Some(d) = self.min_delta.filter(|d| *d > 0) {
            extra.push(format!("repeats after {}", time::friendly(d)));
        }
        match self.max_solves {
            Some(1) => extra.push("once only".into()),
            Some(m) if m > 1 => extra.push(format!("at most {m} times")),
            _ => {}
        }
        if !extra.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text += &format!("({})", extra.join("; "));
        }
        text
    }
}

/// An info's first sentence, with "Pickup timer for" and its like taken off.
pub(crate) fn detail_of(info: &str) -> String {
    let info = info.trim();
    let first = info.split_once(". ").map_or(info, |(first, _)| first);
    let mut text = first.trim_end_matches(['.', ' ']);
    for lead in [
        "Pickup timer for ",
        "Timer for ",
        "Cooldown for ",
        "Counter for ",
    ] {
        let starts = text
            .get(..lead.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(lead));
        if starts && text.len() > lead.len() {
            text = &text[lead.len()..];
            break;
        }
    }
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// The server a pack is for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pack {
    /// The name its rows go under.
    pub tag: String,
    /// The list, and where it came from; both empty for a server with no pack.
    pub csv: String,
    pub from: String,
}

/// The pack RynthServers keeps for a server, by the server's id.
pub fn server_pack(id: &str) -> Option<Pack> {
    let (tag, csv) = match id {
        "aelrynth" => ("Aelrynth", include_str!("../data/quests.aelrynth.csv")),
        "conquest" => ("Conquest", include_str!("../data/quests.conquest.csv")),
        "levistras" => ("Levistras", include_str!("../data/quests.levistras.csv")),
        _ => return None,
    };
    Some(Pack {
        tag: tag.into(),
        csv: csv.into(),
        from: "from RynthServers".into(),
    })
}

/// The quests of this world.
#[derive(Debug, Default)]
pub struct Catalog {
    quests: Vec<Quest>,
    by_flag: HashMap<String, usize>,
    pub retail_count: usize,
    pub server_count: usize,
    /// Retail quests this server's `/myquests` can't show.
    pub hidden_count: usize,
    /// The pack in use: its name and where it came from.
    pub pack: Option<(String, String)>,
    /// The master list in use was downloaded.
    pub downloaded: bool,
    /// Goes up whenever the list changes.
    pub revision: u32,
}

impl Catalog {
    /// The retail quests, from `downloaded` when it is usable, with `pack` over them.
    pub fn load(&mut self, downloaded: Option<&str>, pack: Option<&Pack>) {
        let newer = downloaded.and_then(|csv| read_rows(csv, ""));
        self.downloaded = newer.is_some();
        let base = newer.or_else(|| read_rows(BUNDLED, "")).unwrap_or_default();
        let tag = pack.map_or("", |p| p.tag.as_str());
        let rows = pack
            .filter(|p| !p.csv.is_empty() && !p.tag.is_empty())
            .and_then(|p| Some((p, read_rows(&p.csv, &p.tag)?)));
        self.pack = rows.as_ref().map(|(p, _)| (p.tag.clone(), p.from.clone()));
        self.build(base, rows.map(|(_, r)| r).unwrap_or_default(), tag);
    }

    fn build(&mut self, base: Vec<Quest>, pack_rows: Vec<Quest>, tag: &str) {
        self.quests.clear();
        self.by_flag.clear();
        let mut pack = Vec::new();
        for mut q in base {
            if q.server.is_empty() {
                if !self.by_flag.contains_key(&q.flag) {
                    self.push(q);
                }
            } else if !tag.is_empty() && q.server.eq_ignore_ascii_case(tag) {
                // A downloaded master list carries some servers' rows too.
                q.server = tag.into();
                pack.push(q);
            }
        }
        let mut retail = self.quests.len();
        pack.extend(pack_rows);
        let mut hide = HashSet::new();
        let mut server = 0;
        for mut p in pack {
            if p.not_on_server {
                hide.insert(p.flag);
                continue;
            }
            let Some(&at) = self.by_flag.get(&p.flag) else {
                p.server = tag.into();
                self.push(p);
                server += 1;
                continue;
            };
            // The master list's words win; the pack fills gaps and adds what only the server knows.
            let b = &mut self.quests[at];
            for (have, new) in [
                (&mut b.name, p.name),
                (&mut b.url, p.url),
                (&mut b.info, p.info),
                (&mut b.hint, p.hint),
            ] {
                if have.is_empty() {
                    *have = new;
                }
            }
            b.min_delta = p.min_delta.or(b.min_delta);
            b.max_solves = p.max_solves.or(b.max_solves);
            if !p.source.is_empty() {
                b.source = p.source;
            }
            if p.has_repeatable {
                b.repeatable = p.repeatable;
            }
        }
        let before = self.quests.len();
        self.quests
            .retain(|q| !q.server.is_empty() || !hide.contains(&q.flag));
        self.hidden_count = before - self.quests.len();
        retail -= self.hidden_count;
        self.retail_count = retail;
        self.server_count = server;
        self.reindex();

        let mut names: HashMap<String, u32> = HashMap::new();
        for q in &self.quests {
            *names.entry(q.name.to_lowercase()).or_default() += 1;
        }
        for q in &mut self.quests {
            q.name_shared = !q.name.is_empty() && names[&q.name.to_lowercase()] > 1;
        }
        self.revision += 1;
    }

    fn push(&mut self, q: Quest) {
        self.by_flag.insert(q.flag.clone(), self.quests.len());
        self.quests.push(q);
    }

    fn reindex(&mut self) {
        self.by_flag = self
            .quests
            .iter()
            .enumerate()
            .map(|(i, q)| (q.flag.clone(), i))
            .collect();
    }

    pub fn quests(&self) -> &[Quest] {
        &self.quests
    }

    pub fn get(&self, flag: &str) -> Option<&Quest> {
        let at = self.by_flag.get(&flag.to_lowercase())?;
        self.quests.get(*at)
    }

    /// The flag's row, or one made for a flag no list knows.
    pub fn get_or_unknown(&self, flag: &str) -> Quest {
        self.get(flag)
            .cloned()
            .unwrap_or_else(|| Quest::unknown(flag))
    }

    /// Adds a row for each held flag no list knows, and drops those no longer held.
    pub fn sync_discoveries(&mut self, flags: &FlagStore) {
        let before = self.quests.len();
        self.quests
            .retain(|q| !q.is_new || flags.get(&q.flag).is_some());
        let mut changed = before != self.quests.len();
        if changed {
            self.reindex();
        }
        for f in flags.flags().values() {
            if self.by_flag.contains_key(&f.key) {
                continue;
            }
            self.push(Quest {
                name: f.description.replace(['"', '\''], "").trim().into(),
                repeatable: f.repeat != 0,
                ..Quest::unknown(&f.key)
            });
            changed = true;
        }
        if changed {
            self.revision += 1;
        }
    }
}

/// Whether a downloaded list is a usable master list, or why not.
///
/// # Errors
/// It is empty, has no flag column, or has too few rows.
pub fn validate(text: &str) -> Result<(), String> {
    let mut lines = text.lines();
    let header = lines.next().ok_or("empty")?;
    if csv::Columns::of(header)
        .find(&["questflag", "flag"])
        .is_none()
    {
        return Err("no quest flag column".into());
    }
    let rows = lines.filter(|l| !l.trim().is_empty()).count();
    if rows < LEAST_ROWS {
        return Err(format!("only {rows} rows"));
    }
    Ok(())
}

/// A list's quests: `None` for one with no flag column or no rows.
fn read_rows(text: &str, pack: &str) -> Option<Vec<Quest>> {
    let (cols, rows) = csv::rows(text);
    let flag = Some(cols.find(&["questflag", "flag"])?);
    let server = cols.find(&["server", "world"]);
    let name = cols.find(&["quest", "questname", "name", "title"]);
    let url = cols.find(&["url", "link", "wiki"]);
    let info = cols.find(&["info", "notes", "description"]);
    let hint = cols.find(&["hint", "hints", "directions", "walkthrough"]);
    let repeat = cols.find(&["repeatable", "repeat"]);
    let delta = cols.find(&["mindelta"]);
    let max = cols.find(&["maxsolves"]);
    let source = cols.find(&["source"]);
    let not_on = cols.find(&["notonserver"]);
    let out: Vec<Quest> = rows
        .filter_map(|f| {
            let at = |i| csv::field(&f, i).to_owned();
            let key = at(flag).to_lowercase();
            (!key.is_empty()).then(|| Quest {
                flag: key,
                server: if pack.is_empty() {
                    at(server)
                } else {
                    pack.into()
                },
                name: at(name),
                url: at(url),
                info: at(info),
                hint: at(hint),
                repeatable: csv::is_true(csv::field(&f, repeat)),
                has_repeatable: !csv::field(&f, repeat).is_empty(),
                min_delta: csv::number(&f, delta).filter(|d| *d >= 0),
                max_solves: csv::number(&f, max),
                source: at(source),
                not_on_server: csv::is_true(csv::field(&f, not_on)),
                ..Quest::default()
            })
        })
        .collect();
    (!out.is_empty()).then_some(out)
}
