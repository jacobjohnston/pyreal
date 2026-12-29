//! The attack spell a script chose (`crate::script_spells`), cast with the fight's own checks and
//! bookkeeping, as RynthAi's `TryScriptAttack` and `IssueScriptCast`.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{act, kill_shot, Field, Monster, Sent, Shape, SpellKind, State};
use crate::action::ActionKind;
use crate::activity::{Routine, Step};
use crate::character::Character;
use crate::command::Command;
use crate::script_spells::{Kind, Outcome, Pick};

impl State {
    /// Tells the scripts what is fought and what else may be.
    pub(super) fn scripts_see(&self, field: Option<&Arc<Field>>) {
        let id = self.target.as_ref().map_or(0, |t| t.id);
        let health = field.and_then(|f| f.monster(id)).and_then(|m| m.health);
        let monsters = || {
            let Some(f) = field else {
                return Vec::new();
            };
            let rules = &self.settings.rules;
            let may = |m: &&Monster| {
                m.seen() && self.free(m) && !rules.rule_of(m, &self.matching).ignores()
            };
            let mut near: Vec<(u32, f32)> = f
                .monsters
                .iter()
                .filter(may)
                .map(|m| (m.id, m.distance))
                .collect();
            near.sort_by(|a, b| a.1.total_cmp(&b.1));
            near
        };
        self.scripts.see(id, health, field, monsters);
    }

    /// The step of a script that chooses the attack: waiting for its answer, or its spell. `None`
    /// where the fight chooses for itself.
    pub(super) fn script_attack<C: From<Command>>(
        &mut self,
        m: &Monster,
        field: &Arc<Field>,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<Step<C>> {
        let owner = self.scripts.owner(Kind::Attack)?;
        let c = c?;
        if self.spell_too_soon(m.id, now) {
            return Some(Step::Working);
        }
        self.scripts_see(Some(field));
        let pick = match self.scripts.ask(Kind::Attack, Some(c), 0, true, now) {
            Outcome::Wait => {
                self.say(
                    format!("Waiting for {owner} to choose the attack spell."),
                    false,
                );
                return Some(Step::Working);
            }
            Outcome::Own { late } => {
                if late {
                    self.note(format!(
                        "{owner} did not choose an attack spell in time, so Auto-Combat chose."
                    ));
                }
                return None;
            }
            Outcome::Cast(p) => p,
        };
        let target = if pick.target == 0 { m.id } else { pick.target };
        let (name, mana) = match self.script_spell(pick, target, c, now) {
            Ok(s) => s,
            Err(why) => {
                self.scripts.rejected(Kind::Attack);
                self.note(format!(
                    "{owner}'s attack spell was not cast: {why}. Auto-Combat chose."
                ));
                return None;
            }
        };
        // Its answer is kept while mana comes back.
        if c.spends_reserve(mana) {
            self.say(format!("Waiting for mana to cast {name}."), true);
            return Some(Step::Working);
        }
        let shape = field
            .spells
            .iter()
            .find(|sp| sp.id == pick.spell)
            .map(|sp| &sp.kind);
        let ring = matches!(shape, Some(SpellKind::Attack(Shape::Ring, _)));
        let own = target == c.id;
        self.scripts.sent(Kind::Attack, pick.spell, target, now);
        self.script_out = true;
        self.last_spell = Some((now, m.id));
        let at = if own {
            "yourself"
        } else {
            field.monster(target).map_or("a monster", |m| &m.name)
        };
        self.say(format!("Casting {name} at {at} for {owner}."), false);
        self.routine
            .push((Routine::Casting, format!("Casting: {name}")));
        // Only a cast meant to hurt the monster fought says anything of it.
        if target == m.id && !pick.no_judge {
            let area = pick.area || ring;
            if !area {
                let caster = field.held().map_or(0, |w| w.id);
                let key = kill_shot::Key::new(caster, m.wcid, &m.name, pick.spell);
                self.bolted.insert(m.id, (key, m.name.clone()));
            }
            self.sent = Some(Sent::Bolt {
                target,
                spell: pick.spell,
                ring: area,
            });
            self.attack_sent = Some(now);
            self.fought = field.held().map(|w| (w.id, w.name.clone()));
            if let Some(tt) = self.target.as_mut() {
                tt.attacking.get_or_insert(now);
                tt.last_attack = Some(now);
            }
        } else {
            self.sent = Some(Sent::Script(pick.spell));
        }
        self.last_debuff = None;
        Some(Step::Act(act(
            ActionKind::Cast,
            AutoDomain::Combat,
            Command::Cast {
                spell: pick.spell,
                target: (!ring && !own).then_some(target),
            },
            &format!("casting {name} at {at}, chosen by {owner}"),
        )))
    }

    /// The name and mana of a script's spell that can be cast at `target`, or why it can't.
    fn script_spell(
        &self,
        pick: Pick,
        target: u32,
        c: &Character,
        now: Duration,
    ) -> Result<(String, u32), String> {
        let Some((name, mana)) = self.scripts.known(pick.spell, c) else {
            return Err(format!("spell {} isn't known", pick.spell));
        };
        if self
            .no_components
            .get(&pick.spell)
            .is_some_and(|t| now < *t)
        {
            return Err(format!("{name} is short of components"));
        }
        if target != c.id && !self.scripts.may_target(target) {
            return Err("its target is not a monster that may be fought, or yourself".into());
        }
        if c.mana.1 > 0 && mana > c.mana.1 {
            return Err(format!("{name} costs more mana than you can have"));
        }
        Ok((name, mana))
    }
}
