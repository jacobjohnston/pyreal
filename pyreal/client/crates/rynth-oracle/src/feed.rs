//! What RynthOracle reads from the web, given something that fetches: the AC Community Wiki's
//! quest pages and Oracle of Dereth's quest list. Both are off until the player turns them on.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use crate::catalog;
use crate::guide::{Contract, Guide, GuideQuest};
use crate::time;
use crate::wiki::{self, READER_VERSION, TITLES_PER_REQUEST};

pub const HOST: &str = "asheron.fandom.com";
const API: &str = "https://asheron.fandom.com/api.php";
const WIKI_BASE: &str = "https://asheron.fandom.com/wiki/";
/// Oracle of Dereth's master quest list.
pub const QUEST_LIST_URL: &str = "https://raw.githubusercontent.com/advis61/OracleOfDereth/master/OracleOfDereth/Resources/quests.csv";
/// A saved guide or list is looked at again after a day.
pub const REFRESH_AFTER: i64 = 86_400;
/// The gap to leave between two requests.
pub const REQUEST_GAP: Duration = Duration::from_millis(250);
/// The Quests category is a tree: at most this many categories are followed.
const MAX_CATEGORIES: usize = 400;
/// No read lists more pages than this.
const MAX_PAGES: usize = 5000;
/// No list goes on for more requests than this.
const MAX_PARTS: usize = 100;

/// What the feed reads and from where, said before the first read.
pub const WHAT_IT_READS: &str = "the quest, kill task, society quest and contract pages of the \
    AC Community Wiki, from https://asheron.fandom.com/api.php (public pages, no login; about a \
    thousand pages the first time, then only the pages edited since; requests a quarter second \
    apart). Nothing about you or your character is sent.";

/// Fetches an address as text, waiting as it needs to. An error is a sentence, or the stop.
pub trait Fetch {
    /// # Errors
    /// Nothing came back, or the read was stopped.
    fn get(&mut self, url: &str) -> Result<String, String>;
    /// What the read is on.
    fn status(&mut self, text: String);
}

/// "912 quests, 140 kill tasks, 54 society quests, 80 contracts (read 2026-12-30 14:05)".
pub fn summary(g: &Guide, offset: i32) -> String {
    let read = g.updated.map_or_else(String::new, |at| {
        format!(" (read {})", time::date_time(at, offset))
    });
    format!(
        "{} quests, {} kill tasks, {} society quests, {} contracts{read}",
        g.quests.len(),
        g.kill_tasks.len(),
        g.society.len(),
        g.contracts.len(),
    )
}

/// The saved guide wants reading: there is none, it is a day old, or an older reader made it.
pub fn due(g: &Guide, now: i64) -> bool {
    g.is_empty()
        || g.reader < READER_VERSION
        || g.updated.is_none_or(|at| now - at >= REFRESH_AFTER)
}

static RANK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|:\s*)(\w+)\s+Rank\b").expect("a fixed pattern"));

/// The rank a society category stands for: "Society Quests: Knight Rank" is Knight.
pub(crate) fn rank_of(category: &str) -> String {
    if let Some(m) = RANK.captures(category) {
        let word = m[1].to_lowercase();
        let mut chars = word.chars();
        return chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default();
    }
    if category.to_lowercase().contains("joining") {
        "Joining".into()
    } else {
        String::new()
    }
}

/// A category that lists items, people or pictures.
pub(crate) fn skip_category(category: &str) -> bool {
    let c = category.to_lowercase();
    c.contains("quest items")
        || c.contains("items") && !c.contains("quest")
        || ["npc", "images", "maps"].iter().any(|w| c.contains(w))
}

/// Reads the wiki: the pages listed now, with only those edited since `old` fetched.
///
/// # Errors
/// A request failed, or the wiki listed nothing.
pub fn read_wiki(old: &Guide, now: i64, web: &mut dyn Fetch) -> Result<(Guide, usize), String> {
    let mut titles = BTreeSet::new();
    let mut kill_tasks = BTreeSet::new();
    let mut contracts = BTreeSet::new();
    let mut society = BTreeMap::new();
    let mut add = |page: &str| {
        if titles.len() < MAX_PAGES {
            titles.insert(page.to_owned());
        }
    };

    web.status("listing the quest pages...".into());
    let boxed = [
        ("eititle", "Template:Quest_Summary"),
        ("einamespace", "0"),
        ("eilimit", "max"),
    ];
    for page in list(web, "embeddedin", &boxed)?.0 {
        add(&page);
    }
    walk(web, "Category:Quests", &mut |page, _| add(page))?;
    web.status("listing the kill tasks...".into());
    walk(web, "Category:Kill_Tasks", &mut |page, _| {
        kill_tasks.insert(page.to_owned());
        add(page);
    })?;
    web.status("listing the society quests...".into());
    walk(web, "Category:Society_Quests", &mut |page, category| {
        add(page);
        let rank = rank_of(category);
        if !rank.is_empty() {
            society
                .entry(page.to_lowercase())
                .or_insert_with(|| (page.to_owned(), rank));
        }
    })?;
    web.status("listing the contracts...".into());
    let members = [
        ("cmtitle", "Category:Contracts"),
        ("cmlimit", "max"),
        ("cmtype", "page"),
    ];
    for page in list(web, "categorymembers", &members)?.0 {
        add(&page);
        contracts.insert(page);
    }
    if titles.is_empty() {
        return Err("the wiki listed no quest pages".into());
    }

    let titles: Vec<String> = titles.into_iter().collect();
    let mut revisions = BTreeMap::new();
    for (at, batch) in titles.chunks(TITLES_PER_REQUEST).enumerate() {
        web.status(format!(
            "checking pages ({}/{})...",
            at * TITLES_PER_REQUEST,
            titles.len()
        ));
        let args = [
            ("action", "query"),
            ("prop", "info"),
            ("titles", &batch.join("|")),
        ];
        revisions.extend(wiki::last_revisions(&get(web, &args)?));
    }

    let changed = pages_to_read(old, &revisions);
    let mut quests = HashMap::new();
    let mut fresh_contracts = HashMap::new();
    for (at, batch) in changed.chunks(TITLES_PER_REQUEST).enumerate() {
        web.status(format!(
            "reading pages ({}/{})...",
            at * TITLES_PER_REQUEST,
            changed.len()
        ));
        let args = [
            ("action", "query"),
            ("prop", "revisions"),
            ("rvprop", "content|ids"),
            ("rvslots", "main"),
            ("titles", &batch.join("|")),
        ];
        for (title, rev, text) in wiki::contents(&get(web, &args)?) {
            if wiki::is_quest_page(&text) {
                let q = wiki::parse_quest(&title, &text, rev, WIKI_BASE);
                quests.insert(title, q);
            } else if contracts.contains(&title) && wiki::is_contract_page(&title, &text) {
                let c = wiki::parse_contract(&title, &text, rev, WIKI_BASE);
                fresh_contracts.insert(title, c);
            }
        }
    }
    let read = quests.len() + fresh_contracts.len();
    let mut g = merge(old, &revisions, quests, fresh_contracts, now);
    g.kill_tasks = kill_tasks.into_iter().collect();
    g.society = society;
    Ok((g, read))
}

/// The pages new or edited since the saved guide: the whole list when an older reader made it.
pub(crate) fn pages_to_read(old: &Guide, revisions: &BTreeMap<String, i64>) -> Vec<String> {
    let known: HashMap<&str, i64> = old
        .quests
        .iter()
        .map(|q| (q.title.as_str(), q.rev))
        .chain(old.contracts.iter().map(|c| (c.title.as_str(), c.rev)))
        .collect();
    let whole = old.reader < READER_VERSION;
    revisions
        .iter()
        .filter(|(title, rev)| {
            whole || **rev == 0 || known.get(title.as_str()).is_none_or(|have| have != *rev)
        })
        .map(|(title, _)| title.clone())
        .collect()
}

/// The new guide: each page listed now, as just read or else as saved. A page no longer listed goes.
pub(crate) fn merge(
    old: &Guide,
    listed: &BTreeMap<String, i64>,
    mut quests: HashMap<String, GuideQuest>,
    mut contracts: HashMap<String, Contract>,
    now: i64,
) -> Guide {
    for q in &old.quests {
        quests.entry(q.title.clone()).or_insert_with(|| q.clone());
    }
    for c in &old.contracts {
        contracts
            .entry(c.title.clone())
            .or_insert_with(|| c.clone());
    }
    let mut g = Guide {
        reader: READER_VERSION,
        source: HOST.into(),
        updated: Some(now),
        kill_tasks: old.kill_tasks.clone(),
        society: old.society.clone(),
        ..Guide::default()
    };
    for title in listed.keys() {
        g.quests.extend(quests.remove(title));
        g.contracts.extend(contracts.remove(title));
    }
    g.quests.sort_by_cached_key(|q| q.title.to_lowercase());
    g.contracts.sort_by_cached_key(|c| c.name.to_lowercase());
    g
}

/// A category's pages and, breadth first, those of the categories in it.
fn walk(web: &mut dyn Fetch, root: &str, page: &mut dyn FnMut(&str, &str)) -> Result<(), String> {
    let mut seen = HashSet::from([root.replace('_', " ").to_lowercase()]);
    let mut queue = VecDeque::from([root.to_owned()]);
    while let Some(category) = queue.pop_front() {
        if seen.len() > MAX_CATEGORIES {
            break;
        }
        let args = [
            ("cmtitle", category.as_str()),
            ("cmlimit", "max"),
            ("cmtype", "page|subcat"),
        ];
        let (pages, categories) = list(web, "categorymembers", &args)?;
        for p in pages {
            page(&p, &category);
        }
        for sub in categories {
            if !skip_category(&sub) && seen.insert(sub.to_lowercase()) {
                queue.push_back(sub);
            }
        }
    }
    Ok(())
}

/// A list's pages and categories, followed to its end.
fn list(
    web: &mut dyn Fetch,
    name: &str,
    args: &[(&str, &str)],
) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut pages, mut categories) = (Vec::new(), Vec::new());
    let mut more: Vec<(String, String)> = Vec::new();
    for _ in 0..MAX_PARTS {
        let mut all = vec![("action", "query"), ("list", name)];
        all.extend_from_slice(args);
        all.extend(more.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let answer =
            wiki::members(&get(web, &all)?, name).ok_or("the wiki's answer couldn't be read")?;
        pages.extend(answer.pages);
        categories.extend(answer.categories);
        more = answer.more;
        if more.is_empty() {
            break;
        }
    }
    Ok((pages, categories))
}

fn get(web: &mut dyn Fetch, args: &[(&str, &str)]) -> Result<String, String> {
    web.get(&format!("{}&maxlag=5", wiki::api_url(API, args)))
}

/// Looks for a newer quest list than `have`: its text when there is one, and what to say.
pub fn check_quest_list(have: Option<&str>, web: &mut dyn Fetch) -> (Option<String>, String) {
    let list = match web.get(QUEST_LIST_URL) {
        Ok(list) => list,
        Err(why) => {
            return (
                None,
                format!("Couldn't check for a newer quest list: {why}"),
            )
        }
    };
    if let Err(why) = catalog::validate(&list) {
        return (
            None,
            format!("The downloaded quest list was not usable ({why}); kept the current one."),
        );
    }
    if have == Some(list.as_str()) {
        return (None, "The quest list is up to date.".into());
    }
    (Some(list), "Downloaded a newer quest list.".into())
}
