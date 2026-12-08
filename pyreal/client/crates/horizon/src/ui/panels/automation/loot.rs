//! Auto-Loot's settings the RynthAi windows show and change: the loot profile, the range, chests
//! and combining bags. The run controller fills [`LootView`] from the character's file; each change
//! goes back as an [`super::AutomationRequest::Loot`].

/// Auto-Loot's settings as the character's file holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootView {
    /// The loot profiles in the RynthSuite Loot folder, by file name.
    pub profiles: Vec<String>,
    /// The profile chosen; `None` loots by the Keep marks only.
    pub profile: Option<String>,
    pub chests: bool,
    pub combine_bags: bool,
    /// Corpses and chests within this many metres.
    pub range: u32,
    /// RynthAi's looter is the one picked; otherwise Pyreal's.
    pub rynth: bool,
}

/// A change to Auto-Loot's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootAsk {
    /// The profile by its file name; `None` for the Keep marks only.
    Profile(Option<String>),
    Chests(bool),
    CombineBags(bool),
    Range(u32),
    /// Which looter runs: RynthAi's (`true`) or Pyreal's.
    Looter(bool),
}
