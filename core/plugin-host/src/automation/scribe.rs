//! Level VIII scroll crafting for the player: the `/ra scribe` words, and the job they start,
//! which the host runs a step each frame while the other automation is paused. The recipes and the
//! steps are [`pyreal_automation::scribe`]'s.

use std::time::Duration;

use pyreal_automation::scribe::{self as craft, Do, Job, Lists, Look, Pack, Recipe, Task};
use pyreal_automation::{Command, Phase, World};
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{BotFeature, Value};
use pyreal_primitives::ObjectId;

use super::{plan_of, Native, NATIVE};
use crate::botwords::ScribeWord;

/// The settings section the two options are kept in.
const SECTION: &str = "scribe";
/// How long `make all` waits for its yes.
const CONFIRM_SECONDS: f64 = 60.0;
/// The most rows a list says in chat.
const ROWS: usize = 20;

/// How often the window's lists are made again, seconds.
const LOOK_EVERY: f64 = 0.5;

/// A scroll the window lists: its spell's name, how many, whether the character knows it, and
/// what it would be made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenRow {
    pub name: String,
    pub count: u32,
    pub known: bool,
    pub uses: String,
}

/// Scroll crafting as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// What can be made now.
    pub make: Vec<SeenRow>,
    /// The level VIII scrolls carried.
    pub read: Vec<SeenRow>,
    /// The spells not known that can't be made yet, and what each lacks.
    pub missing: Vec<(String, String)>,
    /// The pieces carried, by kind: each name and how many.
    pub carried: Vec<(String, Vec<(String, u32)>)>,
    pub read_after: bool,
    pub hide_known: bool,
    /// The step running now.
    pub step: Option<String>,
    /// How the last job went.
    pub last: Option<String>,
    /// What "make one of each" would make, while it waits for its yes.
    pub confirm: Option<String>,
    /// Every level VIII spell a scroll can be made for, for the Spellbook's Research tab.
    pub spells: Vec<SeenSpell>,
}

/// A level VIII spell as the Research tab shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenSpell {
    /// The recipe's name, as `/ra scribe make` takes it.
    pub name: String,
    /// The spell, its name and its school (1 War, 2 Life, 3 Item, 4 Creature, 5 Void; 0 unknown).
    pub spell: u32,
    pub spell_name: String,
    pub school: u32,
    /// The spell's icon as the spellbook composes it: icon, power and bitfield (0 when unknown).
    pub spell_icon: [u32; 3],
    pub known: bool,
    /// How many scrolls what is carried makes.
    pub make: u32,
    /// The scrolls of it carried.
    pub scrolls: u32,
    /// What one more scroll still needs.
    pub missing: Vec<String>,
    /// The quill, the Mana Scarab, the Infused Quill, the ink, the enchanted quill, the glyph and
    /// the scroll, each by name with how many are carried.
    pub parts: Vec<(String, u32)>,
    /// The pictures of [`Self::parts`], in their order: icon, underlay and overlay (0 for none).
    pub icons: Vec<[u32; 3]>,
}

/// What the host keeps of scroll crafting.
#[derive(Debug, Default)]
pub struct Desk {
    job: Option<Job>,
    /// The host's id of the action the job waits on.
    pending: Option<i64>,
    /// The combine last sent, which a craft question may be about.
    combining: Option<(u32, u32)>,
    /// The craft question already answered.
    answered: Option<u32>,
    /// The job paused the other automation.
    pub(super) paused: bool,
    /// `make all` waiting for its yes: the scrolls and when it was asked.
    confirm: Option<(Vec<&'static Recipe>, f64)>,
    /// How the last job went.
    last: Option<String>,
    /// The window's lists, and when they were made.
    seen: Option<(f64, Seen)>,
}

/// What is carried and not worn, as the recipes count it.
fn pack_of(frame: &HookFrame<'_>) -> Pack {
    let me = frame.world.player;
    let held = crate::observe::held_items(frame);
    Pack::of(held.keys().filter_map(|id| {
        let w = frame.world.weenie(ObjectId(*id))?;
        (w.pwd.wielder_id.is_none() || w.pwd.wielder_id != me).then(|| {
            (
                *id,
                w.pwd.wcid,
                w.pwd.name.as_str(),
                u32::from(w.pwd.stack_size.unwrap_or(1)),
            )
        })
    }))
}

/// The pieces a scroll would be made from now, in words.
fn uses(r: &Recipe, pack: &Pack) -> String {
    let steps = craft::steps(r, pack);
    let mut names: Vec<&str> = steps
        .first()
        .map(|c| craft::name_of(c.from))
        .into_iter()
        .collect();
    names.extend(steps.iter().map(|c| craft::name_of(c.onto)));
    names.join(" + ")
}

/// A recipe as the Research tab shows it.
fn seen_spell(
    r: &Recipe,
    pack: &Pack,
    knows: &dyn Fn(u32) -> bool,
    frame: &HookFrame<'_>,
) -> SeenSpell {
    let spell = r.spells.first().copied().unwrap_or(0);
    let entry = frame.view.spell(spell);
    let part = |class: u32| (craft::name_of(class).to_owned(), pack.count(class));
    let classes = [
        r.base,
        craft::SCARAB,
        r.infused,
        r.ink,
        r.quill,
        r.glyph,
        r.scroll,
    ];
    SeenSpell {
        name: r.name.to_owned(),
        spell,
        spell_name: entry
            .as_ref()
            .map_or_else(|| format!("Incantation of {}", r.name), |e| e.name.clone()),
        school: entry.as_ref().map_or(0, |e| e.school),
        spell_icon: entry.as_ref().map_or([0; 3], |e| {
            [e.icon.map_or(0, |i| i.0), e.icon_power, e.bitfield]
        }),
        known: craft::known(r, knows),
        make: craft::can_make(r, pack),
        scrolls: pack.count(r.scroll),
        missing: craft::missing(r, pack)
            .iter()
            .map(|c| craft::name_of(*c).to_owned())
            .collect(),
        parts: classes.iter().map(|c| part(*c)).collect(),
        icons: classes
            .iter()
            .map(|c| {
                craft::icon_of(*c).map_or([0; 3], |(i, u, o)| [i, u.unwrap_or(0), o.unwrap_or(0)])
            })
            .collect(),
    }
}

/// The first [`ROWS`] of `lines` under `title`.
fn listed(title: String, lines: Vec<String>) -> String {
    let more = lines.len().saturating_sub(ROWS);
    let mut out = vec![title];
    out.extend(lines.into_iter().take(ROWS));
    if more > 0 {
        out.push(format!(
            "... and {more} more: add part of a name to narrow it."
        ));
    }
    out.join("\n")
}

impl Native {
    fn scribe_option(&self, key: &str) -> bool {
        self.doc
            .section(SECTION)
            .get(key)
            .and_then(toml::Value::as_bool)
            .unwrap_or(true)
    }

    fn set_scribe_option(&mut self, key: &str, on: bool) -> Result<(), String> {
        let mut t = self.doc.section(SECTION);
        t.insert(key.to_owned(), on.into());
        self.doc.set_section(SECTION, t);
        self.keep_settings("Scroll crafting")
    }

    /// One `/ra scribe` word. `frame` is the game as the player typing it sees it.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn scribe_word(
        &mut self,
        word: ScribeWord,
        frame: Option<&HookFrame<'_>>,
    ) -> Result<String, String> {
        const IDLE: &str = "Scroll crafting is not at work.";
        match word {
            ScribeWord::Stop => {
                let job = self.scribe.job.as_mut().ok_or(IDLE)?;
                job.stop();
                return Ok("Scroll crafting stops after this step.".to_owned());
            }
            ScribeWord::ReadAfter(on) => {
                self.set_scribe_option("read_after", on)?;
                return Ok(format!(
                    "A made scroll {} read afterwards.",
                    if on { "is" } else { "is not" }
                ));
            }
            ScribeWord::HideKnown(on) => {
                self.set_scribe_option("hide_known", on)?;
                return Ok(format!(
                    "Spells you know are {}.",
                    if on { "hidden" } else { "listed" }
                ));
            }
            _ => {}
        }
        let frame = frame.ok_or("Type this one yourself.")?;
        let pack = pack_of(frame);
        let knows = |s: u32| frame.world.knows_spell(s) == Some(true);
        let lists = Lists::of(&pack, &knows);
        let hide = self.scribe_option("hide_known");
        let read_after = self.scribe_option("read_after");
        match word {
            ScribeWord::Status => {
                let unknown = lists.make.iter().filter(|r| !r.known).count();
                let mut out = format!(
                    "Level VIII scrolls: {} can be made ({unknown} you don't know), {} carried \
                     to read, {} spells missing components.",
                    lists.make.len(),
                    lists.unknown_scrolls().len(),
                    lists.missing.len()
                );
                if let Some(job) = &self.scribe.job {
                    out.push_str(&format!("\nNow: {}.", job.line()));
                } else if let Some(last) = &self.scribe.last {
                    out.push_str(&format!("\nLast: {last}"));
                }
                Ok(out)
            }
            ScribeWord::List(find) => {
                let find = find.to_lowercase();
                let matching = lists
                    .make
                    .iter()
                    .filter(|r| r.recipe.name.to_lowercase().contains(&find));
                let hidden = matching.clone().filter(|r| hide && r.known).count();
                let lines: Vec<String> = matching
                    .filter(|r| !(hide && r.known))
                    .map(|r| {
                        let known = if r.known { " (known)" } else { "" };
                        format!(
                            "{}{known} x{}: {}",
                            r.recipe.name,
                            r.count,
                            uses(r.recipe, &pack)
                        )
                    })
                    .collect();
                let mut title = format!("{} can be made", lines.len());
                if hidden > 0 {
                    title.push_str(&format!(" ({hidden} you know are hidden)"));
                }
                title.push('.');
                Ok(listed(title, lines))
            }
            ScribeWord::Scrolls => {
                let lines: Vec<String> = lists
                    .read
                    .iter()
                    .map(|r| {
                        let known = if r.known { " (you know it)" } else { "" };
                        format!("{} x{}{known}", r.recipe.name, r.count)
                    })
                    .collect();
                Ok(listed(
                    format!("{} level VIII scrolls carried.", lines.len()),
                    lines,
                ))
            }
            ScribeWord::Missing(find) => {
                let find = find.to_lowercase();
                let lines: Vec<String> = lists
                    .missing
                    .iter()
                    .filter(|(r, _)| r.name.to_lowercase().contains(&find))
                    .map(|(r, m)| {
                        let names: Vec<&str> = m.iter().map(|c| craft::name_of(*c)).collect();
                        format!("{}: needs {}", r.name, names.join(", "))
                    })
                    .collect();
                Ok(listed(
                    format!("{} spells you don't know can't be made yet.", lines.len()),
                    lines,
                ))
            }
            ScribeWord::Carry => {
                if lists.carried.is_empty() {
                    return Ok(
                        "You carry no quills, inks, glyphs, Mana Scarabs or level VIII \
                               scrolls."
                            .to_owned(),
                    );
                }
                let lines: Vec<String> = lists
                    .carried
                    .iter()
                    .map(|(group, rows)| {
                        let items: Vec<String> =
                            rows.iter().map(|(n, c)| format!("{c} {n}")).collect();
                        format!("{group}: {}", items.join(", "))
                    })
                    .collect();
                Ok(lines.join("\n"))
            }
            ScribeWord::Make(name) => {
                let recipe =
                    craft::find(&name, lists.make.iter().map(|r| r.recipe)).map_err(|why| {
                        match craft::find(&name, craft::recipes().iter()) {
                            Ok(r) => {
                                let m: Vec<&str> = craft::missing(r, &pack)
                                    .iter()
                                    .map(|c| craft::name_of(*c))
                                    .collect();
                                format!("{} needs {}.", r.name, m.join(", "))
                            }
                            Err(_) => why,
                        }
                    })?;
                let read_after = read_after && !craft::known(recipe, &knows);
                self.scribe_start(Task::Make {
                    recipes: vec![recipe],
                    read_after,
                })?;
                Ok(format!("Making {}.", recipe.name))
            }
            ScribeWord::MakeAll => {
                let todo = lists.unknown_makeable(&pack);
                if todo.is_empty() {
                    return Err("There is no spell you don't know that you can make.".to_owned());
                }
                let names: Vec<&str> = todo.iter().take(8).map(|r| r.name).collect();
                let out = format!(
                    "Make {} scroll(s){}? {}{}. Type /ra scribe yes, or no.",
                    todo.len(),
                    if read_after { " and read them" } else { "" },
                    names.join(", "),
                    if todo.len() > names.len() {
                        ", ..."
                    } else {
                        ""
                    }
                );
                self.scribe.confirm = Some((todo, frame.local_time));
                Ok(out)
            }
            ScribeWord::Confirm(yes) => {
                let (todo, asked) = self
                    .scribe
                    .confirm
                    .take()
                    .ok_or("Nothing is waiting for a yes.")?;
                if !yes {
                    return Ok("Nothing was made.".to_owned());
                }
                if frame.local_time - asked > CONFIRM_SECONDS {
                    return Err("That was asked too long ago: ask again.".to_owned());
                }
                let n = todo.len();
                self.scribe_start(Task::Make {
                    recipes: todo,
                    read_after,
                })?;
                Ok(format!("Making {n} scroll(s)."))
            }
            ScribeWord::Read(name) => {
                let recipe = craft::find(&name, lists.read.iter().map(|r| r.recipe))?;
                if craft::known(recipe, &knows) {
                    return Err(format!("You know {} already.", recipe.name));
                }
                self.scribe_start(Task::Read(vec![recipe]))?;
                Ok(format!("Reading {}.", recipe.name))
            }
            ScribeWord::ReadAll => {
                let todo = lists.unknown_scrolls();
                if todo.is_empty() {
                    return Err("You carry no level VIII scroll you don't know.".to_owned());
                }
                let n = todo.len();
                self.scribe_start(Task::Read(todo))?;
                Ok(format!("Reading {n} scroll(s)."))
            }
            // Answered above.
            ScribeWord::Stop | ScribeWord::ReadAfter(_) | ScribeWord::HideKnown(_) => {
                Ok(String::new())
            }
        }
    }

    /// Scroll crafting as the window shows it, once a character is in the world.
    #[must_use]
    pub fn scribe_seen(&self) -> Option<&Seen> {
        self.scribe.seen.as_ref().map(|(_, s)| s)
    }

    /// Make the window's lists again when they are old.
    pub(crate) fn scribe_look(&mut self, frame: &HookFrame<'_>) {
        let now = frame.local_time;
        if frame.world.player.is_none() {
            self.scribe.seen = None;
            return;
        }
        let fresh = self
            .scribe
            .seen
            .as_ref()
            .is_some_and(|(at, _)| now >= *at && now - *at < LOOK_EVERY);
        if fresh {
            return;
        }
        let pack = pack_of(frame);
        let knows = |s: u32| frame.world.knows_spell(s) == Some(true);
        let lists = Lists::of(&pack, &knows);
        let row = |r: &craft::Row, from: String| SeenRow {
            name: r.recipe.name.to_owned(),
            count: r.count,
            known: r.known,
            uses: from,
        };
        let confirm = self
            .scribe
            .confirm
            .as_ref()
            .filter(|(_, asked)| now - asked <= CONFIRM_SECONDS)
            .map(|(todo, _)| {
                let names: Vec<&str> = todo.iter().map(|r| r.name).collect();
                format!("Make {} scroll(s)? {}.", todo.len(), names.join(", "))
            });
        let seen = Seen {
            make: lists
                .make
                .iter()
                .map(|r| row(r, uses(r.recipe, &pack)))
                .collect(),
            read: lists.read.iter().map(|r| row(r, String::new())).collect(),
            missing: lists
                .missing
                .iter()
                .map(|(r, m)| {
                    let names: Vec<&str> = m.iter().map(|c| craft::name_of(*c)).collect();
                    (r.name.to_owned(), names.join(", "))
                })
                .collect(),
            carried: lists
                .carried
                .iter()
                .map(|(group, rows)| {
                    let rows = rows.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect();
                    ((*group).to_owned(), rows)
                })
                .collect(),
            read_after: self.scribe_option("read_after"),
            hide_known: self.scribe_option("hide_known"),
            step: self.scribe.job.as_ref().map(|j| j.line().to_owned()),
            last: self.scribe.last.clone(),
            confirm,
            spells: craft::recipes()
                .iter()
                .map(|r| seen_spell(r, &pack, &knows, frame))
                .collect(),
        };
        self.scribe.seen = Some((now, seen));
    }

    /// Start a job, pausing the other automation while it works.
    fn scribe_start(&mut self, task: Task) -> Result<(), String> {
        if !self.engine.is_allowed() {
            return Err(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        if let Some(why) = self.refusal(BotFeature::Macros) {
            return Err(why);
        }
        let crafting = pyreal_plugin_api::gate(
            self.world.policy(),
            self.world.policy_origin(),
            BotFeature::Macros,
            Some(pyreal_plugin_api::AutoDomain::Craft),
            &self.engine.status().context,
        );
        if crafting.is_refused() {
            return Err(crafting.sentence().unwrap_or_default());
        }
        if self.scribe.job.is_some() {
            return Err("Scroll crafting is already at work (/ra scribe stop).".to_owned());
        }
        if self.engine.any_on() && !matches!(self.engine.phase(), Phase::Paused { .. }) {
            self.engine.pause_because(
                &mut self.world,
                "Paused while level VIII scrolls are crafted.",
            );
            self.scribe.paused = true;
        }
        self.scribe.job = Some(Job::new(task));
        self.scribe.pending = None;
        self.scribe.combining = None;
        Ok(())
    }

    /// The job ends now.
    pub(crate) fn scribe_abort(&mut self, why: &str) {
        if let Some(job) = self.scribe.job.as_mut() {
            job.abort(why);
        }
    }

    /// An answer the host settled; whether it was the crafting job's.
    pub(crate) fn scribe_answered(&mut self, host_id: i64, result: &Result<(), String>) -> bool {
        if self.scribe.pending != Some(host_id) {
            return false;
        }
        self.scribe.pending = None;
        if let Some(job) = self.scribe.job.as_mut() {
            job.answered(result.clone());
        }
        true
    }

    /// One frame of the crafting job.
    pub(crate) fn scribe_step(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) {
        if self.scribe.job.is_none() {
            return;
        }
        if frame.world.player.is_none() {
            self.scribe_abort("you left the world");
        } else if !self.engine.is_allowed() {
            self.scribe_abort("the Automations switch is off");
        } else if frame
            .world
            .player
            .and_then(|p| frame.view.vital(p, pyreal_client_contract::Vital::Health))
            .is_some_and(|(now, _)| now == 0)
        {
            self.scribe_abort("you died");
        }
        self.scribe_question(frame);
        let now = frame.local_time;
        let pack = pack_of(frame);
        let peace = frame.view.combat_mode() == pyreal_client_contract::combat_mode::NONCOMBAT;
        let world = frame.world;
        let knows = |s: u32| world.knows_spell(s) == Some(true);
        let Some(job) = self.scribe.job.as_mut() else {
            return;
        };
        let next = job.step(&Look {
            now: Duration::try_from_secs_f64(now).unwrap_or_default(),
            pack: &pack,
            peace,
            knows: &knows,
        });
        if let Some(next) = next {
            let planned = match next {
                Do::Peace => crate::actions::plan(
                    "combat.set_mode",
                    &Value::map().with("mode", "peace"),
                    frame,
                )
                .map_err(|e| e.to_string()),
                Do::UseOn { item, target } => {
                    self.scribe.combining = Some((item, target));
                    plan_of(Command::UseOn { item, target }, frame)
                }
                Do::Read(id) => plan_of(Command::Use(id), frame),
            };
            match planned.and_then(|p| actions.push(NATIVE, p, now).map_err(|e| e.to_string())) {
                Ok(id) => self.scribe.pending = Some(id),
                Err(why) => job.answered(Err(why)),
            }
        }
        let Some(outcome) = job.outcome().map(str::to_owned) else {
            return;
        };
        self.world.told.push(format!("Scroll crafting: {outcome}"));
        self.scribe.last = Some(outcome);
        self.scribe.job = None;
        self.scribe.pending = None;
        self.scribe.combining = None;
        if std::mem::take(&mut self.scribe.paused)
            && matches!(self.engine.phase(), Phase::Paused { until: None })
        {
            self.engine
                .resume_because("Scroll crafting is over, so automation resumed.");
        }
    }

    /// A server that shows its chance before a combine asks about the job's own: yes when it is
    /// certain, otherwise no, and the job stops. The question is not shown to the player, so a
    /// gamble is never taken for them.
    fn scribe_question(&mut self, frame: &mut HookFrame<'_>) {
        let Some((item, target)) = self.scribe.combining else {
            return;
        };
        let Some((context, chance)) = frame
            .world
            .crafting
            .questions
            .iter()
            .find(|q| q.item.0 == item && q.target.0 == target)
            .map(|q| (q.context, q.chance))
        else {
            return;
        };
        if self.scribe.answered == Some(context) {
            return;
        }
        self.scribe.answered = Some(context);
        let yes = chance.is_some_and(|c| c >= 1.0);
        frame.request(UiRequest::AnswerCraft { context, yes });
        if !yes {
            let said = chance.map_or_else(
                || "the server asked to confirm a combine".to_owned(),
                |c| format!("the server gives that combine only {:.0}%", c * 100.0),
            );
            self.scribe_abort(&format!("{said}, so do it by hand"));
        }
    }
}
