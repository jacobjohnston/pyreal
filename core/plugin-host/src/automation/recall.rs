//! The recalls the client's automation makes by itself: back to the hunt after a death (Recall On
//! Death, by a recall spell or an item), the watchdog's recall step, and home to the lifestone when
//! the components run low. RynthAi's timings: a spell is tried every 4 s and an item every 6 s, at
//! most 5 times in a minute, and a recall counts 3 s after portal space or a new landblock.
//!
//! The settings are kept in the character's `[keep_hunting]` table beside Staying Safe's:
//! `recall_after_death` (`"off"`, `"spell"` or `"item"`), `recall_spell` (a recall spell's id,
//! Primary Portal Recall by default), `recall_item` (an item's name), `recall_low_components` and
//! the counts `low_tapers` and `low_scarabs` that count as low.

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
    /// Pause and recall to the lifestone when the components run low.
    pub low_components: bool,
    /// Tapers of every kind together at or under this are low; 0 is off.
    pub low_tapers: u32,
    /// Any one kind of scarab but Diamond at or under this is low; 0 is off.
    pub low_scarabs: u32,
}

impl Default for RecallSettings {
    fn default() -> Self {
        Self {
            after_death: Way::Off,
            low_components: false,
            low_tapers: 10,
            low_scarabs: 2,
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
    let mut why = None;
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
    /// The character's count of deaths (integer property 43).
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
                        "The recall after the death did not take the character anywhere in {fires} tries."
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

    /// One frame, a try every `retry` seconds until it lands.
    pub fn step(&mut self, retry: f64, s: &Seen) -> TryStep {
        let moved = self.from.is_some() && s.landblock.is_some() && s.landblock != self.from;
        if s.portal || (moved && self.landed.is_none()) {
            self.landed = Some(s.now);
            return TryStep::Wait;
        }
        if let Some(t) = self.landed {
            return if s.now - t >= SETTLE {
                TryStep::Landed
            } else {
                TryStep::Wait
            };
        }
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

/// Recall When Low On Components: a kind seen in the pack this run that is at or under its line
/// fires it once; a new run arms it again.
#[derive(Debug, Clone, Default)]
pub struct LowComponents {
    seen: std::collections::BTreeSet<String>,
    fired: bool,
    was_running: bool,
}

impl LowComponents {
    /// What runs low, as "tapers 9, Lead Scarab 2", when it fires this frame.
    pub fn check(
        &mut self,
        s: &RecallSettings,
        running: bool,
        counts: &std::collections::BTreeMap<String, u32>,
    ) -> Option<String> {
        if running && !self.was_running {
            self.fired = false;
        }
        self.was_running = running;
        if !s.low_components || !running || self.fired {
            return None;
        }
        self.seen.extend(counts.keys().cloned());
        let low: Vec<String> = self
            .seen
            .iter()
            .filter_map(|k| {
                let have = counts.get(k).copied().unwrap_or(0);
                let line = if k == "tapers" {
                    s.low_tapers
                } else {
                    s.low_scarabs
                };
                (line > 0 && have <= line).then(|| format!("{k} {have}"))
            })
            .collect();
        if low.is_empty() {
            return None;
        }
        self.fired = true;
        Some(low.join(", "))
    }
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
    fn low_components_fire_once_a_run_for_a_kind_seen_this_run() {
        let s = RecallSettings {
            low_components: true,
            ..RecallSettings::default()
        };
        let mut low = LowComponents::default();
        let counts = component_counts([
            ("Prismatic Taper", 40),
            ("Lead Scarab", 5),
            ("Diamond Scarab", 1),
            ("Ashwood", 9),
        ]);
        assert_eq!(low.check(&s, true, &counts), None);
        let counts = component_counts([("Prismatic Taper", 40), ("Lead Scarab", 2)]);
        assert_eq!(low.check(&s, true, &counts), Some("Lead Scarab 2".into()));
        assert_eq!(low.check(&s, true, &counts), None, "once a run");
        low.check(&s, false, &counts);
        let none = component_counts([("Prismatic Taper", 40)]);
        assert_eq!(
            low.check(&s, true, &none),
            Some("Lead Scarab 0".into()),
            "gone counts as 0"
        );
    }
}
