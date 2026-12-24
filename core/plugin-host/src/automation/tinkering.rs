//! The Crafting window's tinkering calculator ([`pyreal_automation::tinker`]): the pack's items
//! and full salvage bags read once a second (every frame while tinkering goes), the bench, item,
//! counts and Min Chance kept in the character's `[tinkering]` table, and `/ra tinker`. Assess
//! asks the server about the items whose tinks it does not know yet, one at a time. Apply hands
//! the plan to Auto-Combat's runner ([`pyreal_automation::tinker::runner`]), with the run
//! stopped, as Make kits goes.

use std::collections::{BTreeMap, VecDeque};

use pyreal_automation::tinker::{self, runner, Bag, Bench, Bonus, Item, Step};
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::ObjectId;

use super::Native;

/// The character file's table.
pub const SECTION: &str = "tinkering";
/// What `/ra tinker` takes.
pub const USAGE: &str = "/ra tinker [status | bench <name> | item <id> | count <salvage> <n> | \
                         clear | assess | floor <0-100> | apply | stop]";
/// The most items one assessment asks about, and the gap between two.
pub const ASSESS_MAX: usize = 25;
pub const ASSESS_GAP: f64 = 0.5;
/// A bag holds this many units when it is full.
const FULL_BAG: u16 = 100;
/// The salvage item type.
const SALVAGE_TYPE: u32 = 0x4000_0000;
/// The player's Charmed Smith and luminance Craftsman augmentations.
const AUG_IMBUE: u32 = 236;
const AUG_CRAFT: u32 = 343;

/// The assessments still to ask, and the items tinkered since their last one. What the
/// calculator reads of the game is in the engine's observation, where the runner reads it too.
#[derive(Debug, Clone, Default)]
pub struct Tinkering {
    assess: VecDeque<u32>,
    assessed_at: f64,
    /// The item the runner works on, while it goes.
    watching: Option<u32>,
    /// Items tinkered since their last assessment, by the delivery that assessment came in: they
    /// count as not assessed until a newer one comes, which is asked for when the run ends.
    stale: BTreeMap<u32, u64>,
}

/// Apply with the chosen item gone from the packs.
pub const ITEM_GONE: &str =
    "The item you chose is no longer in your packs. Choose another item to tinker.";

/// The calculator as the Crafting window shows it.
#[derive(Debug, Clone, Default)]
pub struct TinkerSeen {
    pub bench: Bench,
    /// The bench's items.
    pub items: Vec<Item>,
    /// The chosen one, by its place in `items`: the first while none is chosen, none when the
    /// one chosen is gone.
    pub item: Option<usize>,
    /// The chosen item is gone from the packs.
    pub gone: bool,
    /// How many of each salvage the plan asks for, by material.
    pub counts: BTreeMap<u32, u32>,
    pub steps: Vec<Step>,
    /// The full bags of each material in the pack.
    pub bags: BTreeMap<u32, u32>,
    /// Each tinkering skill the bench uses, in words.
    pub skills: Vec<String>,
    /// Assessments still to ask.
    pub assessing: usize,
    /// Min Chance: no step under it is tried.
    pub floor: u32,
    /// Tinkering: whether it goes, the item, what it does and how the last run went.
    pub run: pyreal_automation::combat::kitting::TinkerRunView,
    /// The run is going, so nothing is applied by hand.
    pub run_on: bool,
}

impl Native {
    fn tinker_table(&self) -> toml::Table {
        self.doc.section(SECTION)
    }

    /// The bench the calculator shows.
    #[must_use]
    pub fn tinker_bench(&self) -> Bench {
        self.tinker_table()
            .get("bench")
            .and_then(toml::Value::as_str)
            .and_then(Bench::from_word)
            .unwrap_or_default()
    }

    /// The plan's counts on `bench`, by material.
    #[must_use]
    pub fn tinker_counts(&self, bench: Bench) -> BTreeMap<u32, u32> {
        let t = self.tinker_table();
        let Some(b) = t.get(bench.word()).and_then(toml::Value::as_table) else {
            return BTreeMap::new();
        };
        b.iter()
            .filter_map(|(k, v)| {
                let m = k.parse::<u32>().ok()?;
                let n = u32::try_from(v.as_integer()?).ok()?.min(tinker::MAX_TINKS);
                (n > 0 && bench.salvage().iter().any(|s| s.material == m)).then_some((m, n))
            })
            .collect()
    }

    /// Min Chance, as the character's file holds it.
    #[must_use]
    pub fn tinker_floor(&self) -> u32 {
        self.tinker_table()
            .get("floor")
            .and_then(toml::Value::as_integer)
            .and_then(|v| u32::try_from(v).ok())
            .map_or(runner::DEFAULT_FLOOR, |v| v.min(100))
    }

    fn set_tinker(&mut self, f: impl FnOnce(&mut toml::Table)) -> Result<(), String> {
        let mut t = self.tinker_table();
        f(&mut t);
        self.doc.set_section(SECTION, t);
        self.keep_settings("Tinkering Calculator")
    }

    /// The pack's items and full salvage bags, and the augmentations, once a second with the
    /// Crafting window's other reads.
    pub(crate) fn tinker_observe(&mut self, frame: &HookFrame<'_>) {
        let w = frame.world;
        let me = w.player;
        let mut items = Vec::new();
        let mut bags = Vec::new();
        for id in crate::observe::held_items(frame).into_keys() {
            let oid = ObjectId(id);
            let Some(x) = w.weenie(oid) else { continue };
            let d = &x.pwd;
            let worn = d.wielder_id.is_some() && d.wielder_id == me;
            let work = d.workmanship.map(f64::from).unwrap_or(0.0);
            if worn || work <= 0.0 {
                continue;
            }
            if d.obj_type & SALVAGE_TYPE != 0 {
                // An Abyssal-Touched Gem has Black Garnet's material and is not one.
                let abyssal = d.name.to_ascii_lowercase().contains("abyssal");
                if d.structure == Some(FULL_BAG) && !abyssal {
                    bags.push(Bag {
                        id,
                        material: d.material_type.unwrap_or(0),
                        workmanship: work,
                        foolproof: tinker::is_foolproof(&d.name),
                    });
                }
                continue;
            }
            let int = |k: u32| crate::reads::int(w, oid, k);
            let whole = |v: Option<i64>| v.and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let fresh = self
                .tinker
                .stale
                .get(&id)
                .is_none_or(|d| w.appraisal.delivery(oid) > *d);
            if fresh {
                self.tinker.stale.remove(&id);
            }
            // An answer kept from an earlier session, or one the item changed since, may be out
            // of date, so the tinks count as not known until it is asked again.
            let current = frame
                .view
                .appraisal(oid)
                .is_some_and(|a| !a.remembered && !a.changed);
            let assessed = fresh && current;
            let damage = int(45)
                .filter(|&v| v > 0)
                .or_else(|| int(crate::reads::INT_EXTRA + 33));
            items.push(Item {
                id,
                name: d.name.clone(),
                item_type: d.obj_type,
                workmanship: work,
                tinks: assessed.then(|| whole(int(171))),
                imbued: assessed.then(|| int(179).is_some_and(|v| v != 0)),
                damage_type: whole(damage),
                retained: crate::reads::boolean(w, oid, 91).unwrap_or(false),
                max_mana: whole(int(108)),
            });
        }
        items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        let aug = |k: u32| {
            me.and_then(|p| crate::reads::int(w, p, k))
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0)
        };
        self.world.obs.tinker_items = items;
        self.world.obs.tinker_bags = bags;
        self.world.obs.tinker_bonus = Bonus {
            craft: aug(AUG_CRAFT),
            imbue: aug(AUG_IMBUE),
        };
    }

    /// Asks for the appraisals of `items`, one by one.
    pub(super) fn assess_carried(&mut self, items: Vec<u32>) {
        self.tinker.assess.extend(items);
    }

    /// Each frame: a run's item assessed again once the run ends, as its tinks changed, and the
    /// next assessment asked for, one every [`ASSESS_GAP`] seconds.
    pub(crate) fn tinker_step(&mut self, frame: &mut HookFrame<'_>) {
        let run = self.combat.tinker_view();
        if run.running {
            if run.item.is_some() {
                self.tinker.watching = run.item;
            }
        } else if let Some(id) = self.tinker.watching.take() {
            let delivery = frame.world.appraisal.delivery(ObjectId(id));
            self.tinker.stale.insert(id, delivery);
            self.tinker.assess.retain(|i| *i != id);
            self.tinker.assess.push_front(id);
        }
        if self.tinker.assess.is_empty() || frame.world.player.is_none() {
            return;
        }
        if (frame.local_time - self.tinker.assessed_at).abs() < ASSESS_GAP {
            return;
        }
        while let Some(id) = self.tinker.assess.pop_front() {
            let stale = self.tinker.stale.contains_key(&id);
            if stale || frame.world.appraisal.get(ObjectId(id)).is_none() {
                frame.request(UiRequest::Appraise(ObjectId(id)));
                self.tinker.assessed_at = frame.local_time;
                break;
            }
        }
    }

    /// The calculator as the Crafting window shows it.
    #[must_use]
    pub fn tinker_seen(&self) -> TinkerSeen {
        let bench = self.tinker_bench();
        let items: Vec<Item> = self
            .world
            .obs
            .tinker_items
            .iter()
            .filter(|i| bench.takes(i.item_type))
            .cloned()
            .collect();
        let chosen = self
            .tinker_table()
            .get("item")
            .and_then(toml::Value::as_integer)
            .and_then(|v| u32::try_from(v).ok());
        let item = match chosen {
            Some(id) => items.iter().position(|i| i.id == id),
            None => (!items.is_empty()).then_some(0),
        };
        let counts = self.tinker_counts(bench);
        let c = self
            .world
            .obs
            .character
            .clone()
            .or_else(|| self.built.as_ref().map(|(_, c)| std::sync::Arc::clone(c)));
        let skill = |id: u32| {
            c.as_deref()
                .and_then(|c| c.skills.get(&id))
                .map_or_else(tinker::Skill::default, |s| tinker::Skill {
                    known: !(s.trained && s.current == 0),
                    buffed: s.current,
                    trained: s.trained,
                })
        };
        let steps = item.map_or_else(Vec::new, |i| {
            tinker::plan(
                bench,
                &items[i],
                &counts,
                &skill,
                &self.world.obs.tinker_bags,
                self.world.obs.tinker_bonus,
            )
        });
        let mut bags = BTreeMap::new();
        for b in &self.world.obs.tinker_bags {
            *bags.entry(b.material).or_insert(0) += 1;
        }
        let mut used: Vec<u32> = bench.salvage().iter().filter_map(|s| s.skill).collect();
        used.sort_unstable();
        used.dedup();
        let skills = used
            .into_iter()
            .map(|k| {
                let s = skill(k);
                let name = tinker::skill_name(k);
                if !s.known {
                    format!("{name} data is unavailable")
                } else if s.trained {
                    format!("{name} {}", s.buffed + self.world.obs.tinker_bonus.craft)
                } else {
                    format!("{name} is not trained")
                }
            })
            .collect();
        TinkerSeen {
            bench,
            items,
            item,
            gone: chosen.is_some() && item.is_none(),
            counts,
            steps,
            bags,
            skills,
            assessing: self.tinker.assess.len(),
            floor: self.tinker_floor(),
            run: self.combat.tinker_view(),
            run_on: self.kits_run_on(),
        }
    }

    /// One `/ra tinker` word.
    ///
    /// # Errors
    /// The word is not one it takes, or the settings could not be kept.
    pub fn tinker_word(&mut self, args: &[String]) -> Result<String, String> {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        match a.as_slice() {
            [] | ["status"] => Ok(self.tinker_status()),
            ["bench", name] => {
                let b = Bench::from_word(name).ok_or_else(|| {
                    format!("Unknown bench {name}. Choose Armor, Melee, Missile, Caster, Jewelry or Items.")
                })?;
                self.set_tinker(|t| {
                    t.insert("bench".into(), b.word().into());
                    t.remove("item");
                })?;
                Ok(format!("Selected bench: {}.", b.label()))
            }
            ["item", id] => {
                let id: u32 = parse_id(id).ok_or_else(|| format!("Invalid item ID: {id}."))?;
                self.set_tinker(|t| {
                    t.insert("item".into(), i64::from(id).into());
                })?;
                Ok(String::new())
            }
            ["count", salvage, n] => {
                let bench = self.tinker_bench();
                let s = bench
                    .salvage()
                    .iter()
                    .find(|s| {
                        s.material.to_string() == *salvage || s.name.eq_ignore_ascii_case(salvage)
                    })
                    .copied()
                    .ok_or_else(|| {
                        format!(
                            "The {} bench does not support {salvage} salvage.",
                            bench.label()
                        )
                    })?;
                let n: u32 = n
                    .parse()
                    .map_err(|_| format!("Enter a number from 0 to 10 instead of {n}."))?;
                let most = if s.kind == tinker::Kind::Tink {
                    tinker::MAX_TINKS
                } else {
                    1
                };
                let n = n.min(most);
                self.set_tinker(|t| {
                    let mut b = t
                        .get(bench.word())
                        .and_then(toml::Value::as_table)
                        .cloned()
                        .unwrap_or_default();
                    if n == 0 {
                        b.remove(&s.material.to_string());
                    } else {
                        b.insert(s.material.to_string(), i64::from(n).into());
                    }
                    t.insert(bench.word().into(), b.into());
                })?;
                Ok(String::new())
            }
            ["clear"] => {
                let bench = self.tinker_bench();
                self.set_tinker(|t| {
                    t.remove(bench.word());
                })?;
                Ok(format!("No steps planned for the {} bench.", bench.label()))
            }
            ["assess"] => {
                let bench = self.tinker_bench();
                let ids: Vec<u32> = self
                    .world
                    .obs
                    .tinker_items
                    .iter()
                    .filter(|i| bench.takes(i.item_type) && i.tinks.is_none())
                    .map(|i| i.id)
                    .take(ASSESS_MAX)
                    .collect();
                if ids.is_empty() {
                    return Ok(format!(
                        "All {} items in your packs have been assessed.",
                        bench.label()
                    ));
                }
                let n = ids.len();
                self.tinker.assess = ids.into();
                Ok(format!("Assessing {n} item(s) to determine tink counts."))
            }
            ["floor"] => Ok(format!(
                "Min Chance is {}%. Steps below this threshold are skipped.",
                self.tinker_floor()
            )),
            ["floor", n] => {
                let p = n
                    .trim_end_matches('%')
                    .parse::<u32>()
                    .ok()
                    .filter(|p| *p <= 100)
                    .ok_or_else(|| {
                        format!("Invalid Min Chance value ({n}). Enter a percentage from 0 to 100.")
                    })?;
                self.set_tinker(|t| {
                    t.insert("floor".into(), i64::from(p).into());
                })?;
                Ok(String::new())
            }
            ["apply"] => self.tinker_apply(),
            ["stop"] => Ok(if self.combat.tinker_stop() {
                String::new()
            } else {
                "No tinkering is in progress.".to_owned()
            }),
            _ => Err(format!("Usage: {USAGE}")),
        }
    }

    /// `/ra tinker apply`: the plan for the chosen item handed to Auto-Combat's runner.
    fn tinker_apply(&mut self) -> Result<String, String> {
        if let Some(why) = self.craft_refusal() {
            return Err(why);
        }
        if self.kits_run_on() {
            return Err("Stop the macro before tinkering.".into());
        }
        let s = self.tinker_seen();
        if s.gone {
            return Err(ITEM_GONE.into());
        }
        let Some(item) = s.item.and_then(|i| s.items.get(i)) else {
            return Err(format!(
                "No items in your packs match the {} bench.",
                s.bench.label()
            ));
        };
        if s.steps.is_empty() {
            return Err(format!(
                "No tinkering steps are planned for the {}.",
                item.name
            ));
        }
        if item.tinks.is_none() {
            return Err(format!(
                "Select Assess to determine the tink count for the {}.",
                item.name
            ));
        }
        if !s
            .steps
            .iter()
            .any(|st| st.chance.is_some_and(|c| tinker::percent(c) >= s.floor))
        {
            return Err(format!(
                "No step meets the minimum success chance of {}%.",
                s.floor
            ));
        }
        let name = item.name.clone();
        self.combat.tinker_apply(runner::Ask {
            bench: s.bench,
            item: item.id,
            counts: s.counts,
            floor: s.floor,
        });
        Ok(format!(
            "Tinkering the {name} with a minimum success chance of {}%. Enter /ra tinker stop to stop.",
            s.floor
        ))
    }

    /// What `/ra tinker` says: the bench, the item and the plan's chances.
    #[must_use]
    pub fn tinker_status(&self) -> String {
        let s = self.tinker_seen();
        if s.run.running {
            return format!("Tinkering: {}", s.run.status);
        }
        let Some(i) = s.item else {
            return format!(
                "No items in your packs match the {} bench.",
                s.bench.label()
            );
        };
        let item = &s.items[i];
        if s.steps.is_empty() {
            return format!(
                "{} bench, {}. No steps planned.",
                s.bench.label(),
                item.name
            );
        }
        format!(
            "{} bench, {}. {} {}",
            s.bench.label(),
            item.name,
            steps_text(&s.steps),
            all_text(&s.steps)
        )
        .trim_end()
        .to_owned()
    }
}

/// An id as `/ra tinker item` takes it, in figures or hex.
fn parse_id(s: &str) -> Option<u32> {
    s.strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .map_or_else(|| s.parse().ok(), |h| u32::from_str_radix(h, 16).ok())
}

/// "Peridot 3%, Steel 45%, Steel no full salvage bag is available in your packs."
#[must_use]
pub fn steps_text(steps: &[Step]) -> String {
    let parts: Vec<String> = steps
        .iter()
        .map(|s| match s.chance {
            Some(c) => format!("{} {}%", s.name(), tinker::percent(c)),
            None => format!("{}, {}", s.name(), s.why),
        })
        .collect();
    format!("{}.", parts.join("; "))
}

/// The chance the whole plan works, in a sentence.
#[must_use]
pub fn all_text(steps: &[Step]) -> String {
    match tinker::all_work(steps) {
        Some(c) if steps.len() > 1 => {
            let p = c * 100.0;
            if p >= 1.0 || p == 0.0 {
                format!("Combined chance of success: {}%.", tinker::percent(c))
            } else {
                "Combined chance of success: less than 1%.".to_owned()
            }
        }
        _ => String::new(),
    }
}

/// Whether a `/ra tinker` word only reads or changes the calculator, or stops tinkering, which
/// anyone may ask.
#[must_use]
pub fn only_calculates(args: &[String]) -> bool {
    args.first().is_none_or(|a| a != "assess" && a != "apply")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pyreal_automation::tinker::{material as m, Bag, Bench, Item};
    use pyreal_automation::{Clock, FakeClock, Log, WallTime};

    use super::super::Native;

    fn native() -> Native {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let mut n = Native::with(clock, Log::in_memory(), "Alba", None);
        n.world.obs.tinker_items = vec![
            Item {
                id: 7,
                name: "Iron Sword".into(),
                item_type: 0x1,
                workmanship: 6.0,
                damage_type: 1,
                ..Item::default()
            },
            Item {
                id: 8,
                name: "Leather Cap".into(),
                item_type: 0x2,
                workmanship: 4.0,
                tinks: Some(9),
                imbued: Some(false),
                ..Item::default()
            },
        ];
        n.world.obs.tinker_bags = vec![Bag {
            id: 30,
            material: m::STEEL,
            workmanship: 8.0,
            foolproof: true,
        }];
        n
    }

    #[test]
    fn the_tinker_words_choose_the_bench_and_plan_and_the_status_gives_the_chances() {
        let mut n = native();
        assert_eq!(n.tinker_bench(), Bench::Armor);
        assert_eq!(
            n.run_bot_line("/ra tinker"),
            "Armor bench, Leather Cap. No steps planned."
        );
        n.run_bot_line("/ra tinker count steel 3");
        // One slot is free, and the foolproof bag never fails.
        let s = n.tinker_seen();
        assert_eq!(s.counts.get(&m::STEEL), Some(&3));
        assert_eq!(s.steps.len(), 1);
        assert_eq!(
            n.run_bot_line("/ra tinker"),
            "Armor bench, Leather Cap. Steel 100%."
        );
        assert_eq!(
            n.run_bot_line("/ra tinker bench melee"),
            "Selected bench: Melee."
        );
        let s = n.tinker_seen();
        assert_eq!((s.bench, s.items.len(), s.item), (Bench::Melee, 1, Some(0)));
        assert!(s
            .skills
            .iter()
            .any(|l| l == "Weapon Tinkering data is unavailable"));
        assert!(n
            .run_bot_line("/ra tinker count steel 1")
            .contains("does not support steel salvage"));
        // The sword has not been assessed, so assessing asks about it alone.
        assert_eq!(
            n.run_bot_line("/ra tinker assess"),
            "Assessing 1 item(s) to determine tink counts."
        );
        assert_eq!(n.tinker_seen().assessing, 1);
        n.run_bot_line("/ra tinker bench armor");
        assert_eq!(
            n.run_bot_line("/ra tinker clear"),
            "No steps planned for the Armor bench."
        );
        assert!(n.tinker_seen().steps.is_empty());
    }

    #[test]
    fn apply_hands_the_plan_to_auto_combat_at_min_chance_and_stop_takes_it_back() {
        let mut n = native();
        assert_eq!(n.tinker_floor(), 90);
        assert!(n
            .run_bot_line("/ra tinker apply")
            .contains("No tinkering steps are planned"));
        n.run_bot_line("/ra tinker floor 75");
        assert_eq!(n.tinker_floor(), 75);
        assert!(n.run_bot_line("/ra tinker floor 120").contains("0 to 100"));
        n.run_bot_line("/ra tinker count steel 1");
        assert_eq!(
            n.run_bot_line("/ra tinker apply"),
            "Tinkering the Leather Cap with a minimum success chance of 75%. Enter /ra tinker stop to stop."
        );
        assert!(n.tinker_seen().run.running);
        assert_eq!(n.run_bot_line("/ra tinker stop"), "");
        assert!(!n.tinker_seen().run.running);
        assert_eq!(
            n.run_bot_line("/ra tinker stop"),
            "No tinkering is in progress."
        );
        // The chosen item destroyed: the next Apply goes to no other in its place.
        let cap = n.world.obs.tinker_items[1].clone();
        n.world.obs.tinker_items.push(Item { id: 9, ..cap });
        n.run_bot_line("/ra tinker item 9");
        n.world.obs.tinker_items.pop();
        assert_eq!((n.tinker_seen().item, n.tinker_seen().gone), (None, true));
        assert_eq!(n.run_bot_line("/ra tinker apply"), super::ITEM_GONE);
        assert!(!n.tinker_seen().run.running);
        n.run_bot_line("/ra tinker item 8");
        assert!(n
            .run_bot_line("/ra tinker apply")
            .starts_with("Tinkering the Leather Cap"));
    }
}
