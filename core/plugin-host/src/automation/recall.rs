//! The recalls the client's automation makes by itself: back to the hunt after a death (Recall On
//! Death, by a recall spell or an item), the watchdog's recall step, and home to the lifestone when
//! the components run low. RynthAi's timings: a spell is tried every 4 s and an item every 6 s, at
//! most 5 times in a minute, and a recall counts 3 s after portal space or a new landblock.
//!
//! The settings are kept in the character's `[keep_hunting]` table beside Staying Safe's:
//! `recall_after_death` (`"off"`, `"spell"` or `"item"`), `recall_spell` (a recall spell's id,
//! Primary Portal Recall by default), `recall_item` (an item's name), `recall_low_components` and
//! the counts `low_tapers` and `low_scarabs` that count as low. The other stops and the recall
//! after each are [`super::end_rules`]'s.

use pyreal_automation::Command;
use pyreal_primitives::ObjectId;

use super::end_rules::{Caster, EndRules, Home, NO_LIFESTONE_TIE, NO_PORTAL_TIE};

/// How the character recalls.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Way {
    #[default]
    Off,
    /// Cast this recall spell.
    Spell(u32),
    /// Use the carried item of this name (exactly, else the first whose name holds it).
    Item(String),
}

/// Primary Portal Recall, RynthAi's spell when none is named.
pub const PRIMARY_PORTAL_RECALL: u32 = 48;

/// The recall settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallSettings {
    pub after_death: Way,
    /// Stop and recall to the lifestone when the components run low.
    pub low_components: bool,
    /// Tapers of every kind together at or under this are low; 0 is off.
    pub low_tapers: u32,
    /// Any one kind of scarab but Diamond at or under this is low; 0 is off.
    pub low_scarabs: u32,
    /// The other stops, and the recall after each.
    pub ends: EndRules,
}

impl Default for RecallSettings {
    fn default() -> Self {
        Self {
            after_death: Way::Off,
            low_components: false,
            low_tapers: 10,
            low_scarabs: 2,
            ends: EndRules::default(),
        }
    }
}

/// The recall settings from the `[keep_hunting]` table's text; what was wrong, if anything.
#[must_use]
pub fn settings(text: &str) -> (RecallSettings, Option<String>) {
    let mut s = RecallSettings::default();
    let Ok(doc) = text.parse::<toml::Table>() else {
        return (s, None);
    };
    let count = |k: &str| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .map(|v| u32::try_from(v.clamp(0, 10_000)).unwrap_or(0))
    };
    let (ends, mut why) = EndRules::read(&doc);
    s.ends = ends;
    let spell = count("recall_spell")
        .filter(|v| *v > 0)
        .unwrap_or(PRIMARY_PORTAL_RECALL);
    let item = doc
        .get("recall_item")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    match doc.get("recall_after_death").and_then(toml::Value::as_str) {
        None | Some("off") => {}
        Some("spell") => s.after_death = Way::Spell(spell),
        Some("item") if !item.is_empty() => s.after_death = Way::Item(item),
        Some("item") => {
            why = Some("recall_after_death is \"item\" with no recall_item named.".into())
        }
        Some(v) => why = Some(format!("recall_after_death {v:?} is not one it knows.")),
    }
    if let Some(b) = doc
        .get("recall_low_components")
        .and_then(toml::Value::as_bool)
    {
        s.low_components = b;
    }
    if let Some(v) = count("low_tapers") {
        s.low_tapers = v;
    }
    if let Some(v) = count("low_scarabs") {
        s.low_scarabs = v;
    }
    (s, why)
}

/// The recall settings written into the `[keep_hunting]` table, beside Staying Safe's.
pub fn write_into(s: &RecallSettings, doc: &mut toml::Table) {
    let (way, spell, item) = match &s.after_death {
        Way::Off => ("off", None, None),
        Way::Spell(id) => ("spell", Some(*id), None),
        Way::Item(name) => ("item", None, Some(name.clone())),
    };
    doc.insert("recall_after_death".into(), way.into());
    if let Some(id) = spell {
        doc.insert("recall_spell".into(), i64::from(id).into());
    }
    if let Some(n) = item {
        doc.insert("recall_item".into(), n.into());
    }
    doc.insert("recall_low_components".into(), s.low_components.into());
    doc.insert("low_tapers".into(), i64::from(s.low_tapers).into());
    doc.insert("low_scarabs".into(), i64::from(s.low_scarabs).into());
    s.ends.write_into(doc);
}

/// How long after coming back to life, out of portal space, the recall starts.
pub const RESPAWN_WAIT: f64 = 5.0;
/// Between tries: a spell, an item.
pub const SPELL_RETRY: f64 = 4.0;
pub const ITEM_RETRY: f64 = 6.0;
/// The most tries, and how long they may take.
pub const MAX_FIRES: u32 = 5;
pub const GIVE_UP_AFTER: f64 = 60.0;
/// How long portal space or a new landblock lasts before the recall counts.
pub const SETTLE: f64 = 3.0;

/// What a frame shows the recalls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub now: f64,
    /// The character's deaths since it logged in.
    pub deaths: u32,
    /// Health above 0.
    pub alive: bool,
    pub portal: bool,
    /// The landblock the character is in, when known.
    pub landblock: Option<u32>,
    /// Automation runs (a feature on, not paused or stopped).
    pub running: bool,
}

/// What to do this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// Try the recall now.
    Fire,
    /// Say this line; the run is over.
    Say(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    /// Dead with automation running; waiting to come back.
    Dead,
    /// Alive and out of portal space since then.
    Back(f64),
    /// Trying: since when, the last try, how many, the landblock it started in.
    Trying {
        since: f64,
        last: f64,
        fires: u32,
        from: Option<u32>,
    },
    /// Teleported at that time; it counts once settled.
    Settling(f64),
}

/// Recall On Death: armed by a death while automation runs, it recalls once the character is back.
#[derive(Debug, Clone)]
pub struct DeathRecall {
    state: State,
    deaths: Option<u32>,
}

impl Default for DeathRecall {
    fn default() -> Self {
        Self {
            state: State::Idle,
            deaths: None,
        }
    }
}

impl DeathRecall {
    /// Whether a recall after a death is waiting to go or under way, so automation waits for it.
    #[must_use]
    pub const fn pending(&self) -> bool {
        matches!(
            self.state,
            State::Dead | State::Back(_) | State::Trying { .. }
        )
    }

    /// The server's refusal `code`: a tie that was never made ends it at once. What to say then.
    pub fn refused(&mut self, code: u32) -> Option<String> {
        let what = match code {
            NO_LIFESTONE_TIE => "lifestone",
            NO_PORTAL_TIE => "portal",
            _ => return None,
        };
        matches!(self.state, State::Trying { .. }).then(|| {
            self.give_up();
            format!("Recall after death skipped because no {what} destination is available.")
        })
    }

    /// No try can work: automation goes on from here.
    pub fn give_up(&mut self) {
        self.state = State::Idle;
    }

    /// One frame. `way` is the setting; a second death starts it over.
    pub fn step(&mut self, way: &Way, s: &Seen) -> Step {
        let died = self.deaths.is_some_and(|d| s.deaths > d);
        self.deaths = Some(s.deaths);
        if *way == Way::Off {
            self.state = State::Idle;
            return Step::Wait;
        }
        if died {
            self.state = if s.running { State::Dead } else { State::Idle };
            return Step::Wait;
        }
        let retry = if matches!(way, Way::Item(_)) {
            ITEM_RETRY
        } else {
            SPELL_RETRY
        };
        match self.state {
            State::Idle => Step::Wait,
            State::Dead => {
                if s.alive && !s.portal {
                    self.state = State::Back(s.now);
                }
                Step::Wait
            }
            State::Back(t) => {
                if !s.alive || s.portal {
                    self.state = State::Dead;
                    Step::Wait
                } else if s.now - t >= RESPAWN_WAIT {
                    self.state = State::Trying {
                        since: s.now,
                        last: s.now,
                        fires: 1,
                        from: s.landblock,
                    };
                    Step::Fire
                } else {
                    Step::Wait
                }
            }
            State::Trying {
                since,
                last,
                fires,
                from,
            } => {
                if s.portal || (from.is_some() && s.landblock.is_some() && s.landblock != from) {
                    self.state = State::Settling(s.now);
                    Step::Wait
                } else if s.now - since >= GIVE_UP_AFTER
                    || (fires >= MAX_FIRES && s.now - last >= retry)
                {
                    self.state = State::Idle;
                    Step::Say(format!(
                        "The recall after death failed to teleport your character after {fires} attempts."
                    ))
                } else if s.now - last >= retry && fires < MAX_FIRES {
                    self.state = State::Trying {
                        since,
                        last: s.now,
                        fires: fires + 1,
                        from,
                    };
                    Step::Fire
                } else {
                    Step::Wait
                }
            }
            State::Settling(_) if s.portal => {
                self.state = State::Settling(s.now);
                Step::Wait
            }
            State::Settling(t) => {
                if s.now - t >= SETTLE {
                    self.state = State::Idle;
                    Step::Say("Recalled after the death.".into())
                } else {
                    Step::Wait
                }
            }
        }
    }
}

/// What one try of a recall spell does with what the character has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellTry {
    /// Take up this caster from the pack first.
    Wield(usize),
    Cast,
    /// No try can work, and this is why.
    Cannot(String),
}

/// One try of the recall `spell`: the death may have taken the wand out of the hand. `wields` counts
/// the casters this recall took up: each in the pack goes twice.
#[must_use]
pub fn spell_try(spell: u32, c: &Caster, wields: &mut usize) -> SpellTry {
    let taken_up = std::mem::take(wields);
    let name = Home::Spell(spell).name();
    let why = if !c.knows {
        format!("Recall skipped because you have not learned {name}.")
    } else if !c.trained {
        format!("{name} requires Item Enchantment. Recall skipped.")
    } else if c.held {
        return SpellTry::Cast;
    } else if taken_up < 2 * c.in_pack {
        *wields = taken_up + 1;
        return SpellTry::Wield(taken_up % c.in_pack);
    } else if c.in_pack > 0 {
        format!("{name} requires a wand, staff or orb you can equip. Recall skipped.")
    } else {
        format!("{name} requires a wand, staff or orb. Recall skipped because none is available.")
    };
    let mut why = why;
    if let Some(first) = why.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    SpellTry::Cannot(why)
}

/// From taking up a caster to the cast, where nothing else tries again.
pub const WIELD_WAIT: f64 = 2.0;

/// Between tries of the lifestone recall: longer than its animation, so a try while it runs is
/// only refused as too busy.
pub const LIFESTONE_RETRY: f64 = 8.0;

/// One recall tried again until it takes the character somewhere: portal space, or a new
/// landblock, lasting [`SETTLE`]. At most [`MAX_FIRES`] tries in [`GIVE_UP_AFTER`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tries {
    since: f64,
    last: f64,
    fires: u32,
    from: Option<u32>,
    /// Out of portal space in a new place since then.
    landed: Option<f64>,
}

/// What a recall's tries do this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryStep {
    Wait,
    Fire,
    Landed,
    /// Given up after this many tries.
    GaveUp(u32),
}

impl Tries {
    /// The first try, made now.
    #[must_use]
    pub fn start(s: &Seen) -> Self {
        Self {
            since: s.now,
            last: s.now,
            fires: 1,
            from: s.landblock,
            landed: None,
        }
    }

    /// No try made yet: the first is due at once.
    #[must_use]
    pub fn ready(s: &Seen) -> Self {
        Self {
            last: f64::NEG_INFINITY,
            fires: 0,
            ..Self::start(s)
        }
    }

    /// How many tries were made.
    #[must_use]
    pub const fn fires(&self) -> u32 {
        self.fires
    }

    /// One frame, a try every `retry` seconds until it lands.
    pub fn step(&mut self, retry: f64, s: &Seen) -> TryStep {
        self.travel(s).unwrap_or_else(|| self.due(retry, s))
    }

    /// Whether it took the character away: `None` while it has not.
    pub fn travel(&mut self, s: &Seen) -> Option<TryStep> {
        let moved = self.from.is_some() && s.landblock.is_some() && s.landblock != self.from;
        if s.portal || (moved && self.landed.is_none()) {
            self.landed = Some(s.now);
            return Some(TryStep::Wait);
        }
        let t = self.landed?;
        Some(if s.now - t >= SETTLE {
            TryStep::Landed
        } else {
            TryStep::Wait
        })
    }

    /// Whether `retry` seconds have gone since the last try.
    #[must_use]
    pub fn is_due(&self, retry: f64, s: &Seen) -> bool {
        s.now - self.last >= retry
    }

    /// The next try, where the character has gone nowhere.
    pub fn due(&mut self, retry: f64, s: &Seen) -> TryStep {
        if s.now - self.since >= GIVE_UP_AFTER
            || (self.fires >= MAX_FIRES && s.now - self.last >= retry)
        {
            return TryStep::GaveUp(self.fires);
        }
        if s.now - self.last >= retry && self.fires < MAX_FIRES {
            self.last = s.now;
            self.fires += 1;
            return TryStep::Fire;
        }
        TryStep::Wait
    }
}

/// The carried spell components by kind: every taper together as `"tapers"`, and each scarab kind
/// but Diamond by its name. `items` are each carried component's name and stack.
#[must_use]
pub fn component_counts<'a>(
    items: impl IntoIterator<Item = (&'a str, u32)>,
) -> std::collections::BTreeMap<String, u32> {
    let mut out = std::collections::BTreeMap::new();
    for (name, n) in items {
        let key = if name.ends_with(" Taper") {
            "tapers".to_owned()
        } else if name.ends_with(" Scarab") && !name.starts_with("Diamond") {
            name.to_owned()
        } else {
            continue;
        };
        *out.entry(key).or_insert(0) += n.max(1);
    }
    out
}

/// Recall When Low On Components: a kind seen in the pack since login that is at or under its line
/// stops the run once, and again only after it has been over the line.
#[derive(Debug, Clone, Default)]
pub struct LowComponents {
    seen: std::collections::BTreeSet<String>,
    /// The low kinds a stop has named.
    stopped: std::collections::BTreeSet<String>,
    noted: bool,
}

/// What [`LowComponents`] says of a look; the kinds as "tapers 9, Lead Scarab 2".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Low {
    No,
    /// Said once after a stop: the run goes on with these still low.
    Still(String),
    /// The run stops for these.
    Stop(String),
}

impl LowComponents {
    /// One look at the carried `counts`.
    pub fn check(
        &mut self,
        s: &RecallSettings,
        running: bool,
        counts: &std::collections::BTreeMap<String, u32>,
    ) -> Low {
        if !s.low_components {
            return Low::No;
        }
        self.seen.extend(counts.keys().cloned());
        let have = |k: &String| counts.get(k).copied().unwrap_or(0);
        let low: std::collections::BTreeSet<String> = self
            .seen
            .iter()
            .filter(|k| {
                let line = if *k == "tapers" {
                    s.low_tapers
                } else {
                    s.low_scarabs
                };
                line > 0 && have(k) <= line
            })
            .cloned()
            .collect();
        self.stopped.retain(|k| low.contains(k));
        if !running || low.is_empty() {
            return Low::No;
        }
        let named: Vec<String> = low.iter().map(|k| format!("{k} {}", have(k))).collect();
        let named = named.join(", ");
        if low != self.stopped {
            self.stopped = low;
            self.noted = false;
            return Low::Stop(named);
        }
        if std::mem::replace(&mut self.noted, true) {
            return Low::No;
        }
        Low::Still(named)
    }
}

/// The item of the `held` named `name`, any case, that can be used now, or why there is none:
/// `cooling` is the seconds left of a cooldown.
pub(super) fn carried(
    world: &pyreal_client_model::World,
    held: impl IntoIterator<Item = u32>,
    cooling: impl Fn(u32) -> Option<f64>,
    name: &str,
) -> Result<u32, String> {
    let mut why = Command::NOT_CARRIED;
    for id in held {
        let Some(w) = world.weenie(ObjectId(id)) else {
            continue;
        };
        if !w.pwd.name.eq_ignore_ascii_case(name) {
            continue;
        }
        let cooldown = w.pwd.cooldown_id.filter(|c| *c != 0);
        if cooldown.and_then(&cooling).is_none_or(|left| left <= 0.0) {
            return Ok(id);
        }
        why = Command::COOLING_DOWN;
    }
    Err(format!("{name} {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(now: f64, deaths: u32, alive: bool, portal: bool, block: u32) -> Seen {
        Seen {
            now,
            deaths,
            alive,
            portal,
            landblock: Some(block),
            running: true,
        }
    }

    #[test]
    fn recall_settings_read_and_write_back_beside_staying_safes() {
        let (s, why) = settings(
            "after_death = \"stop\"\nrecall_after_death = \"item\"\nrecall_item = \"Portal Recall Gem\"\n\
             recall_low_components = true\nlow_tapers = 5\n",
        );
        assert_eq!(why, None);
        assert_eq!(s.after_death, Way::Item("Portal Recall Gem".into()));
        assert!(s.low_components);
        assert_eq!((s.low_tapers, s.low_scarabs), (5, 2));
        let mut doc = toml::Table::new();
        write_into(&s, &mut doc);
        assert_eq!(settings(&doc.to_string()).0, s);
        let (s, _) = settings("recall_after_death = \"spell\"\n");
        assert_eq!(s.after_death, Way::Spell(PRIMARY_PORTAL_RECALL));
        let (s, why) = settings("recall_after_death = \"item\"\n");
        assert_eq!(s.after_death, Way::Off);
        assert!(why.is_some());
    }

    #[test]
    fn a_death_while_running_recalls_five_seconds_after_coming_back_and_retries_until_it_teleports()
    {
        let way = Way::Spell(48);
        let mut r = DeathRecall::default();
        assert_eq!(r.step(&way, &seen(0.0, 3, true, false, 1)), Step::Wait);
        assert_eq!(
            r.step(&way, &seen(1.0, 4, false, false, 1)),
            Step::Wait,
            "died"
        );
        assert_eq!(
            r.step(&way, &seen(5.0, 4, true, true, 2)),
            Step::Wait,
            "portal space"
        );
        assert_eq!(
            r.step(&way, &seen(8.0, 4, true, false, 2)),
            Step::Wait,
            "back"
        );
        assert_eq!(r.step(&way, &seen(12.0, 4, true, false, 2)), Step::Wait);
        assert_eq!(r.step(&way, &seen(13.0, 4, true, false, 2)), Step::Fire);
        assert_eq!(r.step(&way, &seen(15.0, 4, true, false, 2)), Step::Wait);
        assert_eq!(
            r.step(&way, &seen(17.0, 4, true, false, 2)),
            Step::Fire,
            "a spell every 4 s"
        );
        assert_eq!(
            r.step(&way, &seen(18.0, 4, true, true, 2)),
            Step::Wait,
            "teleporting"
        );
        assert_eq!(r.step(&way, &seen(20.0, 4, true, true, 9)), Step::Wait);
        assert_eq!(
            r.step(&way, &seen(22.0, 4, true, false, 9)),
            Step::Wait,
            "out 2 s"
        );
        assert_eq!(
            r.step(&way, &seen(23.0, 4, true, false, 9)),
            Step::Say("Recalled after the death.".into())
        );
        assert_eq!(r.step(&way, &seen(40.0, 4, true, false, 9)), Step::Wait);
    }

    #[test]
    fn a_recall_that_never_lands_gives_up_after_five_tries_and_a_death_off_the_run_never_recalls() {
        let way = Way::Item("Gem".into());
        let mut r = DeathRecall::default();
        r.step(&way, &seen(0.0, 0, true, false, 1));
        r.step(&way, &seen(1.0, 1, false, false, 1));
        r.step(&way, &seen(2.0, 1, true, false, 1));
        let fires = (0..80)
            .map(|i| r.step(&way, &seen(7.0 + f64::from(i), 1, true, false, 1)))
            .filter(|s| *s == Step::Fire)
            .count();
        assert_eq!(fires, 5);
        let mut r = DeathRecall::default();
        let off = |now, deaths, alive| Seen {
            running: false,
            ..seen(now, deaths, alive, false, 1)
        };
        r.step(&way, &off(0.0, 0, true));
        r.step(&way, &off(1.0, 1, false));
        assert!((2..30).all(|i| r.step(&way, &off(f64::from(i), 1, true)) == Step::Wait));
    }

    #[test]
    fn a_death_recall_takes_up_a_spare_wand_and_ends_where_no_try_can_work() {
        let c = Caster {
            knows: true,
            trained: true,
            in_pack: 1,
            ..Caster::default()
        };
        let at = |c: Caster| spell_try(PRIMARY_PORTAL_RECALL, &c, &mut 0);
        assert_eq!(at(c), SpellTry::Wield(0));
        assert_eq!(at(Caster { held: true, ..c }), SpellTry::Cast);
        for none in [
            Caster { in_pack: 0, ..c },
            Caster { knows: false, ..c },
            Caster {
                trained: false,
                ..c
            },
        ] {
            let SpellTry::Cannot(why) = at(none) else {
                panic!("{none:?} can work");
            };
            assert!(why.contains("Recall skipped"), "{why}");
        }

        let way = Way::Spell(PRIMARY_PORTAL_RECALL);
        let mut r = DeathRecall::default();
        r.step(&way, &seen(0.0, 0, true, false, 1));
        r.step(&way, &seen(1.0, 1, false, false, 1));
        r.step(&way, &seen(2.0, 1, true, false, 1));
        assert_eq!(r.step(&way, &seen(7.0, 1, true, false, 1)), Step::Fire);
        assert_eq!(r.refused(0x0402), None, "a fizzle is tried again");
        assert!(r.pending());
        assert!(r.refused(NO_PORTAL_TIE).is_some());
        assert!(!r.pending());
        assert_eq!(r.step(&way, &seen(11.0, 1, true, false, 1)), Step::Wait);
    }

    /// A wand that can't be held was taken up every 2 seconds without end.
    #[test]
    fn a_recall_tries_each_wand_twice_and_then_says_so() {
        let c = Caster {
            knows: true,
            trained: true,
            in_pack: 2,
            ..Caster::default()
        };
        let mut wields = 0;
        let mut tried = Vec::new();
        while tried.len() < 20 {
            match spell_try(PRIMARY_PORTAL_RECALL, &c, &mut wields) {
                SpellTry::Wield(n) => tried.push(n),
                SpellTry::Cannot(why) => {
                    assert!(why.contains("you can equip"), "{why}");
                    break;
                }
                SpellTry::Cast => panic!("none is held"),
            }
        }
        assert_eq!(tried, [0, 1, 0, 1]);
        // The next recall starts afresh.
        assert_eq!(
            spell_try(PRIMARY_PORTAL_RECALL, &c, &mut wields),
            SpellTry::Wield(0)
        );
    }

    #[test]
    fn a_lifestone_recall_refused_as_too_busy_is_tried_again_until_it_lands() {
        let mut t = Tries::start(&seen(0.0, 0, true, false, 1));
        let steps: Vec<TryStep> = (1..=20)
            .map(|i| t.step(LIFESTONE_RETRY, &seen(f64::from(i), 0, true, false, 1)))
            .collect();
        assert_eq!(
            steps.iter().filter(|s| **s == TryStep::Fire).count(),
            2,
            "at 8 and 16 s"
        );
        assert_eq!(
            t.step(LIFESTONE_RETRY, &seen(21.0, 0, true, true, 1)),
            TryStep::Wait
        );
        assert_eq!(
            t.step(LIFESTONE_RETRY, &seen(23.0, 0, true, false, 7)),
            TryStep::Wait
        );
        assert_eq!(
            t.step(LIFESTONE_RETRY, &seen(26.0, 0, true, false, 7)),
            TryStep::Landed
        );
        let mut t = Tries::start(&seen(0.0, 0, true, false, 1));
        let last = (1..=70)
            .map(|i| t.step(LIFESTONE_RETRY, &seen(f64::from(i), 0, true, false, 1)))
            .find(|s| matches!(s, TryStep::GaveUp(_)));
        assert_eq!(last, Some(TryStep::GaveUp(5)));
    }

    #[test]
    fn low_components_stop_once_until_the_kind_has_been_over_its_line() {
        let s = RecallSettings {
            low_components: true,
            ..RecallSettings::default()
        };
        let mut low = LowComponents::default();
        let carry = |tapers, scarabs| {
            component_counts([
                ("Prismatic Taper", tapers),
                ("Lead Scarab", scarabs),
                ("Diamond Scarab", 1),
                ("Ashwood", 9),
            ])
        };
        let stop = |what: &str| Low::Stop(what.into());
        assert_eq!(low.check(&s, true, &carry(40, 5)), Low::No);
        assert_eq!(low.check(&s, true, &carry(40, 2)), stop("Lead Scarab 2"));
        assert_eq!(low.check(&s, false, &carry(40, 2)), Low::No);
        // Started again as low: said once, and it goes on, even as the kind runs out.
        assert_eq!(
            low.check(&s, true, &carry(40, 2)),
            Low::Still("Lead Scarab 2".into())
        );
        assert_eq!(low.check(&s, true, &carry(40, 1)), Low::No);
        let none = component_counts([("Prismatic Taper", 40)]);
        assert_eq!(low.check(&s, true, &none), Low::No);
        // Another kind has a stop of its own.
        assert_eq!(
            low.check(&s, true, &carry(9, 1)),
            stop("Lead Scarab 1, tapers 9")
        );
        assert_eq!(
            low.check(&s, true, &carry(9, 1)),
            Low::Still("Lead Scarab 1, tapers 9".into())
        );
        // Restocked, while stopped or not, a kind stops the run again, and gone counts as 0.
        assert_eq!(low.check(&s, false, &carry(9, 5)), Low::No);
        assert_eq!(low.check(&s, true, &carry(9, 5)), Low::No);
        let none = component_counts([("Prismatic Taper", 9)]);
        assert_eq!(low.check(&s, true, &none), stop("Lead Scarab 0, tapers 9"));
    }

    #[test]
    fn a_carried_item_is_found_by_its_name_and_waited_for_while_it_cools_down() {
        let mut world = pyreal_client_model::World::new();
        for (id, name, cooldown) in [(1, "Stamped Drift Gem", 7), (2, "Facility Hub Gem", 0)] {
            let mut w = pyreal_client_model::Weenie::new(ObjectId(id));
            w.pwd.name = name.into();
            w.pwd.cooldown_id = Some(cooldown);
            world.tables.weenies.insert(ObjectId(id), w);
        }
        let find = |name: &str, held: &[u32], left: Option<f64>| {
            carried(&world, held.iter().copied(), |_| left, name)
        };
        assert_eq!(find("stamped drift gem", &[2, 1], None), Ok(1));
        assert_eq!(find("Stamped Drift Gem", &[1], Some(-1.0)), Ok(1));
        assert_eq!(find("Facility Hub Gem", &[1, 2], Some(9.0)), Ok(2));
        let why = |r: Result<u32, String>| r.expect_err("not now");
        assert!(why(find("Stamped Drift Gem", &[1], Some(9.0))).contains(Command::COOLING_DOWN));
        assert!(why(find("Stamped Drift Gem", &[2], None)).contains(Command::NOT_CARRIED));
        assert!(why(find("Drift", &[1, 2], None)).contains(Command::NOT_CARRIED));
    }
}
