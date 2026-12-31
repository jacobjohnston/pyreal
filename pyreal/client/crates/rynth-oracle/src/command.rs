//! `/ro`: its words, and what it answers.

/// A tab of the Oracle window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Quests,
    Guide,
    Character,
    Skills,
    Attributes,
    Progress,
    Augs,
    Society,
    Titles,
    Cantrips,
    Void,
    Fellowship,
    Ask,
}

impl Tab {
    pub const ALL: [Self; 13] = [
        Self::Quests,
        Self::Guide,
        Self::Character,
        Self::Skills,
        Self::Attributes,
        Self::Progress,
        Self::Augs,
        Self::Society,
        Self::Titles,
        Self::Cantrips,
        Self::Void,
        Self::Fellowship,
        Self::Ask,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Quests => "Quests",
            Self::Guide => "Guide",
            Self::Character => "Character",
            Self::Skills => "Skills",
            Self::Attributes => "Attributes",
            Self::Progress => "Progress",
            Self::Augs => "Augs",
            Self::Society => "Society",
            Self::Titles => "Titles",
            Self::Cantrips => "Cantrips",
            Self::Void => "Void",
            Self::Fellowship => "Fellowship",
            Self::Ask => "Ask",
        }
    }

    /// The tab of a name; one no longer there opens Quests.
    pub fn named(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.name() == name)
            .unwrap_or(Self::Quests)
    }
}

/// A list of the Guide tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuideList {
    #[default]
    All,
    Story,
    Dailies,
    Weekly,
    KillTasks,
    Society,
    Contracts,
}

impl GuideList {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Story,
        Self::Dailies,
        Self::Weekly,
        Self::KillTasks,
        Self::Society,
        Self::Contracts,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Story => "Story",
            Self::Dailies => "Dailies",
            Self::Weekly => "Weekly",
            Self::KillTasks => "Kill Tasks",
            Self::Society => "Society",
            Self::Contracts => "Contracts",
        }
    }
}

/// What a row of the Quests tab is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Quest,
    Legendary,
    Marker,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Quest, Self::Legendary, Self::Marker];

    pub fn name(self) -> &'static str {
        match self {
            Self::Quest => "Quests",
            Self::Legendary => "Legendary",
            Self::Marker => "Markers",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiWord {
    On,
    Off,
    Read,
    Status,
}

/// What `/ro` was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Open or close the Oracle window.
    Window,
    Void,
    Timers,
    /// Read the quest flags now.
    Quests,
    /// Show the window on a tab: it never closes it.
    Tab(Tab),
    Guide(GuideList),
    /// The Quests tab's trackers: one kind, or all of them.
    Trackers(Option<Kind>),
    Status,
    /// RynthSuite Settings on its About page.
    About,
    Help,
    Wiki(WikiWord),
    Unknown(String),
}

impl Command {
    /// The words after `/ro`.
    pub fn parse(words: &str) -> Self {
        let words = words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        match words.as_str() {
            "" => Self::Window,
            "void" => Self::Void,
            "timers" | "timer" => Self::Timers,
            "quests" | "refresh" => Self::Quests,
            "fellowship" | "fellow" | "fship" => Self::Tab(Tab::Fellowship),
            "character" | "char" => Self::Tab(Tab::Character),
            "legendary" | "legend" | "john" => Self::Trackers(Some(Kind::Legendary)),
            "markers" | "marker" => Self::Trackers(Some(Kind::Marker)),
            "trackers" => Self::Trackers(None),
            "skills" | "skill" => Self::Tab(Tab::Skills),
            "attributes" | "attrs" | "attribute" | "vitals" => Self::Tab(Tab::Attributes),
            "progress" | "progression" => Self::Tab(Tab::Progress),
            "guide" => Self::Tab(Tab::Guide),
            "killtasks" | "kill tasks" | "guide kill tasks" | "guide killtasks" => {
                Self::Guide(GuideList::KillTasks)
            }
            "guide society" => Self::Guide(GuideList::Society),
            "contracts" | "guide contracts" => Self::Guide(GuideList::Contracts),
            "status" => Self::Status,
            "about" => Self::About,
            "help" | "?" => Self::Help,
            "wiki" | "wiki status" => Self::Wiki(WikiWord::Status),
            "wiki on" => Self::Wiki(WikiWord::On),
            "wiki off" => Self::Wiki(WikiWord::Off),
            "wiki read" | "wiki refresh" => Self::Wiki(WikiWord::Read),
            _ => Self::Unknown(words),
        }
    }
}

pub const USAGE: &str = "Commands: /ro (window), /ro character (Character tab: status, session), \
    /ro skills|attributes|progress (those tabs), /ro void (Void window), \
    /ro timers (Quest Timers window), /ro fellowship (Fellowship tab), \
    /ro trackers (Quests tab, trackers only), /ro legendary (John's 30 key quests), /ro markers, \
    /ro guide (Guide tab: wiki quests with steps; /ro killtasks, /ro guide society, /ro contracts), \
    /ro quests (read quest flags), /ro wiki on|off|read|status (the AC Community Wiki feed, off \
    until turned on), /ro status, /ro about (About page of RynthSuite Settings).";

/// The commands and what each does, for the About page.
pub const COMMANDS: &[(&str, &str)] = &[
    ("/ro", "Open or close the Oracle window"),
    ("/ro character", "The Character tab (status, session)"),
    (
        "/ro skills",
        "The Skills tab. /ro attributes and /ro progress open theirs",
    ),
    ("/ro timers", "Open or close the Quest Timers window"),
    ("/ro fellowship", "The Fellowship tab"),
    ("/ro trackers", "The Quests tab, trackers only"),
    (
        "/ro legendary",
        "John's Legendary Key quests: have, missing, repeat timers",
    ),
    (
        "/ro markers",
        "The 100 exploration markers: found and still to find",
    ),
    ("/ro about", "This page"),
    ("/ro void", "Open or close the Void window"),
    ("/ro quests", "Read your quest flags now"),
    (
        "/ro guide",
        "The Guide tab. /ro killtasks, /ro guide society and /ro contracts open its lists",
    ),
    (
        "/ro wiki on|off|read|status",
        "The AC Community Wiki feed, off until you turn it on",
    ),
    ("/ro help", "List the commands in chat"),
];
