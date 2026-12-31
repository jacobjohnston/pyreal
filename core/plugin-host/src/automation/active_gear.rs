//! RynthAi's Active Gear (`RynthAiPlugin.ActiveGear.cs`): what the character wears with its magic
//! on or off ([`pyreal_automation::active_gear`]), its mana and how long that lasts, for the
//! Active Gear window and `/ra gear`. Check Items identifies the worn items again, one every
//! [`CHECK_GAP`] seconds, those not identified yet first.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use pyreal_automation::active_gear::{self as gear, GearFacts, GearRow};
use pyreal_client_contract::UiRequest;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::ObjectId;

use super::Native;

/// What `/ra gear` takes.
pub const USAGE: &str = "Usage: /ra gear [show | hide | check | list]";
/// What `/ra gear help` says.
const HELP: &str = "/ra gear opens the Active Gear window: which worn items have their magic on, \
                    their mana and how long it lasts.\n/ra gear check identifies the worn items \
                    again, /ra gear list says a line for each item, and /ra gear hide closes the \
                    window.";
/// The gap between two items identified, in seconds.
pub const CHECK_GAP: f64 = 1.5;
/// How often the shown window reads the gear, and how often what is worn is noted, in seconds.
const VIEW_EVERY: f64 = 1.0;
const WORN_EVERY: f64 = 2.0;

/// The integer, float and data-id properties read.
const CUR_MANA: u32 = 107;
const MAX_MANA: u32 = 108;
const DIFFICULTY: u32 = 109;
const ACTIVATION_LEVEL: u32 = 115;
const ACTIVATION_SKILL: u32 = 176;
const MANA_RATE: u32 = 5;
const PROC_SPELL: u32 = 55;
/// The Arcane Lore skill.
const ARCANE_LORE: u32 = 14;

/// What `/ra gear` or Check Items asked, carried out at the next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GearAsk {
    /// Say the summary.
    Summary,
    /// Say the summary and a line for each item.
    List,
    /// Identify the worn items again; `said` for a typed word, which is answered.
    Check { said: bool },
}

/// One worn item since it was put on.
#[derive(Debug, Clone, Copy)]
struct Worn {
    since: f64,
    /// Its mana, the appraisal that was with, and when the server told a later one.
    mana: Option<i64>,
    delivery: u64,
    mana_at: Option<f64>,
}

/// The gear as the window shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearView {
    pub rows: Vec<GearRow>,
    pub summary: String,
    /// The player's enchantments can be read.
    pub readable: bool,
    /// Check Items under way: how many are asked, of how many.
    pub checking: Option<(usize, usize)>,
}

/// Active Gear's state.
#[derive(Debug, Clone, Default)]
pub struct ActiveGear {
    /// The window is open, as the front end last said.
    pub(crate) shown: bool,
    view: Option<GearView>,
    viewed_at: Option<f64>,
    noted_at: Option<f64>,
    worn: BTreeMap<u32, Worn>,
    queue: VecDeque<u32>,
    total: usize,
    next_check: f64,
    asks: Vec<GearAsk>,
    /// The window asked open or closed.
    window: Option<bool>,
}

/// Whether `/ra gear <args>` only reads: checking sends to the server.
#[must_use]
pub fn word_only_reads(args: &[String]) -> bool {
    !args
        .first()
        .is_some_and(|a| a.eq_ignore_ascii_case("check") || a.eq_ignore_ascii_case("id"))
}

/// What the player wears, each with its slots.
fn worn_items(world: &World) -> Vec<(ObjectId, u32)> {
    let Some(me) = world.player else {
        return Vec::new();
    };
    let worn = |w: &pyreal_client_model::Weenie| {
        let at = w.pwd.location.unwrap_or(0);
        (w.pwd.wielder_id == Some(me) && at != 0).then_some(at)
    };
    let all = world.tables.weenies.iter();
    all.filter_map(|(id, w)| Some((id, worn(w)?))).collect()
}

/// The spells on the player with no end time, or none while they can't be read.
fn endless(world: &World) -> Option<Arc<BTreeSet<u32>>> {
    let e = &world.player_qualities()?.enchantments;
    let all = e.mult_list.iter().chain(&e.add_list);
    let ids = all.filter(|e| e.is_permanent());
    Some(Arc::new(ids.map(|e| e.spell_id().into()).collect()))
}

fn spell_name(world: &World, id: u32) -> String {
    let table = world.magic.spell_table.as_ref();
    table
        .and_then(|t| t.spells.get(&id))
        .map_or_else(|| id.to_string(), |s| s.name.clone())
}

impl ActiveGear {
    /// Note what is worn since when, and mana the server told since the appraisal.
    fn note_worn(&mut self, world: &World, now: f64) {
        self.noted_at = Some(now);
        let items = worn_items(world);
        self.worn
            .retain(|id, _| items.iter().any(|(i, _)| i.0 == *id));
        for (id, _) in items {
            let mana = crate::reads::int(world, id, CUR_MANA);
            let delivery = world.appraisal.delivery(id);
            let w = self.worn.entry(id.0).or_insert(Worn {
                since: now,
                mana,
                delivery,
                mana_at: None,
            });
            if w.delivery != delivery {
                (w.delivery, w.mana, w.mana_at) = (delivery, mana, None);
            } else if w.mana != mana {
                (w.mana, w.mana_at) = (mana, Some(now));
            }
        }
    }

    /// One worn item as it stands.
    fn facts(
        &self,
        frame: &HookFrame<'_>,
        (id, slot): (ObjectId, u32),
        on_player: Option<&Arc<BTreeSet<u32>>>,
    ) -> GearFacts {
        let world = frame.world;
        let now = frame.local_time;
        let skills = frame.view.skills();
        let skill = |id: u32| skills.iter().find(|s| s.id == id);
        let level = |v: i32| u32::try_from(v).unwrap_or(0);
        let int = |key| {
            let v = crate::reads::int(world, id, key)?;
            Some(u32::try_from(v.max(0)).unwrap_or(u32::MAX))
        };
        let note = self.worn.get(&id.0);
        let mut f = GearFacts {
            name: world
                .weenie(id)
                .map_or_else(String::new, |w| w.pwd.name.clone()),
            slot,
            worn_for: note.map(|w| now - w.since),
            on_player: on_player.cloned(),
            lore: skill(ARCANE_LORE).map(|s| level(s.effective)),
            ..GearFacts::default()
        };
        let Some(read) = world.appraisal.get(id) else {
            return f;
        };
        f.raw_spells = read.spell_book.clone().unwrap_or_default();
        f.max_mana = int(MAX_MANA);
        // An answer kept from an earlier session says what the item is, not how it stands.
        let origin = world.appraisal.origin(id);
        if origin.is_some_and(|o| o.remembered)
            && (!f.raw_spells.is_empty() || f.max_mana.is_some_and(|m| m > 0))
        {
            (f.raw_spells, f.max_mana) = (Vec::new(), None);
            return f;
        }
        f.identified = true;
        f.mana = int(CUR_MANA);
        f.mana_rate = crate::reads::float(world, id, MANA_RATE);
        f.mana_age = note.and_then(|w| w.mana_at).map(|at| now - at);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a session's seconds.
        let age = |at: u64| world.appraisal.kept.wall.saturating_sub(at) as f64;
        f.read_age = origin.filter(|o| o.assessed > 0).map(|o| age(o.assessed));
        f.lore_needed = int(DIFFICULTY).unwrap_or(0);
        f.skill_needed = int(ACTIVATION_LEVEL).unwrap_or(0);
        if let Some(s) = int(ACTIVATION_SKILL).and_then(skill) {
            f.skill_name.clone_from(&s.name);
            f.skill = Some(level(s.effective));
        }
        f.proc_spell = crate::reads::did(world, id, PROC_SPELL).unwrap_or(0);
        f
    }

    /// Read and judge what is worn, by slot and then by name.
    fn look(&mut self, frame: &HookFrame<'_>) {
        let world = frame.world;
        self.note_worn(world, frame.local_time);
        self.viewed_at = Some(frame.local_time);
        let on_player = endless(world);
        let mut rows = Vec::new();
        for item in worn_items(world) {
            let facts = self.facts(frame, item, on_player.as_ref());
            if !facts.listed() {
                continue;
            }
            let verdict = facts.judge();
            let names = verdict.spells.iter().map(|(s, _)| spell_name(world, *s));
            rows.push(GearRow {
                id: item.0 .0,
                spell_names: names.collect(),
                facts,
                verdict,
            });
        }
        rows.sort_by_cached_key(|r| {
            let name = r.facts.name.to_lowercase();
            (gear::slot_order(r.facts.slot), name, r.id)
        });
        let left = self.queue.len();
        self.view = Some(GearView {
            summary: gear::summary(rows.iter().map(|r| (&r.facts, &r.verdict))),
            rows,
            readable: on_player.is_some(),
            checking: (left > 0).then(|| (self.total - left, self.total)),
        });
    }

    /// Ask about the worn items listed, those not identified yet first. How many.
    fn start_check(&mut self) -> usize {
        let rows = self.view.as_ref().map_or(&[][..], |v| &v.rows);
        let (known, new): (Vec<_>, Vec<_>) = rows.iter().partition(|r| r.facts.identified);
        self.queue = new.into_iter().chain(known).map(|r| r.id).collect();
        self.total = self.queue.len();
        self.next_check = 0.0;
        self.viewed_at = None;
        self.total
    }

    /// One worn item identified, when it is time for the next.
    fn check_step(&mut self, frame: &mut HookFrame<'_>) {
        if self.queue.is_empty() || frame.local_time < self.next_check {
            return;
        }
        // One taken off since is passed over.
        while let Some(id) = self.queue.pop_front() {
            if self.worn.contains_key(&id) {
                frame.request(UiRequest::Appraise(ObjectId(id)));
                self.next_check = frame.local_time + CHECK_GAP;
                break;
            }
        }
        if self.queue.is_empty() {
            self.viewed_at = None;
        }
    }
}

impl Native {
    /// Each frame: `/ra gear` answered, the next item of Check Items identified, what is worn
    /// noted, and the gear read for the window while it is open.
    pub(crate) fn gear_step(&mut self, frame: &mut HookFrame<'_>) {
        let asks = std::mem::take(&mut self.gear.asks);
        if frame.world.player.is_none() {
            if asks.iter().any(|a| *a != GearAsk::Check { said: false }) {
                self.tell(format!("Active gear: not in the world yet. {USAGE}"));
            }
            return;
        }
        let now = frame.local_time;
        let due = |at: Option<f64>, every: f64| at.is_none_or(|at| (now - at).abs() >= every);
        if due(self.gear.noted_at, WORN_EVERY) {
            self.gear.note_worn(frame.world, now);
        }
        for ask in asks {
            self.gear.look(frame);
            let v = self.gear.view.as_ref();
            let summary = v.map(|v| format!("Active gear: {}", v.summary));
            match ask {
                GearAsk::Summary => self.world.told.extend(summary),
                GearAsk::List => {
                    let lines = v.into_iter().flat_map(|v| v.rows.iter().map(GearRow::line));
                    self.world.told.extend(summary.into_iter().chain(lines));
                }
                GearAsk::Check { said } => {
                    let n = self.gear.start_check();
                    if said {
                        self.tell(match n {
                            0 => "Active gear: no worn items with spells to identify.".to_owned(),
                            1 => "Active gear: identifying 1 worn item.".to_owned(),
                            _ => format!(
                                "Active gear: identifying {n} worn items, one every {CHECK_GAP} s."
                            ),
                        });
                    }
                }
            }
        }
        self.gear.check_step(frame);
        if self.gear.shown && due(self.gear.viewed_at, VIEW_EVERY) {
            self.gear.look(frame);
        }
    }

    /// `/ra gear`: the window opened or closed, the worn items identified again, or a line for
    /// each. What reads the gear is answered with the next frame.
    ///
    /// # Errors
    /// The option is unknown.
    pub fn gear_word(&mut self, args: &[String]) -> Result<String, String> {
        let arg = args.join(" ").to_ascii_lowercase();
        let ask = match arg.as_str() {
            "" | "show" | "open" => {
                self.gear.window = Some(true);
                GearAsk::Summary
            }
            "hide" | "close" => {
                self.gear.window = Some(false);
                return Ok("Active Gear window closed.".to_owned());
            }
            "check" | "id" => GearAsk::Check { said: true },
            "list" => GearAsk::List,
            "help" | "?" => return Ok(HELP.to_owned()),
            _ => return Err(format!("Active gear: unknown option '{arg}'. {USAGE}")),
        };
        self.gear.asks.push(ask);
        Ok(String::new())
    }

    /// The window's Check Items, which shows how far it is itself.
    pub fn check_gear(&mut self) {
        self.gear.asks.push(GearAsk::Check { said: false });
    }

    /// Whether `/ra gear` asked the window open or closed since the last call.
    pub fn take_gear_window(&mut self) -> Option<bool> {
        self.gear.window.take()
    }

    /// The gear as last read, while the window is open.
    #[must_use]
    pub fn gear_view(&self) -> Option<&GearView> {
        self.gear.view.as_ref().filter(|_| self.gear.shown)
    }
}
