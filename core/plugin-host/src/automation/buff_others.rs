//! Buff Others in the game: its settings file, the tells the frame's chat brings, the players in
//! sight, the post's name, and what is kept per character between logins (the post, the switch,
//! the settings changed in the window).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pyreal_automation::buff_others::{request, PkRule};
use pyreal_automation::{BuffOthersSettings, People, Person, Place, Profile, Restock, Tell};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::bitfield;

/// The chat text type of a tell to the character.
const TELL: u8 = 3;
/// How far players are looked for, in metres.
const LOOK_RANGE: f32 = 60.0;
/// How near a landmark must be to name the post after it, in metres.
const LANDMARK_RANGE: f32 = 15.0;

/// Buff Others' settings from `<settings>/automation/buff-others.toml`: `[[profiles]]` with
/// `name` and `families`, `range`, `come_closer_seconds`, `tries`, `cooldown_minutes`,
/// `line_max`, `ignore`, `friends`, `friends_first`, `pk` (everyone, non-pk or pk), `min_level`,
/// `max_level`, `own_buffs` (keep its casting buffs up; an older file's `own_profile` reads as
/// on for a profile's name and off for false), `mana_below`, `low_players`,
/// `vendor`, `restock_players`, `[[restock]]` with `name` and `count`, `post_reach`,
/// `walk_reach`, `advertise_minutes` and `advert` (the advert's own words).
#[must_use]
pub fn settings(text: &str) -> (BuffOthersSettings, Option<String>) {
    let mut s = BuffOthersSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("buff-others.toml could not be read: {e}"))),
    };
    let int = |k: &str, lo: i64, hi: i64| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .map(|n| u32::try_from(n.clamp(lo, hi)).unwrap_or(0))
    };
    #[allow(clippy::cast_possible_truncation)]
    let metres = |k: &str, lo: f64, hi: f64| {
        doc.get(k)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map(|m| m.clamp(lo, hi) as f32)
    };
    let names = |k: &str| -> Option<Vec<String>> {
        doc.get(k).and_then(toml::Value::as_array).map(|a| {
            a.iter()
                .filter_map(toml::Value::as_str)
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .collect()
        })
    };
    if let Some(rows) = doc.get("profiles").and_then(toml::Value::as_array) {
        let profiles: Vec<Profile> = rows
            .iter()
            .filter_map(toml::Value::as_table)
            .filter_map(|r| {
                let name = r.get("name")?.as_str()?.trim();
                // A profile is one word a player can tell.
                if name.is_empty() || name.contains(char::is_whitespace) {
                    return None;
                }
                let families = r
                    .get("families")?
                    .as_array()?
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned)
                    .collect();
                Some(Profile {
                    name: name.to_owned(),
                    families,
                })
            })
            .collect();
        if !profiles.is_empty() {
            // The owner's own profiles: the default bundles name the default ones.
            s.profiles = profiles;
            s.bundles = Vec::new();
        }
    }
    if let Some(m) = metres("range", 2.0, 60.0) {
        s.range = m;
    }
    if let Some(n) = int("come_closer_seconds", 5, 600) {
        s.come_closer = Duration::from_secs(u64::from(n));
    }
    if let Some(n) = int("tries", 1, 10) {
        s.tries = n;
    }
    if let Some(n) = int("cooldown_minutes", 0, 24 * 60) {
        s.rules.cooldown = Duration::from_secs(u64::from(n) * 60);
    }
    if let Some(n) = int("line_max", 1, 50) {
        s.rules.line_max = n as usize;
    }
    if let Some(v) = names("ignore") {
        s.rules.ignore = v;
    }
    if let Some(v) = names("friends") {
        s.friends = v;
    }
    if let Some(b) = doc.get("friends_first").and_then(toml::Value::as_bool) {
        s.rules.friends_first = b;
    }
    if let Some(p) = doc
        .get("pk")
        .and_then(toml::Value::as_str)
        .and_then(PkRule::parse)
    {
        s.rules.pk = p;
    }
    if let Some(n) = int("min_level", 0, 999) {
        s.rules.min_level = n;
    }
    if let Some(n) = int("max_level", 0, 999) {
        s.rules.max_level = (n > 0).then_some(n);
    }
    match doc.get("own_buffs").or_else(|| doc.get("own_profile")) {
        Some(toml::Value::Boolean(on)) => s.own_buffs = *on,
        Some(toml::Value::String(p)) if !p.trim().is_empty() => s.own_buffs = true,
        _ => {}
    }
    if let Some(n) = int("mana_below", 0, 95) {
        s.mana_below = n;
    }
    if let Some(n) = int("low_players", 0, 100) {
        s.low_players = n;
    }
    s.vendor = doc
        .get("vendor")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    if let Some(n) = int("restock_players", 1, 200) {
        s.restock_players = n;
    }
    if let Some(rows) = doc.get("restock").and_then(toml::Value::as_array) {
        for r in rows.iter().filter_map(toml::Value::as_table) {
            if let (Some(name), Some(count)) = (
                r.get("name").and_then(toml::Value::as_str),
                r.get("count").and_then(toml::Value::as_integer),
            ) {
                s.restock_extra.push(Restock {
                    name: name.to_owned(),
                    count: u32::try_from(count.clamp(0, 10_000)).unwrap_or(0),
                });
            }
        }
    }
    if let Some(m) = metres("post_reach", 1.0, 50.0) {
        s.post_reach = m;
    }
    if let Some(m) = metres("walk_reach", 0.0, 2000.0) {
        s.walk_reach = m;
    }
    if let Some(n) = int("advertise_minutes", 5, 24 * 60) {
        s.advertise_minutes = n;
    }
    s.advert = doc
        .get("advert")
        .and_then(toml::Value::as_str)
        .map(|a| {
            a.lines()
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(300)
                .collect::<String>()
        })
        .filter(|a| !a.is_empty());
    (s, None)
}

/// A tell to the character from a chat line's text: `Name tells you, "words"`, the name in the
/// clickable form when the server gave the teller's id.
#[must_use]
pub fn tell_of(body: &str) -> Option<Tell> {
    const SAYS: &str = " tells you, \"";
    let body = body.trim_end_matches('\n');
    let (from, id, rest) = if let Some(rest) = body.strip_prefix("<Tell:IIDString:") {
        let (id, rest) = rest.split_once(':')?;
        let (_, rest) = rest.split_once('>')?;
        let (name, rest) = rest.split_once("<\\Tell>")?;
        let rest = rest.strip_prefix(SAYS)?;
        (
            name.to_owned(),
            id.parse::<u32>().ok().filter(|i| *i != 0),
            rest,
        )
    } else {
        let at = body.find(SAYS)?;
        (body[..at].to_owned(), None, &body[at + SAYS.len()..])
    };
    let text = rest.strip_suffix('"')?;
    Some(Tell {
        from: from.trim().to_owned(),
        id,
        text: text.to_owned(),
    })
}

/// The tells to the character in this frame's chat.
#[must_use]
pub fn tells(frame: &HookFrame<'_>) -> Vec<Tell> {
    frame
        .chat
        .iter()
        .filter(|l| l.ty == TELL)
        .filter_map(|l| tell_of(&l.body))
        .collect()
}

fn place_of(p: &pyreal_primitives::Position) -> Place {
    Place {
        cell: p.cell.0,
        x: p.frame.origin.x,
        y: p.frame.origin.y,
        z: p.frame.origin.z,
    }
}

/// What player `id` holds that the client sees: a weapon, a caster or a shield, each with its
/// type and whether its appraisal says Unenchantable (ResistMagic 9999 or more). Held by its
/// description's wielder, or drawn in their hand (the physics parent a create or `0xF749` gives).
#[must_use]
pub fn held_by(
    world: &pyreal_client_model::World,
    id: ObjectId,
) -> Vec<pyreal_automation::buff_others::Held> {
    let mut items: Vec<ObjectId> = world
        .tables
        .weenies
        .iter()
        .filter(|(_, w)| w.pwd.wielder_id == Some(id))
        .map(|(item, _)| item)
        .collect();
    items.extend(world.physics_children(id));
    items.sort_by_key(|i| i.0);
    items.dedup();
    items
        .into_iter()
        .filter_map(|item| {
            let w = world.weenie(item)?;
            Some(pyreal_automation::buff_others::Held {
                id: item.0,
                name: w.pwd.name.clone(),
                item_type: w.inq_type(),
                unenchantable: crate::reads::int(world, item, 0x24).is_some_and(|r| r >= 9999),
            })
        })
        .collect()
}

/// The players in sight, with their level once appraised and whether each is a player killer,
/// what each holds, and the friends list.
#[must_use]
pub fn people(frame: &HookFrame<'_>) -> People {
    let world = frame.world;
    let mut players = Vec::new();
    if let (Some(me), Some(here)) = (world.player, frame.places.player()) {
        for (id, w) in world.tables.weenies.iter() {
            if id == me || w.pwd.bitfield & bitfield::PLAYER == 0 {
                continue;
            }
            let Some(at) = frame.places.object(id) else {
                continue;
            };
            if pyreal_primitives::position::distance(&here, &at) > LOOK_RANGE {
                continue;
            }
            let level = frame
                .view
                .appraisal(ObjectId(id.0))
                .and_then(|a| a.level)
                .and_then(|l| u32::try_from(l).ok())
                .filter(|l| *l > 0);
            players.push(Person {
                name: w.pwd.name.clone(),
                id: id.0,
                place: Some(place_of(&at)),
                level,
                player_killer: Some(w.pwd.bitfield & bitfield::PLAYER_KILLER_ANY != 0),
                buffs: None,
                wielded: held_by(world, id),
            });
        }
    }
    players.sort_by_key(|p| p.id);
    People {
        players,
        friends: frame.view.friends().into_iter().map(|f| f.name).collect(),
    }
}

/// The character's place now, as a post's text, named after a Life Stone or portal near by.
#[must_use]
pub fn post_here(frame: &HookFrame<'_>) -> Option<String> {
    let world = frame.world;
    let here = frame.places.player()?;
    let mut best: Option<(f32, String)> = None;
    for (id, w) in world.tables.weenies.iter() {
        let name = w.pwd.name.trim();
        let landmark =
            name.contains("Life Stone") || name.contains("Lifestone") || name.contains("Portal");
        if !landmark || w.pwd.container_id.is_some() {
            continue;
        }
        let Some(at) = frame.places.object(id) else {
            continue;
        };
        let d = pyreal_primitives::position::distance(&here, &at);
        if d <= LANDMARK_RANGE && best.as_ref().is_none_or(|(b, _)| d < *b) {
            best = Some((d, format!("the {name}")));
        }
    }
    let p = place_of(&here);
    let mut s = format!("{:08X} {:.2} {:.2} {:.2}", p.cell, p.x, p.y, p.z);
    if let Some((_, label)) = best {
        s.push('|');
        s.push_str(&label);
    }
    Some(s)
}

/// A tell line from the engine, checked before it goes: `/t Name, words` to a plain name, one
/// line within the chat limit.
#[must_use]
pub fn tell_line_ok(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("/t ") else {
        return false;
    };
    let Some((name, text)) = rest.split_once(", ") else {
        return false;
    };
    request::tellable(name)
        && !text.trim().is_empty()
        && pyreal_plugin_api::pace::chat_line_fits(line)
}

/// The AI answers' settings from the `[ai]` table of `buff-others.toml`: `model`
/// (`claude-haiku-5-5` or `claude-sonnet-5-5`), `daily_limit_cents`, `replies_per_player_hour`,
/// `seconds_between_requests`, `links` and `banned_words`. The window's choices, kept per
/// character, are laid over them ([`ai_option`]).
#[must_use]
pub fn ai_settings(text: &str) -> pyreal_automation::ai::AiSettings {
    let mut a = pyreal_automation::ai::AiSettings::default();
    let Ok(doc) = text.parse::<toml::Table>() else {
        return a;
    };
    let Some(t) = doc.get("ai").and_then(toml::Value::as_table) else {
        return a;
    };
    let int = |k: &str, lo: i64, hi: i64| {
        t.get(k)
            .and_then(toml::Value::as_integer)
            .map(|n| u64::try_from(n.clamp(lo, hi)).unwrap_or(0))
    };
    if let Some(m) = t
        .get("model")
        .and_then(toml::Value::as_str)
        .and_then(pyreal_automation::ai::Model::from_id)
    {
        a.model = m;
    }
    if let Some(c) = int("daily_limit_cents", 1, 10_000) {
        a.daily_limit = c * pyreal_automation::ai::CENT;
    }
    if let Some(n) = int("replies_per_player_hour", 1, 60) {
        a.per_player_hour = u32::try_from(n).unwrap_or(10);
    }
    if let Some(n) = int("seconds_between_requests", 1, 60) {
        a.gap = Duration::from_secs(n);
    }
    if let Some(l) = t.get("links").and_then(toml::Value::as_bool) {
        a.links = l;
    }
    if let Some(words) = t.get("banned_words").and_then(toml::Value::as_array) {
        a.banned = words
            .iter()
            .filter_map(toml::Value::as_str)
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
    }
    a
}

/// One of the window's AI choices laid over `a`: `ai_model`, `ai_daily_cents` or
/// `ai_per_player_hour`.
///
/// # Errors
/// Why the value was not taken.
pub fn ai_option(
    a: &mut pyreal_automation::ai::AiSettings,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let n = || {
        value
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("{key} takes a number"))
    };
    match key {
        "ai_model" => {
            a.model = pyreal_automation::ai::Model::from_id(value)
                .ok_or_else(|| format!("No model {value}."))?;
        }
        "ai_daily_cents" => a.daily_limit = n()?.clamp(1, 10_000) * pyreal_automation::ai::CENT,
        "ai_per_player_hour" => {
            a.per_player_hour = u32::try_from(n()?.clamp(1, 60)).unwrap_or(10);
        }
        _ => return Err(format!("AI answers have no setting {key}.")),
    }
    Ok(())
}

/// What is kept of Buff Others per character between logins: the switch, the post and the
/// settings changed in the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub on: bool,
    pub post: Option<String>,
    /// Settings changed in the window, by key.
    pub options: BTreeMap<String, String>,
}

/// The settings the window changes, which are kept per character.
pub const KEPT_OPTIONS: [&str; 11] = [
    "cooldown_minutes",
    "advertise_minutes",
    "advert",
    "line_max",
    "friends_first",
    "pk",
    "min_level",
    "ai_on",
    "ai_model",
    "ai_daily_cents",
    "ai_per_player_hour",
];

impl Kept {
    /// The file for `character` in the settings' `automation` folder.
    #[must_use]
    pub fn file(dir: &Path, character: &str) -> PathBuf {
        let safe: String = character
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        dir.join(format!("{safe}.buff-others.txt"))
    }

    /// Read from a file's text: `on yes|no`, `post <post>`, `<setting> <value>`, a tab apart.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut k = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('\t') else {
                continue;
            };
            let value = value.trim();
            match key {
                "on" => k.on = value == "yes",
                "post" if !value.is_empty() => k.post = Some(value.to_owned()),
                other if KEPT_OPTIONS.contains(&other) => {
                    k.options.insert(other.to_owned(), value.to_owned());
                }
                _ => {}
            }
        }
        k
    }

    /// Read from the `[kept.buff_others]` table of the character's file.
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let mut k = Self {
            on: t.get("on").and_then(toml::Value::as_bool).unwrap_or(false),
            post: t
                .get("post")
                .and_then(toml::Value::as_str)
                .filter(|p| !p.is_empty())
                .map(str::to_owned),
            options: BTreeMap::new(),
        };
        for o in KEPT_OPTIONS {
            if let Some(v) = t.get(o) {
                let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                k.options.insert(o.to_owned(), v);
            }
        }
        k
    }

    /// As the `[kept.buff_others]` table of the character's file.
    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let mut t = toml::Table::new();
        t.insert("on".into(), self.on.into());
        if let Some(p) = &self.post {
            t.insert("post".into(), p.as_str().into());
        }
        for (k, v) in &self.options {
            t.insert(k.clone(), v.as_str().into());
        }
        t
    }

    #[must_use]
    pub fn write(&self) -> String {
        let mut s = format!("on\t{}\n", if self.on { "yes" } else { "no" });
        if let Some(p) = &self.post {
            s.push_str(&format!("post\t{p}\n"));
        }
        for (k, v) in &self.options {
            s.push_str(&format!("{k}\t{v}\n"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ai_table_sets_its_settings_and_the_windows_choices_lay_over_it() {
        use pyreal_automation::ai::{Model, CENT};
        let a = ai_settings(
            "cooldown_minutes = 5\n[ai]\nmodel = \"claude-sonnet-5-5\"\ndaily_limit_cents = 250\n\
             replies_per_player_hour = 99\nseconds_between_requests = 0\nlinks = true\n\
             banned_words = [\" Scammer \", \"\"]\n",
        );
        assert_eq!(a.model, Model::Sonnet);
        assert_eq!(a.daily_limit, 250 * CENT);
        assert_eq!(a.per_player_hour, 60, "kept in bounds");
        assert_eq!(a.gap, Duration::from_secs(1), "kept in bounds");
        assert!(a.links);
        assert_eq!(a.banned, ["scammer"]);
        // No table, or nonsense: the defaults.
        assert_eq!(
            ai_settings(""),
            pyreal_automation::ai::AiSettings::default()
        );
        assert_eq!(
            ai_settings("[ai]\nmodel = \"gpt\""),
            pyreal_automation::ai::AiSettings::default()
        );
        let mut a = pyreal_automation::ai::AiSettings::default();
        ai_option(&mut a, "ai_model", "claude-sonnet-5-5").expect("model");
        ai_option(&mut a, "ai_daily_cents", "500").expect("limit");
        ai_option(&mut a, "ai_per_player_hour", "3").expect("per player");
        assert_eq!(
            (a.model, a.daily_limit, a.per_player_hour),
            (Model::Sonnet, 500 * CENT, 3)
        );
        assert!(
            ai_option(&mut a, "ai_key", "sk-ant-x").is_err(),
            "no key is ever a setting"
        );
        assert!(ai_option(&mut a, "ai_daily_cents", "lots").is_err());
        // Kept per character with the rest, and never a key.
        let mut k = Kept::default();
        for (key, v) in [
            ("ai_on", "yes"),
            ("ai_model", "claude-sonnet-5-5"),
            ("ai_daily_cents", "500"),
        ] {
            k.options.insert(key.into(), v.into());
        }
        assert_eq!(Kept::read(&k.write()), k);
        assert!(!Kept::read("ai_key\tsk-ant-secret\n")
            .write()
            .contains("sk-ant"));
    }

    #[test]
    fn buff_others_toml_sets_every_setting_and_keeps_numbers_in_bounds() {
        let (s, why) = settings(
            "range = 25\ncome_closer_seconds = 30\ntries = 2\ncooldown_minutes = 15\nline_max = 5\n\
             ignore = [\"Grib\", \" \"]\nfriends = [\"Borin\"]\nfriends_first = true\npk = \"non-pk\"\n\
             min_level = 20\nmax_level = 0\nown_profile = false\nmana_below = 40\nlow_players = 8\n\
             vendor = \"Archmage Cindrue\"\nrestock_players = 30\npost_reach = 3\nwalk_reach = 9999\n\
             [[profiles]]\nname = \"Archer\"\nfamilies = [\"Coordination Other\", \"Quickness Other\"]\n\
             [[profiles]]\nname = \"Two Words\"\nfamilies = [\"Strength Other\"]\n\
             [[restock]]\nname = \"Mana Potion\"\ncount = 20\n",
        );
        assert!(why.is_none());
        assert!((s.range - 25.0).abs() < f32::EPSILON);
        assert_eq!(s.come_closer, Duration::from_secs(30));
        assert_eq!(s.tries, 2);
        assert_eq!(s.rules.cooldown, Duration::from_secs(900));
        assert_eq!(s.rules.line_max, 5);
        assert_eq!(s.rules.ignore, ["Grib"]);
        assert_eq!(s.friends, ["Borin"]);
        assert!(s.rules.friends_first);
        assert_eq!(s.rules.pk, PkRule::NonPkOnly);
        assert_eq!((s.rules.min_level, s.rules.max_level), (20, None));
        assert!(!s.own_buffs, "an older file's own_profile = false");
        assert_eq!(
            (s.mana_below, s.low_players, s.restock_players),
            (40, 8, 30)
        );
        assert_eq!(s.vendor.as_deref(), Some("Archmage Cindrue"));
        assert_eq!(s.restock_extra[0].name, "Mana Potion");
        assert!((s.walk_reach - 2000.0).abs() < f32::EPSILON, "held to 2 km");
        // A profile named with two words can't be told, so it is left out.
        let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Archer"]);
        assert!(
            s.bundles.is_empty(),
            "the owner's own profiles: no default bundles"
        );
        let (d, why) = settings("line_max = [");
        assert!(why.is_some());
        assert_eq!(d.rules.line_max, 8);
        assert_eq!(
            d.profiles,
            pyreal_automation::buff_others::default_profiles(),
            "the default profiles"
        );
        assert_eq!(d.bundles.len(), 3, "melee, missile and mage");
    }

    #[test]
    fn own_buffs_reads_as_set_and_an_older_files_own_profile_still_reads() {
        assert!(settings("").0.own_buffs, "on by default");
        assert!(!settings("own_buffs = false\n").0.own_buffs);
        assert!(settings("own_buffs = true\n").0.own_buffs);
        assert!(settings("own_profile = \"Standard\"\n").0.own_buffs);
        assert!(!settings("own_profile = false\n").0.own_buffs);
        assert!(
            !settings("own_buffs = false\nown_profile = \"Standard\"\n")
                .0
                .own_buffs,
            "the new key first"
        );
    }

    #[test]
    fn buff_others_toml_sets_the_advert_and_its_interval_within_bounds() {
        let (s, _) = settings("advertise_minutes = 2\nadvert = \"  Buffs at the lifestone.  \"\n");
        assert_eq!(s.advertise_minutes, 5, "never under five minutes");
        assert_eq!(s.advert.as_deref(), Some("Buffs at the lifestone."));
        let (s, _) = settings("advertise_minutes = 30\nadvert = \"\"\n");
        assert_eq!((s.advertise_minutes, s.advert), (30, None));
        let (s, _) = settings("");
        assert_eq!((s.advertise_minutes, s.advert), (15, None), "the defaults");
    }

    #[test]
    fn a_tell_line_gives_its_teller_their_id_and_their_words() {
        let t = tell_of("<Tell:IIDString:1342185473:Alba>Alba<\\Tell> tells you, \"mage pls\"\n")
            .unwrap();
        assert_eq!(
            (t.from.as_str(), t.id, t.text.as_str()),
            ("Alba", Some(1_342_185_473), "mage pls")
        );
        let t = tell_of("Kaelis tells you, \"buffs\"").unwrap();
        assert_eq!(
            (t.from.as_str(), t.id, t.text.as_str()),
            ("Kaelis", None, "buffs")
        );
        // Words that look like the line's own shape stay words.
        let t = tell_of("Grib tells you, \"x\" Bob tells you, \"mage\"").unwrap();
        assert_eq!(t.from, "Grib");
        assert_eq!(t.text, "x\" Bob tells you, \"mage");
        for junk in [
            "You tell Alba, \"hi\"",
            "Alba says, \"mage\"",
            "",
            "tells you, \"x\"",
        ] {
            assert!(tell_of(junk).is_none(), "{junk}");
        }
    }

    #[test]
    fn only_a_tell_to_a_plain_name_within_the_limit_goes_out() {
        assert!(tell_line_ok("/t Alba, Done: 3 buffs cast on you."));
        for bad in [
            "/t Alba, ",
            "Alba, hi",
            "/say hi",
            "/t Alba, hi\n/quit",
            &format!("/t Alba, {}", "x".repeat(400)),
        ] {
            assert!(!tell_line_ok(bad), "{bad}");
        }
    }

    #[test]
    fn what_is_kept_per_character_reads_back_as_it_was_written() {
        let mut k = Kept {
            on: true,
            post: Some("A9B40031 96.00 96.00 0.00|the Life Stone".into()),
            options: BTreeMap::new(),
        };
        k.options.insert("line_max".into(), "5".into());
        assert_eq!(Kept::read(&k.write()), k);
        assert_eq!(Kept::read("colour\tred\non\tno\n"), Kept::default());
        assert!(Kept::file(Path::new("/s"), "Sir O'Brien").ends_with("Sir_O_Brien.buff-others.txt"));
    }
}
