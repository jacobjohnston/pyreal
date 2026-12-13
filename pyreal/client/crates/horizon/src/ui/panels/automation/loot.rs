//! Auto-Loot's settings the RynthAi windows show and change: the loot profile and combining
//! bags. The run controller fills [`LootView`] from the character's file; each change
//! goes back as an [`super::AutomationRequest::Loot`].

/// Auto-Loot's settings as the character's file holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootView {
    /// The loot profiles in the RynthSuite Loot folder, by file name.
    pub profiles: Vec<String>,
    /// The profile chosen; `None` loots by the Keep marks only.
    pub profile: Option<String>,
    pub combine_bags: bool,
}

/// A change to Auto-Loot's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootAsk {
    /// The profile by its file name; `None` for the Keep marks only.
    Profile(Option<String>),
    CombineBags(bool),
}
