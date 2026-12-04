//! A scenario: a world set up, features switched on, a run, and the outcomes it asserts; the
//! features, activities and gap rows it covers; and whether today's engine is expected to fail it
//! (a known gap a lane flips to passing when it closes the row).

use pyreal_plugin_api::BotFeature;

use super::{Report, Speed};

/// The engine's activities a scenario may cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Activity {
    AutoHeal,
    AutoBuff,
    StayAlive,
    AutoLoot,
    AutoSell,
    BuffOthers,
    Shop,
    FollowAndAssist,
    KeepHunting,
    DeathRecovery,
    Metas,
}

impl Activity {
    pub const ALL: [Self; 11] = [
        Self::AutoHeal,
        Self::AutoBuff,
        Self::StayAlive,
        Self::AutoLoot,
        Self::AutoSell,
        Self::BuffOthers,
        Self::Shop,
        Self::FollowAndAssist,
        Self::KeepHunting,
        Self::DeathRecovery,
        Self::Metas,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AutoHeal => "Auto-Heal",
            Self::AutoBuff => "Auto-Buff",
            Self::StayAlive => "Stay alive",
            Self::AutoLoot => "Auto-Loot",
            Self::AutoSell => "Auto-Sell",
            Self::BuffOthers => "Buff Others",
            Self::Shop => "Shop",
            Self::FollowAndAssist => "Follow and assist",
            Self::KeepHunting => "Keep Hunting While Away",
            Self::DeathRecovery => "Death recovery",
            Self::Metas => "Metas",
        }
    }
}

/// How a scenario is run: its seed, its speed, and whether it prints a running summary.
#[derive(Debug, Clone)]
pub struct Pace {
    pub seed: u64,
    pub speed: Speed,
    pub verbose: bool,
    /// Who watches the run in a real client ([`super::watch`]); none for a test.
    pub watch: Option<super::watch::WatchRef>,
}

impl Pace {
    /// Seed `seed`, as fast as the machine allows, quiet: how the tests run.
    #[must_use]
    pub fn headless(seed: u64) -> Self {
        Self {
            seed,
            speed: Speed::Max,
            verbose: false,
            watch: None,
        }
    }
}

/// One scenario.
#[derive(Debug, Clone, Copy)]
pub struct Scenario {
    pub name: &'static str,
    /// What it shows, in a sentence.
    pub about: &'static str,
    pub features: &'static [BotFeature],
    pub activities: &'static [Activity],
    /// The gap review's inventory rows it covers (`area:number`).
    pub rows: &'static [&'static str],
    /// The known gap today's engine fails it on, naming its inventory rows; `None` when it is
    /// expected to pass.
    pub gap: Option<&'static str>,
    pub run: fn(&Pace) -> Report,
}

/// The scenario named `name`, in any list.
#[must_use]
pub fn find(name: &str) -> Option<Scenario> {
    every().find(|s| s.name == name)
}

/// The scenarios added after the first version, which the second coverage file maps.
pub fn more() -> impl Iterator<Item = Scenario> {
    super::scenarios_world::ALL
        .iter()
        .chain(super::scenarios_lanes::ALL)
        .chain(super::scenarios_travel::ALL)
        .chain(super::scenarios_nav::ALL)
        .chain(super::scenarios_retail::ALL)
        .chain(super::scenarios_nav::RETAIL)
        .chain(super::scenarios_metas::ALL)
        .chain(super::scenarios_hold::ALL)
        .chain(super::scenarios_fights::ALL)
        .chain(super::scenarios_order::ALL)
        .copied()
}

/// Every scenario: the first version's, then the newer ones.
pub fn every() -> impl Iterator<Item = Scenario> {
    super::scenarios::ALL.iter().copied().chain(more())
}

/// Whether `s` reads the retail data (so runs only where it is).
#[must_use]
pub fn needs_retail_data(s: &Scenario) -> bool {
    super::scenarios_retail::ALL
        .iter()
        .chain(super::scenarios_nav::RETAIL)
        .any(|r| r.name == s.name)
}

/// Run `s` at `pace`; its report carries its known gap.
#[must_use]
pub fn run(s: &Scenario, pace: &Pace) -> Report {
    let mut r = (s.run)(pace);
    r.gap = s.gap.map(str::to_owned);
    r
}
