//! The options the interface shows, as one set: three pages, each a list of headings, each
//! heading a list of rows.
//!
//! The Character Options page (the character's own options,
//! kept by the server), the Chat Options page and the Client Options page (sound, the interface,
//! graphics and camera, kept in the profile, each heading of it under a [`Topic`]). A row names where its value is kept ([`Value`]);
//! nothing here keeps a value of its own. A row for something the world's era does not have is
//! left out ([`Needs`]).
//! So is a row for something only some hosts do, where the host does not ([`Row::hosted`]): the
//! render scale, which only a window that goes by points offers.

use crate::options::config::PrefValueConst;
use crate::view::PlayerOption;

/// The three pages, in the order the tabs list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageId {
    /// The character's own options, kept by the server.
    Character,
    /// The chat windows' options.
    Chat,
    /// Sound, display, graphics and camera, kept in the profile.
    Client,
}

/// A localized options caption with an honest literal fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub table_enum: u32,
    pub token: Option<&'static str>,
    pub fallback: &'static str,
}
impl Text {
    #[must_use]
    pub const fn literal(fallback: &'static str) -> Self {
        Self {
            table_enum: 0x1000_0003,
            token: None,
            fallback,
        }
    }
    #[must_use]
    pub const fn preference(token: &'static str, fallback: &'static str) -> Self {
        Self {
            table_enum: 0x1000_0003,
            token: Some(token),
            fallback,
        }
    }
}

/// One page.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub id: PageId,
    pub title: &'static str,
    pub headings: &'static [Heading],
}

/// One heading of a page and the rows under it.
#[derive(Debug, Clone, Copy)]
pub struct Heading {
    pub title: &'static str,
    pub text: Text,
    pub rows: &'static [Row],
}

/// What a row needs of the world's era to mean anything. A row whose need is not met is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// Any world.
    Nothing,
    /// Houses.
    Housing,
    /// Rare items.
    Rares,
    /// Cloaks.
    Cloaks,
    /// Character titles.
    Titles,
    /// Secure trade.
    Trade,
    /// Salvaging and the tinkering recipes.
    Tinkering,
    /// Salvaging items of several materials in one go.
    SalvageMultiple,
    /// Chess on the game boards.
    Chess,
    /// Corpse-looting permissions.
    CorpsePermissions,
    /// A fellowship founder's choice of sharing experience.
    FellowshipOptions,
    /// A fellowship's sharing of loot.
    FellowshipShareLoot,
    /// Accepting fellowship invitations at once.
    FellowshipAutoAccept,
    /// The allegiance chat room.
    AllegianceChat,
    /// The game's own chat rooms.
    GlobalChatRooms,
    /// The journal.
    Journal,
    /// The contracts.
    Contracts,
    /// The Create Spell page.
    SpellResearch,
    /// The spellcasting panel's tabs of favorites.
    SpellTabs,
    /// Anything but a Launch world: an option the client came to have after it.
    AfterLaunch,
}

impl Needs {
    /// Whether a world with `features` has what the row needs. A world whose era is not known
    /// has everything. The answer for a system with a window is that window's own.
    #[must_use]
    pub fn met(self, features: Option<&pyreal_primitives::EraFeatures>) -> bool {
        use crate::era::EraSurface as S;
        let Some(&f) = features else { return true };
        match self {
            Self::Nothing => true,
            Self::Housing => S::House.offered(f),
            Self::Rares => f.pre_order_items_and_rares,
            Self::Cloaks => S::CloakSlot.offered(f),
            Self::Titles => S::Titles.offered(f),
            Self::Trade => S::Trade.offered(f),
            Self::Tinkering => S::Salvage.offered(f),
            Self::SalvageMultiple => S::Salvage.offered(f) && f.salvaging,
            Self::Chess => S::Chess.offered(f),
            Self::CorpsePermissions => f.corpse_permissions,
            Self::FellowshipOptions => f.fellowship_options,
            Self::FellowshipShareLoot => f.fellowship_share_loot,
            Self::FellowshipAutoAccept => f.fellowship_auto_accept,
            Self::AllegianceChat => f.allegiance_chat,
            Self::GlobalChatRooms => f.global_chat_rooms,
            Self::Journal => S::Journal.offered(f),
            Self::Contracts => S::Contracts.offered(f),
            Self::SpellResearch => S::SpellResearch.offered(f),
            Self::SpellTabs => f.spell_tabs,
            Self::AfterLaunch => f != pyreal_primitives::EraFeatures::LAUNCH,
        }
    }
}

/// Where a row's value is kept, and so what kind of control shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    /// One of the character's options, kept by the server.
    Option(PlayerOption),
    /// A bit of the character's first option word that no option of the final client names
    /// (`mask`), kept by the server all the same.
    Bit { mask: u32 },
    /// A check box on a profile preference.
    Check(&'static str),
    /// A slider on a profile preference.
    Slider(&'static str),
    /// A drop-down on a profile preference.
    Menu(&'static str),
    /// A sound: its on/off preference (true is on) and its volume.
    Sound {
        on: &'static str,
        volume: &'static str,
    },
    /// One group of a chat window's message filter: `mask` of the window's filter.
    Filter { window: u32, mask: u64 },
    /// One of the chat windows' two opacities, a gameplay option property.
    Opacity(u32),
}

/// What a row costs in frame rate, as its tooltip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Impact {
    /// Two or more milliseconds a frame outdoors.
    High,
    /// About one to two milliseconds a frame.
    Medium,
    /// Under about a millisecond.
    Low,
    /// Nothing measurable.
    None,
    /// Very Low to Ultra by the preset chosen.
    Preset,
    /// Nothing drawn: a read-out.
    Information,
    /// Memory and loading, by the art pack chosen.
    Pack,
    /// The Dynamic render scale's target, which trades sharpness for frame rate.
    Sharpness,
}

impl Impact {
    /// The tooltip's line, for a row with a frame rate cost of its own.
    #[must_use]
    pub const fn line(self) -> Option<&'static str> {
        match self {
            Self::High => Some("Performance Impact: High"),
            Self::Medium => Some("Performance Impact: Medium"),
            Self::Low => Some("Performance Impact: Low"),
            Self::None | Self::Preset | Self::Information | Self::Pack | Self::Sharpness => None,
        }
    }
}

/// One row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub caption: &'static str,
    pub value: Value,
    pub needs: Needs,
    /// The value the page's Defaults button gives a profile preference row; `None` for a row
    /// whose default is the character's, the chat window's, or none at all.
    pub default: Option<PrefValueConst>,
    /// The volume half of a sound row's UI restore value.
    pub volume_default: Option<f32>,
    /// Preference-table tokens for a slider's end captions.
    pub slider_ends: Option<(&'static str, &'static str)>,
    /// What the row does when its caption alone does not say, for a tooltip.
    pub note: Option<&'static str>,
    /// What the row costs in frame rate, for the tooltip's last line.
    pub impact: Option<Impact>,
    /// Whether only some hosts offer the row: a host offers it by registering its preference, and
    /// a page leaves it out where the host has not ([`Row::offered`]).
    pub hosted: bool,
    /// Whether a character option's box is ticked while the option is off: it names what the
    /// option turns off.
    pub inverted: bool,
}

impl Row {
    /// UI restore value for either preference owned by this row.
    #[must_use]
    pub fn default_for(&self, preference: &str) -> Option<PrefValueConst> {
        if self.preference() == Some(preference) {
            return self.default;
        }
        match self.value {
            Value::Sound { volume, .. } if preference == volume => {
                self.volume_default.map(PrefValueConst::Float)
            }
            _ => None,
        }
    }

    /// Whether this host offers the row: every row but a [`Row::hosted`] one, which a host offers
    /// by registering its preference.
    #[must_use]
    pub fn offered(&self) -> bool {
        !self.hosted || self.preference().is_some_and(super::store::is_registered)
    }

    /// The profile preference the row edits, if it edits one (a sound row's on/off one).
    #[must_use]
    pub const fn preference(&self) -> Option<&'static str> {
        match self.value {
            Value::Check(p) | Value::Slider(p) | Value::Menu(p) => Some(p),
            Value::Sound { on, .. } => Some(on),
            _ => None,
        }
    }
}

const fn row(caption: &'static str, value: Value) -> Row {
    Row {
        caption,
        value,
        needs: Needs::Nothing,
        default: None,
        volume_default: None,
        slider_ends: None,
        note: None,
        impact: None,
        hosted: false,
        inverted: false,
    }
}

const fn opt(caption: &'static str, option: PlayerOption) -> Row {
    row(caption, Value::Option(option))
}

const fn needs(needs: Needs, r: Row) -> Row {
    Row { needs, ..r }
}

const fn noted(note: &'static str, r: Row) -> Row {
    Row {
        note: Some(note),
        ..r
    }
}

/// A row with its tooltip: what it does and what it costs.
const fn tip(note: &'static str, impact: Impact, r: Row) -> Row {
    Row {
        note: Some(note),
        impact: Some(impact),
        ..r
    }
}

const fn pref(caption: &'static str, value: Value, default: PrefValueConst) -> Row {
    Row {
        default: Some(default),
        volume_default: match value {
            Value::Sound { .. } => Some(1.0),
            _ => None,
        },
        ..row(caption, value)
    }
}

const fn ends(left: &'static str, right: &'static str, r: Row) -> Row {
    Row {
        slider_ends: Some((left, right)),
        ..r
    }
}

/// A row only some hosts offer.
const fn hosted(r: Row) -> Row {
    Row { hosted: true, ..r }
}

/// A character option's row whose box is ticked while the option is off.
const fn inverted(r: Row) -> Row {
    Row {
        inverted: true,
        ..r
    }
}

/// Static registered bounds shared by the option rows.
pub use super::preferences::range as preference_range;

/// UI restore values in the page's presentation order, including paired volume controls.
#[must_use]
pub fn defaults(page: PageId) -> Vec<(&'static str, PrefValueConst)> {
    rows_for(page)
        .flat_map(|row| {
            let names = match row.value {
                Value::Sound { on, volume } => [Some(on), Some(volume)],
                _ => [row.preference(), None],
            };
            names
                .into_iter()
                .flatten()
                .filter_map(move |p| row.default_for(p).map(|v| (p, v)))
        })
        .collect()
}

use PlayerOption as P;
use PrefValueConst::{Bool, Float, Int};

// ---- Character Options -----------------------------------------------------------------------

const CHARACTER: [Heading; 6] = [
    Heading {
        title: "Interface Behavior",
        text: Text::preference(
            "ID_CharacterOption_UIBehavior_Section",
            "Interface Behavior",
        ),
        rows: &[
            opt("Keep Combat Targets in View", P::ViewCombatTarget),
            needs(
                Needs::SalvageMultiple,
                noted(
                    "Puts items of different materials in the Salvage window together. Turn it \
                     off to add only items of the first one's material, which picks one material \
                     out of a whole pack.",
                    opt("Salvage Multiple Materials at Once", P::SalvageMultiple),
                ),
            ),
            needs(
                Needs::AfterLaunch,
                opt(
                    "Use Main Pack as Default for Picking Up Items",
                    P::MainPackPreferred,
                ),
            ),
            opt("Vivid Targeting Indicator", P::VividTargetingIndicator),
            opt("Display Tooltips", P::ShowTooltips),
            needs(
                Needs::AfterLaunch,
                opt("Show Coordinates By the Radar", P::CoordinatesOnRadar),
            ),
            opt("Side By Side Vitals", P::SideBySideVitals),
            needs(
                Needs::AfterLaunch,
                opt("Display Spell Durations", P::SpellDuration),
            ),
        ],
    },
    Heading {
        title: "Chat",
        text: Text::preference("ID_CharacterOption_Chat_Section", "Chat"),
        rows: &[
            opt(
                "Stay in Chat Mode After Sending a Message",
                P::StayInChatMode,
            ),
            needs(
                Needs::AfterLaunch,
                opt("Display Timestamps", P::DisplayTimeStamps),
            ),
            opt("Filter Language", P::FilterLanguage),
            needs(
                Needs::AllegianceChat,
                opt("Listen to Allegiance Chat", P::HearAllegianceChat),
            ),
            needs(
                Needs::GlobalChatRooms,
                opt("Listen to General Chat", P::HearGeneralChat),
            ),
            needs(
                Needs::GlobalChatRooms,
                opt("Listen to Trade Chat", P::HearTradeChat),
            ),
            needs(
                Needs::GlobalChatRooms,
                opt("Listen to LFG Chat", P::HearLFGChat),
            ),
            needs(
                Needs::GlobalChatRooms,
                opt("Listen to Roleplay Chat", P::HearRoleplayChat),
            ),
            needs(
                Needs::GlobalChatRooms,
                opt("Listen to Society Chat", P::HearSocietyChat),
            ),
            needs(
                Needs::AfterLaunch,
                opt("Listen to PK Death Messages", P::HearPKDeaths),
            ),
        ],
    },
    Heading {
        title: "Fellowship and Allegiance",
        text: Text::preference(
            "ID_CharacterOption_Grouping_Section",
            "Fellowship and Allegiance",
        ),
        rows: &[
            opt("Ignore Allegiance Requests", P::IgnoreAllegianceRequests),
            opt("Ignore Fellowship Requests", P::IgnoreFellowshipRequests),
            needs(
                Needs::AfterLaunch,
                opt(
                    "Show Allegiance Logons",
                    P::DisplayAllegianceLogonNotifications,
                ),
            ),
            needs(
                Needs::FellowshipOptions,
                opt("Share Fellowship Experience", P::FellowshipShareXP),
            ),
            needs(
                Needs::FellowshipShareLoot,
                opt("Share Fellowship Loot", P::FellowshipShareLoot),
            ),
            needs(
                Needs::FellowshipAutoAccept,
                opt(
                    "Automatically Accept Fellowship Requests",
                    P::FellowshipAutoAcceptRequests,
                ),
            ),
        ],
    },
    Heading {
        title: "Other Players",
        text: Text::preference("ID_CharacterOption_OtherPlayers_Section", "Other Players"),
        rows: &[
            needs(
                Needs::CorpsePermissions,
                opt("Accept Corpse-Looting Permissions", P::AcceptLootPermits),
            ),
            opt("Attempt to Deceive Other Players", P::UseDeception),
            opt("Let Other Players Give You Items", P::AllowGive),
            needs(
                Needs::Trade,
                opt("Ignore All Trade Requests", P::IgnoreTradeRequests),
            ),
            needs(
                Needs::Trade,
                opt(
                    "Drag Item to Player Opens Trade",
                    P::DragItemOnPlayerOpensSecureTrade,
                ),
            ),
            needs(
                Needs::AfterLaunch,
                opt("Show Your Helm or Head Gear", P::ShowHelm),
            ),
            needs(Needs::Cloaks, opt("Show Your Cloak", P::ShowCloak)),
        ],
    },
    Heading {
        title: "Allow Others to See Your",
        text: Text::literal("Allow Others to See Your"),
        rows: &[
            needs(
                Needs::AfterLaunch,
                opt("Date of Birth", P::DisplayDateOfBirth),
            ),
            needs(Needs::AfterLaunch, opt("Age", P::DisplayAge)),
            needs(Needs::Chess, opt("Chess Rank", P::DisplayChessRank)),
            needs(
                Needs::AfterLaunch,
                opt("Fishing Skill", P::DisplayFishingSkill),
            ),
            needs(
                Needs::AfterLaunch,
                opt("Number of Deaths", P::DisplayNumberDeaths),
            ),
            needs(
                Needs::Titles,
                opt("Number of Titles", P::DisplayNumberCharacterTitles),
            ),
        ],
    },
    Heading {
        title: "Combat and Movement",
        text: Text::preference(
            "ID_CharacterOption_CharacterBehavior_Section",
            "Combat and Movement",
        ),
        rows: &[
            opt("Run as Default Movement", P::ToggleRun),
            opt("Advanced Combat Interface", P::AdvancedCombatUI),
            opt("Auto Target", P::AutoTarget),
            opt("Automatically Repeat Attacks", P::AutoRepeatAttack),
            needs(
                Needs::AfterLaunch,
                opt("Use Charge Attack", P::UseChargeAttack),
            ),
            needs(
                Needs::AfterLaunch,
                opt("Lead Missile Targets", P::LeadMissileTargets),
            ),
            needs(
                Needs::AfterLaunch,
                opt("Use Fast Missiles", P::UseFastMissiles),
            ),
        ],
    },
];

// ---- Chat Options ----------------------------------------------------------------------------

/// The chat windows' ids, as the options name them.
pub mod window {
    pub use crate::chat::interface::window::{FLOATY_1, FLOATY_2, FLOATY_3, FLOATY_4, MAIN};
}

/// The main chat window's filter before the player sets one: every kind of message but the one
/// meant for the speech bubbles over heads (`1 << 26`).
pub const MAIN_WINDOW_DEFAULT_FILTER: u64 = 0xFBFF_FFFF;

/// The groups of a chat window's message filter, in the order the pages list them: the group's
/// caption and its mask of the filter. The first, Gameplay, is offered for the floating
/// windows only; the main window shows its messages always.
pub const FILTER_GROUPS: [(&str, u64); 13] = [
    ("Gameplay", 0x8391_2021),
    // Chat types 6, 21 and 22.
    ("Combat", 1 << 6 | 1 << 21 | 1 << 22),
    ("Magic", 0x0002_0080),
    ("Area Speech", 0x0000_1004),
    ("Tells", 0x0000_0018),
    ("Allegiance", 0x0004_0C00),
    ("Fellowship", 0x0008_0000),
    ("General", 0x0800_0000),
    ("Trade", 0x1000_0000),
    ("LFG", 0x2000_0000),
    ("Roleplay", 0x4000_0000),
    ("Society", 0x1_0000_0000),
    ("Errors", 0x0400_0000),
];

/// The filter rows of one window: `N` groups of [`FILTER_GROUPS`] from `from` on.
const fn filter_rows<const N: usize>(window: u32, from: usize) -> [Row; N] {
    let mut out = [row("", Value::Filter { window, mask: 0 }); N];
    let mut i = 0;
    while i < N {
        let (caption, mask) = FILTER_GROUPS[from + i];
        out[i] = row(caption, Value::Filter { window, mask });
        // General, Trade, LFG, Roleplay and Society are the rooms' lines.
        if mask >= 0x0800_0000 {
            out[i].needs = Needs::GlobalChatRooms;
        }
        i += 1;
    }
    out
}

const fn floaty_rows(window: u32) -> [Row; 13] {
    filter_rows::<13>(window, 0)
}

const MAIN_FILTERS: [Row; 12] = filter_rows::<12>(window::MAIN, 1);
const FLOATY_1_FILTERS: [Row; 13] = floaty_rows(window::FLOATY_1);
const FLOATY_2_FILTERS: [Row; 13] = floaty_rows(window::FLOATY_2);
const FLOATY_3_FILTERS: [Row; 13] = floaty_rows(window::FLOATY_3);
const FLOATY_4_FILTERS: [Row; 13] = floaty_rows(window::FLOATY_4);

const CHAT: [Heading; 6] = [
    Heading {
        title: "Chat Windows",
        text: Text::preference("ID_ChatOption_GeneralOptions_Section", "Chat Windows"),
        rows: &[
            row("Inactive Window Opacity", Value::Opacity(0x1000_0080)),
            row("Active Window Opacity", Value::Opacity(0x1000_0081)),
            pref(
                "Chat Font",
                Value::Menu(crate::options::names::CHAT_FONT_FACE),
                Int(2),
            ),
            pref(
                "Chat Font Size",
                Value::Menu(crate::options::names::CHAT_FONT_SIZE),
                Int(1),
            ),
        ],
    },
    Heading {
        title: "Main Chat Window",
        text: Text::preference("ID_ChatOption_MainChatWindow_Section", "Main Chat Window"),
        rows: &MAIN_FILTERS,
    },
    Heading {
        title: "Floating Chat Window 1",
        text: Text::preference(
            "ID_ChatOption_FloatyChatWindow1_Section",
            "Floating Chat Window 1",
        ),
        rows: &FLOATY_1_FILTERS,
    },
    Heading {
        title: "Floating Chat Window 2",
        text: Text::preference(
            "ID_ChatOption_FloatyChatWindow2_Section",
            "Floating Chat Window 2",
        ),
        rows: &FLOATY_2_FILTERS,
    },
    Heading {
        title: "Floating Chat Window 3",
        text: Text::preference(
            "ID_ChatOption_FloatyChatWindow3_Section",
            "Floating Chat Window 3",
        ),
        rows: &FLOATY_3_FILTERS,
    },
    Heading {
        title: "Floating Chat Window 4",
        text: Text::preference(
            "ID_ChatOption_FloatyChatWindow4_Section",
            "Floating Chat Window 4",
        ),
        rows: &FLOATY_4_FILTERS,
    },
];

// ---- Client Options --------------------------------------------------------------------------

const SOUND: Heading = Heading {
    title: "Sound",
    text: Text::preference("ID_Sound_SoundSection", "Sound Options"),
    rows: &[
        noted(
            super::sound_style::NOTE,
            pref(
                super::sound_style::CAPTION,
                Value::Menu(crate::options::names::SOUND_STYLE),
                Int(super::sound_style::DEFAULT),
            ),
        ),
        pref(
            "Sound Output",
            Value::Menu(crate::options::names::SOUND_FEATURES),
            Int(0),
        ),
        pref(
            "Sound Effects",
            Value::Sound {
                on: crate::options::names::SOUND_DISABLED,
                volume: crate::options::names::SOUND_VOLUME,
            },
            Bool(true),
        ),
        pref(
            "Ambient Sounds",
            Value::Sound {
                on: crate::options::names::AMBIENT_SOUND_DISABLED,
                volume: crate::options::names::AMBIENT_SOUND_VOLUME,
            },
            Bool(true),
        ),
        // Offered where registered: in a build with the high-fidelity presentation.
        hosted(noted(
            super::weather_sound::NOTE,
            pref(
                super::weather_sound::CAPTION,
                Value::Sound {
                    on: crate::options::names::WEATHER_SOUND,
                    volume: crate::options::names::WEATHER_SOUND_VOLUME,
                },
                Bool(true),
            ),
        )),
        pref(
            "Interface Sounds",
            Value::Sound {
                on: crate::options::names::INTERFACE_SOUND_DISABLED,
                volume: crate::options::names::INTERFACE_SOUND_VOLUME,
            },
            Bool(true),
        ),
        // Offered where registered: under the Horizon interface, whose chat plays it.
        hosted(noted(
            super::chat_alert_sound::NOTE,
            pref(
                super::chat_alert_sound::CAPTION,
                Value::Sound {
                    on: crate::options::names::CHAT_ALERT,
                    volume: crate::options::names::CHAT_ALERT_VOLUME,
                },
                Bool(false),
            ),
        )),
        pref(
            "Play Sounds Only When Active",
            Value::Check(crate::options::names::PLAY_SOUND_ONLY_WHEN_ACTIVE),
            Bool(true),
        ),
    ],
};

const CAMERA: Heading = Heading {
    title: "Camera and Mouse",
    text: Text::literal("Camera and Mouse"),
    rows: &[
        ends(
            "ID_Graphics_Value_Soft",
            "ID_Graphics_Value_Hard",
            pref(
                "Camera Stiffness",
                Value::Slider(crate::options::names::CAMERA_STIFFNESS),
                Float(0.45),
            ),
        ),
        ends(
            "ID_Graphics_Value_Slow",
            "ID_Graphics_Value_Fast",
            pref(
                "Camera Adjustment Speed",
                Value::Slider(crate::options::names::CAMERA_ADJUSTMENT_SPEED),
                Float(40.0),
            ),
        ),
        pref(
            "Align Camera to Slope",
            Value::Check(crate::options::names::CAMERA_ALIGN_TO_SLOPE),
            Bool(true),
        ),
        pref(
            "Mouselook Sensitivity",
            Value::Slider(crate::options::names::MOUSE_LOOK_SENSITIVITY),
            Float(0.55),
        ),
        pref(
            "Invert Mouselook Axes",
            Value::Check(crate::options::names::INVERT_MOUSE_LOOK_Y_AXIS),
            Bool(false),
        ),
        pref(
            "Turn Your Character with Camera Turning",
            Value::Check(crate::options::names::USE_MOUSE_TURNING),
            Bool(false),
        ),
    ],
};

/// The Client page's headings' titles, but the sound's and the camera's. The Quality heading is
/// the presets' ([`super::fidelity::QUALITY_HEADING`]); Information holds the performance panel.
pub const GENERAL_HEADING: &str = "General";
pub const CONFIRMATIONS_HEADING: &str = "Confirmations";
pub const SCREEN_HEADING: &str = "Screen";
pub const QUALITY_HEADING: &str = super::fidelity::QUALITY_HEADING;
pub const LIGHTING_HEADING: &str = "Lighting & Shadows";
pub const SKY_HEADING: &str = "Sky & Weather";
pub const SURFACES_HEADING: &str = "Surfaces & Detail";
pub const INFORMATION_HEADING: &str = "Information";

/// The Interface tab's confirmations, two of the character's options kept by the server.
pub const CRAFT_CHANCE_CAPTION: &str = "Use Crafting Chance of Success Dialog";
pub const RARE_GEMS_CAPTION: &str = "Confirm Use of Rare Gems";

/// The Graphics tab's boxes for two of the character's options, kept by the server.
pub const FORCE_DAYLIGHT_CAPTION: &str = "Force Daylight";
const FORCE_DAYLIGHT_NOTE: &str = "Use midday lighting outdoors at all hours. Type /day to toggle.";
pub const HOUSE_EFFECTS_CAPTION: &str = "House Restriction Effects";
const HOUSE_EFFECTS_NOTE: &str = "Show sparks when you hit a house barrier you cannot pass.";

/// Which tab a Client page heading is shown under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Sound,
    /// The windows, text and HUD.
    Interface,
    /// The screen and the world's drawing.
    Graphics,
    /// The game camera's.
    Camera,
}

/// The topic of the Client page heading titled `title`.
#[must_use]
pub fn topic(title: &str) -> Topic {
    match title {
        t if t == SOUND.title => Topic::Sound,
        t if t == CAMERA.title => Topic::Camera,
        GENERAL_HEADING | CONFIRMATIONS_HEADING | INFORMATION_HEADING => Topic::Interface,
        _ => Topic::Graphics,
    }
}

/// The topic of the Client page row that edits `preference`.
#[must_use]
pub fn topic_of_preference(preference: &str) -> Option<Topic> {
    page(PageId::Client).headings.iter().find_map(|h| {
        h.rows
            .iter()
            .any(|r| {
                r.preference() == Some(preference)
                    || matches!(r.value, Value::Sound { volume, .. } if volume == preference)
            })
            .then(|| topic(h.title))
    })
}

/// The Client Options page: the sound, the interface's general settings and information, the
/// graphics' five topics (each most important first), then the game camera's.
const CLIENT: [Heading; 10] = [
    SOUND,
    Heading {
        title: GENERAL_HEADING,
        text: Text::literal(GENERAL_HEADING),
        rows: &[tip(
            super::ui_effects::BLUR_NOTE,
            Impact::Low,
            pref(
                super::ui_effects::BLUR_CAPTION,
                Value::Check(crate::options::names::UI_BLUR),
                Bool(true),
            ),
        )],
    },
    Heading {
        title: CONFIRMATIONS_HEADING,
        text: Text::literal(CONFIRMATIONS_HEADING),
        rows: &[
            needs(
                Needs::AfterLaunch,
                tip(
                    "Show the success chance and ask for confirmation before combining items or \
                     applying salvage.",
                    Impact::None,
                    opt(CRAFT_CHANCE_CAPTION, P::UseCraftSuccessDialog),
                ),
            ),
            needs(
                Needs::Rares,
                tip(
                    "Asks you to confirm before you use a rare gem.",
                    Impact::None,
                    opt(RARE_GEMS_CAPTION, P::ConfirmVolatileRareUse),
                ),
            ),
        ],
    },
    Heading {
        title: INFORMATION_HEADING,
        text: Text::literal(INFORMATION_HEADING),
        rows: &[
            tip(
                "Show FPS, frame times and video memory usage.",
                Impact::Information,
                pref(
                    super::performance::CAPTION,
                    Value::Check(crate::options::performance::PERFORMANCE_PANEL),
                    Bool(false),
                ),
            ),
            tip(
                "Add frame timing by stage, render scale and video memory breakdown to the \
                 performance panel.",
                Impact::Information,
                pref(
                    super::performance::DETAILED_CAPTION,
                    Value::Check(crate::options::performance::DETAILED),
                    Bool(false),
                ),
            ),
        ],
    },
    Heading {
        title: SCREEN_HEADING,
        text: Text::literal(SCREEN_HEADING),
        rows: &[
            tip(
                "Pyreal covers the entire screen.",
                Impact::None,
                pref(
                    "Full Screen",
                    Value::Check(crate::options::names::DISPLAY_FULL_SCREEN),
                    Bool(false),
                ),
            ),
            tip(
                super::pointer_fence::NOTE,
                Impact::None,
                pref(
                    super::pointer_fence::CAPTION,
                    Value::Check(crate::options::names::DISPLAY_KEEP_POINTER_ON_SCREEN),
                    Bool(super::pointer_fence::DEFAULT),
                ),
            ),
            fidelity_box(5, Impact::None),
            fidelity_box(6, Impact::Low),
            tip(
                "Brightens or darkens the whole picture.",
                Impact::None,
                ends(
                    "ID_Graphics_Value_Dark",
                    "ID_Graphics_Value_Bright",
                    pref(
                        "Brightness",
                        Value::Slider(crate::options::names::SCREEN_BRIGHTNESS),
                        Float(0.0),
                    ),
                ),
            ),
            tip(
                "Adjust the field of view. Wider angles show more of your surroundings and \
                 increase rendering work.",
                Impact::Low,
                ends(
                    "ID_Graphics_Value_Narrow",
                    "ID_Graphics_Value_Wide",
                    pref(
                        "Field of View",
                        Value::Slider(crate::options::names::FIELD_OF_VIEW),
                        Float(90.0),
                    ),
                ),
            ),
            tip(
                super::wide_view::NOTE,
                Impact::Medium,
                pref(
                    super::wide_view::CAPTION,
                    Value::Check(crate::options::names::WIDE_SCREEN_VIEW),
                    Bool(super::wide_view::DEFAULT),
                ),
            ),
        ],
    },
    Heading {
        title: QUALITY_HEADING,
        text: Text::literal(QUALITY_HEADING),
        rows: &[
            tip(
                super::fidelity::SCALE_NOTE,
                Impact::High,
                pref(
                    super::fidelity::SCALE_CAPTION,
                    Value::Menu(crate::options::names::fidelity::RENDER_SCALE),
                    Int(super::fidelity::SCALE_DEFAULT as i32),
                ),
            ),
            tip(
                super::dynamic_resolution::NOTE,
                Impact::Sharpness,
                pref(
                    super::dynamic_resolution::CAPTION,
                    Value::Menu(crate::options::names::fidelity::DYNAMIC_RESOLUTION),
                    Int(super::dynamic_resolution::DEFAULT),
                ),
            ),
            tip(
                super::background::NOTE,
                Impact::None,
                pref(
                    super::background::CAPTION,
                    Value::Menu(crate::options::names::DISPLAY_SLOW_DOWN_IN_BACKGROUND),
                    Int(super::background::DEFAULT),
                ),
            ),
            fidelity_box(4, Impact::Medium),
            tip(
                super::upscaler::NOTE,
                Impact::Low,
                pref(
                    super::upscaler::CAPTION,
                    Value::Menu(crate::options::names::fidelity::UPSCALER),
                    Int(super::upscaler::DEFAULT),
                ),
            ),
            tip(
                super::effects_method::NOTE,
                Impact::High,
                pref(
                    super::effects_method::CAPTION,
                    Value::Menu(crate::options::names::EFFECTS_METHOD),
                    Int(super::effects_method::DEFAULT),
                ),
            ),
        ],
    },
    Heading {
        title: LIGHTING_HEADING,
        text: Text::literal(LIGHTING_HEADING),
        rows: &[
            fidelity_box(17, Impact::High),
            fidelity_box(0, Impact::High),
            tip(
                super::shadow_distance::NOTE,
                Impact::Low,
                pref(
                    super::shadow_distance::CAPTION,
                    Value::Menu(crate::options::names::fidelity::SHADOW_DISTANCE),
                    Int(super::shadow_distance::DEFAULT),
                ),
            ),
            fidelity_box(1, Impact::Medium),
            fidelity_box(20, Impact::Low),
            fidelity_box(2, Impact::Medium),
            tip(
                super::light_distance::NOTE,
                Impact::Low,
                pref(
                    super::light_distance::CAPTION,
                    Value::Menu(crate::options::names::fidelity::LIGHT_DRAW_DISTANCE),
                    Int(super::light_distance::DEFAULT),
                ),
            ),
            fidelity_box(8, Impact::None),
            tip(
                super::bloom::NOTE,
                Impact::Low,
                pref(
                    super::bloom::CAPTION,
                    Value::Menu(crate::options::names::fidelity::BLOOM),
                    Int(super::bloom::DEFAULT),
                ),
            ),
        ],
    },
    Heading {
        title: SKY_HEADING,
        text: Text::literal(SKY_HEADING),
        rows: &[
            tip(
                super::god_rays::NOTE,
                Impact::Low,
                pref(
                    super::god_rays::CAPTION,
                    Value::Menu(crate::options::names::fidelity::GOD_RAYS),
                    Int(super::god_rays::DEFAULT),
                ),
            ),
            fidelity_box(3, Impact::Low),
            needs(
                Needs::AfterLaunch,
                tip(
                    FORCE_DAYLIGHT_NOTE,
                    Impact::None,
                    opt(FORCE_DAYLIGHT_CAPTION, P::PersistentAtDay),
                ),
            ),
            tip(
                super::fog_density::NOTE,
                Impact::None,
                pref(
                    super::fog_density::CAPTION,
                    Value::Menu(crate::options::names::fidelity::FOG_DENSITY),
                    Int(super::fog_density::DEFAULT),
                ),
            ),
        ],
    },
    Heading {
        title: SURFACES_HEADING,
        text: Text::literal(SURFACES_HEADING),
        rows: &[
            fidelity_box(18, Impact::Medium),
            tip(
                super::object_detail::NOTE,
                Impact::High,
                pref(
                    super::object_detail::CAPTION,
                    Value::Menu(crate::options::names::fidelity::OBJECT_DETAIL),
                    Int(super::object_detail::DEFAULT),
                ),
            ),
            tip(
                "Set how far you can see terrain, trees and haze. Longer distances increase memory \
                 use and load times.",
                Impact::Low,
                pref(
                    "Terrain Draw Distance",
                    Value::Menu(crate::options::names::LANDSCAPE_DRAW_DISTANCE),
                    Int(crate::options::fidelity::TERRAIN_DEFAULT),
                ),
            ),
            tip(
                super::distant_landmarks::NOTE,
                Impact::Low,
                pref(
                    super::distant_landmarks::CAPTION,
                    Value::Menu(crate::options::names::fidelity::DISTANT_LANDMARKS),
                    Int(super::distant_landmarks::DEFAULT),
                ),
            ),
            tip(
                super::draw_distance::GROUND_COVER_NOTE,
                Impact::High,
                pref(
                    super::draw_distance::GROUND_COVER_CAPTION,
                    Value::Menu(crate::options::names::fidelity::GROUND_COVER_DRAW_DISTANCE),
                    Int(super::draw_distance::GROUND_COVER_DEFAULT),
                ),
            ),
            tip(
                super::grass_height::NOTE,
                Impact::Low,
                pref(
                    super::grass_height::CAPTION,
                    Value::Menu(crate::options::names::fidelity::GRASS_HEIGHT),
                    Int(super::grass_height::DEFAULT),
                ),
            ),
            tip(
                super::depth_mapping::NOTE,
                Impact::Medium,
                pref(
                    super::depth_mapping::CAPTION,
                    Value::Menu(crate::options::names::fidelity::DEPTH_MAPPING),
                    Int(super::depth_mapping::DEFAULT),
                ),
            ),
            #[cfg(feature = "natural-edges")]
            fidelity_box(22, Impact::Low),
            tip(
                super::water_detail::NOTE,
                Impact::Low,
                pref(
                    super::water_detail::CAPTION,
                    Value::Menu(crate::options::names::fidelity::WATER_DETAIL),
                    Int(super::water_detail::DEFAULT),
                ),
            ),
            tip(
                super::landscape_smoothing::NOTE,
                Impact::Medium,
                pref(
                    super::landscape_smoothing::CAPTION,
                    Value::Menu(crate::options::names::fidelity::LANDSCAPE_SMOOTHING),
                    Int(super::landscape_smoothing::DEFAULT),
                ),
            ),
            tip(
                super::ground_coloring::NOTE,
                Impact::Low,
                pref(
                    super::ground_coloring::CAPTION,
                    Value::Menu(crate::options::names::GROUND_COLORING),
                    Int(super::ground_coloring::DEFAULT),
                ),
            ),
            fidelity_box(10, Impact::Low),
            fidelity_box(7, Impact::Low),
            fidelity_box(9, Impact::Low),
            fidelity_box(19, Impact::Low),
            fidelity_box(12, Impact::Low),
            fidelity_box(13, Impact::Low),
            fidelity_box(21, Impact::Low),
            fidelity_box(15, Impact::Low),
            fidelity_box(16, Impact::Low),
            tip(
                super::portal_style::NOTE,
                Impact::Low,
                pref(
                    super::portal_style::CAPTION,
                    Value::Menu(crate::options::names::PORTAL_STYLE),
                    Int(super::portal_style::DEFAULT),
                ),
            ),
            needs(
                Needs::Housing,
                tip(
                    HOUSE_EFFECTS_NOTE,
                    Impact::None,
                    inverted(opt(
                        HOUSE_EFFECTS_CAPTION,
                        P::DisableHouseRestrictionEffects,
                    )),
                ),
            ),
            tip(
                super::face_detail::NOTE,
                Impact::Low,
                pref(
                    super::face_detail::CAPTION,
                    Value::Check(crate::options::names::DETAILED_FACES),
                    Bool(true),
                ),
            ),
        ],
    },
    CAMERA,
];

/// The row of the `i`th box.
const fn fidelity_box(i: usize, impact: Impact) -> Row {
    let o = &super::fidelity::OPTIONS[i];
    tip(
        o.note,
        impact,
        pref(o.caption, Value::Check(o.name), Bool(o.on_by_default)),
    )
}

/// The three pages, in tab order.
pub const PAGES: [Page; 3] = [
    Page {
        id: PageId::Character,
        title: "Character Options",
        headings: &CHARACTER,
    },
    Page {
        id: PageId::Chat,
        title: "Chat Options",
        headings: &CHAT,
    },
    Page {
        id: PageId::Client,
        title: "Client Options",
        headings: &CLIENT,
    },
];

/// One page by its id.
#[must_use]
pub fn page(id: PageId) -> &'static Page {
    match id {
        PageId::Character => &PAGES[0],
        PageId::Chat => &PAGES[1],
        PageId::Client => &PAGES[2],
    }
}

/// The headings of `page`, each with its rows, in order; a row this host does not offer
/// ([`Row::offered`]) is left out, and so is a heading with no row left.
pub fn headings_for(id: PageId) -> impl Iterator<Item = (&'static Heading, Vec<&'static Row>)> {
    page(id).headings.iter().filter_map(move |h| {
        let rows: Vec<&'static Row> = h.rows.iter().filter(|r| r.offered()).collect();
        (!rows.is_empty()).then_some((h, rows))
    })
}

/// Every row of `page` this host offers, in order.
pub fn rows_for(id: PageId) -> impl Iterator<Item = &'static Row> {
    page(id)
        .headings
        .iter()
        .flat_map(|h| h.rows.iter())
        .filter(move |r| r.offered())
}

/// The row of `page` that edits `preference`, if there is one.
#[must_use]
pub fn row_of_preference(id: PageId, preference: &str) -> Option<&'static Row> {
    page(id)
        .headings
        .iter()
        .flat_map(|h| h.rows.iter())
        .find(|r| {
            r.preference() == Some(preference)
                || matches!(r.value, Value::Sound { volume, .. } if volume == preference)
        })
}

/// The row that edits `option`: on the Character Options page, or for a few on the Client page.
#[must_use]
pub fn row_of_option(option: PlayerOption) -> Option<&'static Row> {
    [PageId::Character, PageId::Client]
        .into_iter()
        .flat_map(|id| page(id).headings.iter())
        .flat_map(|h| h.rows.iter())
        .find(|r| r.value == Value::Option(option))
}

/// The character's options no page shows: the radar's lock and the friends panel's
/// appear-offline box, set elsewhere, and two that drew nothing here, whose work the Graphics
/// tab's Fog Density and Weather Effects do.
pub const OPTIONS_ON_NO_PAGE: [PlayerOption; 4] = [
    PlayerOption::LockUI,
    PlayerOption::AppearOffline,
    PlayerOption::DisableDistanceFog,
    PlayerOption::DisableMostWeatherEffects,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_option_on_a_page_is_on_one_row() {
        let mut seen: Vec<PlayerOption> = rows_for(PageId::Character)
            .chain(rows_for(PageId::Client))
            .filter_map(|r| match r.value {
                Value::Option(o) => Some(o),
                _ => None,
            })
            .collect();
        seen.sort_unstable();
        seen.dedup();
        let mut want: Vec<PlayerOption> = PlayerOption::ALL
            .into_iter()
            .filter(|o| !OPTIONS_ON_NO_PAGE.contains(o))
            .collect();
        want.sort_unstable();
        assert_eq!(seen, want);
        let all: Vec<&Row> = [PageId::Character, PageId::Chat, PageId::Client]
            .into_iter()
            .flat_map(|id| page(id).headings.iter())
            .flat_map(|h| h.rows.iter())
            .collect();
        for o in want {
            assert_eq!(
                all.iter().filter(|r| r.value == Value::Option(o)).count(),
                1,
                "{o:?}"
            );
        }
    }

    #[test]
    fn the_three_pages_are_in_tab_order_and_each_has_rows() {
        let ids: Vec<PageId> = PAGES.iter().map(|p| p.id).collect();
        assert_eq!(ids, [PageId::Character, PageId::Chat, PageId::Client]);
        for p in PAGES {
            assert!(rows_for(p.id).count() > 0, "{:?}", p.id);
        }
        assert_eq!(rows_for(PageId::Chat).count(), 2 + 2 + 12 + 13 * 4);
        // The chat font's face and size are the chat page's, under the windows' opacity.
        let chat: Vec<Option<&str>> = rows_for(PageId::Chat)
            .take(4)
            .map(Row::preference)
            .collect();
        assert_eq!(
            chat[2..],
            [Some("UI.ChatFontFace"), Some("UI.ChatFontSize")]
        );
        assert!(!rows_for(PageId::Client)
            .any(|r| r.preference().is_some_and(|p| p.starts_with("UI.ChatFont"))));
    }

    #[test]
    fn the_client_page_has_mouse_turning_and_invert_and_no_vertical_sync() {
        let has = |p: &str| rows_for(PageId::Client).any(|r| r.preference() == Some(p));
        assert!(has("Input.InvertMouseLookYAxis"));
        assert!(has("Input.UseMouseTurning"));
        // No row for vertical sync: it does nothing in a borderless window.
        assert!(!has("Display.SyncToRefresh"));
    }

    #[test]
    fn a_row_the_era_lacks_is_marked_and_met_by_an_era_that_has_it() {
        let f = pyreal_primitives::EraFeatures::INFILTRATION;
        let cloak = row_of_option(P::ShowCloak).unwrap();
        assert!(!cloak.needs.met(Some(&f)));
        assert!(cloak
            .needs
            .met(Some(&pyreal_primitives::EraFeatures::END_OF_RETAIL)));
        assert!(cloak.needs.met(None));
        assert!(row_of_option(P::DisableHouseRestrictionEffects)
            .unwrap()
            .needs
            .met(Some(&f)));
    }

    /// An option for a system the world lacks is left out, each by its own system; a world whose
    /// era is not known has every row.
    #[test]
    fn an_option_row_follows_the_system_it_belongs_to() {
        use pyreal_primitives::EraFeatures as F;
        let without = |f: fn(&mut F)| {
            let mut features = F::ALL;
            f(&mut features);
            features
        };
        for (option, off) in [
            (P::SalvageMultiple, without(|f| f.tinkering = false)),
            (P::SalvageMultiple, without(|f| f.salvaging = false)),
            (P::DisplayChessRank, without(|f| f.chess = false)),
            (
                P::AcceptLootPermits,
                without(|f| f.corpse_permissions = false),
            ),
            (
                P::FellowshipShareXP,
                without(|f| f.fellowship_options = false),
            ),
            (P::IgnoreTradeRequests, without(|f| f.trade = false)),
            (
                P::FellowshipShareLoot,
                without(|f| f.fellowship_share_loot = false),
            ),
            (
                P::FellowshipAutoAcceptRequests,
                without(|f| f.fellowship_auto_accept = false),
            ),
            (
                P::HearAllegianceChat,
                without(|f| f.allegiance_chat = false),
            ),
            (P::HearGeneralChat, without(|f| f.global_chat_rooms = false)),
            (P::HearSocietyChat, without(|f| f.global_chat_rooms = false)),
            (
                P::DragItemOnPlayerOpensSecureTrade,
                without(|f| f.trade = false),
            ),
        ] {
            let needs = row_of_option(option).unwrap().needs;
            assert!(needs.met(Some(&F::ALL)), "{option:?}");
            assert!(!needs.met(Some(&off)), "{option:?}");
            assert!(needs.met(None), "{option:?}");
        }
    }

    /// The graphics' five headings follow the sound, the windows and information, each effect box and menu under
    /// one of them once, at its default, and every row of theirs has a tooltip with its cost.
    #[test]
    fn the_graphics_headings_hold_every_effect_once_at_its_default_each_with_a_tooltip() {
        use crate::options::fidelity;
        let titles: Vec<&str> = page(PageId::Client)
            .headings
            .iter()
            .map(|h| h.title)
            .collect();
        assert_eq!(
            titles,
            [
                "Sound",
                GENERAL_HEADING,
                CONFIRMATIONS_HEADING,
                INFORMATION_HEADING,
                SCREEN_HEADING,
                QUALITY_HEADING,
                LIGHTING_HEADING,
                SKY_HEADING,
                SURFACES_HEADING,
                "Camera and Mouse"
            ]
        );
        let display: Vec<&Row> = page(PageId::Client).headings[4..9]
            .iter()
            .flat_map(|h| h.rows.iter())
            .collect();
        for o in &fidelity::OPTIONS {
            let rows: Vec<&&Row> = display
                .iter()
                .filter(|r| r.value == Value::Check(o.name))
                .collect();
            if fidelity::RETIRED.contains(&o.name) {
                assert!(rows.is_empty(), "{}", o.name);
                continue;
            }
            assert_eq!(rows.len(), 1, "{}", o.name);
            assert_eq!(rows[0].caption, o.caption);
            assert_eq!(rows[0].default, Some(Bool(o.on_by_default)), "{}", o.name);
        }
        for (name, _) in fidelity::MENUS {
            let n = display
                .iter()
                .filter(|r| r.value == Value::Menu(name))
                .count();
            assert_eq!(n, usize::from(!fidelity::RETIRED.contains(name)), "{name}");
        }
        let default_of = |name: &'static str| {
            display
                .iter()
                .find(|r| r.value == Value::Menu(name))
                .and_then(|r| r.default)
        };
        use crate::options::names::fidelity as n;
        assert_eq!(
            default_of(n::RENDER_SCALE),
            Some(Int(crate::options::render_scale::DYNAMIC as i32))
        );
        assert_eq!(
            default_of(n::GOD_RAYS),
            Some(Int(crate::options::god_rays::DEFAULT))
        );
        assert_eq!(
            default_of(n::DEPTH_MAPPING),
            Some(Int(crate::options::depth_mapping::DEFAULT))
        );
        assert_eq!(
            default_of(n::GROUND_COVER_DRAW_DISTANCE),
            Some(Int(crate::options::draw_distance::GROUND_COVER_DEFAULT))
        );
        assert_eq!(
            default_of(n::LIGHT_DRAW_DISTANCE),
            Some(Int(crate::options::light_distance::DEFAULT))
        );
        assert_eq!(
            default_of(n::SHADOW_DISTANCE),
            Some(Int(crate::options::shadow_distance::DEFAULT))
        );
        assert_eq!(
            default_of(crate::options::names::EFFECTS_METHOD),
            Some(Int(crate::options::effects_method::DEFAULT))
        );
        assert_eq!(
            default_of(n::WATER_DETAIL),
            Some(Int(crate::options::water_detail::DEFAULT))
        );
        for r in &display {
            assert!(r.note.is_some() && r.impact.is_some(), "{}", r.caption);
        }
        // The window's own render scale and the retail degrade distance have no row.
        for gone in [
            crate::options::names::DISPLAY_RENDER_SCALE,
            crate::options::names::DEGRADE_DISTANCE,
        ] {
            assert!(row_of_preference(PageId::Client, gone).is_none(), "{gone}");
        }
    }

    /// UI Blur and the performance panel are the interface's, the screen and quality rows the
    /// graphics', and every Client page row's preference has the topic of its heading.
    #[test]
    fn each_client_heading_has_its_topic_and_its_rows_follow_it() {
        use crate::options::names;
        assert_eq!(topic("Sound"), Topic::Sound);
        assert_eq!(topic(GENERAL_HEADING), Topic::Interface);
        assert_eq!(topic(CONFIRMATIONS_HEADING), Topic::Interface);
        assert_eq!(topic(INFORMATION_HEADING), Topic::Interface);
        for graphics in [
            SCREEN_HEADING,
            QUALITY_HEADING,
            LIGHTING_HEADING,
            SKY_HEADING,
            SURFACES_HEADING,
        ] {
            assert_eq!(topic(graphics), Topic::Graphics, "{graphics}");
        }
        assert_eq!(topic("Camera and Mouse"), Topic::Camera);
        for interface in [
            names::UI_BLUR,
            names::PERFORMANCE_PANEL,
            names::PERFORMANCE_PANEL_DETAILED,
        ] {
            assert_eq!(
                topic_of_preference(interface),
                Some(Topic::Interface),
                "{interface}"
            );
        }
        for graphics in [
            names::DISPLAY_FULL_SCREEN,
            names::fidelity::VSYNC,
            names::fidelity::RENDER_SCALE,
            names::fidelity::NO_ANTI_ALIASING,
        ] {
            assert_eq!(
                topic_of_preference(graphics),
                Some(Topic::Graphics),
                "{graphics}"
            );
        }
        assert_eq!(
            topic_of_preference(names::AMBIENT_SOUND_VOLUME),
            Some(Topic::Sound)
        );
        assert_eq!(topic_of_preference("Nothing.ByThisName"), None);
    }

    /// Each graphics row's cost follows the 2026-11-26 setting-cost sweep: the four that cost
    /// most, the six of about a millisecond or two, and the rest.
    #[test]
    fn each_graphics_row_s_cost_follows_the_measured_costs() {
        use crate::options::names::{self, fidelity as n};
        let impact = |p: &str| row_of_preference(PageId::Client, p).and_then(|r| r.impact);
        for (p, want) in [
            (n::RENDER_SCALE, Impact::High),
            (n::OBJECT_DETAIL, Impact::High),
            (n::SHADOWS, Impact::High),
            (n::GROUND_COVER_DRAW_DISTANCE, Impact::High),
            (n::NO_ANTI_ALIASING, Impact::Medium),
            (n::DEPTH_MAPPING, Impact::Medium),
            #[cfg(feature = "natural-edges")]
            (n::NATURAL_EDGES, Impact::Low),
            (n::LANDSCAPE_SMOOTHING, Impact::Medium),
            (n::GLOBAL_ILLUMINATION, Impact::Medium),
            (n::AMBIENT_OCCLUSION, Impact::Medium),
            (names::EFFECTS_METHOD, Impact::High),
            (n::SHADOW_DISTANCE, Impact::Low),
            (n::NO_WIND, Impact::Low),
            (names::GROUND_COLORING, Impact::Low),
            (names::LANDSCAPE_DRAW_DISTANCE, Impact::Low),
            (n::LIGHT_DRAW_DISTANCE, Impact::Low),
            (n::GOD_RAYS, Impact::Low),
            (n::BLOOM, Impact::Low),
            (n::WATER_DETAIL, Impact::Low),
            (n::WEATHER, Impact::Low),
            (n::GRASS_HEIGHT, Impact::Low),
            (n::DISTANT_LANDMARKS, Impact::Low),
            (n::UPSCALER, Impact::Low),
            (n::NO_SILK_COBWEBS, Impact::Low),
            (n::NO_WEAR_PATTERNS, Impact::Low),
            (n::NO_FLOWING_WATERFALLS, Impact::Low),
            (n::NO_FLOWING_FOUNTAINS, Impact::Low),
            (n::NO_ANIMATED_MAGMA, Impact::Low),
            (n::NO_LIGHT_BEAMS, Impact::Low),
            (n::NO_ENHANCED_SPELL_EFFECTS, Impact::Low),
            (n::NO_ENHANCED_LIGHTING, Impact::High),
            (n::NO_ENHANCED_ASSETS, Impact::Medium),
            (n::NO_HIGH_RES_TEXTURES, Impact::Low),
            (names::DETAILED_FACES, Impact::Low),
            (n::NO_FLAME_FLICKER, Impact::None),
            (n::NO_RAY_TRACED_REFLECTIONS, Impact::Low),
            (names::DISPLAY_SLOW_DOWN_IN_BACKGROUND, Impact::None),
            (names::DISPLAY_KEEP_POINTER_ON_SCREEN, Impact::None),
            (n::DYNAMIC_RESOLUTION, Impact::Sharpness),
        ] {
            assert_eq!(impact(p), Some(want), "{p}");
        }
    }

    #[test]
    fn every_profile_row_has_a_default_and_a_registered_preference() {
        crate::options::store::init();
        for r in rows_for(PageId::Client) {
            // The character's own options keep the server's defaults.
            if matches!(r.value, Value::Option(_)) {
                assert!(r.default.is_none(), "{}", r.caption);
                continue;
            }
            let p = r.preference().unwrap();
            assert!(r.default.is_some(), "{p}");
            assert!(crate::options::store::is_registered(p), "{p}");
        }
    }

    /// The Character page's display heading is gone: its distance fog and weather boxes with it,
    /// and its daylight and house boxes moved to the Graphics tab's headings, still the
    /// character's options, with no preset or default of the profile's.
    #[test]
    fn the_display_options_moved_to_the_graphics_tab() {
        assert!(page(PageId::Character)
            .headings
            .iter()
            .all(|h| h.text.token != Some("ID_CharacterOption_UIDisplay_Section")));
        for gone in [P::DisableDistanceFog, P::DisableMostWeatherEffects] {
            assert!(row_of_option(gone).is_none(), "{gone:?}");
        }
        let heading_of = |o: PlayerOption| {
            page(PageId::Client)
                .headings
                .iter()
                .find(|h| h.rows.iter().any(|r| r.value == Value::Option(o)))
                .map(|h| h.title)
        };
        assert_eq!(heading_of(P::PersistentAtDay), Some(SKY_HEADING));
        assert_eq!(
            heading_of(P::DisableHouseRestrictionEffects),
            Some(SURFACES_HEADING)
        );
        let day = row_of_option(P::PersistentAtDay).unwrap();
        assert_eq!(
            (day.caption, day.inverted, day.needs),
            (FORCE_DAYLIGHT_CAPTION, false, Needs::AfterLaunch)
        );
        let house = row_of_option(P::DisableHouseRestrictionEffects).unwrap();
        assert_eq!(
            (house.caption, house.inverted, house.needs),
            (HOUSE_EFFECTS_CAPTION, true, Needs::Housing)
        );
        for r in [day, house] {
            assert_eq!(topic(heading_of_row(r)), Topic::Graphics);
            assert_eq!((r.default, r.impact), (None, Some(Impact::None)));
            assert!(
                r.note.is_some_and(|n| !n.contains('\u{2014}')),
                "{}",
                r.caption
            );
        }
        // Weather Effects is the one weather box: the profile's, beside Force Daylight.
        let sky = page(PageId::Client)
            .headings
            .iter()
            .find(|h| h.title == SKY_HEADING)
            .unwrap();
        let weather = sky
            .rows
            .iter()
            .filter(|r| r.caption.contains("Weather"))
            .collect::<Vec<_>>();
        assert_eq!(weather.len(), 1);
        assert_eq!(
            weather[0].value,
            Value::Check(crate::options::names::fidelity::WEATHER)
        );
        assert_eq!(weather[0].caption, "Weather Effects");
        assert_eq!(weather[0].default, Some(Bool(true)));
    }

    /// The two confirmations moved from the Character tab to their own heading on the Interface
    /// tab, still the character's options, with no default of the profile's.
    #[test]
    fn the_confirmations_moved_to_the_interface_tab() {
        for (o, caption, needs) in [
            (
                P::UseCraftSuccessDialog,
                CRAFT_CHANCE_CAPTION,
                Needs::AfterLaunch,
            ),
            (P::ConfirmVolatileRareUse, RARE_GEMS_CAPTION, Needs::Rares),
        ] {
            assert!(
                rows_for(PageId::Character).all(|r| r.value != Value::Option(o)),
                "{o:?}"
            );
            let r = row_of_option(o).unwrap();
            assert_eq!(heading_of_row(r), CONFIRMATIONS_HEADING);
            assert_eq!(topic(heading_of_row(r)), Topic::Interface);
            assert_eq!(
                (r.caption, r.inverted, r.needs, r.default, r.impact),
                (caption, false, needs, None, Some(Impact::None))
            );
            assert!(r.note.is_some_and(|n| !n.contains('\u{2014}')), "{caption}");
        }
    }

    fn heading_of_row(row: &Row) -> &'static str {
        page(PageId::Client)
            .headings
            .iter()
            .find(|h| h.rows.iter().any(|r| r == row))
            .map_or("", |h| h.title)
    }
}
