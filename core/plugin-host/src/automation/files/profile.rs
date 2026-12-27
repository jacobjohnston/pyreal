//! The Profile file menu's Import: a RynthAi settings profile or monster list (`.json`) or a VTank
//! settings profile (`.usd`) made into a new profile named after the file, which is then loaded as
//! any profile is.
//!
//! A RynthAi profile is laid over the character's settings as New leaves them, as it holds every
//! setting and list of its own; a VTank profile is laid over them as they are, a monster rule or an
//! item of the same name replaced and the rest kept, as RynthSuite's importer does.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_automation::{character::Aim, Catalogue, Phase};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::platform::files;
use pyreal_plugin_api::BotFeature;

use super::super::{Ask, Native};
use super::bundle::{Bundle, Kind, LeftOut, Loaded, Part, WorldNames};
use super::import::{self, Content};
use super::layout::{self, Files, MAX_BYTES};
use super::named::{self, Done};

/// The most names said of what is left out for one reason.
const NAMES_SAID: usize = 40;
/// The most reasons told.
const LINES_SAID: usize = 24;
/// The most profiles of one name, numbered.
const NUMBERED: u32 = 1_000;

/// The world's spells and the character's items, for the numbers a file gives.
#[derive(Debug)]
pub struct Carried {
    catalogue: Option<Arc<Catalogue>>,
    items: BTreeMap<u32, String>,
}

impl WorldNames for Carried {
    fn family(&self, name: &str) -> Option<bool> {
        Some(!self.catalogue.as_ref()?.family_named(name).is_empty())
    }
    fn family_of_spell(&self, id: i64) -> Option<String> {
        let cat = self.catalogue.as_ref()?;
        let spell = cat.spells.get(&u32::try_from(id).ok()?)?;
        cat.family(&spell.family).map(|f| f.name.clone())
    }
    fn families_of_category(&self, id: i64) -> Vec<String> {
        let Some(cat) = &self.catalogue else {
            return Vec::new();
        };
        let names: BTreeSet<&String> = cat
            .families
            .iter()
            .filter(|(k, _)| i64::from(k.category) == id && k.aim != Aim::Other)
            .map(|(_, f)| &f.name)
            .collect();
        names.into_iter().cloned().collect()
    }
    fn item_name(&self, id: i64) -> Option<String> {
        // Both tools write an object's id as a signed number.
        let id = u32::try_from(id)
            .ok()
            .or_else(|| i32::try_from(id).ok().map(i32::cast_unsigned))?;
        self.items.get(&id).cloned()
    }
}

/// The word of `n` of a thing.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What tells a list's rows apart: a name in lower case, with a rule's expression or an item's id
/// beside it.
fn row_key(v: &toml::Value) -> String {
    let Some(t) = v.as_table() else {
        return v.as_str().unwrap_or_default().trim().to_lowercase();
    };
    ["name", "expression", "id"]
        .map(|k| match t.get(k) {
            Some(toml::Value::String(s)) => s.trim().to_lowercase(),
            Some(v) => v.to_string(),
            None => String::new(),
        })
        .join("\n")
}

/// Lay `incoming` over `into`: a table key by key, a list row by row, anything else in its place.
fn lay_over(into: &mut toml::Table, incoming: &toml::Table) {
    for (k, v) in incoming {
        match (into.get_mut(k), v) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => lay_over(a, b),
            (Some(toml::Value::Array(a)), toml::Value::Array(b)) => {
                let new: BTreeSet<String> = b.iter().map(row_key).collect();
                a.retain(|r| !new.contains(&row_key(r)));
                a.extend(b.iter().cloned());
            }
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The lists a RynthAi profile holds whole: what it doesn't name goes.
const WHOLE_LISTS: [(&str, &str); 6] = [
    ("auto_combat", "weapon"),
    ("auto_combat", "weapons"),
    ("auto_buff", "extra"),
    ("auto_buff", "skip"),
    ("trade_shop", "listing"),
    ("auto_trade", "accept_from"),
];

/// The new profile's tables: `now`, the character's settings, with the file's in them.
fn laid(now: toml::Table, b: &Bundle) -> toml::Table {
    let mut t = now;
    if b.kind == Kind::RynthSettings {
        t = named::fresh(t);
        for (section, key) in WHOLE_LISTS {
            if let Some(s) = t.get_mut(section).and_then(toml::Value::as_table_mut) {
                s.remove(key);
            }
        }
        if let Some(s) = t
            .get_mut("auto_combat")
            .and_then(|c| c.get_mut("summons"))
            .and_then(toml::Value::as_table_mut)
        {
            s.remove("essences");
        }
    }
    let monsters = b
        .sections
        .get("auto_combat")
        .is_some_and(|c| c.contains_key("monster"));
    if b.kind != Kind::Usd && monsters {
        if let Some(c) = t.get_mut("auto_combat").and_then(toml::Value::as_table_mut) {
            c.remove("monster");
        }
    }
    let incoming: toml::Table = b
        .sections
        .iter()
        .map(|(k, v)| (k.clone(), v.clone().into()))
        .collect();
    lay_over(&mut t, &incoming);
    t
}

/// The lines naming what did not come in, by reason.
#[must_use]
pub fn left_out_lines(left: &[LeftOut]) -> Vec<String> {
    let mut by: Vec<(&str, Vec<&str>)> = Vec::new();
    for l in left {
        match by.iter_mut().find(|(why, _)| *why == l.why) {
            Some((_, names)) => names.push(&l.name),
            None => by.push((&l.why, vec![&l.name])),
        }
    }
    let untold = by.len().saturating_sub(LINES_SAID);
    let last = (untold > 0).then(|| {
        let entries = if untold == 1 { "entry" } else { "entries" };
        format!("Skipped {untold} additional {entries} with invalid values.")
    });
    by.into_iter()
        .take(LINES_SAID)
        .map(|(why, names)| {
            let more = names.len().saturating_sub(NAMES_SAID);
            let said: Vec<String> = names
                .iter()
                .take(NAMES_SAID)
                .map(|n| import::shown(n))
                .collect();
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            format!("Not imported: {}{more}. {why}.", said.join(", "))
        })
        .chain(last)
        .collect()
}

/// What came in, counted: "12 monster rules, 5 listed items and 140 settings".
fn came_in(b: &Bundle) -> String {
    let rows = |section: &str, key: &str| {
        b.sections
            .get(section)
            .and_then(|t| t.get(key))
            .and_then(toml::Value::as_array)
            .map_or(0, Vec::len)
    };
    let essences = b
        .sections
        .get("auto_combat")
        .and_then(|t| t.get("summons"))
        .and_then(|t| t.get("essences"))
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let items = rows("auto_combat", "weapons")
        + essences
        + b.count(Part::BuffedItems)
        + b.count(Part::Heal)
        + b.count(Part::ItemLists);
    let mut parts = Vec::new();
    for (n, one, many) in [
        (b.count(Part::Monsters), "monster rule", "monster rules"),
        (items, "listed item", "listed items"),
        (
            b.count(Part::BuffChanges),
            "included or excluded buff",
            "included or excluded buffs",
        ),
        (b.count(Part::Options), "setting", "settings"),
    ] {
        if n > 0 {
            parts.push(count(n, one, many));
        }
    }
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    pyreal_automation::combat::and_list(&parts)
}

impl Native {
    /// What the world and the character's packs say of a file's numbers.
    pub(crate) fn names_for_import(&mut self, frame: &HookFrame<'_>) -> Carried {
        self.read_catalogue(frame);
        let mut items = BTreeMap::new();
        if let Some(me) = frame.world.player {
            let mut packs = vec![me];
            packs.extend(frame.view.contained_containers(me).iter().copied());
            for (id, w) in frame.world.tables.weenies.iter() {
                let held = w.pwd.container_id.is_some_and(|c| packs.contains(&c));
                if held || w.pwd.wielder_id == Some(me) {
                    items.insert(id.0, w.pwd.name.clone());
                }
            }
        }
        Carried {
            catalogue: self.catalogue.as_ref().map(|(_, c)| Arc::clone(c)),
            items,
        }
    }

    /// Choose the route, loot profile and meta the file had loaded where their folders have them.
    fn choose_loaded(f: &Files, b: &mut Bundle) {
        for l in std::mem::take(&mut b.loaded) {
            let (name, dir, exts, section, key, what): (_, _, &[&str], _, _, _) = match l {
                Loaded::Route(n) => (n, f.routes_dir(), &["nav"], "hunt", "route", "Nav"),
                Loaded::Loot(n) => (n, f.loot_dir(), &["utl"], "auto_loot", "profile", "Loot"),
                Loaded::Meta(n) => (n, f.metas_dir(), &["met", "af"], "metas", "chosen", "Meta"),
            };
            match named::list(&dir, exts, false)
                .into_iter()
                .find(|x| x.eq_ignore_ascii_case(&name))
            {
                Some(own) => {
                    b.set(section, key, own);
                    b.options.push(name);
                }
                None => b.leave_out(
                    name,
                    format!("Copy the file to the {what} folder and select it in Loaded Files"),
                ),
            }
        }
    }

    /// Import `text`, the file `file`, as a new profile and load it. Nothing it switches on runs
    /// until the player starts the macro.
    ///
    /// # Errors
    /// What to tell the player: why nothing changed.
    pub fn import_profile(
        &mut self,
        file: &str,
        text: &str,
        names: &dyn WorldNames,
    ) -> Result<Done, String> {
        let f = self
            .files
            .clone()
            .ok_or("The RynthSuite folder is missing. File operations are unavailable.")?;
        let shown = import::shown(file);
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        let not_one = || {
            format!(
                "{shown} is not a RynthAi (.json) or Virindi Tank (.usd) profile. No settings were changed."
            )
        };
        if !["json", "usd"].contains(&ext.to_ascii_lowercase().as_str()) {
            return Err(not_one());
        }
        let plan = import::read(file, text.as_bytes(), names)
            .map_err(|why| format!("{why} No settings were changed."))?;
        let Content::Settings(mut b) = plan.content else {
            return Err(not_one());
        };
        if b.options.is_empty() && b.sections.is_empty() {
            return Err(format!(
                "{shown} contains no settings. No settings were changed."
            ));
        }
        Self::choose_loaded(&f, &mut b);
        // Keep Hunting goes on and off with Auto-Combat.
        let combat = b.switches.contains(&(BotFeature::Combat, true));
        if !combat && b.switches.contains(&(BotFeature::CombatUnattended, true)) {
            b.switches
                .retain(|(f, _)| *f != BotFeature::CombatUnattended);
            b.leave_out(
                "KeepHuntingAfterDeath",
                "Keep Hunting After Death requires Auto-Combat, which is disabled in this profile",
            );
        }
        let table = laid(self.settings_as_profile()?, &b);
        if layout::write_doc(&table).len() > MAX_BYTES {
            return Err(format!(
                "{shown} exceeds the maximum profile size. No settings were changed."
            ));
        }
        let dir = named::profiles_dir(&f);
        let name = named::clean_name(stem).unwrap_or_else(|_| "Imported".to_owned());
        let (name, path) = std::iter::once(name.clone())
            .chain((2..NUMBERED).map(|n| format!("{name} {n}")))
            .map(|n| {
                let path = named::named_path(&dir, &n);
                (n, path)
            })
            .find(|(_, p)| !files::exists(p))
            .ok_or_else(|| {
                format!("Too many profiles share the name {name}. No settings were changed.")
            })?;
        named::write_table(&path, &table).map_err(|e| format!("{e}. No settings were changed."))?;
        let meta = b
            .sections
            .get("metas")
            .is_some_and(|t| t.contains_key("chosen"));
        let loaded = self.load_imported(&f, &name, meta);
        let mut done = loaded.inspect_err(|_| {
            let _ = files::remove_file(&path);
        })?;
        done.line = format!(
            "Imported {shown} as {name} with {}. The new profile is active.{}",
            came_in(&b),
            done.line.split_once("now.").map_or("", |(_, rest)| rest)
        );
        done.notes = left_out_lines(&b.left_out);
        done.display = std::mem::take(&mut b.display);
        self.switch_imported(&b.switches, &mut done);
        Ok(done)
    }

    /// The file's switches asked for, held by a pause unless a run is under way with all it has on.
    fn switch_imported(&mut self, switches: &[(BotFeature, bool)], done: &mut Done) {
        let going = matches!(self.engine.phase(), Phase::Running)
            && switches.iter().all(|(f, on)| !on || self.engine.is_on(*f));
        // Off before on, and Auto-Combat before what goes with it.
        let mut order = switches.to_vec();
        order.sort_by_key(|(f, on)| (*on, *f != BotFeature::Combat));
        // Not as the player's own click, which drops the route with Navigation.
        self.asks
            .extend(order.iter().map(|(f, on)| Ask::Switch(*f, *on)));
        if !going && order.iter().any(|(_, on)| *on) {
            self.ask(Ask::Pause);
            done.notes.insert(
                0,
                "The macro is stopped. Select Start to resume.".to_owned(),
            );
        }
    }
}
