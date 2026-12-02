//! What the player switched on, pressed in and paused, kept per character between logins in the
//! `[kept.automation]` table. Buff Others and the Shop keep their own switches
//! (`[kept.buff_others]`, `[kept.shop]`); Test Mode is never kept. A run the watchdog stopped
//! keeps its switches and comes back paused, with why.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_plugin_api::BotFeature;

/// The features whose switches Buff Others' and the Shop's own tables keep.
const KEPT_ELSEWHERE: [BotFeature; 4] = [
    BotFeature::BuffBot,
    BotFeature::BuffBotAi,
    BotFeature::Shop,
    BotFeature::ShopAi,
];

/// The pairs that run one at a time: turning one on drops the other.
const ONE_AT_A_TIME: [(BotFeature, BotFeature); 1] =
    [(BotFeature::CombatRoute, BotFeature::CombatRoam)];

/// Whether this table keeps `f`'s switch.
#[must_use]
pub fn keeps(f: BotFeature) -> bool {
    !KEPT_ELSEWHERE.contains(&f)
}

/// The switches on, the run paused, and each row's toggles pressed in, by their place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub on: BTreeSet<BotFeature>,
    pub paused: bool,
    /// The line saying why, when the watchdog's stop paused it.
    pub why: Option<String>,
    pub toggles: BTreeMap<BotFeature, BTreeSet<u8>>,
}

impl Kept {
    /// From the `[kept.automation]` table; keys it doesn't know are left out.
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let features = |v: &toml::Value| -> Vec<BotFeature> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(toml::Value::as_str)
                        .filter_map(BotFeature::parse)
                        .collect()
                })
                .unwrap_or_default()
        };
        let on = t
            .get("on")
            .map(features)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| keeps(*f))
            .collect();
        let toggles = t
            .get("toggles")
            .and_then(toml::Value::as_table)
            .map(|tt| {
                tt.iter()
                    .filter_map(|(k, v)| {
                        let f = BotFeature::parse(k)?;
                        let pressed: BTreeSet<u8> = v
                            .as_array()?
                            .iter()
                            .filter_map(toml::Value::as_integer)
                            .filter_map(|i| u8::try_from(i).ok())
                            .collect();
                        (!pressed.is_empty()).then_some((f, pressed))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let paused = t.get("paused").and_then(toml::Value::as_bool) == Some(true);
        Self {
            on,
            paused,
            why: t
                .get("paused_why")
                .and_then(toml::Value::as_str)
                .filter(|w| paused && !w.is_empty())
                .map(str::to_owned),
            toggles,
        }
    }

    /// As the `[kept.automation]` table.
    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let mut t = toml::Table::new();
        t.insert(
            "on".into(),
            self.on
                .iter()
                .map(|f| toml::Value::from(f.key()))
                .collect::<Vec<_>>()
                .into(),
        );
        t.insert("paused".into(), self.paused.into());
        if let Some(w) = &self.why {
            t.insert("paused_why".into(), w.as_str().into());
        }
        let toggles: toml::Table = self
            .toggles
            .iter()
            .map(|(f, p)| {
                (
                    f.key().to_owned(),
                    p.iter()
                        .map(|i| toml::Value::from(i64::from(*i)))
                        .collect::<Vec<_>>()
                        .into(),
                )
            })
            .collect();
        if !toggles.is_empty() {
            t.insert("toggles".into(), toggles.into());
        }
        t
    }

    /// The player's switch of `f` and what the engine had on before and after it. A refused switch
    /// on leaves the file as it was, so a feature the world refused at login is asked again at the
    /// next.
    pub fn switched(
        &mut self,
        f: BotFeature,
        on: bool,
        taken: bool,
        before: &BTreeSet<BotFeature>,
        after: &BTreeSet<BotFeature>,
    ) {
        if on && !taken {
            return;
        }
        for g in after.difference(before) {
            self.on.insert(*g);
        }
        for g in before.difference(after) {
            self.on.remove(g);
        }
        if on {
            for (a, b) in ONE_AT_A_TIME {
                let other = if f == a {
                    Some(b)
                } else {
                    (f == b).then_some(a)
                };
                if let Some(o) = other.filter(|o| !after.contains(o)) {
                    self.on.remove(&o);
                }
            }
        } else {
            self.on.remove(&f);
            self.on.retain(|g| g.needs() != Some(f));
            if after.is_empty() {
                self.set_paused(false);
            }
        }
        self.on.retain(|g| keeps(*g));
    }

    /// A row's toggle pressed in or out.
    pub fn toggled(&mut self, f: BotFeature, index: u8, on: bool) {
        let pressed = self.toggles.entry(f).or_default();
        if on {
            pressed.insert(index);
        } else {
            pressed.remove(&index);
        }
        if pressed.is_empty() {
            self.toggles.remove(&f);
        }
    }

    /// Stop All or Panic ended the run: every switch off, nothing paused.
    pub fn ended(&mut self) {
        self.on.clear();
        self.paused = false;
        self.why = None;
    }

    /// The watchdog stopped the run: the switches stay, and the next login comes back paused
    /// saying `why`.
    pub fn stopped(&mut self, why: String) {
        self.paused = true;
        self.why = Some(why);
    }

    /// The player paused or resumed.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.why = None;
    }

    /// A run begun again after a stop: what is on now, running.
    pub fn begun(&mut self, on: BTreeSet<BotFeature>) {
        self.on = on;
        self.set_paused(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_back_what_it_wrote_and_skips_what_it_does_not_know() {
        let mut k = Kept::default();
        k.on.extend([BotFeature::Vitals, BotFeature::CombatRoute]);
        k.stopped("Automation is paused because it stopped when you were disconnected.".into());
        k.toggled(BotFeature::Vitals, 2, true);
        let t = k.to_table();
        assert_eq!(Kept::from_table(&t), k);
        let odd: toml::Table = "on = [\"vitals\", \"warp\", \"buff_bot\", 3]\npaused = \"yes\"\n\
            [toggles]\nvitals = [0, -1, 300]\nwarp = [1]\n"
            .parse()
            .expect("toml");
        let r = Kept::from_table(&odd);
        assert_eq!(r.on, BTreeSet::from([BotFeature::Vitals]));
        assert!(!r.paused);
        assert_eq!(
            r.toggles,
            BTreeMap::from([(BotFeature::Vitals, BTreeSet::from([0]))])
        );
        assert_eq!(Kept::from_table(&toml::Table::new()), Kept::default());
    }

    #[test]
    fn a_switch_follows_the_engine_and_a_refusal_changes_nothing() {
        let set = |fs: &[BotFeature]| fs.iter().copied().collect::<BTreeSet<_>>();
        let mut k = Kept::default();
        k.switched(
            BotFeature::CombatRoute,
            true,
            true,
            &set(&[]),
            &set(&[BotFeature::Combat, BotFeature::CombatRoute]),
        );
        assert_eq!(k.on, set(&[BotFeature::Combat, BotFeature::CombatRoute]));
        // Refused at a login: still asked at the next.
        k.on.insert(BotFeature::CombatUnattended);
        k.switched(
            BotFeature::CombatUnattended,
            true,
            false,
            &set(&[]),
            &set(&[]),
        );
        assert!(k.on.contains(&BotFeature::CombatUnattended));
        // Auto-Combat off takes the ways of hunting with it, refused ones too.
        k.paused = true;
        k.switched(
            BotFeature::Combat,
            false,
            true,
            &set(&[BotFeature::Combat, BotFeature::CombatRoute]),
            &set(&[]),
        );
        assert!(k.on.is_empty());
        assert!(!k.paused);
        // The area in place of the route.
        k.on.insert(BotFeature::CombatRoute);
        k.switched(
            BotFeature::CombatRoam,
            true,
            true,
            &set(&[]),
            &set(&[BotFeature::Combat, BotFeature::CombatRoam]),
        );
        assert_eq!(k.on, set(&[BotFeature::Combat, BotFeature::CombatRoam]));
    }
}
