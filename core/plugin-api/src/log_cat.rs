//! The client's automation log categories, as RynthAi's Diagnostics settings name them, and the
//! level each is traced at.
//!
//! Every line of the automation's log has a category. A category at [`TraceLevel::Trace`] writes
//! its lines to a file of its own, and at [`TraceLevel::Info`] to the character's log as well.
//! The levels are kept as RynthAi keeps them: `Name=Level` for each category, joined by `,`,
//! with 0 for Off, 1 for Trace and 2 for Info.

/// One part of the automation, for its log lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogCat {
    /// Switches, stops, deaths, settings and files.
    General,
    /// The `/ra`, `/vt`, `/mt` and `/ub` words.
    Commands,
    Combat,
    /// Lines of sight: what stands between the character and a monster.
    Raycast,
    Buffing,
    Healing,
    Pets,
    /// Routes, walks, hunts, patrols and getting unstuck.
    Navigation,
    Doors,
    Looting,
    /// Stacking, cramming and opening what the character carries.
    Inventory,
    Salvage,
    Vendor,
    Trade,
    ManaStones,
    Meta,
    /// Ammunition and kits made.
    Crafting,
}

impl LogCat {
    /// Every category, in the order the settings list them.
    pub const ALL: [Self; 17] = [
        Self::General,
        Self::Commands,
        Self::Combat,
        Self::Raycast,
        Self::Buffing,
        Self::Healing,
        Self::Pets,
        Self::Navigation,
        Self::Doors,
        Self::Looting,
        Self::Inventory,
        Self::Salvage,
        Self::Vendor,
        Self::Trade,
        Self::ManaStones,
        Self::Meta,
        Self::Crafting,
    ];

    /// Its name, as RynthAi writes it in a file and the settings show it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Commands => "Commands",
            Self::Combat => "Combat",
            Self::Raycast => "Raycast",
            Self::Buffing => "Buffing",
            Self::Healing => "Healing",
            Self::Pets => "Pets",
            Self::Navigation => "Navigation",
            Self::Doors => "Doors",
            Self::Looting => "Looting",
            Self::Inventory => "Inventory",
            Self::Salvage => "Salvage",
            Self::Vendor => "Vendor",
            Self::Trade => "Trade",
            Self::ManaStones => "ManaStones",
            Self::Meta => "Meta",
            Self::Crafting => "Crafting",
        }
    }

    /// The category of `name`, in any case.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name.trim()))
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// How far a category's lines are kept beyond the automation's own log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum TraceLevel {
    #[default]
    Off,
    /// Its lines go to its own trace file.
    Trace,
    /// Its lines go to its trace file and the character's log.
    Info,
}

impl TraceLevel {
    const fn number(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Trace => 1,
            Self::Info => 2,
        }
    }

    const fn of(n: u8) -> Option<Self> {
        match n {
            0 => Some(Self::Off),
            1 => Some(Self::Trace),
            2 => Some(Self::Info),
            _ => None,
        }
    }
}

/// The level of every category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TraceLevels([TraceLevel; LogCat::ALL.len()]);

impl TraceLevels {
    #[must_use]
    pub const fn get(&self, cat: LogCat) -> TraceLevel {
        self.0[cat.index()]
    }

    pub fn set(&mut self, cat: LogCat, level: TraceLevel) {
        self.0[cat.index()] = level;
    }

    /// Whether `cat`'s lines are traced at all.
    #[must_use]
    pub fn traced(&self, cat: LogCat) -> bool {
        self.get(cat) != TraceLevel::Off
    }

    /// Whether any category is traced.
    #[must_use]
    pub fn any(&self) -> bool {
        self.0.iter().any(|l| *l != TraceLevel::Off)
    }

    /// The levels as RynthAi keeps them; a category that is off is left out.
    #[must_use]
    pub fn to_words(&self) -> String {
        LogCat::ALL
            .into_iter()
            .filter(|c| self.traced(*c))
            .map(|c| format!("{}={}", c.name(), self.get(c).number()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The levels from RynthAi's words. A name it doesn't know, a level it doesn't know or a
    /// category named without a level is passed over; a bare name is traced.
    #[must_use]
    pub fn parse(words: &str) -> Self {
        let mut out = Self::default();
        for part in words.split([',', ';']) {
            let (name, level) = part.split_once('=').unwrap_or((part, "1"));
            let Some(cat) = LogCat::parse(name) else {
                continue;
            };
            if let Some(level) = level.trim().parse().ok().and_then(TraceLevel::of) {
                out.set(cat, level);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{LogCat, TraceLevel, TraceLevels};

    #[test]
    fn the_levels_read_back_as_rynthai_writes_them() {
        let mut l = TraceLevels::default();
        assert_eq!(l.to_words(), "");
        l.set(LogCat::Combat, TraceLevel::Trace);
        l.set(LogCat::ManaStones, TraceLevel::Info);
        assert_eq!(l.to_words(), "Combat=1,ManaStones=2");
        assert_eq!(TraceLevels::parse(&l.to_words()), l);
        // Any case, spaces, a bare name, and words it doesn't know.
        let read = TraceLevels::parse(" combat = 1 ,Looting, Radar=1, Doors=7, Meta=0");
        assert_eq!(read.get(LogCat::Combat), TraceLevel::Trace);
        assert_eq!(read.get(LogCat::Looting), TraceLevel::Trace);
        assert_eq!(read.get(LogCat::Doors), TraceLevel::Off);
        assert_eq!(read.get(LogCat::Meta), TraceLevel::Off);
        assert!(read.any() && !TraceLevels::default().any());
    }

    #[test]
    fn every_category_has_its_own_name() {
        for c in LogCat::ALL {
            assert_eq!(LogCat::parse(c.name()), Some(c));
        }
    }
}
