//! Salvaging what is already carried, by command (RynthAi's `/ub autosalvage`). The carried items
//! a Salvage rule takes are appraised where that is not done yet, then listed. The force form
//! salvages them, with Salvage Carried Items switched on. Its protections are stricter than for
//! what was just looted, since a carried item may be one the player put by.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::salvage::Salvager;
use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::command::Command;
use crate::inventory::{Inventory, Thing, Verdict};

/// How long an appraisal is waited for.
const APPRAISE_WAIT: Duration = Duration::from_secs(3);
/// The most appraisals one look asks for, and the longest it takes.
const MOST_LOOKS: usize = 100;
const LONGEST: Duration = Duration::from_secs(60);
/// The most items a line names.
const NAMED: usize = 12;

/// A look over the packs under way.
#[derive(Debug)]
pub(super) struct Look {
    /// Salvage what is found, rather than only list it.
    force: bool,
    since: Option<Duration>,
    asked: BTreeMap<u32, Duration>,
}

/// Whether `t` is where a look reaches: in a pack, and only the main pack when `main_only`.
fn reached(inv: &Inventory, t: &Thing, main_only: bool) -> bool {
    inv.is_pack(t.container) && (!main_only || inv.packs.first().map(|p| p.id) == Some(t.container))
}

/// Why `t` can never be salvaged by command, as its description alone tells.
fn ruled_out(inv: &Inventory, t: &Thing, main_only: bool) -> Option<String> {
    if let Some(why) = Salvager::skip(inv, t) {
        Some(why.to_owned())
    } else if !reached(inv, t, main_only) {
        Some("it is not in your main pack".to_owned())
    } else if t.extra.rare {
        Some("it is rare".to_owned())
    } else if t.attuned {
        Some("it is attuned".to_owned())
    } else if t.bonded {
        Some("it is bonded".to_owned())
    } else if t.extra.material == 0 {
        Some("it has no material".to_owned())
    } else {
        None
    }
}

/// Why `t`, already carried, must not be salvaged by command; `None` when it may be.
pub(super) fn refusal(inv: &Inventory, t: &Thing, main_only: bool) -> Option<String> {
    if let Some(why) = ruled_out(inv, t, main_only) {
        return Some(why);
    }
    if let Some(n) = t.never_sell {
        return Some(format!("it is {}", n.words()));
    }
    if !t.appraised {
        return Some("it has not been appraised".to_owned());
    }
    match &t.judged {
        Some(j) if j.verdict == Verdict::Salvage => {
            if let Some(k) = &j.kept_by {
                Some(format!("the rule {} may keep it", k.rule))
            } else if j.certain {
                None
            } else {
                Some("a rule before its Salvage rule may match it".to_owned())
            }
        }
        _ => Some("no Salvage rule takes it".to_owned()),
    }
}

/// The carried items a look considers.
fn candidates(inv: &Inventory, main_only: bool) -> impl Iterator<Item = &Thing> {
    inv.carried().filter(move |t| {
        ruled_out(inv, t, main_only).is_none()
            && t.judged
                .as_ref()
                .is_none_or(|j| matches!(j.verdict, Verdict::Salvage | Verdict::Appraise))
    })
}

fn count(n: usize) -> String {
    if n == 1 {
        "1 item".to_owned()
    } else {
        format!("{n} items")
    }
}

/// The names of `items`, the first few of a long list.
fn names(items: &[(u32, String)]) -> String {
    let mut shown: Vec<&str> = items.iter().take(NAMED).map(|(_, n)| n.as_str()).collect();
    let more = items.len() - shown.len();
    if more > 0 {
        return format!("{} and {more} more", shown.join(", "));
    }
    match shown.pop() {
        Some(last) if !shown.is_empty() => format!("{} and {last}", shown.join(", ")),
        Some(last) => last.to_owned(),
        None => String::new(),
    }
}

impl RynthLoot {
    /// Start a look: `list` says what would be salvaged and `force` salvages it.
    pub(super) fn look_command(&mut self, value: &str) -> Result<(), String> {
        let force = match value {
            "list" => false,
            "force" => true,
            _ => return Err("Salvage takes list or force.".to_owned()),
        };
        if self.look.is_some() {
            return Err("Your packs are still being looked over for salvage.".to_owned());
        }
        self.look = Some(Look {
            force,
            since: None,
            asked: BTreeMap::new(),
        });
        Ok(())
    }

    /// See whether the look has all it needs, and say what came of it.
    pub(super) fn look_tick(&mut self, inv: &Inventory, now: Duration) {
        let main_only = self.settings.salvage_main_only;
        let Some(look) = self.look.as_mut() else {
            return;
        };
        let since = *look.since.get_or_insert(now);
        let waiting = candidates(inv, main_only).any(|t| {
            t.judged.is_none()
                || (!t.appraised
                    && look
                        .asked
                        .get(&t.id)
                        .map_or(look.asked.len() < MOST_LOOKS, |at| {
                            now.saturating_sub(*at) < APPRAISE_WAIT
                        }))
        });
        if waiting && now.saturating_sub(since) < LONGEST {
            return;
        }
        let force = look.force;
        self.look = None;
        self.look_done(inv, force, now);
    }

    fn look_done(&mut self, inv: &Inventory, force: bool, now: Duration) {
        let main_only = self.settings.salvage_main_only;
        let mut take = Vec::new();
        let mut unknown = 0;
        let mut kept = 0;
        for t in inv.carried() {
            if !reached(inv, t, main_only) {
                continue;
            }
            match refusal(inv, t, main_only) {
                None => take.push((t.id, t.name.clone())),
                // Only what a Salvage rule points at is worth a word.
                Some(why) if t.verdict() == Some(Verdict::Salvage) => {
                    if !t.appraised && ruled_out(inv, t, main_only).is_none() {
                        unknown += 1;
                    } else if !(t.bag.is_some() || inv.salvage_tool == Some(t.id)) {
                        kept += 1;
                        self.notes
                            .push(format!("The {} is not salvaged because {why}.", t.name));
                    }
                }
                Some(_) => {
                    if t.verdict() == Some(Verdict::Appraise)
                        && ruled_out(inv, t, main_only).is_none()
                    {
                        unknown += 1;
                    }
                }
            }
        }
        take.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        if take.is_empty() {
            self.answer("Nothing you carry would be salvaged.".to_owned());
        } else {
            self.answer(format!(
                "Salvage would take {} you carry. {}.",
                count(take.len()),
                names(&take)
            ));
        }
        match kept {
            0 => {}
            1 => self.answer(
                "1 item a Salvage rule takes is protected and stays. The automation log says why."
                    .to_owned(),
            ),
            n => self.answer(format!(
                "{n} items a Salvage rule takes are protected and stay. The automation log says why."
            )),
        }
        match unknown {
            0 => {}
            1 => self.answer("1 item could not be appraised and stays.".to_owned()),
            n => self.answer(format!("{n} items could not be appraised and stay.")),
        }
        if take.is_empty() {
            return;
        }
        if !self.settings.salvage_carried {
            self.answer(
                "Nothing is salvaged while Salvage Carried Items is off in RynthSuite Settings."
                    .to_owned(),
            );
        } else if !force {
            self.answer("Type /ub autosalvage force to salvage them.".to_owned());
        } else if inv.salvage_tool.is_none() {
            self.answer(
                "Nothing is salvaged because there is no salvaging tool in your pack.".to_owned(),
            );
        } else {
            for (id, name) in &take {
                self.salvager.commanded(*id, name, now);
            }
            self.answer(format!("Salvaging {}.", count(take.len())));
        }
    }

    /// A line for the player, in the chat and in the log.
    fn answer(&mut self, line: String) {
        if let Ok(mut shown) = self.salvage_shown.lock() {
            shown.said.push(line.clone());
        }
        self.notes.push(line);
    }

    /// The next appraisal the look wants, one at a time.
    pub(super) fn look_job(&self, inv: &Inventory, now: Duration) -> Option<Job> {
        let look = self.look.as_ref()?;
        if !inv.ready
            || inv.busy
            || look.asked.len() >= MOST_LOOKS
            || look.asked.iter().any(|(id, at)| {
                now.saturating_sub(*at) < APPRAISE_WAIT
                    && inv.items.get(id).is_some_and(|t| !t.appraised)
            })
        {
            return None;
        }
        let t = candidates(inv, self.settings.salvage_main_only)
            .find(|t| t.judged.is_some() && !t.appraised && !look.asked.contains_key(&t.id))?;
        Some(Job {
            command: Command::Appraise(t.id),
            kind: ActionKind::Use,
            domain: AutoDomain::Loot,
            what: format!("appraising the {} before salvage", t.name),
            extra: Extra::Look(t.id),
        })
    }

    pub(super) fn look_sent(&mut self, id: u32, now: Duration) {
        if let Some(look) = self.look.as_mut() {
            look.asked.insert(id, now);
        }
    }

    /// An appraisal stopped before it went: it is asked again.
    pub(super) fn look_stopped(&mut self, id: u32) {
        if let Some(look) = self.look.as_mut() {
            look.asked.remove(&id);
        }
    }
}
