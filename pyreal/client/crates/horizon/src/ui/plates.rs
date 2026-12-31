//! Health bars in the names over creatures: what each bar may show, from what the player has
//! seen. The game sends a creature's health only for the selection, on each change and every few
//! seconds, so only the target's name has a health bar; another shows its name, level and debuffs.
//! A world with the health bars extension sends every creature's health, so every bar is live, and
//! players have bars too; DreamWeave sends that of monsters and pets. An assess
//! gives the creature's level and, when it succeeds, its maximum health, so the bar can read
//! "118 / 190". The player's own debuffs on it come from the game's "You cast ... on ..." lines,
//! timed by the spell's duration in the data. A line names the creature only, so a debuff goes on
//! the one the spell was last cast at under that name, else the selection of that name. Corrosion
//! and Corruption fly, and show only where the one they hit is sure ([`Plates::struck`]). The effects the player's Dirty Fighting sets off go on the body they
//! landed on. DreamWeave sends everyone's debuffs on the creatures about, which show in place of
//! the player's own.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_primitives::ObjectId;

use crate::art::AcArt as _;
use crate::ui::awareness::{HealthBars, Settings, PLATES_FEATURE};
use crate::ui::game::{BlipKind, CastAt, GameState, Nameplate, Relation};

/// How long one that hit the player counts as an attacker, in seconds.
pub const ATTACKER_SECONDS: f64 = 20.0;
/// The spell bit for a beneficial spell, which never shows as a debuff.
const BENEFICIAL: u32 = 0x4;
/// The most debuffs over a name; a count stands for the rest.
pub const MOST_OVER_NAME: usize = 6;
/// How long a spell cast at a creature waits for the game's line saying it landed, in seconds.
const CAST_SECONDS: f64 = 20.0;
/// How long a bolt takes at most from the cast to its hit, in seconds.
const BOLT_SECONDS: f64 = 7.0;

/// What the game's assess told of a creature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Assessed {
    /// Its maximum health, from an assess that succeeded.
    pub max_health: Option<u32>,
    pub level: Option<u32>,
}

/// One of the player's own debuffs on a creature.
#[derive(Debug, Clone, PartialEq)]
pub struct Debuff {
    /// The creature it went on.
    pub on: ObjectId,
    pub spell: String,
    /// The spell's icon in the data, and its category: a newer spell of the same category
    /// replaces the older.
    pub icon: u32,
    pub category: u32,
    pub ends: f64,
    pub lasts: f64,
}

/// How much longer a server makes the player's debuffs than the game does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Longer {
    /// What its own augmentations add, as a part of the spell's duration.
    pub added: f64,
    /// Its damage over time spells last longer too. One cast again while it runs lasts its plain
    /// duration, and only where that is more than what is left.
    pub over_time: bool,
}

/// The ranks of Archmage's Endurance, each a fifth longer for the player's own spells.
const ENDURANCE: u32 = 238;

/// A spell's facts a debuff needs.
#[derive(Debug, Clone, Copy)]
struct SpellFacts {
    icon: u32,
    category: u32,
    duration: f64,
    /// It does damage over time, which Archmage's Endurance does not make longer.
    over_time: bool,
    beneficial: bool,
    flies: Flies,
}

/// How a spell gets to what it lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flies {
    /// It lands on what it was cast at.
    Not,
    /// One bolt, at what it was cast at: Corrosion.
    One,
    /// Several bolts, spread out: Corruption.
    Several,
}

/// What a creature's bar shows this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Its health share, live for the target; `None` shows the name and level alone.
    pub share: Option<f32>,
    /// Its health and maximum, once an assess has given the maximum.
    pub numbers: Option<(u32, u32)>,
    pub level: Option<u32>,
    /// The debuffs on it, the first [`MOST_OVER_NAME`], and how many more there are.
    pub debuffs: Vec<Shown>,
    pub more: usize,
}

/// A debuff as a bar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub spell: String,
    pub icon: u32,
    /// The share of its time left, and its seconds left; `None` for one with no end.
    pub left: f32,
    pub seconds: Option<f64>,
}

/// What the health bars remember across frames.
#[derive(Debug, Default)]
pub struct Plates {
    /// Who hit the player, by name, and when.
    hits: Vec<(String, f64)>,
    /// Who hit the player, by id from a world that names them, and when.
    hit_by: Vec<(ObjectId, f64)>,
    debuffs: Vec<Debuff>,
    /// The spells cast at creatures lately, and when.
    casts: Vec<(CastAt, f64)>,
    /// The count of casts last taken from the game state.
    cast_count: u64,
    spells: Option<Arc<HashMap<String, SpellFacts>>>,
    /// The same facts and each spell's name by its id, for the debuffs a world sends.
    by_id: Option<Arc<HashMap<u32, (String, SpellFacts)>>>,
    /// What the server the session is on adds to the player's debuffs.
    pub longer: Longer,
}

/// Spells DreamWeave sends for its own class abilities, by the ability's name.
const DREAMWEAVE_NAMES: [(u32, &str); 2] = [
    (6324, "Hunter's Mark"),
    (5947, "Pocket Sand or Dirty Fighting"),
];

impl Plates {
    /// The character left the world: what it cast and what hit it are not the next one's.
    pub fn left_world(&mut self) {
        self.hits.clear();
        self.hit_by.clear();
        self.debuffs.clear();
        self.casts.clear();
    }

    /// Plates that know these spells (name, icon, category, seconds) in place of the data's spell
    /// table, for tests and pictures.
    #[doc(hidden)]
    #[must_use]
    pub fn knowing(spells: &[(&str, u32, u32, f64)]) -> Self {
        let facts = spells.iter().map(|&(name, icon, category, duration)| {
            let f = SpellFacts {
                icon,
                category,
                duration,
                over_time: name.contains(CURSE),
                beneficial: false,
                flies: Flies::Not,
            };
            (name.to_owned(), f)
        });
        // By id they are numbered from 1, as listed.
        Self {
            by_id: Some(Arc::new((1..).zip(facts.clone()).collect())),
            spells: Some(Arc::new(facts.collect())),
            ..Self::default()
        }
    }

    /// Keep up with this frame: who hit the player and the player's casts.
    pub fn follow(&mut self, state: &GameState, time: f64, art: &crate::art::Art) {
        if state.debuff_feed.is_some() && self.by_id.is_none() {
            self.by_id = Some(Arc::new(spell_facts(art, |id, _| id).unwrap_or_default()));
        }
        self.hits.retain(|(_, at)| time - *at < ATTACKER_SECONDS);
        self.hit_by.retain(|(_, at)| time - *at < ATTACKER_SECONDS);
        for h in &state.damage_hits {
            if Some(ObjectId(h.target)) == state.player_id && h.attacker != h.target {
                let by = ObjectId(h.attacker);
                self.hit_by.retain(|(id, _)| *id != by);
                self.hit_by.push((by, time));
            }
        }
        self.debuffs.retain(|d| d.ends > time);
        if let Some(cast) = &state.cast_at {
            if cast.count != self.cast_count {
                self.cast_count = cast.count;
                self.casts.push((cast.clone(), time));
            }
        }
        self.casts.retain(|(_, at)| time - *at < CAST_SECONDS);
        for line in crate::ui::combat_numbers::frame_lines(state) {
            let said = crate::ui::combat_numbers::without_timestamp(line.text.trim());
            if let Some(name) = said.strip_suffix(" resists your spell") {
                self.bolt_resisted(name, art);
            }
            if let Some(r) = crate::ui::combat_numbers::read(line.chat_type, &line.text) {
                use crate::ui::combat_numbers::{Over, Side};
                if let (Side::Incoming, Some(Over::Named(name))) = (r.hit.side, &r.by) {
                    self.hits.push((name.clone(), time));
                }
                continue;
            }
            if let Some((spell, name)) = cast_on(&line.text) {
                let facts = self.spell(spell, art);
                let Some(f) = facts.filter(|f| !f.beneficial && f.duration > 0.0) else {
                    continue;
                };
                let on = match f.flies {
                    Flies::Not => self.cast_at(spell, name, state),
                    flies => self.struck(spell, name, flies, state, time),
                };
                // Under a stronger one that shows, it does nothing: the stronger one stays.
                let under = |on| {
                    surpassed_by(&line.text)
                        .is_some_and(|by| self.debuffs.iter().any(|d| d.on == on && d.spell == by))
                };
                if let Some(on) = on.filter(|on| !under(*on)) {
                    if let Some(f) = self.lasting(on, spell, f, state, time) {
                        self.put(on, spell, f, time);
                    }
                }
            }
        }
    }

    /// The player's own Dirty Fighting effects among this frame's procs, as debuffs on the
    /// bodies they landed on.
    pub fn landed(
        &mut self,
        landed: &[crate::ui::procs::Landed],
        time: f64,
        art: &crate::art::Art,
    ) {
        use crate::ui::combat_numbers::Side;
        use crate::ui::procs::Proc;
        for l in landed {
            let (Proc::Dirty(_, spell), Side::Outgoing) = (l.proc, l.side) else {
                continue;
            };
            if let Some(f) = self.spell(spell, art).filter(|f| f.duration > 0.0) {
                self.put(l.on, spell, f, time);
            }
        }
    }

    /// `f` with the time `spell` lasts on `on` as the player cast it at `time`; `None` where one
    /// that runs there already lasts longer.
    fn lasting(
        &self,
        on: ObjectId,
        spell: &str,
        f: SpellFacts,
        state: &GameState,
        time: f64,
    ) -> Option<SpellFacts> {
        if f.over_time && !self.longer.over_time {
            return Some(f);
        }
        let mut running = self.debuffs.iter().filter(|d| d.on == on);
        if let Some(d) = running.find(|d| f.over_time && d.spell == spell) {
            return (time + f.duration > d.ends).then_some(f);
        }
        let info = state.character_info.as_ref();
        let ranks = info.and_then(|c| c.aug_ints.get(&ENDURANCE).copied());
        let times = 1.0 + f64::from(ranks.unwrap_or(0).max(0)) * 0.2 + self.longer.added;
        Some(SpellFacts {
            duration: f.duration * times,
            ..f
        })
    }

    /// Put `spell` on `on` from `time`, in place of one of its category there.
    fn put(&mut self, on: ObjectId, spell: &str, f: SpellFacts, time: f64) {
        self.debuffs
            .retain(|d| !(d.on == on && (d.category == f.category || d.spell == spell)));
        self.debuffs.push(Debuff {
            on,
            spell: spell.to_owned(),
            icon: f.icon,
            category: f.category,
            ends: time + f.duration,
            lasts: f.duration,
        });
    }

    /// The creature named `name` that `spell` just landed on: the last one it was cast at by that
    /// name, else the last one anything was, else the selection when it has that name. `None` when
    /// none is.
    fn cast_at(&self, spell: &str, name: &str, state: &GameState) -> Option<ObjectId> {
        let named = || self.casts.iter().rev().filter(|(c, _)| c.name == name);
        named()
            .find(|(c, _)| c.spell == spell)
            .or_else(|| named().next())
            .map(|(c, _)| c.on)
            .or_else(|| {
                state
                    .target
                    .as_ref()
                    .filter(|t| t.name == name)
                    .map(|t| t.id)
            })
    }

    /// One named `name` resisted a spell: the first bolt cast at that name is in the air no more.
    fn bolt_resisted(&mut self, name: &str, art: &crate::art::Art) {
        let first = (0..self.casts.len()).find(|&i| {
            let cast = &self.casts[i].0;
            let spell = cast.spell.clone();
            cast.name == name
                && self
                    .spell(&spell, art)
                    .is_some_and(|f| f.flies != Flies::Not)
        });
        if let Some(i) = first {
            self.casts.remove(i);
        }
    }

    /// The creature named `name` that a bolt of `spell` just hit. A bolt cast at a creature passes
    /// through every other, so a single one hit what it was cast at; the outer bolts of a spread
    /// hit whatever they meet, so it is known only with one of that name about. `None` where it may
    /// have been another.
    fn struck(
        &mut self,
        spell: &str,
        name: &str,
        flies: Flies,
        state: &GameState,
        time: f64,
    ) -> Option<ObjectId> {
        let one = |mut ids: Vec<ObjectId>| {
            ids.sort_unstable();
            ids.dedup();
            <[ObjectId; 1]>::try_from(ids).ok().map(|[id]| id)
        };
        let aimed: Vec<ObjectId> = self
            .casts
            .iter()
            .filter(|(c, at)| c.name == name && c.spell == spell && time - *at < BOLT_SECONDS)
            .map(|(c, _)| c.on)
            .collect();
        let on = if flies == Flies::One && !aimed.is_empty() {
            one(aimed)
        } else {
            let about = state.targets.iter().chain(&state.blips);
            let about = about.filter(|b| b.name == name).map(|b| b.id);
            let selected = state.target.iter().filter(|t| t.name == name);
            one(about.chain(selected.map(|t| t.id)).chain(aimed).collect())
        }?;
        // The next line is another bolt's.
        self.casts
            .retain(|(c, _)| !(c.on == on && c.spell == spell));
        Some(on)
    }

    /// The facts of the spell named `name`, from the data's spell table, read once.
    fn spell(&mut self, name: &str, art: &crate::art::Art) -> Option<SpellFacts> {
        if self.spells.is_none() {
            let facts = spell_facts(art, |_, name| name.to_owned()).unwrap_or_default();
            self.spells = Some(Arc::new(facts.into_values().collect()));
        }
        self.spells.as_ref()?.get(name).copied()
    }

    /// Whether `name` hit the player in the last [`ATTACKER_SECONDS`].
    #[must_use]
    pub fn attacked_by(&self, name: &str) -> bool {
        self.hits.iter().any(|(n, _)| n == name)
    }

    /// Whether the body of `plate` hit the player in the last [`ATTACKER_SECONDS`], by its id where
    /// the world names who hit, else by its name.
    fn attacker(&self, plate: &Nameplate) -> bool {
        self.hit_by.iter().any(|(id, _)| *id == plate.id) || self.attacked_by(&plate.name)
    }

    /// The debuffs on `on`, oldest first, where the settings and the world show them: with Health
    /// Bars on and Creature Debuff Bars ticked. The nameplates and the target bar both show these:
    /// everyone's from a world that sends them with Show Debuffs on All Monsters ticked, else the
    /// player's own, the casts' and Dirty Fighting's alike.
    #[must_use]
    pub fn debuffs_on(
        &self,
        on: ObjectId,
        state: &GameState,
        settings: Settings,
        time: f64,
    ) -> Vec<Shown> {
        if !settings.bar_debuffs
            || settings.health_bars == HealthBars::Off
            || !state.allows_feature(PLATES_FEATURE)
        {
            return Vec::new();
        }
        if let Some(feed) = settings.sent_debuffs(state) {
            return self.sent_on(feed.get(&on).map_or(&[], Vec::as_slice));
        }
        self.debuffs
            .iter()
            .filter(|d| d.on == on && d.ends > time)
            .map(|d| {
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: a share.
                let left = ((d.ends - time) / d.lasts.max(1.0)).clamp(0.0, 1.0) as f32;
                Shown {
                    spell: d.spell.clone(),
                    icon: d.icon,
                    left,
                    seconds: Some(d.ends - time),
                }
            })
            .collect()
    }

    /// The debuffs a world sent as they show; a spell the data does not have is left out.
    fn sent_on(&self, sent: &[(u32, Option<f64>)]) -> Vec<Shown> {
        let Some(by_id) = &self.by_id else {
            return Vec::new();
        };
        sent.iter()
            .filter_map(|(id, seconds)| {
                let (name, facts) = by_id.get(id)?;
                let named = DREAMWEAVE_NAMES.iter().find(|(i, _)| i == id);
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: a share.
                let left = seconds.map_or(1.0, |s| {
                    (s / facts.duration.max(1.0)).clamp(0.0, 1.0) as f32
                });
                Some(Shown {
                    spell: named.map_or_else(|| name.clone(), |(_, n)| (*n).to_owned()),
                    icon: facts.icon,
                    left,
                    seconds: *seconds,
                })
            })
            .collect()
    }

    /// The debuffs over the name of `on`, the first [`MOST_OVER_NAME`], and how many more.
    fn over_name(
        &self,
        on: ObjectId,
        state: &GameState,
        settings: Settings,
        time: f64,
    ) -> (Vec<Shown>, usize) {
        let mut debuffs = self.debuffs_on(on, state, settings, time);
        let more = debuffs.len().saturating_sub(MOST_OVER_NAME);
        debuffs.truncate(MOST_OVER_NAME);
        (debuffs, more)
    }

    /// The bar over `plate`, where the settings and the world have one there.
    #[must_use]
    pub fn bar(
        &self,
        plate: &Nameplate,
        state: &GameState,
        settings: Settings,
        time: f64,
    ) -> Option<Bar> {
        if !state.allows_feature(PLATES_FEATURE) || settings.health_bars == HealthBars::Off {
            return None;
        }
        let target = state.target.as_ref().filter(|t| t.id == plate.id);
        // A world that sends every creature's health has bars over players too.
        let feed = state.health_feed;
        // A pet that can't be fought has one where DreamWeave sends its health.
        let pet = !feed && state.healths.contains_key(&plate.id);
        let hostile = plate.kind == BlipKind::Creature
            || target.is_some_and(|t| matches!(t.relation, Relation::Hostile | Relation::Engaged));
        let creature = match plate.kind {
            BlipKind::Creature => true,
            BlipKind::Player | BlipKind::Fellow => feed,
            BlipKind::Selected => target.is_some_and(|t| match t.relation {
                Relation::Hostile | Relation::Engaged => true,
                Relation::Player => feed,
                Relation::Npc => pet,
                Relation::Object => false,
            }),
            BlipKind::Npc => pet,
            _ => false,
        };
        if !creature {
            return None;
        }
        let shown = match settings.health_bars {
            HealthBars::Off => false,
            HealthBars::Target => plate.selected,
            // Any monster may attack; pets and players at peace wait for All Nearby.
            HealthBars::Attackers => {
                plate.selected || self.attacker(plate) || monster(plate, state)
            }
            HealthBars::All => true,
        };
        if !shown {
            // A world that sends everyone's debuffs has them over the creatures with no bar too,
            // unless the player asked for the target's alone.
            if settings.sent_debuffs(state).is_none()
                || settings.health_bars == HealthBars::Target
                || plate.kind == BlipKind::Npc
            {
                return None;
            }
            let (debuffs, more) = self.over_name(plate.id, state, settings, time);
            return (!debuffs.is_empty()).then_some(Bar {
                share: None,
                numbers: None,
                level: None,
                debuffs,
                more,
            });
        }
        let assessed = state.assessed.get(&plate.id).copied().unwrap_or_default();
        // Only a share the world sends now: the target's, or any from a world with the feed.
        let share = target
            .and_then(|t| t.health)
            .or_else(|| state.healths.get(&plate.id).copied())
            .or_else(|| {
                let told = state.told_healths.get(&plate.id);
                told.filter(|_| settings.nearby_health && hostile).copied()
            });
        let numbers = share.zip(assessed.max_health).map(|(s, max)| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: health.
            let now = (s.clamp(0.0, 1.0) * max as f32).round() as u32;
            (now, max)
        });
        let (debuffs, more) = self.over_name(plate.id, state, settings, time);
        Some(Bar {
            share,
            numbers,
            level: assessed.level.or_else(|| target.and_then(|t| t.level)),
            debuffs,
            more,
        })
    }
}

/// Whether `plate` is over a monster: a creature that can be fought and is no one's pet.
fn monster(plate: &Nameplate, state: &GameState) -> bool {
    plate.kind == BlipKind::Creature && !state.pets_near.contains_key(&plate.id)
}

/// The stronger spell already there, in the game's line for one that landed under it: "You cast
/// Corrosion V on Drudge Ravener, but it is surpassed by Corrosion VII".
fn surpassed_by(text: &str) -> Option<&str> {
    let (_, by) = text.trim().rsplit_once(", but it is surpassed by ")?;
    Some(by.trim_end_matches(['.', '!']))
}

/// The spell and its target in the game's line for a spell the player cast on someone:
/// "You cast Imperil Other VI on Drudge Ravener" and what may follow after a comma.
#[must_use]
pub fn cast_on(text: &str) -> Option<(&str, &str)> {
    let s = crate::ui::combat_numbers::without_timestamp(text.trim());
    let rest = s.strip_prefix("You cast ")?;
    let (spell, on) = rest.split_once(" on ")?;
    let on = on.split(',').next()?.trim_end_matches(['.', '!']).trim();
    (on != "yourself" && !on.is_empty() && !spell.is_empty()).then_some((spell, on))
}

/// The damage over time spell that lands on what it is cast at.
const CURSE: &str = "Destructive Curse";

/// Each spell's name and facts by `key` of its id and name, from the spell table of the data the
/// art holds.
fn spell_facts<K: Eq + std::hash::Hash>(
    art: &crate::art::Art,
    key: impl Fn(u32, &str) -> K,
) -> Option<HashMap<K, (String, SpellFacts)>> {
    use pyreal_assets::Decode as _;
    use pyreal_primitives::AssetSource as _;
    let store = art.ac_data()?;
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table =
        pyreal_assets::tables::SpellTable::decode_payload(id, &store.read(id).ok()?).ok()?;
    Some(
        table
            .spells
            .iter()
            .map(|(id, s)| {
                let facts = SpellFacts {
                    icon: s.icon,
                    category: s.category,
                    duration: s.lasts().unwrap_or(0.0),
                    over_time: s.is_enchantment_bolt() || s.name.contains(CURSE),
                    beneficial: s.bitfield & BENEFICIAL != 0,
                    flies: match s.is_enchantment_bolt() {
                        false => Flies::Not,
                        true if s.description.starts_with("Sends a bolt ") => Flies::One,
                        true => Flies::Several,
                    },
                };
                (key(*id, &s.name), (s.name.clone(), facts))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::awareness::Settings;
    use crate::ui::game::{ChatLine, Target};

    fn plate(id: u32, name: &str, kind: BlipKind, selected: bool) -> Nameplate {
        Nameplate {
            id: ObjectId(id),
            name: name.into(),
            x: 0.0,
            y: 0.0,
            kind,
            selected,
            bounds: crate::draw::Rect::new(0.0, 0.0, 1.0, 1.0),
            distance: None,
            nearness: 1.0,
        }
    }

    #[test]
    fn leaving_the_world_forgets_the_casts_and_the_attackers() {
        let mut plates = Plates::default();
        plates.debuffs.push(Debuff {
            on: ObjectId(7),
            spell: "Imperil Other VI".into(),
            icon: 1,
            category: 2,
            ends: 100.0,
            lasts: 60.0,
        });
        plates.hits.push(("Drudge Ravener".into(), 1.0));
        plates.left_world();
        assert!(plates.debuffs.is_empty() && !plates.attacked_by("Drudge Ravener"));
    }

    /// Plates that know one debuff, Imperil Other VI, lasting a minute.
    fn knowing_imperil() -> Plates {
        let facts = SpellFacts {
            icon: 0x0600_1234,
            category: 2,
            duration: 60.0,
            over_time: false,
            beneficial: false,
            flies: Flies::Not,
        };
        Plates {
            spells: Some(Arc::new(HashMap::from([(
                "Imperil Other VI".to_owned(),
                facts,
            )]))),
            ..Plates::default()
        }
    }

    fn drudge(id: u32) -> Target {
        Target {
            id: ObjectId(id),
            name: "Drudge Ravener".into(),
            relation: Relation::Engaged,
            ..Target::default()
        }
    }

    /// The player's `count`th cast: `spell` at the Drudge Ravener `on`.
    fn cast(count: u64, on: u32, spell: &str) -> CastAt {
        CastAt {
            count,
            on: ObjectId(on),
            name: "Drudge Ravener".into(),
            spell: spell.into(),
        }
    }

    fn landed() -> Vec<ChatLine> {
        vec![ChatLine {
            chat_type: u8::try_from(pyreal_client_model::chat::text_type::MAGIC).unwrap_or(0),
            text: "You cast Imperil Other VI on Drudge Ravener".into(),
            window: 0,
        }]
    }

    /// The debuff icons over each of two Drudge Ravener, 7 and 8.
    fn icons(plates: &Plates, state: &GameState) -> [usize; 2] {
        let settings = Settings {
            health_bars: HealthBars::All,
            ..Settings::default()
        };
        [7, 8].map(|id| {
            plates
                .bar(
                    &plate(id, "Drudge Ravener", BlipKind::Creature, false),
                    state,
                    settings,
                    3.0,
                )
                .map_or(0, |b| b.debuffs.len())
        })
    }

    #[test]
    fn of_two_creatures_of_one_name_only_the_one_debuffed_shows_it() {
        let art = crate::art::Art::empty();
        let mut plates = knowing_imperil();
        let mut state = GameState {
            target: Some(drudge(7)),
            cast_at: Some(cast(1, 7, "Imperil Other VI")),
            ..GameState::default()
        };
        plates.follow(&state, 1.0, &art);
        state.new_chat = landed();
        plates.follow(&state, 2.0, &art);
        assert_eq!(icons(&plates, &state), [1, 0]);
    }

    #[test]
    fn a_debuff_stays_on_the_one_cast_at_when_the_selection_moves_to_its_namesake() {
        let art = crate::art::Art::empty();
        let mut plates = knowing_imperil();
        let mut state = GameState {
            target: Some(drudge(7)),
            cast_at: Some(cast(1, 7, "Imperil Other VI")),
            ..GameState::default()
        };
        plates.follow(&state, 1.0, &art);
        state.target = Some(drudge(8));
        state.new_chat = landed();
        plates.follow(&state, 2.0, &art);
        assert_eq!(icons(&plates, &state), [1, 0]);
        // Cast at the other next, it has its own; the first keeps its.
        state.new_chat.clear();
        state.cast_at = Some(cast(2, 8, "Imperil Other VI"));
        plates.follow(&state, 2.5, &art);
        state.new_chat = landed();
        plates.follow(&state, 2.6, &art);
        assert_eq!(icons(&plates, &state), [1, 1]);
    }

    #[test]
    fn with_no_cast_known_a_debuff_goes_on_the_selection_of_that_name_alone() {
        let art = crate::art::Art::empty();
        let mut plates = knowing_imperil();
        let mut state = GameState {
            target: Some(drudge(8)),
            new_chat: landed(),
            ..GameState::default()
        };
        plates.follow(&state, 2.0, &art);
        assert_eq!(icons(&plates, &state), [0, 1]);
        // Neither cast at nor selected: no creature gets it.
        let mut plates = knowing_imperil();
        state.target = None;
        plates.follow(&state, 2.0, &art);
        assert_eq!(icons(&plates, &state), [0, 0]);
    }

    /// Plates that know Corrosion V and VII, Corruption V and Destructive Curse V.
    fn knowing_void() -> Plates {
        let facts = |category, duration, flies| SpellFacts {
            icon: 0x0600_1234,
            category,
            duration,
            over_time: true,
            beneficial: false,
            flies,
        };
        Plates {
            spells: Some(Arc::new(HashMap::from([
                ("Corrosion V".to_owned(), facts(637, 15.0, Flies::One)),
                ("Corrosion VII".to_owned(), facts(637, 15.0, Flies::One)),
                ("Corruption V".to_owned(), facts(638, 30.0, Flies::Several)),
                (
                    "Destructive Curse V".to_owned(),
                    facts(636, 30.0, Flies::Not),
                ),
            ]))),
            ..Plates::default()
        }
    }

    /// A world of these Drudge Raveners, 7 selected.
    fn raveners(ids: &[u32]) -> GameState {
        GameState {
            target: Some(drudge(7)),
            targets: ids
                .iter()
                .map(|&id| crate::ui::game::Blip {
                    id: ObjectId(id),
                    dx: 0.0,
                    dy: 10.0,
                    kind: BlipKind::Creature,
                    colour: 0,
                    shape: 0,
                    name: "Drudge Ravener".into(),
                })
                .collect(),
            ..GameState::default()
        }
    }

    /// The game's lines, one frame.
    fn say(plates: &mut Plates, state: &mut GameState, time: f64, lines: &[&str]) {
        state.new_chat = lines
            .iter()
            .map(|l| ChatLine {
                text: (*l).into(),
                ..landed().remove(0)
            })
            .collect();
        plates.follow(state, time, &crate::art::Art::empty());
        state.new_chat.clear();
    }

    /// Each debuff on `id` at `time`, with its whole seconds left.
    fn on(plates: &Plates, state: &GameState, id: u32, time: f64) -> Vec<(String, f64)> {
        plates
            .debuffs_on(ObjectId(id), state, Settings::default(), time)
            .into_iter()
            .map(|d| (d.spell, d.seconds.unwrap_or(-1.0).round()))
            .collect()
    }

    /// The character has two ranks of Archmage's Endurance.
    fn enduring(state: &mut GameState) {
        let mut info = pyreal_client_contract::view::CharacterInfo::default();
        info.aug_ints.insert(ENDURANCE, 2);
        state.character_info = Some(info);
    }

    #[test]
    fn archmage_s_endurance_makes_a_debuff_last_longer_and_no_damage_over_time() {
        let mut plates = knowing_imperil();
        let mut state = raveners(&[7]);
        enduring(&mut state);
        let imperil = ["You cast Imperil Other VI on Drudge Ravener"];
        say(&mut plates, &mut state, 1.0, &imperil);
        let lasts = |left| [("Imperil Other VI".to_owned(), left)];
        assert_eq!(on(&plates, &state, 7, 1.0), lasts(84.0));
        // A server's own augmentations add to it.
        plates.longer.added = 0.3;
        say(&mut plates, &mut state, 2.0, &imperil);
        assert_eq!(on(&plates, &state, 7, 2.0), lasts(102.0));

        let mut plates = knowing_void();
        let curse = ["You cast Destructive Curse V on Drudge Ravener"];
        say(&mut plates, &mut state, 1.0, &curse);
        let lasts = |left| [("Destructive Curse V".to_owned(), left)];
        assert_eq!(on(&plates, &state, 7, 1.0), lasts(30.0));
    }

    #[test]
    fn where_damage_over_time_lasts_longer_one_cast_again_early_changes_nothing() {
        let mut plates = knowing_void();
        plates.longer = Longer {
            added: 0.3,
            over_time: true,
        };
        let mut state = raveners(&[7]);
        enduring(&mut state);
        let curse = ["You cast Destructive Curse V on Drudge Ravener"];
        let lasts = |left| [("Destructive Curse V".to_owned(), left)];
        say(&mut plates, &mut state, 0.0, &curse);
        assert_eq!(on(&plates, &state, 7, 0.0), lasts(51.0));
        // 41 seconds are left, more than the spell's own 30.
        say(&mut plates, &mut state, 10.0, &curse);
        assert_eq!(on(&plates, &state, 7, 10.0), lasts(41.0));
        // 11 are left: it lasts its own 30 from here.
        say(&mut plates, &mut state, 40.0, &curse);
        assert_eq!(on(&plates, &state, 7, 40.0), lasts(30.0));
        // Once it has ended, it is a first cast again.
        say(&mut plates, &mut state, 71.0, &curse);
        assert_eq!(on(&plates, &state, 7, 71.0), lasts(51.0));
    }

    #[test]
    fn corrosion_shows_beside_destructive_curse_from_when_it_lands_until_it_ends() {
        let mut plates = knowing_void();
        let mut state = raveners(&[7]);
        state.cast_at = Some(cast(1, 7, "Destructive Curse V"));
        say(
            &mut plates,
            &mut state,
            1.0,
            &["You cast Destructive Curse V on Drudge Ravener"],
        );
        state.cast_at = Some(cast(2, 7, "Corrosion V"));
        say(&mut plates, &mut state, 3.0, &[]);
        let curse = |left| ("Destructive Curse V".to_owned(), left);
        let corrosion = |left| ("Corrosion V".to_owned(), left);
        // Still in the air, and nothing for one that is resisted.
        say(
            &mut plates,
            &mut state,
            5.0,
            &["Drudge Ravener resists your spell"],
        );
        assert_eq!(on(&plates, &state, 7, 5.0), [curse(26.0)]);
        state.cast_at = Some(cast(3, 7, "Corrosion V"));
        say(&mut plates, &mut state, 6.0, &[]);
        say(
            &mut plates,
            &mut state,
            9.0,
            &["You cast Corrosion V on Drudge Ravener"],
        );
        assert_eq!(on(&plates, &state, 7, 9.0), [curse(22.0), corrosion(15.0)]);
        // Cast again before it ends, it starts anew, once.
        state.cast_at = Some(cast(4, 7, "Corrosion V"));
        say(&mut plates, &mut state, 16.0, &[]);
        let again = "You cast Corrosion V on Drudge Ravener, refreshing Corrosion V";
        say(&mut plates, &mut state, 19.0, &[again]);
        assert_eq!(on(&plates, &state, 7, 19.0), [curse(12.0), corrosion(15.0)]);
        say(&mut plates, &mut state, 34.1, &[]);
        assert!(on(&plates, &state, 7, 34.1).is_empty());
    }

    #[test]
    fn a_bolt_shows_only_where_the_one_it_hit_is_sure() {
        // Which Raveners are about, whom it was cast at, and who shows it.
        let (one, many) = ("Corrosion V", "Corruption V");
        for (spell, about, aimed, shows) in [
            (one, &[7][..], Some(7), Some(7)),
            (many, &[7], Some(7), Some(7)),
            // It passes through the others; the outer bolts of a spread may hit them.
            (one, &[7, 8, 9], Some(8), Some(8)),
            (many, &[7, 8, 9], Some(8), None),
            // Cast at something of another name: the only Ravener about took an outer bolt.
            (many, &[7], None, Some(7)),
            (many, &[7, 8, 9], None, None),
        ] {
            let mut plates = knowing_void();
            let mut state = raveners(about);
            state.cast_at = Some(match aimed {
                Some(id) => cast(1, id, spell),
                None => CastAt {
                    name: "Mosswart Mire".into(),
                    ..cast(1, 5, spell)
                },
            });
            say(&mut plates, &mut state, 1.0, &[]);
            let line = format!("You cast {spell} on Drudge Ravener");
            say(&mut plates, &mut state, 3.0, &[&line]);
            let shown: Vec<u32> = [7, 8, 9]
                .into_iter()
                .filter(|id| !on(&plates, &state, *id, 3.0).is_empty())
                .collect();
            assert_eq!(
                shown,
                Vec::from_iter(shows),
                "{spell} at {aimed:?} among {about:?}"
            );
        }
    }

    #[test]
    fn corrosion_cast_at_one_after_another_goes_on_each_and_shows_when_it_is_selected() {
        let mut plates = knowing_void();
        let mut state = raveners(&[7, 8]);
        for (n, at, id) in [(1, 1.0, 7), (2, 4.0, 8)] {
            state.cast_at = Some(cast(n, id, "Corrosion V"));
            say(&mut plates, &mut state, at, &[]);
            // Another spell cast at the other one does not draw it off.
            state.cast_at = Some(cast(n + 10, 15 - id, "Destructive Curse V"));
            say(&mut plates, &mut state, at + 1.0, &[]);
            let line = "You cast Corrosion V on Drudge Ravener";
            say(&mut plates, &mut state, at + 2.0, &[line]);
        }
        state.target = None;
        let left = |id| on(&plates, &state, id, 6.0);
        assert_eq!(left(7), [("Corrosion V".to_owned(), 12.0)]);
        assert_eq!(left(8), [("Corrosion V".to_owned(), 15.0)]);
        // Two in the air at two of one name: the line does not say which hit, unless the first
        // was resisted.
        for (resisted, shows) in [(false, 0), (true, 1)] {
            let mut plates = knowing_void();
            state.cast_at = Some(cast(1, 7, "Corrosion V"));
            say(&mut plates, &mut state, 1.0, &[]);
            if resisted {
                let line = "Drudge Ravener resists your spell";
                say(&mut plates, &mut state, 2.0, &[line]);
            }
            state.cast_at = Some(cast(2, 8, "Corrosion V"));
            say(&mut plates, &mut state, 2.5, &[]);
            let line = "You cast Corrosion V on Drudge Ravener";
            say(&mut plates, &mut state, 4.0, &[line]);
            assert!(on(&plates, &state, 7, 4.0).is_empty());
            assert_eq!(on(&plates, &state, 8, 4.0).len(), shows);
        }
    }

    #[test]
    fn a_stronger_corrosion_takes_the_place_of_a_weaker_one_and_not_the_other_way() {
        let mut plates = knowing_void();
        let mut state = raveners(&[7]);
        let mut n = 0;
        let mut land = |plates: &mut Plates, time: f64, spell: &str, also: &str| {
            n += 1;
            state.cast_at = Some(cast(n, 7, spell));
            let line = format!("You cast {spell} on Drudge Ravener{also}");
            say(plates, &mut state, time, &[&line]);
            on(plates, &state, 7, time)
        };
        // Under another player's, which no line told of, the player's own still shows.
        let shown = land(
            &mut plates,
            1.0,
            "Corrosion V",
            ", but it is surpassed by Corrosion VII",
        );
        assert_eq!(shown, [("Corrosion V".to_owned(), 15.0)]);
        let shown = land(
            &mut plates,
            2.0,
            "Corrosion VII",
            ", surpassing Corrosion V",
        );
        assert_eq!(shown, [("Corrosion VII".to_owned(), 15.0)]);
        let shown = land(
            &mut plates,
            6.0,
            "Corrosion V",
            ", but it is surpassed by Corrosion VII",
        );
        assert_eq!(shown, [("Corrosion VII".to_owned(), 11.0)]);
    }

    #[test]
    fn a_dirty_fighting_effect_shows_with_the_casts_and_none_show_with_health_bars_off() {
        use crate::ui::combat_numbers::Side;
        use crate::ui::procs::{Dirty, Landed, Proc};
        let art = crate::art::Art::empty();
        let mut plates = Plates::knowing(&[
            ("Imperil Other VI", 0x0600_1234, 2, 60.0),
            ("Bleeding Blow", 0x0600_2345, 3, 20.0),
        ]);
        let mut state = GameState {
            target: Some(drudge(7)),
            cast_at: Some(cast(1, 7, "Imperil Other VI")),
            ..GameState::default()
        };
        plates.follow(&state, 1.0, &art);
        state.new_chat = landed();
        plates.follow(&state, 2.0, &art);
        let blow = |on, side| Landed {
            on: ObjectId(on),
            proc: Proc::Dirty(Dirty::Bleed, "Bleeding Blow"),
            side,
        };
        plates.landed(
            &[blow(7, Side::Outgoing), blow(8, Side::Incoming)],
            2.0,
            &art,
        );
        let on = |id, settings| -> Vec<String> {
            plates
                .debuffs_on(ObjectId(id), &state, settings, 3.0)
                .into_iter()
                .map(|d| d.spell)
                .collect()
        };
        assert_eq!(
            on(7, Settings::default()),
            ["Imperil Other VI", "Bleeding Blow"]
        );
        assert!(
            on(8, Settings::default()).is_empty(),
            "not the one that hit the player"
        );
        let off = Settings {
            health_bars: HealthBars::Off,
            ..Settings::default()
        };
        assert!(on(7, off).is_empty());
    }

    #[test]
    fn a_cast_line_names_the_spell_and_who_it_went_on() {
        assert_eq!(
            cast_on("You cast Imperil Other VI on Drudge Ravener"),
            Some(("Imperil Other VI", "Drudge Ravener"))
        );
        assert_eq!(
            cast_on("12:01:02 You cast Fire Vulnerability Other V on Flamma, surpassing Fire Vulnerability Other IV"),
            Some(("Fire Vulnerability Other V", "Flamma"))
        );
        assert_eq!(cast_on("You cast Heal Self VI on yourself"), None);
        assert_eq!(cast_on("Flamma casts Flame Bolt on you"), None);
    }

    #[test]
    fn the_target_s_bar_is_live_and_a_monster_away_from_it_shows_no_health() {
        let art = crate::art::Art::empty();
        let mut plates = Plates::default();
        let settings = Settings::default();
        let mut state = GameState {
            target: Some(Target {
                id: ObjectId(7),
                name: "Flamma".into(),
                relation: Relation::Engaged,
                health: Some(0.5),
                ..Target::default()
            }),
            ..GameState::default()
        };
        state.assessed.insert(
            ObjectId(7),
            Assessed {
                max_health: Some(190),
                level: Some(48),
            },
        );
        plates.follow(&state, 1.0, &art);
        let live = plates
            .bar(
                &plate(7, "Flamma", BlipKind::Selected, true),
                &state,
                settings,
                1.0,
            )
            .expect("the target's bar");
        assert_eq!(
            (live.share, live.numbers, live.level),
            (Some(0.5), Some((95, 190)), Some(48))
        );
        // Another selected: Flamma keeps its name and level, as any monster does whether it has
        // attacked or not, and no health, which the game no longer sends for it.
        state.target = None;
        plates.follow(&state, 2.0, &art);
        let away = |id, state: &GameState| {
            let plate = plate(id, "Flamma", BlipKind::Creature, false);
            plates
                .bar(&plate, state, settings, 2.0)
                .map(|b| (b.share, b.numbers, b.level))
        };
        assert_eq!(away(7, &state), Some((None, None, Some(48))));
        assert_eq!(away(8, &state), Some((None, None, None)));
        // What the world last told of it counts only while the player asked for that.
        state.told_healths.insert(ObjectId(7), 0.3);
        assert_eq!(away(7, &state), Some((None, None, Some(48))));
        let asked = Settings {
            nearby_health: true,
            ..settings
        };
        let nearby = |kind, state: &GameState| {
            let bar = plates.bar(&plate(7, "Flamma", kind, false), state, asked, 2.0);
            bar.and_then(|b| b.share)
        };
        assert_eq!(nearby(BlipKind::Creature, &state), Some(0.3));
        assert_eq!(nearby(BlipKind::Player, &state), None);
        // A pet is no monster, and has none by default.
        state.pets_near.insert(ObjectId(8), false);
        assert_eq!(away(8, &state), None);
    }

    #[test]
    fn people_and_a_world_that_turns_bars_off_have_none() {
        use pyreal_plugin_api::{FeatureRule, WorldPolicy};
        let plates = Plates::default();
        let settings = Settings {
            health_bars: HealthBars::All,
            ..Settings::default()
        };
        let mut state = GameState::default();
        assert!(plates
            .bar(
                &plate(1, "Drudge", BlipKind::Creature, false),
                &state,
                settings,
                0.0
            )
            .is_some());
        assert_eq!(
            plates.bar(
                &plate(2, "Guard", BlipKind::Npc, false),
                &state,
                settings,
                0.0
            ),
            None
        );
        let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
        policy
            .features
            .insert(PLATES_FEATURE.into(), FeatureRule::Deny);
        state.world_policy = Arc::new(policy);
        assert_eq!(
            plates.bar(
                &plate(1, "Drudge", BlipKind::Creature, false),
                &state,
                settings,
                0.0
            ),
            None
        );
    }

    #[test]
    fn a_world_that_sends_every_health_has_every_bar_live_players_too() {
        let plates = Plates::default();
        let settings = Settings {
            health_bars: HealthBars::All,
            ..Settings::default()
        };
        let mut state = GameState {
            health_feed: true,
            ..GameState::default()
        };
        state.healths.insert(ObjectId(7), 0.25);
        state.healths.insert(ObjectId(9), 1.0);
        let bar = |id, kind, state: &GameState| {
            plates
                .bar(&plate(id, "Someone", kind, false), state, settings, 0.0)
                .map(|b| b.share)
        };
        assert_eq!(bar(7, BlipKind::Creature, &state), Some(Some(0.25)));
        assert_eq!(bar(9, BlipKind::Player, &state), Some(Some(1.0)));
        assert_eq!(bar(2, BlipKind::Npc, &state), None, "no bars over NPCs");
        // A world that doesn't send them has no bars over players, and a creature other than the
        // target shows its name with no health.
        state.health_feed = false;
        state.healths.clear();
        assert_eq!(bar(9, BlipKind::Player, &state), None);
        assert_eq!(bar(7, BlipKind::Creature, &state), Some(None));
    }

    #[test]
    fn dreamweave_s_health_has_bars_over_monsters_and_pets_and_none_over_players() {
        let plates = Plates::default();
        let mut state = GameState::default();
        state.healths.insert(ObjectId(7), 0.25);
        state.healths.insert(ObjectId(8), 1.0);
        state.healths.insert(ObjectId(9), 0.6);
        let bar = |id, kind, health_bars| {
            let settings = Settings {
                health_bars,
                ..Settings::default()
            };
            plates
                .bar(&plate(id, "Someone", kind, false), &state, settings, 0.0)
                .map(|b| b.share)
        };
        let all = HealthBars::All;
        assert_eq!(bar(7, BlipKind::Creature, all), Some(Some(0.25)));
        assert_eq!(bar(8, BlipKind::Creature, all), Some(Some(1.0)));
        assert_eq!(bar(9, BlipKind::Npc, all), Some(Some(0.6)), "a pet");
        assert_eq!(bar(2, BlipKind::Npc, all), None, "a person");
        assert_eq!(bar(3, BlipKind::Player, all), None);
        // Target and Attackers has all the monsters and no pets; the choices under it neither.
        let attackers = HealthBars::Attackers;
        assert_eq!(bar(7, BlipKind::Creature, attackers), Some(Some(0.25)));
        assert_eq!(bar(8, BlipKind::Creature, attackers), Some(Some(1.0)));
        assert_eq!(bar(9, BlipKind::Npc, attackers), None);
        for fewer in [HealthBars::Target, HealthBars::Off] {
            assert_eq!(bar(7, BlipKind::Creature, fewer), None);
            assert_eq!(bar(9, BlipKind::Npc, fewer), None);
        }
    }

    #[test]
    fn a_player_the_world_names_as_hitting_the_player_counts_as_an_attacker() {
        let art = crate::art::Art::empty();
        let mut plates = Plates::default();
        let settings = Settings::default();
        let mut state = GameState {
            player_id: Some(ObjectId(1)),
            health_feed: true,
            ..GameState::default()
        };
        state.healths.insert(ObjectId(7), 0.5);
        state.damage_hits = vec![pyreal_client_model::combat::DamageHit {
            attacker: 7,
            target: 1,
            vital: 1,
            amount: 12,
            ..Default::default()
        }];
        plates.follow(&state, 1.0, &art);
        let twin = |id| {
            plates
                .bar(
                    &plate(id, "Borin", BlipKind::Player, false),
                    &state,
                    settings,
                    1.0,
                )
                .map(|b| b.share)
        };
        assert_eq!(twin(7), Some(Some(0.5)), "the one that hit");
        assert_eq!(twin(8), None, "its namesake");
    }
}
