//! Importing a file from the import folder: read it into what it brings, report what comes in,
//! what is left out and how the world's rules apply, and write it into the character's settings
//! as one step that can be undone. The Profile file menu's Import ([`super::profile`]) reads by
//! [`read`]; no window calls the rest.

use std::path::PathBuf;

use pyreal_client_runtime::platform::files;
use pyreal_plugin_api::{BotFeature, GateContext, PolicyOrigin, WorldPolicy};

use super::bundle::{is_private, strip_private, Bundle, Kind, LeftOut, Part, WorldNames, SECTIONS};
use super::layout::{safe_name, write_file, Files};
use super::seed::SeedRow;

/// The most bytes a file imported may hold: as much as a file given to a plugin.
pub const MAX_BYTES: usize = crate::import::MAX_BYTES;

/// What a file is, by what it holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Settings for the character's features.
    Settings(Bundle),
    /// A loot profile, kept as it is: its rules, and the names of those that hold what never
    /// matches here.
    Loot { rules: usize, never: Vec<String> },
    /// A route, kept as it is: its waypoints, and how many of each kind.
    Route {
        points: usize,
        kinds: Vec<(String, usize)>,
    },
    /// Learned damage rows for the weakness table.
    Seed { rows: Vec<SeedRow>, world: String },
    /// A meta, kept as it is in the Meta folder and never turned on: its states and rules, and
    /// its file's extension.
    Meta {
        states: usize,
        rules: usize,
        ext: String,
    },
}

/// A file read and ready to import.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Its name in the import folder.
    pub file: String,
    pub content: Content,
    /// The file's text, for a loot profile or a route copied as it is.
    pub text: String,
}

/// Why a file is not read at all, for the kinds no import takes.
fn refused_kind(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "dll" => "Pyreal does not run Decal plugins. They require the Windows retail client. Use Pyreal's built-in features or Luau plugins instead",
        "xml" => "Of Mag-Tools' files, only its loot profiles (.utl) are read",
        "lua" | "luau" | "ubs" => "Scripts are code and run as plugins, under the plugin permissions",
        _ => return None,
    })
}

/// Read `bytes`, the file `name` from the import folder, into what it brings.
///
/// # Errors
/// Over [`MAX_BYTES`], a kind no import takes, or it does not read; the line says why or where.
pub fn read(name: &str, bytes: &[u8], names: &dyn WorldNames) -> Result<Plan, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!(
            "{} is over {} MB, the most a file imported may hold.",
            shown(name),
            MAX_BYTES >> 20
        ));
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if let Some(why) = refused_kind(&ext) {
        return Err(format!("{} isn't imported. {why}.", shown(name)));
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    let bad = |e: String| format!("{} could not be read: {e}.", shown(name));
    let content = match ext.as_str() {
        "usd" => Content::Settings(super::usd::bundle(&super::usd::read(&text).map_err(bad)?, names)),
        "json" => {
            let looks_seed = text.contains("\"Entries\"") && text.contains("\"Elements\"");
            if looks_seed {
                let (rows, world) = super::seed::read(&text).map_err(bad)?;
                Content::Seed { rows, world }
            } else {
                let (kind, v) = super::rynth::read(&text).map_err(bad)?;
                Content::Settings(super::rynth::bundle(kind, &v, names))
            }
        }
        "toml" => Content::Settings(pyreal_bundle(&text).map_err(bad)?),
        "utl" => {
            let p = crate::loot::Profile::read(&text).map_err(|e| bad(e.0))?;
            let never = p
                .rules
                .iter()
                .filter(|r| r.conditions().iter().any(|c| c.contains("never matches")))
                .map(|r| r.name.clone())
                .collect();
            Content::Loot {
                rules: p.rules.len(),
                never,
            }
        }
        "nav" => {
            let r = crate::navfile::parse(&text).map_err(bad)?;
            let mut kinds: Vec<(String, usize)> = Vec::new();
            let points = r.get("points").as_list().map_or(0, <[_]>::len);
            for p in r.get("points").as_list().into_iter().flatten() {
                let k = p.get("kind").as_str().unwrap_or("point").to_owned();
                match kinds.iter_mut().find(|(n, _)| *n == k) {
                    Some(e) => e.1 += 1,
                    None => kinds.push((k, 1)),
                }
            }
            Content::Route { points, kinds }
        }
        "met" | "af" => {
            let v = crate::automation::metas::parse(&text).map_err(bad)?;
            let r = crate::automation::metas::report(&v);
            Content::Meta {
                states: r.states,
                rules: r.rules,
                ext,
            }
        }
        _ => {
            return Err(format!(
                "{} isn't a kind of file Pyreal imports: settings profiles (.usd), RynthAi files (.json), Pyreal settings (.toml), loot profiles (.utl), routes (.nav) and metas (.met and .af).",
                shown(name)
            ))
        }
    };
    let keep_text = matches!(
        content,
        Content::Loot { .. } | Content::Route { .. } | Content::Meta { .. }
    );
    Ok(Plan {
        file: name.to_owned(),
        content,
        text: if keep_text { text } else { String::new() },
    })
}

/// A file's name as the window shows it: at most 60 characters, no control characters.
pub(crate) fn shown(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    if name.chars().count() > 60 {
        format!("{n}…")
    } else {
        n
    }
}

/// A Pyreal settings export read into what it brings: the feature tables it holds, without the
/// keys no import takes.
///
/// # Errors
/// Not Pyreal settings, or written by a newer Pyreal.
pub fn pyreal_bundle(text: &str) -> Result<Bundle, String> {
    let doc = super::layout::read_doc(text)?;
    let mut b = Bundle::new(Kind::Pyreal);
    for (section, v) in doc {
        if section == "exported" {
            continue;
        }
        let Some(t) = v.as_table() else {
            b.leave_out(section, "It isn't a feature's settings");
            continue;
        };
        if !SECTIONS.iter().any(|(s, _)| *s == section) {
            b.leave_out(section, "Pyreal has no feature by this name");
            continue;
        }
        let mut t = t.clone();
        let private: Vec<String> = t.keys().filter(|k| is_private(k)).cloned().collect();
        for k in private {
            b.leave_out(
                format!("{section}.{k}"),
                "This stays with the character it was exported from",
            );
        }
        strip_private(&mut t);
        for (k, v) in &t {
            if Part::of(&section, k) == Part::Options {
                b.options.push(format!("{section}.{k}"));
            }
            if k == "monster" {
                for r in v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(toml::Value::as_table)
                {
                    // A part of a name names no one creature.
                    let part = r.get("match").and_then(toml::Value::as_str) == Some("part");
                    if let Some(n) = r
                        .get("name")
                        .and_then(toml::Value::as_str)
                        .filter(|n| !part && !n.is_empty())
                    {
                        b.names.push(("monster", n.to_owned()));
                    }
                }
            }
        }
        b.sections.insert(section, t);
    }
    Ok(b)
}

/// How the world's rules stand for a feature, as the window's chip says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleChip {
    Allowed,
    AtTheKeyboard,
    NotAllowed,
    Unknown,
}

impl RuleChip {
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Allowed => "Allowed",
            Self::AtTheKeyboard => "Attended only",
            Self::NotAllowed => "Not allowed",
            Self::Unknown => "Unknown",
        }
    }
}

/// The report the window shows before anything is changed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub file: String,
    /// The kind of file, in words.
    pub kind: String,
    /// The character it goes into: "Mira on Thistledown".
    pub into: String,
    /// What comes in, with how much.
    pub rows: Vec<(String, String)>,
    /// What is left out, by name, and why.
    pub left_out: Vec<LeftOut>,
    /// Names this world doesn't have: what kind of name, the name.
    pub not_in_world: Vec<(String, String)>,
    /// Each feature the file sets: its line and its chip.
    pub rules: Vec<(BotFeature, String, RuleChip)>,
}

/// Plural `word` for `n`.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What each feature's settings are called in a rules line.
fn what_for(f: BotFeature) -> &'static str {
    match f {
        BotFeature::Combat => "The monster rules are",
        BotFeature::SelfBuff => "The buff settings are",
        BotFeature::Vitals => "The healing settings and item lists are",
        BotFeature::Loot => "The loot settings are",
        BotFeature::VendorTrip => "The selling settings are",
        BotFeature::Follow => "The follow settings are",
        _ => "The settings are",
    }
}

/// The report for `plan` going into `character` on `world`, under the world's rules.
#[must_use]
pub fn report(
    plan: &Plan,
    character: &str,
    world: &str,
    policy: &WorldPolicy,
    origin: &PolicyOrigin,
    names: &dyn WorldNames,
) -> Report {
    let mut r = Report {
        file: shown(&plan.file),
        into: format!("{character} on {world}"),
        ..Report::default()
    };
    let mut features = Vec::new();
    match &plan.content {
        Content::Settings(b) => {
            r.kind = b.kind.words().to_owned();
            for p in Part::ALL {
                let n = b.count(p);
                if n == 0 {
                    continue;
                }
                let label = if p == Part::Options && b.kind == Kind::Usd {
                    "Options, by their Virindi Tank names".to_owned()
                } else if p == Part::Options && b.kind != Kind::Pyreal {
                    "Options, by their RynthAi names".to_owned()
                } else {
                    p.name().to_owned()
                };
                r.rows.push((label, n.to_string()));
            }
            r.left_out.clone_from(&b.left_out);
            let mut seen = std::collections::BTreeSet::new();
            for (what, name) in &b.names {
                if !seen.insert((*what, name.to_ascii_lowercase())) {
                    continue;
                }
                let has = match *what {
                    "monster" => names.creature(name),
                    "spell" => {
                        if name.starts_with("spell ") {
                            Some(false)
                        } else {
                            names.family(name)
                        }
                    }
                    _ => None,
                };
                if has == Some(false) {
                    r.not_in_world.push(((*what).to_owned(), name.clone()));
                }
            }
            features = b.features();
        }
        Content::Loot { rules, never } => {
            r.kind = "A loot profile".into();
            r.rows.push((
                "Loot rules for Auto-Loot and Auto-Sell".into(),
                rules.to_string(),
            ));
            for n in never {
                r.left_out.push(LeftOut {
                    name: n.clone(),
                    why: "This rule names a color, a palette or a buff-computed value, which never match here".into(),
                });
            }
            features = vec![BotFeature::Loot];
        }
        Content::Route { points, kinds } => {
            r.kind = "A route".into();
            r.rows.push(("Waypoints".into(), points.to_string()));
            for (k, n) in kinds {
                if matches!(k.as_str(), "jump" | "use_npc" | "vendor") {
                    r.left_out.push(LeftOut {
                        name: count(*n, &format!("{k} waypoint"), &format!("{k} waypoints")),
                        why: "Pyreal's route following can't do these yet; they are kept in the route".into(),
                    });
                }
            }
        }
        Content::Meta { states, rules, .. } => {
            r.kind = "A meta. It goes to your Meta folder, and nothing turns it on".into();
            r.rows.push(("States".into(), states.to_string()));
            r.rows.push(("Rules".into(), rules.to_string()));
        }
        Content::Seed { rows, world: from } => {
            r.kind = "A RynthSuite damage seed".into();
            r.rows.push((
                "Creatures' damage rows for the weakness table".into(),
                rows.len().to_string(),
            ));
            if !from.is_empty() && !from.eq_ignore_ascii_case(world) {
                r.left_out.push(LeftOut {
                    name: format!("Made on {from}"),
                    why: "The rows are kept, marked with where they came from; creatures this world doesn't have do nothing".into(),
                });
            }
            features = vec![BotFeature::Combat];
        }
    }
    let ctx = GateContext::default();
    for f in features {
        let g = pyreal_plugin_api::bots::gate(policy, origin, f, None, &ctx);
        let (line, chip) = if g.is_refused() {
            (
                format!(
                    "{} saved for {}. {world} doesn't allow {}, so its switch stays greyed.",
                    what_for(f),
                    f.name(),
                    f.name()
                ),
                RuleChip::NotAllowed,
            )
        } else if g.is_allowed() && !pyreal_plugin_api::bots::published_rule(policy, f) {
            (
                format!(
                    "{} saved for {}. {world} hasn't published a rule for {}.",
                    what_for(f),
                    f.name(),
                    f.name()
                ),
                RuleChip::Unknown,
            )
        } else if g.is_allowed() {
            (
                format!(
                    "{} saved for {}. {world} allows {}.",
                    what_for(f),
                    f.name(),
                    f.name()
                ),
                RuleChip::Allowed,
            )
        } else {
            (
                format!(
                    "{} saved for {}. {world} allows {} only while you are at the keyboard.",
                    what_for(f),
                    f.name(),
                    f.name()
                ),
                RuleChip::AtTheKeyboard,
            )
        };
        r.rules.push((f, line, chip));
    }
    r
}

/// What an import changed, to put back: each file written, with what it held before (none when
/// it was not there).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Undo {
    pub file: String,
    pub before: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl Undo {
    /// Put every file back as it was.
    ///
    /// # Errors
    /// A file could not be written or removed.
    pub fn restore(&self) -> Result<(), String> {
        for (p, bytes) in &self.before {
            match bytes {
                Some(b) => write_file(p, b)?,
                None if files::exists(p) => {
                    files::remove_file(p).map_err(|e| format!("{}: {e}", p.display()))?
                }
                None => {}
            }
        }
        Ok(())
    }
}

fn snapshot(paths: &[PathBuf]) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    paths
        .iter()
        .map(|p| {
            (
                p.clone(),
                files::exists(p).then(|| files::read(p).ok()).flatten(),
            )
        })
        .collect()
}

/// Merge `incoming` into `into`: a table into a table key by key, anything else replacing.
fn merge(into: &mut toml::Table, incoming: &toml::Table) {
    for (k, v) in incoming {
        match (into.get_mut(k), v) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The file name a loot profile or route is kept under: safe, with its extension.
#[must_use]
pub fn kept_name(file: &str, ext: &str) -> String {
    let stem = file
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file)
        .rsplit_once('.')
        .map_or(file, |(s, _)| s);
    format!("{}.{ext}", safe_name(stem))
}

/// Import `plan` into the character's settings, `seed` taking learned rows: what to undo.
///
/// # Errors
/// A file could not be written, or one the import would change was written by a newer Pyreal.
pub fn apply(
    plan: &Plan,
    f: &Files,
    seed: &mut dyn super::seed::LearnedRows,
    seed_path: &std::path::Path,
) -> Result<Undo, String> {
    let mut doc = f.load();
    let mut paths = vec![f.character_path()];
    let mut copy: Option<(PathBuf, &str)> = None;
    match &plan.content {
        Content::Settings(b) => {
            for (section, t) in &b.sections {
                let mut cur = doc.section(section);
                merge(&mut cur, t);
                doc.set_section(section, cur);
            }
        }
        Content::Loot { .. } => {
            let name = kept_name(&plan.file, "utl");
            let to = f.loot_dir().join(&name);
            let mut cur = doc.section("auto_loot");
            cur.insert("profile".into(), name.into());
            doc.set_section("auto_loot", cur);
            paths.push(to.clone());
            copy = Some((to, &plan.text));
        }
        Content::Route { .. } => {
            let to = f.routes_dir().join(kept_name(&plan.file, "nav"));
            paths = vec![to.clone()];
            copy = Some((to, &plan.text));
        }
        Content::Meta { ext, .. } => {
            let to = f.metas_dir().join(kept_name(&plan.file, ext));
            paths = vec![to.clone()];
            copy = Some((to, &plan.text));
        }
        Content::Seed { rows, .. } => {
            let undo = Undo {
                file: plan.file.clone(),
                before: snapshot(&[seed_path.to_owned()]),
            };
            seed.learn(rows)?;
            return Ok(undo);
        }
    }
    let writes_doc = !matches!(plan.content, Content::Route { .. } | Content::Meta { .. });
    if writes_doc {
        for kind in super::layout::LIST_KINDS {
            if doc.lists.contains_key(kind) {
                paths.push(f.list_path(kind, &doc.list_name(kind)));
            }
        }
    }
    let undo = Undo {
        file: plan.file.clone(),
        before: snapshot(&paths),
    };
    if let Some((to, text)) = copy {
        write_file(&to, text.as_bytes())?;
    }
    if writes_doc {
        if let Err(e) = doc.save(f) {
            let _ = undo.restore();
            return Err(e);
        }
    }
    Ok(undo)
}

/// The kits, potions and food the character's item lists name, for Auto-Heal to use first.
#[must_use]
pub fn assist_names(doc: &super::layout::Doc) -> Vec<String> {
    doc.section("items")
        .get("assist")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        .filter(|r| {
            matches!(
                r.get("kind").and_then(toml::Value::as_str),
                Some("kit" | "health" | "stamina" | "mana")
            )
        })
        .filter_map(|r| {
            r.get("name")
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        })
        .collect()
}
