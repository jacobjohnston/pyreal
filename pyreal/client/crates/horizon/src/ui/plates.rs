//! Health bars in the names over creatures: what each bar may show, from what the player has
//! seen. The game sends a creature's health only for the selection, on each change and every few
//! seconds, so only the target's name has a health bar; another shows its name, level and debuffs.
//! A world with the health bars extension sends every creature's health, so every bar is live, and
//! players have bars too; DreamWeave sends that of monsters and pets. An assess
//! gives the creature's level and, when it succeeds, its maximum health, so the bar can read
//! "118 / 190". The player's own debuffs on it come from the game's "You cast ... on ..." lines,
//! timed by the spell's duration in the data. A line names the creature only, so a debuff goes on
//! the one the spell was last cast at under that name, else the selection of that name. The
//! effects the player's Dirty Fighting sets off go on the body they landed on. DreamWeave sends
//! everyone's debuffs on the creatures about, which show in place of the player's own.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_primitives::ObjectId;

use crate::art::AcArt as _;
use crate::ui::awareness::{HealthBars, Settings, PLATES_FEATURE};
use crate::ui::game::{BlipKind, GameState, Nameplate, Relation};

/// How long one that hit the player counts as an attacker, in seconds.
pub const ATTACKER_SECONDS: f64 = 20.0;
/// The spell bit for a beneficial spell, which never shows as a debuff.
const BENEFICIAL: u32 = 0x4;
/// The most debuffs over a name; a count stands for the rest.
pub const MOST_OVER_NAME: usize = 6;
/// How long a spell cast at a creature waits for the game's line saying it landed, in seconds.
const CAST_SECONDS: f64 = 20.0;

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

/// A spell's facts a debuff needs.
#[derive(Debug, Clone, Copy)]
struct SpellFacts {
    icon: u32,
    category: u32,
    duration: f64,
    beneficial: bool,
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
    /// The spells cast at creatures lately: what each went at, its name and when.
    casts: Vec<(ObjectId, String, f64)>,
    /// The count of casts last taken from the game state.
    cast_count: u64,
    spells: Option<Arc<HashMap<String, SpellFacts>>>,
    /// The same facts and each spell's name by its id, for the debuffs a world sends.
    by_id: Option<Arc<HashMap<u32, (String, SpellFacts)>>>,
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
                beneficial: false,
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
        if let Some((n, id, name)) = &state.cast_at {
            if *n != self.cast_count {
                self.cast_count = *n;
                self.casts.push((*id, name.clone(), time));
            }
        }
        self.casts.retain(|(_, _, at)| time - *at < CAST_SECONDS);
        for line in crate::ui::combat_numbers::frame_lines(state) {
            if let Some(r) = crate::ui::combat_numbers::read(line.chat_type, &line.text) {
                use crate::ui::combat_numbers::{Over, Side};
                if let (Side::Incoming, Some(Over::Named(name))) = (r.hit.side, &r.by) {
                    self.hits.push((name.clone(), time));
                }
                continue;
            }
            if let Some((spell, name)) = cast_on(&line.text) {
                let facts = self.spell(spell, art);
                let on = self.cast_at(name, state);
                if let (Some(f), Some(on)) =
                    (facts.filter(|f| !f.beneficial && f.duration > 0.0), on)
                {
                    self.put(on, spell, f, time);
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

    /// The creature named `name` a spell just landed on: the last one cast at by that name, else
    /// the selection when it has that name. `None` when neither is.
    fn cast_at(&self, name: &str, state: &GameState) -> Option<ObjectId> {
        self.casts
            .iter()
            .rev()
            .find(|(_, n, _)| n == name)
            .map(|(id, _, _)| *id)
            .or_else(|| {
                state
                    .target
                    .as_ref()
                    .filter(|t| t.name == name)
                    .map(|t| t.id)
            })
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
            .or_else(|| state.healths.get(&plate.id).copied());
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
                    duration: s.duration.map_or(0.0, |d| d.0),
                    beneficial: s.bitfield & BENEFICIAL != 0,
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
            beneficial: false,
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
            cast_at: Some((1, ObjectId(7), "Drudge Ravener".into())),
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
            cast_at: Some((1, ObjectId(7), "Drudge Ravener".into())),
            ..GameState::default()
        };
        plates.follow(&state, 1.0, &art);
        state.target = Some(drudge(8));
        state.new_chat = landed();
        plates.follow(&state, 2.0, &art);
        assert_eq!(icons(&plates, &state), [1, 0]);
        // Cast at the other next, it has its own; the first keeps its.
        state.new_chat.clear();
        state.cast_at = Some((2, ObjectId(8), "Drudge Ravener".into()));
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
            cast_at: Some((1, ObjectId(7), "Drudge Ravener".into())),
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
