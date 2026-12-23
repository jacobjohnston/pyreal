//! RynthAi's Crafting tab: its settings, kept in the character's `[crafting]` table, and
//! Auto-confirm crafting with its `/ra autoconfirm` words, ported from `CraftAutoConfirm.cs` and
//! `RynthAiPlugin.AutoConfirm.cs`.
//!
//! Auto-confirm crafting says Yes to the server's chance question about a combine the player
//! starts by hand when the chance is at least the percent, with no dialog. A lower chance shows
//! the game's dialog as usual, and it never says No. The client holds the answer for
//! [`ARM_SECONDS`], and the host renews it every [`REARM_SECONDS`] while the setting is on, so it
//! lapses by itself once the host stops.

use pyreal_automation::World;
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::HookFrame;

use super::Native;

/// The character file's table.
pub const SECTION: &str = "crafting";
/// The lowest and highest chance Auto-confirm crafting says Yes at, and where it starts.
pub const MIN_PERCENT: u32 = 50;
pub const MAX_PERCENT: u32 = 100;
pub const DEFAULT_PERCENT: u32 = 100;
/// How long the client holds the answer.
pub const ARM_SECONDS: f32 = 60.0;
/// How often the host renews it while the setting is on.
pub const REARM_SECONDS: f64 = 20.0;
/// What `/ra autoconfirm` takes.
pub const AUTOCONFIRM_USAGE: &str = "/ra autoconfirm [on | off | <percent 50-100> | status]";

/// The Crafting tab's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CraftSettings {
    pub auto_confirm: bool,
    pub auto_confirm_percent: u32,
    /// Make kits: no combine is tried under this chance in percent, 0 for any.
    pub kit_floor: u32,
    /// Make kits: how many one run makes, 0 for as many as the pack makes.
    pub kit_count: u32,
    pub kits_when_low: bool,
    /// Make kits when low: a run starts with fewer kits than this, and makes up to the other.
    pub kits_below: u32,
    pub kits_up_to: u32,
}

impl Default for CraftSettings {
    fn default() -> Self {
        Self {
            auto_confirm: false,
            auto_confirm_percent: DEFAULT_PERCENT,
            kit_floor: pyreal_automation::kits::DEFAULT_FLOOR,
            kit_count: 0,
            kits_when_low: false,
            kits_below: pyreal_automation::kits::DEFAULT_BELOW,
            kits_up_to: pyreal_automation::kits::DEFAULT_UP_TO,
        }
    }
}

impl CraftSettings {
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let d = Self::default();
        let flag = |k: &str, or: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(or);
        let whole = |k: &str, or: u32, lo: u32, hi: u32| {
            t.get(k)
                .and_then(toml::Value::as_integer)
                .and_then(|n| u32::try_from(n).ok())
                .map_or(or, |n| n.clamp(lo, hi))
        };
        use pyreal_automation::kits::{MAX_BELOW, MAX_UP_TO};
        Self {
            auto_confirm: flag("auto_confirm", d.auto_confirm),
            auto_confirm_percent: whole(
                "auto_confirm_percent",
                d.auto_confirm_percent,
                MIN_PERCENT,
                MAX_PERCENT,
            ),
            kit_floor: whole("kit_floor", d.kit_floor, 0, 100),
            kit_count: whole("kit_count", d.kit_count, 0, 1000),
            kits_when_low: flag("kits_when_low", d.kits_when_low),
            kits_below: whole("kits_below", d.kits_below, 1, MAX_BELOW),
            kits_up_to: whole("kits_up_to", d.kits_up_to, 1, MAX_UP_TO),
        }
    }

    /// The table, holding only what differs from the defaults.
    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let d = Self::default();
        let mut t = toml::Table::new();
        let mut flag = |k: &str, v: bool, or: bool| {
            if v != or {
                t.insert(k.into(), v.into());
            }
        };
        flag("auto_confirm", self.auto_confirm, d.auto_confirm);
        flag("kits_when_low", self.kits_when_low, d.kits_when_low);
        for (k, v, or) in [
            (
                "auto_confirm_percent",
                self.auto_confirm_percent,
                d.auto_confirm_percent,
            ),
            ("kit_floor", self.kit_floor, d.kit_floor),
            ("kit_count", self.kit_count, d.kit_count),
            ("kits_below", self.kits_below, d.kits_below),
            ("kits_up_to", self.kits_up_to, d.kits_up_to),
        ] {
            if v != or {
                t.insert(k.into(), i64::from(v).into());
            }
        }
        t
    }

    /// The kit settings, as Auto-Combat takes them.
    #[must_use]
    pub const fn kits(&self) -> pyreal_automation::combat::kitting::KitSettings {
        pyreal_automation::combat::kitting::KitSettings {
            floor: self.kit_floor,
            count: self.kit_count,
            when_low: self.kits_when_low,
            below: self.kits_below,
            up_to: self.kits_up_to,
        }
    }

    /// The percent Auto-confirm crafting says Yes at.
    #[must_use]
    pub fn percent(&self) -> u32 {
        self.auto_confirm_percent.clamp(MIN_PERCENT, MAX_PERCENT)
    }
}

/// What Auto-confirm crafting keeps between frames.
#[derive(Debug, Clone, Default)]
pub struct AutoConfirm {
    /// The answer the client holds: its percent and when it was renewed.
    armed: Option<(u32, f64)>,
    /// The client's count of Yes answers last seen.
    seen: Option<u32>,
    /// Questions said Yes to this session.
    pub accepted: u32,
    status: String,
}

impl AutoConfirm {
    /// What it is doing, as a sentence.
    #[must_use]
    pub fn status(&self) -> &str {
        if self.status.is_empty() {
            "Off."
        } else {
            &self.status
        }
    }

    /// The client holds the answer.
    #[must_use]
    pub const fn armed(&self) -> bool {
        self.armed.is_some()
    }
}

/// The chat line after a question was said Yes to.
#[must_use]
pub fn accepted_line(percent: u8) -> String {
    format!("Auto-confirm crafting said Yes to a {percent}% chance.")
}

/// The free slots of the main pack and the side packs.
fn free_slots(frame: &HookFrame<'_>) -> u32 {
    let Some(me) = frame.world.player else {
        return 0;
    };
    let side = frame.view.contained_containers(me);
    std::iter::once(&me)
        .chain(side)
        .map(|p| {
            let slots = frame
                .view
                .items_capacity(*p)
                .or_else(|| {
                    let w = frame.world.weenie(*p)?;
                    w.pwd.items_capacity.map(i32::from)
                })
                .unwrap_or(if *p == me { 102 } else { 24 });
            let slots = usize::try_from(slots).unwrap_or(0);
            slots.saturating_sub(frame.view.container_contents(*p).len())
        })
        .sum::<usize>()
        .try_into()
        .unwrap_or(u32::MAX)
}

impl Native {
    /// The Crafting tab's settings.
    #[must_use]
    pub const fn craft_settings(&self) -> CraftSettings {
        self.crafting
    }

    /// Change the Crafting tab's settings, in force at once and kept in the character's file.
    ///
    /// # Errors
    /// The settings could not be written.
    pub fn set_craft_settings(&mut self, s: CraftSettings) -> Result<(), String> {
        self.doc.set_section(SECTION, s.to_table());
        self.combat.set_kit_settings(s.kits(), self.clock.now());
        self.crafting = s;
        self.keep_settings("Crafting")
    }

    /// Why crafting for the player is refused now: the Automations switch, or the world's rules.
    pub(crate) fn craft_refusal(&self) -> Option<String> {
        use pyreal_plugin_api::BotFeature;
        if !self.engine.is_allowed() {
            return Some(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        if let Some(why) = self.refusal(BotFeature::Macros) {
            return Some(why);
        }
        let gate = pyreal_plugin_api::gate(
            self.world.policy(),
            self.world.policy_origin(),
            BotFeature::Macros,
            Some(pyreal_plugin_api::AutoDomain::Craft),
            &self.engine.status().context,
        );
        gate.is_refused()
            .then(|| gate.sentence().unwrap_or_default())
    }

    /// Auto-confirm crafting, each frame: a line for each question said Yes to, then the answer
    /// kept up in the client while the setting is on, or ended.
    pub(crate) fn auto_confirm_step(&mut self, frame: &mut HookFrame<'_>) {
        let yes = frame.world.crafting.auto_yes;
        let ac = &mut self.auto_confirm;
        match ac.seen {
            Some(seen) if yes > seen => {
                ac.accepted += yes - seen;
                self.world
                    .told
                    .push(accepted_line(frame.world.crafting.auto_yes_percent));
            }
            _ => {}
        }
        self.auto_confirm.seen = Some(yes);
        let now = frame.local_time;
        let why = if !self.crafting.auto_confirm {
            Some("Off.".to_owned())
        } else if frame.world.player.is_none() {
            Some("Waiting until you are in the world.".to_owned())
        } else {
            self.craft_refusal().map(|w| format!("Waiting because {w}"))
        };
        let ac = &mut self.auto_confirm;
        if let Some(why) = why {
            if let Some((p, _)) = ac.armed.take() {
                frame.request(UiRequest::CraftYesAtLeast {
                    percent: u8::try_from(p).unwrap_or(100),
                    seconds: 0.0,
                });
            }
            ac.status = why;
            return;
        }
        let p = self.crafting.percent();
        if matches!(ac.armed, Some((q, at)) if q == p && now - at < REARM_SECONDS) {
            return;
        }
        frame.request(UiRequest::CraftYesAtLeast {
            percent: u8::try_from(p).unwrap_or(100),
            seconds: ARM_SECONDS,
        });
        ac.armed = Some((p, now));
        ac.status = format!("On, and says Yes at {p}% or better.");
    }

    /// One `/ra autoconfirm` word: `status` (the default), `on`, `off`, or a percent, which sets
    /// it and turns it on.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn autoconfirm_word(&mut self, args: &[String]) -> Result<String, String> {
        let verb = args
            .first()
            .map(|s| s.trim().trim_end_matches('%').to_ascii_lowercase())
            .unwrap_or_default();
        let mut s = self.crafting;
        match verb.as_str() {
            "" | "status" => Ok(self.autoconfirm_status()),
            "on" => {
                s.auto_confirm = true;
                self.set_craft_settings(s)?;
                Ok(format!(
                    "Auto-confirm crafting is on and says Yes at {}% or better. A lower chance \
                     shows the game's dialog.",
                    s.percent()
                ))
            }
            "off" => {
                s.auto_confirm = false;
                self.set_craft_settings(s)?;
                Ok("Auto-confirm crafting is off, so the game asks you every time.".to_owned())
            }
            n => {
                let Ok(p) = n.parse::<u32>() else {
                    return Err(format!(
                        "Auto-confirm crafting has no option {:?}. {AUTOCONFIRM_USAGE}",
                        args[0]
                    ));
                };
                if !(MIN_PERCENT..=MAX_PERCENT).contains(&p) {
                    return Err(format!(
                        "The percent must be {MIN_PERCENT} to {MAX_PERCENT}, not {p}. \
                         {AUTOCONFIRM_USAGE}"
                    ));
                }
                s.auto_confirm_percent = p;
                s.auto_confirm = true;
                self.set_craft_settings(s)?;
                Ok(format!(
                    "Auto-confirm crafting is on and says Yes at {p}% or better. A lower chance \
                     shows the game's dialog."
                ))
            }
        }
    }

    /// The `/ra autoconfirm status` line.
    #[must_use]
    pub fn autoconfirm_status(&self) -> String {
        let p = self.crafting.percent();
        if !self.crafting.auto_confirm {
            return format!(
                "Auto-confirm crafting is off, at {p}%. Turn it on with /ra autoconfirm on, or \
                 in the Crafting window."
            );
        }
        let ac = &self.auto_confirm;
        let doing = if ac.armed() {
            "it is ready".to_owned()
        } else {
            ac.status().trim_end_matches('.').to_owned()
        };
        format!(
            "Auto-confirm crafting is on and says Yes at {p}% or better. Now {doing}, and {} \
             were confirmed this session.",
            ac.accepted
        )
    }
}

/// What `/ra kits` takes.
pub const KITS_USAGE: &str = "/ra kits [status | make [count | all] | stop | floor <0-100> | \
                              auto [on | off | status | below <1-50> | upto <1-100>]]";

/// Whether `/ra kits` with `args` only reads, so anyone may ask it.
#[must_use]
pub fn kits_only_reads(args: &[String]) -> bool {
    let w = |i: usize| {
        args.get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    match w(0).as_str() {
        "" | "status" | "show" => true,
        "floor" => args.len() < 2,
        "auto" => match w(1).as_str() {
            "" | "status" => true,
            "below" | "upto" => args.len() < 3,
            _ => false,
        },
        _ => false,
    }
}

/// Whether `/ra autoconfirm` with `args` only reads.
#[must_use]
pub fn autoconfirm_only_reads(args: &[String]) -> bool {
    args.first()
        .is_none_or(|a| a.eq_ignore_ascii_case("status"))
}

/// Make kits as the Crafting window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KitsSeen {
    pub rows: Vec<pyreal_automation::kits::PlanRow>,
    pub view: pyreal_automation::combat::kitting::KitsView,
    pub run_on: bool,
}

impl Native {
    /// Make kits wants the pack, the skills and the chat: a run by hand, or Make kits when low.
    /// So does ammunition being made, which stops when the pack is full.
    pub(crate) fn kits_wanted(&self) -> bool {
        self.combat.kits_asked() || self.crafting.kits_when_low || self.combat.crafting()
    }

    /// The run going, which is RynthAi's macro running for Make kits.
    pub(crate) fn kits_run_on(&self) -> bool {
        self.engine.phase() == pyreal_automation::Phase::Running
            && self.engine.is_on(pyreal_plugin_api::BotFeature::Combat)
    }

    /// What Make kits uses and makes, carried and not worn, and the craft questions about the
    /// character's own combines, into the engine's look.
    pub(crate) fn kits_observe(&mut self, frame: &HookFrame<'_>) {
        use pyreal_automation::kits::RECIPES;
        let me = frame.world.player;
        let wanted = |wcid: u32, name: &str| {
            RECIPES.iter().flat_map(|r| r.steps).any(|s| {
                [s.source, s.target, s.product].iter().any(|p| {
                    if wcid != 0 {
                        p.wcid == wcid
                    } else {
                        p.name.eq_ignore_ascii_case(name)
                    }
                })
            })
        };
        let held = crate::observe::held_items(frame);
        self.world.obs.kit_pack = held
            .keys()
            .filter_map(|id| {
                let w = frame.world.weenie(pyreal_primitives::ObjectId(*id))?;
                let worn = w.pwd.wielder_id.is_some() && w.pwd.wielder_id == me;
                (!worn && wanted(w.pwd.wcid, &w.pwd.name)).then(|| {
                    pyreal_automation::combat::kitting::stack(
                        *id,
                        w.pwd.wcid,
                        &w.pwd.name,
                        u32::from(w.pwd.stack_size.unwrap_or(1)),
                    )
                })
            })
            .collect();
        self.combat.set_pack_room(free_slots(frame));
        self.world.obs.craft_questions = frame
            .world
            .crafting
            .questions
            .iter()
            .map(|q| {
                pyreal_automation::combat::kitting::question(
                    q.context, q.item.0, q.target.0, q.chance,
                )
            })
            .collect();
    }

    /// Make kits as the Crafting window shows it, once a character is in the world.
    #[must_use]
    pub fn kits_seen(&self) -> KitsSeen {
        let c = self
            .world
            .obs
            .character
            .clone()
            .or_else(|| self.built.as_ref().map(|(_, c)| std::sync::Arc::clone(c)));
        let skill = |id: u32| {
            c.as_deref().and_then(|c| c.skills.get(&id)).map_or_else(
                pyreal_automation::kits::Skill::default,
                |s| pyreal_automation::kits::Skill {
                    known: !(s.trained && s.current == 0),
                    buffed: s.current,
                    trained: s.trained,
                },
            )
        };
        KitsSeen {
            rows: pyreal_automation::kits::plan(
                &self.world.obs.kit_pack,
                &skill,
                self.crafting.kit_floor,
            ),
            view: self.combat.kits_view(),
            run_on: self.kits_run_on(),
        }
    }

    /// RynthAi's `/ra kits`.
    ///
    /// # Errors
    /// The word is not one it takes, a number is out of its range, or crafting is refused.
    pub fn kits_word(&mut self, args: &[String]) -> Result<String, String> {
        let verb = args
            .first()
            .map_or_else(|| "status".to_owned(), |a| a.trim().to_ascii_lowercase());
        let now = self.clock.now();
        match verb.as_str() {
            "status" | "show" => {
                let seen = self.kits_seen();
                let mut lines: Vec<String> = seen
                    .rows
                    .iter()
                    .map(pyreal_automation::kits::line)
                    .collect();
                let doing = if seen.view.running {
                    seen.view.status.trim_end_matches('.').to_owned()
                } else {
                    "nothing is running".to_owned()
                };
                lines.push(format!(
                    "Make kits: {doing}, with a {}% floor. It is in the Crafting window, or use \
                     /ra kits make.",
                    self.crafting.kit_floor
                ));
                lines.push(self.kits_auto_status());
                Ok(lines.join("\n"))
            }
            "make" => {
                if let Some(why) = self.craft_refusal() {
                    return Err(why);
                }
                let count = match args.get(1).map(|a| a.to_ascii_lowercase()) {
                    None => self.crafting.kit_count,
                    Some(a) if a == "all" => 0,
                    Some(a) => match a.parse::<u32>() {
                        Ok(n) if n >= 1 => n,
                        _ => {
                            return Err(format!(
                                "The count must be a number of 1 or more, or all, not {a:?}. \
                                 {KITS_USAGE}"
                            ))
                        }
                    },
                };
                if self.kits_run_on() {
                    return Err(
                        "Kits are made only while the run is stopped, so stop it first.".to_owned(),
                    );
                }
                self.combat.kits_make(count);
                let what = if count == 0 {
                    "as many kits as the pack makes".to_owned()
                } else {
                    pyreal_automation::kits::kits_text(count)
                };
                Ok(format!(
                    "Make kits is making {what}, with a {}% floor. Stop it with /ra kits stop.",
                    self.crafting.kit_floor
                ))
            }
            "stop" => {
                if self.combat.kits_stop(now) {
                    Ok(String::new())
                } else {
                    Ok("Make kits has nothing running.".to_owned())
                }
            }
            "floor" => {
                let Some(a) = args.get(1) else {
                    return Ok(format!(
                        "The floor is {}%, and no combine under it is tried. {KITS_USAGE}",
                        self.crafting.kit_floor
                    ));
                };
                let Ok(p) = a.trim().trim_end_matches('%').parse::<u32>() else {
                    return Err(format!(
                        "The floor must be 0 to 100, not {a:?}. {KITS_USAGE}"
                    ));
                };
                if p > 100 {
                    return Err(format!("The floor must be 0 to 100, not {p}. {KITS_USAGE}"));
                }
                let mut s = self.crafting;
                s.kit_floor = p;
                self.set_craft_settings(s)?;
                Ok(if p == 0 {
                    "The floor is set to 0%, so any chance is tried.".to_owned()
                } else {
                    format!("The floor is set to {p}%.")
                })
            }
            // The Crafting window's Kits to Make box.
            "count" => {
                let n = args
                    .get(1)
                    .and_then(|a| a.trim().parse::<u32>().ok())
                    .filter(|n| *n <= 1000)
                    .ok_or_else(|| "The count must be 0 to 1000.".to_owned())?;
                let mut s = self.crafting;
                s.kit_count = n;
                self.set_craft_settings(s)?;
                Ok(String::new())
            }
            "auto" => self.kits_auto_word(&args[1..]),
            _ => Err(format!(
                "Make kits has no option {:?}. {KITS_USAGE}",
                args[0]
            )),
        }
    }

    fn kits_auto_word(&mut self, args: &[String]) -> Result<String, String> {
        use pyreal_automation::kits::{MAX_BELOW, MAX_UP_TO, WHEN_LOW};
        let verb = args
            .first()
            .map_or_else(|| "status".to_owned(), |a| a.trim().to_ascii_lowercase());
        let mut s = self.crafting;
        match verb.as_str() {
            "status" => Ok(self.kits_auto_status()),
            "on" | "off" => {
                s.kits_when_low = verb == "on";
                self.set_craft_settings(s)?;
                let tail = if s.kits_when_low && !self.kits_run_on() {
                    " It works while the run is going."
                } else {
                    ""
                };
                Ok(format!(
                    "{WHEN_LOW} is {verb}, and under {} makes up to {}.{tail}",
                    pyreal_automation::kits::kits_text(s.kits_below),
                    pyreal_automation::kits::kits_text(s.kits_up_to)
                ))
            }
            "below" | "upto" => {
                let max = if verb == "below" {
                    MAX_BELOW
                } else {
                    MAX_UP_TO
                };
                let Some(a) = args.get(1) else {
                    return Ok(if verb == "below" {
                        format!(
                            "{WHEN_LOW} starts under {}.",
                            pyreal_automation::kits::kits_text(s.kits_below)
                        )
                    } else {
                        format!(
                            "{WHEN_LOW} makes up to {} a run.",
                            pyreal_automation::kits::kits_text(s.kits_up_to)
                        )
                    });
                };
                let n = a
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=max).contains(n));
                let Some(n) = n else {
                    return Err(format!(
                        "{verb} must be a number from 1 to {max}, not {a:?}."
                    ));
                };
                if verb == "below" {
                    s.kits_below = n;
                } else {
                    s.kits_up_to = n;
                }
                self.set_craft_settings(s)?;
                let off = if s.kits_when_low {
                    ""
                } else {
                    " It is off, so turn it on with /ra kits auto on."
                };
                Ok(if verb == "below" {
                    format!(
                        "{WHEN_LOW} starts when you carry fewer than {}.{off}",
                        pyreal_automation::kits::kits_text(n)
                    )
                } else {
                    format!(
                        "{WHEN_LOW} makes up to {} a run.{off}",
                        pyreal_automation::kits::kits_text(n)
                    )
                })
            }
            _ => Err(format!("{WHEN_LOW} has no option {:?}.", args[0])),
        }
    }

    /// The `/ra kits auto status` line.
    #[must_use]
    pub fn kits_auto_status(&self) -> String {
        use pyreal_automation::kits::{kits_text, WHEN_LOW};
        let s = self.crafting;
        let radius =
            pyreal_automation::combat::fletching::safe_radius(self.combat.settings().range);
        let state = if s.kits_when_low { "on" } else { "off" };
        let mut line = format!(
            "{WHEN_LOW} is {state}. Under {} it makes up to {}, with no monster within {radius:.0} m.",
            kits_text(s.kits_below),
            kits_text(s.kits_up_to)
        );
        if s.kits_when_low {
            line.push(' ');
            line.push_str(&self.kits_auto_doing());
        }
        line
    }

    /// What Make kits when low is doing, as a sentence.
    #[must_use]
    pub fn kits_auto_doing(&self) -> String {
        if !self.crafting.kits_when_low {
            return "Off.".to_owned();
        }
        let v = self.combat.kits_view();
        if v.auto {
            return format!("Running, {} of {} made.", v.made.0, v.made.1.max(1));
        }
        if !self.kits_run_on() {
            return "Waiting because the run is stopped.".to_owned();
        }
        v.auto_status
    }
}

#[cfg(test)]
mod tests {
    use super::CraftSettings;

    #[test]
    fn the_crafting_table_reads_back_and_keeps_only_changes() {
        assert!(CraftSettings::default().to_table().is_empty());
        let s = CraftSettings {
            auto_confirm: true,
            auto_confirm_percent: 80,
            kit_floor: 50,
            kit_count: 3,
            kits_when_low: true,
            kits_below: 4,
            kits_up_to: 9,
        };
        assert_eq!(CraftSettings::from_table(&s.to_table()), s);
        // A percent out of range is brought inside it.
        let t: toml::Table = toml::from_str("auto_confirm_percent = 20\nkits_below = 900").unwrap();
        let r = CraftSettings::from_table(&t);
        assert_eq!((r.auto_confirm_percent, r.kits_below), (50, 50));
    }
}
