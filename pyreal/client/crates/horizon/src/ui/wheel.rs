//! The touch screen's wheels: a ring of a few large choices, for what is awkward to reach under a
//! finger. A finger held on another player or on the bare ground opens a wheel under it: slid to a
//! choice and lifted it takes it, lifted where it is the wheel stays for a tap. The player's own
//! wheels ([`Ring`]) also open from the strip, and from each other. Each of their places holds what
//! the player put there: an action, a supply, a weapon, a recall, a line to say or an emote. The
//! middle changes them. A tap off a wheel closes it.

use pyreal_primitives::num::math;
use std::path::Path;

use pyreal_client_contract::actions::pyreal as own;
use pyreal_client_contract::combat_mode;
use pyreal_client_contract::view::{DropTarget, PlayerOption};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_rynthai_panel::glyphs::{glyph, Glyph};
use pyreal_rynthai_panel::interface::{Key, Request};
use pyreal_ui_kit::vector::{rasterise, Canvas};

use super::game::{GameState, Item, Spell};
use super::orb::{orb, plate, spring, Glass};
use super::paint::{Painter, TextStyle};
use super::panels::{WindowId, Windows};
use super::touch::{words, Act, EDGE_LIGHT, GROUND, ON, RIM};
use super::Outcome;
use crate::art::{AcArt as _, Family, Image};
use crate::draw::{with_alpha, Rect};

type Point = (f32, f32);

/// The emotes to choose from: the name on the wheel, and the pose's in the game's table.
const EMOTES: [(&str, &str); 48] = [
    ("Spit", "spit"),
    ("Shoo", "shoo"),
    ("Mock", "mock"),
    ("Shake Fist", "shakefist"),
    ("Talk to the Hand", "talktothehand"),
    ("Big Laugh", "heartylaugh"),
    ("Laugh", "laugh"),
    ("Smack Head", "smackhead"),
    ("Tap Foot", "tapfoot"),
    ("Yawn", "yawn"),
    ("Shake Head", "shakehead"),
    ("Cross Arms", "crossarms"),
    ("Whoa", "whoa"),
    ("Wave", "wave"),
    ("Wave High", "wavehigh"),
    ("Wave Lazily", "wavelow"),
    ("Be Seeing You", "beseeingyou"),
    ("Beckon", "beckon"),
    ("Bow", "bowdeep"),
    ("Curtsey", "curtsey"),
    ("Salute", "salute"),
    ("Kneel", "kneel"),
    ("Clap", "clap"),
    ("Cheer", "cheer"),
    ("YMCA", "ymca"),
    ("Crazy Dance", "dance"),
    ("Teapot", "teapot"),
    ("Snow Angel", "snowangel"),
    ("Play Dead", "playdead"),
    ("Blow Kiss", "blowkiss"),
    ("Nudge", "nudgeleft"),
    ("Nod", "nod"),
    ("Shrug", "shrug"),
    ("Point", "point"),
    ("Scratch Head", "scratchhead"),
    ("Hands on Hips", "akimbo"),
    ("Cry", "cry"),
    ("Cringe", "cringe"),
    ("Plead", "plead"),
    ("Surrender", "surrender"),
    ("Shiver", "shiver"),
    ("Pray", "pray"),
    ("Sit", "sit"),
    ("Sit Back", "sitback"),
    ("Have a Seat", "haveaseat"),
    ("Think", "think"),
    ("Eat", "eat"),
    ("Drink", "drink"),
];
/// What to say to the fellowship, or aloud with none.
const PHRASES: [&str; 32] = [
    "Need heals",
    "Buffs please",
    "Pulling",
    "Ready",
    "Wait",
    "Go",
    "BRB",
    "I'm back",
    "On my way",
    "Follow me",
    "Come to me",
    "Stay here",
    "Where are you?",
    "Incoming!",
    "Run!",
    "Watch out",
    "Low on supplies",
    "Packs are full",
    "Going to town",
    "Last run",
    "Nice!",
    "Good job",
    "Thanks",
    "You're welcome",
    "Sorry",
    "Yes",
    "No",
    "Lag",
    "Hello",
    "Good night",
    "On my tablet",
    "Can't type now",
];
/// How many a wheel holds.
pub const PLACES: usize = 8;
/// The file the emotes were kept in before every wheel was in one, a pose a line.
const OLD_EMOTES: &str = "touch-emotes.txt";

/// The wheel's sizes, as shares of the screen's height: to a choice's middle, a choice across, and
/// the middle across.
const REACH: f32 = 0.2;
const CHOICE: f32 = 0.135;
const MIDDLE: f32 = 0.14;

/// How long a wheel takes to pop out, seconds.
const POP: f64 = 0.22;

/// The player's own wheels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ring {
    Main,
    Supplies,
    Weapons,
    Travel,
    Chat,
    Emotes,
    Windows,
    Hotbar,
}

impl Ring {
    const ALL: [Self; 8] = [
        Self::Main,
        Self::Supplies,
        Self::Weapons,
        Self::Travel,
        Self::Chat,
        Self::Emotes,
        Self::Windows,
        Self::Hotbar,
    ];

    /// Its word in the file, and what it holds until the player changes it.
    const fn first(self) -> (&'static str, [&'static str; PLACES]) {
        match self {
            Self::Main => (
                "main",
                [
                    "ring-supplies",
                    "ring-weapons",
                    "ring-travel",
                    "ring-chat",
                    "ring-emotes",
                    "ring-windows",
                    "rebuff",
                    "ring-hotbar",
                ],
            ),
            Self::Supplies => ("supplies", [AUTO; PLACES]),
            Self::Weapons => ("weapons", [AUTO; PLACES]),
            Self::Travel => (
                "travel",
                [
                    "lifestone",
                    "market",
                    "house",
                    "hometown",
                    AUTO,
                    AUTO,
                    AUTO,
                    AUTO,
                ],
            ),
            Self::Chat => (
                "chat",
                [
                    "chat:Need heals",
                    "chat:Ready",
                    "chat:Wait",
                    "chat:On my way",
                    "chat:BRB",
                    "chat:I'm back",
                    "chat:Thanks",
                    "chat:Packs are full",
                ],
            ),
            Self::Emotes => (
                "emotes",
                [
                    "emote:wave",
                    "emote:spit",
                    "emote:shoo",
                    "emote:mock",
                    "emote:heartylaugh",
                    "emote:talktothehand",
                    "emote:dance",
                    "emote:bowdeep",
                ],
            ),
            Self::Windows => (
                "windows",
                [
                    "pack",
                    "character",
                    "spells",
                    "map",
                    "social",
                    "journal",
                    "settings",
                    "show-hotbar",
                ],
            ),
            Self::Hotbar => (
                "hotbar",
                [
                    "slot-1", "slot-2", "slot-3", "slot-4", "slot-5", "slot-6", "slot-7", "slot-8",
                ],
            ),
        }
    }

    /// The page of the picker that is for it.
    const fn tab(self) -> Tab {
        match self {
            Self::Supplies => Tab::Supplies,
            Self::Weapons => Tab::Weapons,
            Self::Travel => Tab::Recalls,
            Self::Chat => Tab::Chat,
            Self::Emotes => Tab::Emotes,
            _ => Tab::Actions,
        }
    }
}

/// The word of a place that fills itself, with the next of what its wheel is for.
const AUTO: &str = "auto";

/// The picker's pages: everything a place can hold, by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Actions,
    Supplies,
    Weapons,
    Recalls,
    Chat,
    Emotes,
}

impl Tab {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Actions, "Actions"),
        (Self::Supplies, "Supplies"),
        (Self::Weapons, "Weapons"),
        (Self::Recalls, "Recalls"),
        (Self::Chat, "Chat"),
        (Self::Emotes, "Emotes"),
    ];
}

/// What a place does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Does {
    Nothing,
    /// A line sent as if typed.
    Send(&'static str),
    /// Said to the fellowship, or aloud with none.
    Phrase(String),
    Pose(String),
    Tap(u32),
    Window(WindowId),
    Open(Ring),
    Rebuff,
    ShowHotbar,
    /// What a button on the screen does.
    Act(Act),
    Item(ObjectId),
    Spell(u32),
}

/// The actions a place can hold: the word in the file, its name, its picture and what it does,
/// those alike together. None of them plays the character: that is RynthSuite's.
const ACTIONS: [(&str, &str, Picture, Does); 59] = {
    use pyreal_client_contract::actions::mapped as m;
    use Does as D;
    use Glyph as G;
    use Picture as P;
    const SLOT: u32 = 0x1000_0042;
    [
        (
            "ring-main",
            "Main Wheel",
            P::Glyph(G::SquaresFour),
            D::Open(Ring::Main),
        ),
        (
            "ring-supplies",
            "Supplies",
            P::Glyph(G::Flask),
            D::Open(Ring::Supplies),
        ),
        (
            "ring-weapons",
            "Weapons",
            P::Glyph(G::Sword),
            D::Open(Ring::Weapons),
        ),
        (
            "ring-travel",
            "Travel",
            P::Glyph(G::Globe),
            D::Open(Ring::Travel),
        ),
        (
            "ring-chat",
            "Chat",
            P::Glyph(G::TextAa),
            D::Open(Ring::Chat),
        ),
        (
            "ring-emotes",
            "Emotes",
            P::Glyph(G::User),
            D::Open(Ring::Emotes),
        ),
        (
            "ring-windows",
            "Windows",
            P::Glyph(G::Desktop),
            D::Open(Ring::Windows),
        ),
        (
            "ring-hotbar",
            "Hotbar",
            P::Glyph(G::DotsThree),
            D::Open(Ring::Hotbar),
        ),
        (
            "side-bar",
            "Side Bar",
            P::Glyph(G::ArrowsIn),
            D::Act(Act::Bar),
        ),
        (
            "show-hotbar",
            "Show Hotbar",
            P::Glyph(G::ArrowsOut),
            D::ShowHotbar,
        ),
        (
            "lifestone",
            "Life Stone",
            P::Icon(100_668_245),
            D::Send("@lifestone"),
        ),
        (
            "market",
            "Market",
            P::Icon(100_668_115),
            D::Send("@marketplace"),
        ),
        (
            "house",
            "House",
            P::Icon(100_671_873),
            D::Send("@house recall"),
        ),
        (
            "mansion",
            "Mansion",
            P::Icon(100_671_883),
            D::Send("@house mansion_recall"),
        ),
        (
            "hometown",
            "Home Town",
            P::Glyph(G::Undo),
            D::Send("@allegiance hometown"),
        ),
        (
            "navigate",
            "Navigate",
            P::Glyph(G::Locate),
            D::Window(WindowId::Navigation),
        ),
        (
            "turn-round",
            "Turn Around",
            P::Glyph(G::ArrowDown),
            D::Act(Act::TurnRound),
        ),
        (
            "auto-run",
            "Auto Run",
            P::Glyph(G::ArrowUp),
            D::Act(Act::AutoRun),
        ),
        ("run", "Run Macro", P::Glyph(G::Play), D::Act(Act::Run)),
        ("hunt", "Hunt", P::Glyph(G::Crosshair), D::Act(Act::Hunt)),
        (
            "combat",
            "Auto Combat",
            P::Glyph(G::Knife),
            D::Act(Act::Switch(Key::Combat)),
        ),
        (
            "buffs",
            "Auto Buff",
            P::Glyph(G::Sparkle),
            D::Act(Act::Switch(Key::Buffing)),
        ),
        (
            "loot",
            "Auto Loot",
            P::Glyph(G::TreasureChest),
            D::Act(Act::Switch(Key::Looting)),
        ),
        (
            "nav",
            "Auto Nav",
            P::Glyph(G::Footprints),
            D::Act(Act::Switch(Key::Navigation)),
        ),
        ("pets", "Pets", P::Icon(100_670_274), D::Act(Act::Pets)),
        ("rebuff", "Rebuff", P::Glyph(G::ArrowsClockwise), D::Rebuff),
        (
            "stop-all",
            "Stop All",
            P::Glyph(G::Stop),
            D::Tap(own::STOP_ALL_AUTOMATION.0),
        ),
        ("heal", "Heal", P::Glyph(G::Heart), D::Send("/ra heal")),
        (
            "stamina",
            "Stamina",
            P::Glyph(G::Lightning),
            D::Send("/ra stam"),
        ),
        ("mana", "Mana", P::Glyph(G::Drop), D::Send("/ra mana")),
        (
            "examine",
            "Examine",
            P::Glyph(G::Magnifier),
            D::Tap(m::SELECTION_EXAMINE.0),
        ),
        ("use", "Use", P::Glyph(G::ArrowSquareOut), D::Act(Act::Use)),
        (
            "pick-up",
            "Pick Up",
            P::Glyph(G::ArrowSquareIn),
            D::Tap(m::SELECTION_PICK_UP.0),
        ),
        (
            "corpse",
            "Open Corpse",
            P::Glyph(G::Skull),
            D::Act(Act::Corpse),
        ),
        (
            "loot-all",
            "Loot All",
            P::Glyph(G::Bag),
            D::Tap(own::LOOT_ALL.0),
        ),
        (
            "tidy",
            "Tidy Packs",
            P::Glyph(G::SortAscending),
            D::Tap(own::TIDY_PACK.0),
        ),
        (
            "pack",
            "Pack",
            P::Glyph(G::Backpack),
            D::Window(WindowId::Inventory),
        ),
        (
            "character",
            "Character",
            P::Menu("menu.character"),
            D::Window(WindowId::Character),
        ),
        (
            "spells",
            "Spells",
            P::Menu("menu.spellbook"),
            D::Window(WindowId::Actions),
        ),
        ("map", "Map", P::Menu("menu.map"), D::Window(WindowId::Map)),
        (
            "dungeon-map",
            "Dungeon Map",
            P::Glyph(G::Stairs),
            D::Window(WindowId::DungeonMap),
        ),
        (
            "social",
            "Social",
            P::Menu("menu.social"),
            D::Window(WindowId::Social),
        ),
        (
            "allegiance",
            "Allegiance",
            P::Menu("menu.allegiance"),
            D::Window(WindowId::Allegiance),
        ),
        (
            "journal",
            "Journal",
            P::Menu("menu.journal"),
            D::Window(WindowId::Journal),
        ),
        (
            "dashboard",
            "Rynth Panel",
            P::Glyph(G::Sliders),
            D::Act(Act::Rynth),
        ),
        (
            "layout",
            "HUD Layout",
            P::Glyph(G::Ruler),
            D::Window(WindowId::Layout),
        ),
        (
            "settings",
            "Settings",
            P::Menu("menu.settings"),
            D::Window(WindowId::Options),
        ),
        ("slot-1", "Hotbar 1", P::None, D::Tap(SLOT)),
        ("slot-2", "Hotbar 2", P::None, D::Tap(SLOT + 1)),
        ("slot-3", "Hotbar 3", P::None, D::Tap(SLOT + 2)),
        ("slot-4", "Hotbar 4", P::None, D::Tap(SLOT + 3)),
        ("slot-5", "Hotbar 5", P::None, D::Tap(SLOT + 4)),
        ("slot-6", "Hotbar 6", P::None, D::Tap(SLOT + 5)),
        ("slot-7", "Hotbar 7", P::None, D::Tap(SLOT + 6)),
        ("slot-8", "Hotbar 8", P::None, D::Tap(SLOT + 7)),
        ("slot-9", "Hotbar 9", P::None, D::Tap(SLOT + 8)),
        ("slot-10", "Hotbar 10", P::None, D::Tap(SLOT + 9)),
        ("slot-11", "Hotbar 11", P::None, D::Tap(SLOT + 10)),
        ("slot-12", "Hotbar 12", P::None, D::Tap(SLOT + 11)),
    ]
};
/// The file the player's wheels are kept in: a line for each, its places' words after its own.
const RINGS_FILE: &str = "touch-wheels.txt";

/// The file one character's are kept in, by their world's address and their name; until they change
/// one, theirs are those of [`RINGS_FILE`], which a client from before kept for all.
fn rings_file(address: &str, name: &str) -> String {
    super::layout::file_name(address, name).replace("horizon-hud-", "touch-wheels-")
}
/// Its lines while the strip is put away, and while the hotbar is shown.
const BAR_AWAY: &str = "bar=away";
const HOTBAR_SHOWN: &str = "show=hotbar";

/// Whether `word` is one a place can hold.
fn known(word: &str) -> bool {
    match word.split_once(':') {
        Some((kind, rest)) => {
            matches!(kind, "item" | "own" | "spell" | "chat" | "emote") && !rest.is_empty()
        }
        None => word == "empty" || word == AUTO || ACTIONS.iter().any(|(w, ..)| *w == word),
    }
}

/// A name as the file can hold it: a comma parts the places.
fn plain(name: &str) -> String {
    name.replace([',', '\n'], " ")
}

const WIELDED: u32 = 0x0010_0000 | 0x0040_0000 | 0x0100_0000 | 0x0200_0000;
const SHIELD: u32 = 0x0020_0000;
const CASTER: u32 = 0x0100_0000;

/// Everything the character carries or has on, but its packs.
fn carried(state: &GameState) -> impl Iterator<Item = &Item> {
    state
        .equipped
        .iter()
        .chain(state.pack.iter())
        .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
        .filter(|i| !i.container)
}

/// What kind of supply an item is, those wanted most often first: a healing kit, food or drink,
/// mana, a gem, and the rest that comes in stacks; `None` for what is not used up.
fn supply(i: &Item) -> Option<u8> {
    let d = i.decoration.as_ref()?;
    if i.equip_locations != 0 {
        return None;
    }
    // Used from the pack, as its description says.
    let used = i.useability & 0x8 != 0;
    if d.bitfield & bitfield::HEALER != 0 {
        Some(0)
    } else if d.bitfield & bitfield::FOOD != 0 || d.obj_type & item_type::FOOD != 0 {
        Some(1)
    } else if d.obj_type & item_type::MANASTONE != 0 {
        Some(2)
    } else if used && d.obj_type & item_type::GEM != 0 {
        Some(3)
    } else if used && d.obj_type & item_type::MISC != 0 && d.stack_size > 1 {
        Some(4)
    } else {
        None
    }
}

/// The word for an item: by its kind where one is as good as another, else that very one.
fn word_of(i: &Item) -> String {
    let stacks = i.stack.is_some_and(|n| n > 1);
    if supply(i).is_some() || stacks {
        format!("item:{}:{}", i.wcid, plain(&i.name))
    } else {
        format!("own:{}:{}", i.id.0, plain(&i.name))
    }
}

/// Each once: the supplies carried, by kind and name.
fn supplies(state: &GameState) -> Vec<&Item> {
    let mut all: Vec<(u8, &Item)> = carried(state)
        .filter_map(|i| supply(i).map(|k| (k, i)))
        .collect();
    all.sort_by(|a, b| (a.0, &a.1.name, a.1.wcid).cmp(&(b.0, &b.1.name, b.1.wcid)));
    all.dedup_by_key(|(_, i)| i.wcid);
    all.into_iter().map(|(_, i)| i).collect()
}

/// The weapons carried, by name, and the shields after them.
fn weapons(state: &GameState) -> Vec<&Item> {
    let mut all: Vec<&Item> = carried(state)
        .filter(|i| i.equip_locations & (WIELDED | SHIELD) != 0)
        .collect();
    all.sort_by_key(|i| (i.equip_locations & WIELDED == 0, i.name.clone(), i.id.0));
    let mut seen = Vec::new();
    all.retain(|i| {
        let word = word_of(i);
        let new = !seen.contains(&word);
        seen.push(word);
        new
    });
    all
}

/// The recall spells known, by name.
fn recalls(state: &GameState) -> Vec<&Spell> {
    let mut all: Vec<&Spell> = state
        .spells
        .iter()
        .filter(|s| {
            s.name.contains("Recall")
                || matches!(&*s.name, "Call of the Mhoire Forge" | "Return to the Keep")
        })
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all.dedup_by_key(|s| s.id);
    all
}

fn spell_word(s: &Spell) -> String {
    format!("spell:{}:{}", s.id, plain(&s.name))
}

/// A place as it is shown.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    picture: Picture,
    /// How many are left.
    count: Option<u32>,
    /// It is what is in hand now, or it is on.
    on: bool,
    does: Does,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Picture {
    None,
    Glyph(Glyph),
    /// One of the game menu's own.
    Menu(&'static str),
    Item(Box<Item>),
    Spell(u32, u32, u32),
    /// One of the game's icons.
    Icon(u32),
}

impl Shown {
    fn words(name: &str, does: Does) -> Self {
        Self {
            name: name.to_owned(),
            picture: Picture::None,
            count: None,
            on: false,
            does,
        }
    }

    fn item(state: &GameState, i: &Item) -> Self {
        let left = i
            .decoration
            .as_ref()
            .filter(|d| d.max_structure > 1)
            .map(|d| d.structure);
        let held: u32 = carried(state)
            .filter(|o| o.wcid == i.wcid)
            .map(|o| o.stack.unwrap_or(1).max(1))
            .sum();
        // A lone kit shows the uses left in it, anything else how many there are.
        let count = match left {
            Some(uses) if held == 1 => Some(uses),
            _ if supply(i).is_some() || i.stack.is_some_and(|n| n > 1) => Some(held),
            _ => None,
        };
        Self {
            name: i.name.clone(),
            picture: Picture::Item(Box::new(i.clone())),
            count,
            on: i.worn != 0,
            does: Does::Item(i.id),
        }
    }

    fn spell(s: &Spell) -> Self {
        Self {
            name: s.name.clone(),
            picture: Picture::Spell(s.ac_icon, s.icon_power, s.bitfield),
            count: None,
            on: false,
            does: Does::Spell(s.id),
        }
    }

    /// What a place's `word` stands for now; `None` for an empty place.
    fn of(word: &str, state: &GameState) -> Option<Self> {
        if let Some((kind, rest)) = word.split_once(':') {
            let (id, name) = rest.split_once(':').unwrap_or(("", rest));
            let id: u32 = id.parse().unwrap_or(0);
            return Some(match kind {
                "item" => {
                    let most = carried(state).filter(|i| i.wcid == id);
                    // The one in hand, of several alike.
                    match most.max_by_key(|i| i.worn != 0) {
                        Some(i) => Self::item(state, i),
                        None => Self {
                            count: Some(0),
                            ..Self::words(name, Does::Nothing)
                        },
                    }
                }
                "own" => match carried(state).find(|i| i.id.0 == id) {
                    Some(i) => Self::item(state, i),
                    None => Self {
                        count: Some(0),
                        ..Self::words(name, Does::Nothing)
                    },
                },
                "spell" => match state.spells.iter().find(|s| s.id == id) {
                    Some(s) => Self::spell(s),
                    None => Self::words(name, Does::Spell(id)),
                },
                "chat" => Self::words(rest, Does::Phrase(rest.to_owned())),
                _ => {
                    let name = EMOTES.iter().find(|(_, pose)| *pose == rest);
                    Self::words(name.map_or(rest, |(n, _)| n), Does::Pose(rest.to_owned()))
                }
            });
        }
        let (_, name, picture, does) = ACTIONS.iter().find(|(w, ..)| *w == word)?;
        let mut shown = Self::words(name, does.clone());
        shown.picture = picture.clone();
        if let Some(slot) = word
            .strip_prefix("slot-")
            .and_then(|n| n.parse::<u32>().ok())
        {
            if let Some(s) = state.shortcuts.iter().find(|s| s.index + 1 == slot) {
                s.name.clone_into(&mut shown.name);
                shown.picture = match (&s.look, s.ac_icon) {
                    (Some(i), _) => Picture::Item(Box::new(i.clone())),
                    (None, Some(icon)) => Picture::Icon(icon),
                    _ => Picture::None,
                };
            }
        }
        Some(shown)
    }
}

/// What `ring` shows at each place: a place that fills itself takes the next of what the wheel is
/// for that is not on it already.
fn shown(ring: Ring, words: &[String; PLACES], state: &GameState) -> [Option<Shown>; PLACES] {
    let next: Vec<String> = match ring {
        Ring::Supplies => supplies(state)
            .into_iter()
            .filter(|i| supply(i).is_some_and(|k| k < 3))
            .map(word_of)
            .collect(),
        Ring::Weapons => weapons(state)
            .into_iter()
            .filter(|i| i.equip_locations & WIELDED != 0)
            .map(word_of)
            .collect(),
        Ring::Travel => recalls(state).into_iter().map(spell_word).collect(),
        _ => Vec::new(),
    };
    // The kind and the number are what it is; the name can be written another way.
    let same = |a: &str, b: &str| a.split(':').take(2).eq(b.split(':').take(2));
    let mut next = next
        .into_iter()
        .filter(|n| !words.iter().any(|w| same(w, n)));
    std::array::from_fn(|i| {
        if words[i] == AUTO {
            next.next().and_then(|w| Shown::of(&w, state))
        } else {
            Shown::of(&words[i], state)
        }
    })
}

/// What a page of the picker offers for a place on `ring`: each word and how it is shown.
fn offered(tab: Tab, ring: Ring, state: &GameState) -> Vec<(String, Shown)> {
    let mut words = vec!["empty".to_owned()];
    let fills = matches!(tab, Tab::Supplies | Tab::Weapons | Tab::Recalls);
    if fills && ring.tab() == tab {
        words.push(AUTO.to_owned());
    }
    match tab {
        Tab::Actions => words.extend(ACTIONS.iter().map(|(w, ..)| (*w).to_owned())),
        Tab::Supplies => words.extend(supplies(state).into_iter().map(word_of)),
        Tab::Weapons => words.extend(weapons(state).into_iter().map(word_of)),
        Tab::Recalls => {
            let commands = [
                "lifestone",
                "market",
                "house",
                "mansion",
                "hometown",
                "navigate",
            ];
            words.extend(commands.map(str::to_owned));
            words.extend(recalls(state).into_iter().map(spell_word));
        }
        Tab::Chat => words.extend(PHRASES.iter().map(|w| format!("chat:{w}"))),
        Tab::Emotes => words.extend(EMOTES.iter().map(|(_, pose)| format!("emote:{pose}"))),
    }
    words.truncate(MOST);
    words
        .into_iter()
        .filter_map(|w| {
            let s = match &*w {
                "empty" => Shown::words("Leave Empty", Does::Nothing),
                AUTO => Shown::words("Fill By Itself", Does::Nothing),
                _ => Shown::of(&w, state)?,
            };
            Some((w, s))
        })
        .collect()
}

/// What a finger was held on in the world, or what is to be put on a wheel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    Player(ObjectId, String),
    Ground,
    /// An item of the character's own, to put on a wheel.
    Put(ObjectId),
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Player(ObjectId, String),
    Mine(Ring),
}

/// What of a wheel is being changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Edit {
    No,
    /// The place to change is asked for, then what goes there.
    Place,
    Pick(usize, Tab),
    /// The place for this word is asked for.
    Put(String),
}

/// A choice on another player's wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Trade,
    Tell,
    Invite,
    Swear,
    Emotes,
    Examine,
}

const PLAYER: [(&str, Glyph, Pick); 6] = [
    ("Examine", Glyph::Magnifier, Pick::Examine),
    ("Trade", Glyph::Coins, Pick::Trade),
    ("Tell", Glyph::TextAa, Pick::Tell),
    ("Invite", Glyph::Plus, Pick::Invite),
    ("Emotes", Glyph::User, Pick::Emotes),
    ("Swear", Glyph::Star, Pick::Swear),
];

/// The finger on a wheel this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finger {
    pub at: Point,
    pub up: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Wheel {
    kind: Kind,
    at: Point,
    /// The finger that opened it is still down, and whether it has been out of the middle.
    held: Option<bool>,
    edit: Edit,
    /// When it was first drawn: it pops out from its middle.
    since: Option<f64>,
}

/// A recall on its way: the spell, when it is given up, and when the next step may be taken.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Casting {
    spell: u32,
    until: f64,
    next: f64,
    /// How many wands have been tried: one may be past the character's skill.
    wands: usize,
}

/// The wheel open, and what the player's own hold.
#[derive(Debug, Default)]
pub struct Wheels {
    open: Option<Wheel>,
    /// The words of each place, by [`Ring::ALL`]; none before they are read.
    rings: Vec<[String; PLACES]>,
    /// The strip at the left is put away, but for the key that brings it back.
    pub bar_away: bool,
    /// The hotbar is on the screen; the wheels have its place otherwise.
    pub hotbar: bool,
    /// The wheels changed, to keep.
    changed: bool,
    /// The file they are kept in: the character's.
    file: String,
    /// What was chosen that the screen's own buttons do.
    pub acts: Vec<Act>,
    /// A player to invite once the fellowship made for it is there, and until when.
    invite: Option<(ObjectId, f64)>,
    casting: Option<Casting>,
}

/// Where choice `i` of `n` stands on a wheel at `at`, on a screen `h` high: round from the top.
fn place(at: Point, i: usize, n: usize, h: f32) -> Point {
    #[allow(clippy::cast_precision_loss)] // a few choices
    let turn = std::f32::consts::TAU * i as f32 / n.max(1) as f32;
    (
        at.0 + math::sinf(turn) * REACH * h,
        at.1 - math::cosf(turn) * REACH * h,
    )
}

fn far(a: Point, b: Point) -> f32 {
    math::hypotf(a.0 - b.0, a.1 - b.1)
}

/// The choice a finger at `p` is on: held from the middle the one it points toward, however far
/// out it goes; tapped, the one under it.
fn choice(at: Point, p: Point, n: usize, h: f32, held: bool) -> Option<usize> {
    let out = far(at, p);
    if out < MIDDLE * h / 2.0 {
        return None;
    }
    let nearest = (0..n)
        .min_by(|a, b| far(place(at, *a, n, h), p).total_cmp(&far(place(at, *b, n, h), p)))?;
    (held || far(place(at, nearest, n, h), p) <= CHOICE * h * 0.56).then_some(nearest)
}

/// The most a page of the picker shows.
const MOST: usize = 66;

/// The picker's grid: `n` places on a screen, six across, under its pages' names.
fn grid(i: usize, n: usize, screen: Point) -> Rect {
    const ACROSS: usize = 6;
    let u = screen.1 / 1600.0;
    let gap = 10.0 * u;
    let head = 150.0 * u;
    #[allow(clippy::cast_precision_loss)] // a few dozen
    let tall = (screen.1 - head - gap) / n.div_ceil(ACROSS).max(1) as f32 - gap;
    let (w, h) = (400.0 * u, tall.min(150.0 * u));
    #[allow(clippy::cast_precision_loss)] // a few dozen
    let (col, row) = ((i % ACROSS) as f32, (i / ACROSS) as f32);
    let left = (screen.0 - 6.0 * w - 5.0 * gap) / 2.0;
    Rect::new(left + col * (w + gap), head + row * (h + gap), w, h)
}

/// Where the picker's page `i` is chosen.
fn page(i: usize, screen: Point) -> Rect {
    let r = grid(i, 1, screen);
    let u = screen.1 / 1600.0;
    Rect::new(r.x, 24.0 * u, r.w, 108.0 * u)
}

impl Wheels {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    fn show(&mut self, kind: Kind, at: Option<Point>, screen: Point) {
        let edge = (REACH + CHOICE / 2.0) * screen.1 + 12.0;
        let (x, y) = at.unwrap_or((screen.0 / 2.0, screen.1 / 2.0));
        self.open = Some(Wheel {
            kind,
            at: (
                x.clamp(edge, (screen.0 - edge).max(edge)),
                y.clamp(edge, (screen.1 - edge).max(edge)),
            ),
            held: at.is_some().then_some(false),
            edit: Edit::No,
            since: None,
        });
    }

    /// One of the player's wheels in the middle of the screen, or it put away.
    pub fn toggle(&mut self, ring: Ring, screen: Point) {
        match &self.open {
            Some(w) if w.kind == Kind::Mine(ring) => self.close(),
            _ => self.show(Kind::Mine(ring), None, screen),
        }
    }

    /// Put the strip away, or bring it back.
    pub fn toggle_bar(&mut self) {
        self.bar_away = !self.bar_away;
        self.changed = true;
    }

    fn ring(&self, ring: Ring) -> &[String; PLACES] {
        &self.rings[ring as usize]
    }

    /// Read what the wheels of the character `name` of the world at `address` hold from the
    /// settings folder, the first time and when it is another's turn.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let file = rings_file(address, name);
        if !self.rings.is_empty() && self.file == file {
            return;
        }
        self.rings.clear();
        self.changed = false;
        self.file = file;
        let read = |file: &str| {
            dir.and_then(|d| std::fs::read_to_string(d.join(file)).ok())
                .unwrap_or_default()
        };
        let mut kept = read(&self.file);
        if kept.is_empty() {
            kept = read(RINGS_FILE);
        }
        let old = read(OLD_EMOTES);
        self.bar_away = kept.lines().any(|l| l.trim() == BAR_AWAY);
        self.hotbar = kept.lines().any(|l| l.trim() == HOTBAR_SHOWN);
        for ring in Ring::ALL {
            let (word, first) = ring.first();
            let mut places = first.map(str::to_owned);
            let line = kept
                .lines()
                .filter_map(|l| l.split_once('='))
                .find(|(w, _)| w.trim() == word);
            let mut words: Vec<String> = line
                .iter()
                .flat_map(|l| l.1.split(','))
                .map(|w| w.trim().to_owned())
                .collect();
            if ring == Ring::Emotes && line.is_none() {
                words = old.lines().map(|l| format!("emote:{}", l.trim())).collect();
            }
            for (place, w) in places.iter_mut().zip(words) {
                // A word this version does not know leaves the place as it was at first.
                if known(&w) {
                    *place = w;
                }
            }
            self.rings.push(places);
        }
    }

    fn save(&self, dir: Option<&Path>) {
        let Some(d) = dir else {
            return;
        };
        let mut text: Vec<String> = Ring::ALL
            .iter()
            .map(|r| format!("{}={}", r.first().0, self.ring(*r).join(",")))
            .collect();
        if self.bar_away {
            text.push(BAR_AWAY.to_owned());
        }
        if self.hotbar {
            text.push(HOTBAR_SHOWN.to_owned());
        }
        if let Err(e) = std::fs::write(d.join(&self.file), text.join("\n")) {
            tracing::warn!("the wheels were not saved: {e}");
        }
    }

    fn put(&mut self, ring: Ring, slot: usize, word: String) {
        if let Some(place) = self.rings[ring as usize].get_mut(slot) {
            *place = word;
            self.changed = true;
        }
    }

    /// Open the wheel asked for by a finger held on something.
    fn asked(&mut self, held: Held, finger: Option<Finger>, state: &GameState, screen: Point) {
        let at = finger.filter(|f| !f.up).map(|f| f.at);
        match held {
            Held::Player(id, name) => self.show(Kind::Player(id, name), at, screen),
            // The thumb's side of the ground is the thumb's: rested there it is about to steer.
            Held::Ground if at.is_some_and(|a| a.0 < screen.0 * crate::runtime::STICK_SIDE) => {}
            Held::Ground => self.show(Kind::Mine(Ring::Main), at, screen),
            Held::Put(id) => {
                let Some(i) = carried(state).find(|i| i.id == id) else {
                    return;
                };
                let ring = if i.equip_locations & (WIELDED | SHIELD) != 0 {
                    Ring::Weapons
                } else {
                    Ring::Supplies
                };
                self.show(Kind::Mine(ring), None, screen);
                if let Some(w) = &mut self.open {
                    w.edit = Edit::Put(word_of(i));
                }
            }
        }
    }

    /// Draw the wheel open, and do what the finger on it chose.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        state: &GameState,
        windows: &mut Windows,
        dir: Option<&Path>,
        finger: Option<Finger>,
        now: f64,
        out: &mut Outcome,
    ) {
        self.load_for(dir, &state.address, &state.name);
        self.follow_invite(state, now, out);
        self.follow_cast(state, now, out);
        if std::mem::take(&mut self.changed) {
            self.save(dir);
        }
        if !state.in_world {
            self.close();
        }
        if let Some(held) = windows.wheel_asked.take() {
            self.asked(held, finger, state, p.screen);
        }
        let Some(mut w) = self.open.take() else {
            return;
        };
        let (screen, h) = (p.screen, p.screen.1);
        let u = h / 1600.0;
        p.fill_as_is(
            Rect::new(0.0, 0.0, screen.0, screen.1),
            with_alpha(EDGE_LIGHT, 0.35),
        );
        if let (Kind::Mine(ring), Edit::Pick(slot, tab)) = (&w.kind, &w.edit) {
            w.edit = self.pick(p, (*ring, *slot, *tab), state, finger);
            self.open = Some(w);
            return;
        }
        let shown: Vec<Option<Shown>> = match &w.kind {
            Kind::Player(..) => PLAYER
                .iter()
                .map(|(name, glyph, _)| {
                    Some(Shown {
                        picture: Picture::Glyph(*glyph),
                        ..Shown::words(name, Does::Nothing)
                    })
                })
                .collect(),
            Kind::Mine(ring) => shown(*ring, self.ring(*ring), state).to_vec(),
        };
        let changing = w.edit != Edit::No;
        // Out past the choices, where it fades to nothing.
        let pool = (REACH + CHOICE) * h;
        plate(p, w.at, pool, REACH * h / pool);
        #[allow(clippy::cast_possible_truncation)] // a fraction of a second
        let gone = ((now - *w.since.get_or_insert(now)) / POP) as f32;
        let out_by = spring(gone);
        let was = p.fade;
        let hot = finger.and_then(|f| choice(w.at, f.at, shown.len(), h, w.held.is_some()));
        for (i, s) in shown.iter().enumerate() {
            let there = place(w.at, i, shown.len(), h);
            let at = (
                w.at.0 + (there.0 - w.at.0) * out_by,
                w.at.1 + (there.1 - w.at.1) * out_by,
            );
            p.fade = was * (gone * 2.5).clamp(0.0, 1.0);
            match s {
                Some(s) => petal(p, at, CHOICE * h, (hot == Some(i), changing), s),
                None if changing => {
                    let s = Shown::words("Empty", Does::Nothing);
                    petal(p, at, CHOICE * h, (hot == Some(i), changing), &s);
                }
                None => {}
            }
        }
        p.fade = was;
        if changing || shown.iter().all(Option::is_none) {
            let line = match &w.edit {
                Edit::No => "Nothing here yet",
                Edit::Put(_) => "Tap where it goes",
                _ => "Tap the spot to change",
            };
            let y = (w.at.1 - (REACH + CHOICE / 2.0) * h - 90.0 * u).max(10.0 * u);
            words(p, Rect::new(0.0, y, screen.0, 70.0 * u), 48.0 * u, line);
        }
        let middle = match (&w.kind, &w.edit) {
            (Kind::Mine(_), Edit::No) => "Change",
            (Kind::Mine(_), _) => "Done",
            (Kind::Player(_, name), _) => name.as_str(),
        };
        let middle = Shown::words(middle, Does::Nothing);
        petal(p, w.at, MIDDLE * h, (false, false), &middle);
        let mut open = true;
        if let Some(f) = finger {
            let out_of_middle = far(w.at, f.at) >= MIDDLE * h / 2.0;
            if let Some(left) = &mut w.held {
                *left |= out_of_middle;
            }
            if f.up {
                match (w.held.take(), hot) {
                    // Lifted where it was put down: the wheel stays for a tap.
                    (Some(false), _) => {}
                    (Some(true), None) => open = false,
                    (_, Some(i)) => {
                        let does = shown.get(i).cloned().flatten().map(|s| s.does);
                        open = self.chose(&mut w, i, does, state, windows, now, out);
                    }
                    (None, None) if out_of_middle => open = false,
                    (None, None) => match (&w.kind, &w.edit) {
                        (Kind::Mine(_), Edit::No) => w.edit = Edit::Place,
                        (Kind::Mine(_), _) => w.edit = Edit::No,
                        _ => open = false,
                    },
                }
            }
        }
        if open && self.open.is_none() {
            self.open = Some(w);
        }
    }

    /// The grid of what place `slot` of `ring` can hold, a page at a time: what is changed next.
    fn pick(
        &mut self,
        p: &mut Painter<'_>,
        (ring, slot, tab): (Ring, usize, Tab),
        state: &GameState,
        finger: Option<Finger>,
    ) -> Edit {
        let screen = p.screen;
        let u = screen.1 / 1600.0;
        let mut next = Edit::Pick(slot, tab);
        let on = |r: Rect| finger.is_some_and(|f| r.contains(f.at.0, f.at.1));
        let lifted = finger.is_some_and(|f| f.up);
        let mut hit = false;
        for (i, (t, name)) in Tab::ALL.iter().enumerate() {
            let r = page(i, screen);
            p.fill_as_is(
                r,
                with_alpha(RIM, if on(r) || *t == tab { 0.95 } else { 0.4 }),
            );
            p.fill_as_is(
                r.inset(4.0),
                with_alpha(if *t == tab { ON } else { GROUND }, 0.95),
            );
            words(p, r, 44.0 * u, name);
            if on(r) && lifted {
                next = Edit::Pick(slot, *t);
                hit = true;
            }
        }
        let here = self.ring(ring).get(slot).cloned().unwrap_or_default();
        let offered = offered(tab, ring, state);
        for (i, (word, s)) in offered.iter().enumerate() {
            let r = grid(i, offered.len(), screen);
            p.fill_as_is(r, with_alpha(RIM, if on(r) { 0.9 } else { 0.4 }));
            p.fill_as_is(
                r.inset(3.0),
                with_alpha(if *word == here { ON } else { GROUND }, 0.92),
            );
            let side = (r.h - 16.0 * u).min(110.0 * u);
            let mut label = r.inset(6.0 * u);
            let square = Rect::new(r.x + 10.0 * u, r.y + (r.h - side) / 2.0, side, side);
            if picture(p, &s.picture, square) {
                label = Rect::new(
                    square.right() + 6.0 * u,
                    r.y,
                    r.right() - square.right() - 12.0 * u,
                    r.h,
                );
            }
            let lines = two_lines(&s.name, 14);
            #[allow(clippy::cast_precision_loss)] // two at most
            let (n, size) = (
                lines.len() as f32,
                if lines.len() > 1 { 31.0 * u } else { 36.0 * u },
            );
            #[allow(clippy::cast_precision_loss)] // two at most
            for (l, line) in lines.iter().enumerate() {
                let y = r.y + r.h / 2.0 + (l as f32 - n / 2.0) * size * 1.2;
                words(
                    p,
                    Rect::new(label.x, y, label.w, size * 1.2),
                    size * fits(line, if label.w < r.w * 0.8 { 12 } else { 17 }),
                    line,
                );
            }
            if on(r) && lifted {
                self.put(ring, slot, word.clone());
                next = Edit::Place;
                hit = true;
            }
        }
        // A tap between them all goes back to the wheel.
        if lifted && !hit {
            next = Edit::Place;
        }
        next
    }

    /// Do choice `i` of wheel `w`: whether the wheel stays.
    #[allow(clippy::too_many_arguments)]
    fn chose(
        &mut self,
        w: &mut Wheel,
        i: usize,
        does: Option<Does>,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        out: &mut Outcome,
    ) -> bool {
        let (id, name) = match (&w.kind, &w.edit) {
            (Kind::Mine(_), Edit::No) => {
                return does.is_some_and(|d| self.does(w, d, state, windows, now, out));
            }
            (Kind::Mine(ring), Edit::Put(word)) => {
                self.put(*ring, i, word.clone());
                w.edit = Edit::No;
                return true;
            }
            (Kind::Mine(ring), _) => {
                w.edit = Edit::Pick(i, ring.tab());
                return true;
            }
            (Kind::Player(id, name), _) => (*id, name.clone()),
        };
        match PLAYER.get(i).map(|(_, _, pick)| *pick) {
            Some(Pick::Emotes) => {
                w.kind = Kind::Mine(Ring::Emotes);
                w.since = None;
                return true;
            }
            // Using a player asks them to trade.
            Some(Pick::Trade) => out.requests.push(UiRequest::Use(id)),
            Some(Pick::Tell) => out.chat_prefill = Some(format!("/t {name}, ")),
            Some(Pick::Examine) => out.requests.push(UiRequest::Examine(id)),
            Some(Pick::Swear) => windows.ask_to_swear(out, id, &name),
            Some(Pick::Invite) => {
                if state.fellowship_view.is_some() {
                    out.requests
                        .push(UiRequest::FellowshipRecruit { target: id });
                } else {
                    // One is made first, and the player asked once it is there.
                    out.requests.push(UiRequest::FellowshipCreate {
                        name: state.name.clone(),
                        share_xp: state.option(PlayerOption::FellowshipShareXP),
                    });
                    self.invite = Some((id, now + 6.0));
                }
            }
            None => {}
        }
        false
    }

    /// Do what a place on one of the player's wheels holds: whether a wheel stays.
    fn does(
        &mut self,
        w: &mut Wheel,
        does: Does,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        out: &mut Outcome,
    ) -> bool {
        match does {
            Does::Nothing => {}
            Does::Send(line) => out.chat.push(line.to_owned()),
            Does::Phrase(line) => {
                let to = if state.fellowship_view.is_some() {
                    "/f"
                } else {
                    "@say"
                };
                out.chat.push(format!("{to} {line}"));
            }
            // Said aloud whatever channel the chat is on, or it would go there as words.
            Does::Pose(pose) => out.chat.push(format!("@say *{pose}*")),
            Does::Tap(action) => out.action_taps.push(action),
            Does::Window(id) => windows.toggle(id, now),
            Does::Act(act) => self.acts.push(act),
            Does::Rebuff => {
                windows.rynthai_request(state, now, Request::ForceRebuff(true), out);
            }
            Does::ShowHotbar => {
                self.hotbar = !self.hotbar;
                self.changed = true;
            }
            Does::Item(id) => {
                if let Some(i) = carried(state).find(|i| i.id == id) {
                    out.requests.extend(use_item(i, state));
                }
            }
            Does::Spell(spell) => {
                // The macro would take the wand out of hand again, and it has no work where the
                // recall leads.
                if windows.rynthsuite && windows.rynthai_view(state, now).run.runs() {
                    windows.rynthai_request(state, now, Request::Run(false), out);
                }
                self.casting = Some(Casting {
                    spell,
                    until: now + 20.0,
                    next: now,
                    wands: 0,
                });
            }
            Does::Open(ring) => {
                w.kind = Kind::Mine(ring);
                w.since = None;
                return true;
            }
        }
        false
    }

    /// Take the next step of a recall: a wand in hand, the magic stance, then the spell.
    fn follow_cast(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        let Some(mut c) = self.casting.filter(|c| now < c.until && state.in_world) else {
            self.casting = None;
            return;
        };
        if now < c.next {
            return;
        }
        c.next = now + 2.0;
        self.casting = Some(c);
        if state.combat_mode == combat_mode::MAGIC {
            out.requests
                .push(UiRequest::CastSpell { spell_id: c.spell });
            self.casting = None;
        } else if state.equipped.iter().any(|i| i.worn & CASTER != 0) {
            out.action_taps.push(super::ACTION_TOGGLE_COMBAT);
        } else if let Some(wand) = weapons(state)
            .into_iter()
            .filter(|i| i.equip_locations & CASTER != 0)
            .nth(c.wands)
        {
            out.requests.extend(use_item(wand, state));
            c.wands += 1;
            self.casting = Some(c);
        } else {
            self.casting = None;
            out.requests.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text: "A recall spell needs a wand you can wield.".into(),
            });
        }
    }

    fn follow_invite(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        let Some((id, until)) = self.invite else {
            return;
        };
        if state.fellowship_view.is_some() {
            out.requests
                .push(UiRequest::FellowshipRecruit { target: id });
            self.invite = None;
        } else if now > until {
            self.invite = None;
        }
    }
}

/// Use an item as a player means it: a weapon goes in hand, a kit or a mana stone is used on the
/// character, and the rest is used.
fn use_item(i: &Item, state: &GameState) -> Option<UiRequest> {
    if i.equip_locations != 0 {
        return (i.worn == 0).then_some(UiRequest::DragDrop {
            item: i.id,
            target: DropTarget::EquipLocation {
                mask: i.equip_locations,
                side: 0,
            },
        });
    }
    Some(match (supply(i), state.player_id) {
        (Some(0 | 2), Some(me)) => UiRequest::UseOn {
            item: i.id,
            target: me,
            equipped: false,
        },
        _ => UiRequest::Use(i.id),
    })
}

/// `image` with what is outside the circle in it cleared, made larger for a smooth edge.
fn rounded(image: &Image) -> Image {
    const UP: u32 = 4;
    let (width, height) = (image.width * UP, image.height * UP);
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // an icon's pixels
    for y in 0..height {
        for x in 0..width {
            let from = ((y / UP * image.width + x / UP) * 4) as usize;
            let (hx, hy) = (width as f32 / 2.0, height as f32 / 2.0);
            let out = math::hypotf(x as f32 + 0.5 - hx, y as f32 + 0.5 - hy);
            let kept = (hx.min(hy) - out).clamp(0.0, 1.0);
            let Some(px) = image.bgra.get(from..from + 4) else {
                bgra.extend([0; 4]);
                continue;
            };
            bgra.extend([px[0], px[1], px[2], (f32::from(px[3]) * kept) as u8]);
        }
    }
    Image {
        width,
        height,
        bgra,
    }
}

/// Draw a choice's picture in `r`: whether it has one.
pub(super) fn picture(p: &mut Painter<'_>, picture: &Picture, r: Rect) -> bool {
    let sprite = match picture {
        Picture::None => None,
        // With no tile under it: the glass is its ground.
        Picture::Item(i) => p.art.ac_item_drag(i).or_else(|| p.art.ac_item(i)),
        Picture::Menu(piece) => p.piece(piece),
        Picture::Icon(icon) => p.art.ac_icon(*icon),
        // Cut round: some have a square ground.
        Picture::Spell(icon, power, bits) => {
            let whole = p
                .art
                .ac_spell(*icon, *power, *bits)
                .or_else(|| p.art.ac_icon(*icon));
            whole.and_then(|s| {
                let key = format!("wheel.spell.{icon}.{power}.{bits}");
                p.art
                    .cached(&key, || p.art.image(s.tex).map(|i| rounded(&i)))
            })
        }
        Picture::Glyph(g) => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a finger's size
            let n = r.w.round().max(8.0) as u32;
            p.art.cached(&format!("wheel.glyph.{g:?}.{n}"), || {
                let mut c = Canvas::new();
                #[allow(clippy::cast_precision_loss)] // a finger's size
                let s = n as f32;
                glyph(&mut c, *g, (0.0, 0.0), (s, s), s * 0.86, 0xFFFF_FFFF);
                Some(rasterise(&c.ops, (0.0, 0.0), n, n))
            })
        }
    };
    let Some(s) = sprite else {
        return false;
    };
    p.sprite(&s, r, 0xFFFF_FFFF);
    true
}

/// `name` on lines of about `wide` letters, two at most, the rest of a longer one left out.
fn two_lines(name: &str, wide: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in name.split(' ') {
        let full = lines.len() == 2;
        match lines.last_mut() {
            Some(l) if full || l.chars().count() + word.chars().count() < wide => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    for l in &mut lines {
        // Still read once drawn a little smaller; beyond that it is cut.
        let most = wide + wide / 3 + 1;
        if l.chars().count() > most {
            *l = l
                .chars()
                .take(most - 1)
                .collect::<String>()
                .trim_end()
                .to_owned()
                + "\u{2026}";
        }
    }
    lines
}

/// How much smaller a line longer than `wide` letters is drawn, rather than past the edge.
fn fits(line: &str, wide: u16) -> f32 {
    #[allow(clippy::cast_precision_loss)] // a name
    let long = line.chars().count() as f32;
    (f32::from(wide) / long.max(f32::from(wide))).max(0.7)
}

/// A name as it stands in a choice: its lines, their size and how far under the middle they start.
struct Laid {
    words: Vec<String>,
    size: f32,
    top: f32,
}

/// `name` on the one, two or three lines that let it be largest inside the glass of a choice `d`
/// across, under its picture where it is `pictured`.
fn laid(p: &mut Painter<'_>, name: &str, d: f32, pictured: bool) -> Laid {
    let all: Vec<&str> = name.split(' ').collect();
    let n = all.len();
    let mut ways: Vec<Vec<String>> = vec![vec![name.to_owned()]];
    for a in 1..n {
        ways.push(vec![all[..a].join(" "), all[a..].join(" ")]);
        for b in a + 1..n {
            ways.push(vec![
                all[..a].join(" "),
                all[a..b].join(" "),
                all[b..].join(" "),
            ]);
        }
    }
    // One too long for any of them is cut.
    let least = d * 0.105;
    let mut best: Option<Laid> = None;
    for (last, words) in ways
        .into_iter()
        .map(|w| (false, w))
        .chain([(true, two_lines(name, 9))])
    {
        if last && best.as_ref().is_some_and(|b| b.size >= least) {
            break;
        }
        let most = d * match (pictured, words.len()) {
            (true, 3) => 0.13,
            (true, 1) => 0.19,
            (true, _) => 0.15,
            _ => 0.17,
        };
        #[allow(clippy::cast_precision_loss)] // three at most
        let tall = words.len() as f32 * most * 1.15;
        let middle = match (pictured, words.len()) {
            (true, 3) => 0.14,
            (true, _) => 0.2,
            _ => 0.0,
        };
        let top = d * middle - tall / 2.0;
        let style = TextStyle::new(Family::Body, most / p.scale, 0xFFFF_FFFF);
        let mut fit = 1.0_f32;
        for (i, line) in words.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // three at most
            let y = top + (i as f32 + 0.5) * most * 1.15;
            // The glass is narrower away from its middle.
            let off = y.abs() + most * 0.3;
            let half = ((d * 0.43).powi(2) - off * off).max(0.0).sqrt();
            fit = fit.min(half * 2.0 / p.measure(&style, line).max(1.0));
        }
        let size = (most * fit).max(if last { least } else { 0.0 });
        if last || best.as_ref().is_none_or(|b| size > b.size + 0.5) {
            // Smaller lines close up about where they stood.
            best = Some(Laid {
                words,
                size,
                top: top + tall * (1.0 - size / most) / 2.0,
            });
        }
    }
    best.unwrap_or(Laid {
        words: Vec::new(),
        size: least,
        top: 0.0,
    })
}

/// What is on a round button `d` across about `at`: its picture, and its name under it.
pub(super) fn face(p: &mut Painter<'_>, at: Point, d: f32, shows: &Picture, name: &str) {
    let lines = laid(p, name, d, *shows != Picture::None);
    let three = lines.words.len() > 2;
    let side = d * if three { 0.36 } else { 0.42 };
    let high = d * if three { 0.45 } else { 0.42 };
    picture(
        p,
        shows,
        Rect::new(at.0 - side / 2.0, at.1 - high, side, side),
    );
    for (i, line) in lines.words.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // three at most
        let y = at.1 + lines.top + i as f32 * lines.size * 1.15;
        words(
            p,
            Rect::new(at.0 - d / 2.0, y, d, lines.size * 1.15),
            lines.size,
            line,
        );
    }
}

/// One of a wheel's choices, `d` across about `at`: its picture, how many there are, and its name.
fn petal(p: &mut Painter<'_>, at: Point, d: f32, (hot, changing): (bool, bool), s: &Shown) {
    let glass = match (hot, s.on) {
        (true, _) => Glass::Hot,
        (_, true) => Glass::On,
        _ => Glass::Plain,
    };
    // The one the finger points at comes up to meet it; all give a little to be changed.
    let d = d * match (hot, changing) {
        (true, _) => 1.1,
        (_, true) => 0.94,
        _ => 1.0,
    };
    orb(p, at, d / 2.0, glass, 1.0);
    let was = p.fade;
    if s.count == Some(0) {
        p.fade *= 0.45;
    }
    face(p, at, d, &s.picture, &s.name);
    if let Some(n) = s.count {
        // On the rim at the upper right, clear of the picture.
        let r = d * 0.17;
        let c = (at.0 + d * 0.36, at.1 - d * 0.36);
        orb(p, c, r, Glass::Plain, 1.0);
        let n = if n > 999 {
            format!("{}k", n / 1000)
        } else {
            n.to_string()
        };
        words(
            p,
            Rect::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0),
            d * 0.15,
            &n,
        );
    }
    p.fade = was;
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: f32 = 1600.0;
    const AT: Point = (1280.0, 800.0);

    fn thing(id: u32, wcid: u32, name: &str, obj_type: u32, stack: u32) -> Item {
        Item {
            id: ObjectId(id),
            wcid,
            name: name.into(),
            stack: Some(stack),
            useability: 0x8,
            decoration: Some(pyreal_client_contract::view::SlotDecoration {
                obj_type,
                stack_size: stack,
                ..Default::default()
            }),
            ..Item::default()
        }
    }

    fn sword(id: u32, name: &str) -> Item {
        Item {
            equip_locations: 0x0010_0000,
            ..thing(id, 7, name, item_type::MELEE_WEAPON, 1)
        }
    }

    #[test]
    fn choices_stand_clear_of_each_other_and_of_the_middle() {
        for n in [PLAYER.len(), PLACES] {
            for i in 0..n {
                let here = place(AT, i, n, H);
                let next = place(AT, (i + 1) % n, n, H);
                assert!(far(here, next) >= CHOICE * H, "{n} choices, {i}");
                assert!(far(here, AT) >= (CHOICE + MIDDLE) * H / 2.0);
            }
        }
    }

    #[test]
    fn a_slide_takes_the_way_it_points_and_a_tap_only_what_it_is_on() {
        // Straight up, far past the ring.
        assert_eq!(choice(AT, (1280.0, 60.0), 8, H, true), Some(0));
        assert_eq!(choice(AT, (1280.0, 60.0), 8, H, false), None);
        assert_eq!(choice(AT, (1300.0, 810.0), 8, H, true), None, "the middle");
        for i in 0..8 {
            assert_eq!(choice(AT, place(AT, i, 8, H), 8, H, false), Some(i));
        }
    }

    #[test]
    fn everything_offered_has_a_place_on_the_screen_big_enough_for_a_finger() {
        let screen = (2560.0, 1600.0);
        for n in [1, EMOTES.len() + 1, ACTIONS.len() + 1, MOST] {
            for i in 0..n {
                let r = grid(i, n, screen);
                assert!(r.x >= 0.0 && r.right() <= screen.0, "{i} of {n}");
                assert!(r.y >= page(0, screen).bottom() && r.bottom() <= screen.1);
                assert!(r.h >= 110.0, "a finger's size: {}", r.h);
            }
        }
        assert!(ACTIONS.len() < MOST);
    }

    #[test]
    fn every_wheels_first_choices_are_real_and_none_is_listed_twice() {
        for (i, (word, name, picture, _)) in ACTIONS.iter().enumerate() {
            let at = ACTIONS.iter().position(|(w, ..)| w == word);
            assert_eq!(at, Some(i), "{word} is listed twice");
            assert!(!name.is_empty() && !word.contains([',', '=', ':']));
            // No picture means two things.
            let twice = ACTIONS[..i].iter().any(|(_, _, p, _)| p == picture);
            assert!(*picture == Picture::None || !twice, "{word}'s picture");
        }
        assert!(PHRASES.iter().all(|w| !w.contains(',')));
        for (i, ring) in Ring::ALL.into_iter().enumerate() {
            assert_eq!(ring as usize, i);
            for word in ring.first().1 {
                assert!(known(word), "{word}");
                if let Some(pose) = word.strip_prefix("emote:") {
                    assert!(EMOTES.iter().any(|(_, p)| *p == pose), "{pose}");
                }
                if let Some(line) = word.strip_prefix("chat:") {
                    assert!(PHRASES.contains(&line), "{line}");
                }
            }
        }
    }

    #[test]
    fn a_changed_wheel_is_kept_and_an_unknown_word_leaves_its_place_as_it_was() {
        let dir = std::env::temp_dir().join(format!("pyreal-rings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(dir.join(RINGS_FILE), "main=pack,from-later,heal").expect("a file");
        std::fs::write(dir.join(OLD_EMOTES), "ymca\nspit").expect("a file");
        let mut w = Wheels::default();
        // A character with none of their own has those kept for all before.
        w.load_for(Some(&dir), "a.world:9000", "Ann");
        assert_eq!(
            w.ring(Ring::Main)[..4],
            ["pack", "ring-weapons", "heal", "ring-chat"]
        );
        assert_eq!(
            w.ring(Ring::Emotes)[..3],
            ["emote:ymca", "emote:spit", "emote:shoo"]
        );
        w.put(
            Ring::Supplies,
            2,
            word_of(&thing(1, 55, "Kit, the Best", item_type::FOOD, 3)),
        );
        w.hotbar = true;
        w.save(Some(&dir));
        let mut again = Wheels::default();
        again.load_for(Some(&dir), "a.world:9000", "Ann");
        assert_eq!(again.rings, w.rings);
        assert_eq!(again.ring(Ring::Supplies)[2], "item:55:Kit  the Best");
        assert!(again.hotbar && !again.bar_away);
        // Another character's are their own.
        again.load_for(Some(&dir), "a.world:9000", "Bob");
        assert_ne!(again.rings, w.rings);
        assert!(!again.hotbar);
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_wheel_fills_itself_with_what_is_carried_and_leaves_out_what_was_put_there() {
        let state = GameState {
            pack: vec![
                thing(1, 10, "Stew", item_type::FOOD, 5),
                thing(2, 10, "Stew", item_type::FOOD, 7),
                thing(3, 11, "Ale", item_type::FOOD, 1),
                thing(4, 12, "Letter", item_type::WRITABLE, 1),
                sword(5, "Frost Sword"),
                sword(6, "Acid Sword"),
            ],
            ..GameState::default()
        };
        let mut words = Ring::Supplies.first().1.map(str::to_owned);
        let names = |ring, words: &[String; PLACES]| -> Vec<String> {
            shown(ring, words, &state)
                .into_iter()
                .flatten()
                .map(|s| s.name)
                .collect()
        };
        assert_eq!(names(Ring::Supplies, &words), ["Ale", "Stew"]);
        assert_eq!(
            shown(Ring::Supplies, &words, &state)[1]
                .as_ref()
                .unwrap()
                .count,
            Some(12)
        );
        words[3] = "item:11:Ale".into();
        assert_eq!(names(Ring::Supplies, &words), ["Stew", "Ale"]);
        // Two alike in kind are two weapons.
        let words = Ring::Weapons.first().1.map(str::to_owned);
        assert_eq!(names(Ring::Weapons, &words), ["Acid Sword", "Frost Sword"]);
    }

    #[test]
    fn what_has_run_out_keeps_its_place_and_does_nothing() {
        let s = Shown::of("item:11:Ale", &GameState::default()).expect("shown");
        assert_eq!(
            (s.name.as_str(), s.count, s.does),
            ("Ale", Some(0), Does::Nothing)
        );
    }

    #[test]
    fn a_recall_waits_for_the_magic_stance_and_is_cast_once() {
        let mut w = Wheels {
            casting: Some(Casting {
                spell: 48,
                until: 20.0,
                next: 0.0,
                wands: 0,
            }),
            ..Wheels::default()
        };
        let wand = Item {
            equip_locations: CASTER,
            ..thing(9, 9, "Wand", item_type::CASTER, 1)
        };
        let mut state = GameState {
            in_world: true,
            pack: vec![wand.clone()],
            combat_mode: 1,
            ..GameState::default()
        };
        let mut out = Outcome::default();
        w.follow_cast(&state, 0.0, &mut out);
        assert!(matches!(
            &out.requests[..],
            [UiRequest::DragDrop {
                item: ObjectId(9),
                ..
            }]
        ));
        w.follow_cast(&state, 1.0, &mut out);
        assert_eq!(out.requests.len(), 1, "not asked again at once");
        state.pack.clear();
        state.equipped = vec![Item {
            worn: CASTER,
            ..wand
        }];
        w.follow_cast(&state, 2.1, &mut out);
        assert_eq!(out.action_taps, [super::super::ACTION_TOGGLE_COMBAT]);
        state.combat_mode = combat_mode::MAGIC;
        w.follow_cast(&state, 4.2, &mut out);
        w.follow_cast(&state, 9.0, &mut out);
        let casts = out
            .requests
            .iter()
            .filter(|r| matches!(r, UiRequest::CastSpell { spell_id: 48 }));
        assert_eq!(casts.count(), 1);
    }

    #[test]
    fn a_wand_that_will_not_go_in_hand_is_followed_by_the_next_and_then_given_up() {
        let mut w = Wheels {
            casting: Some(Casting {
                spell: 48,
                until: 20.0,
                next: 0.0,
                wands: 0,
            }),
            ..Wheels::default()
        };
        let wand = |id, name| Item {
            equip_locations: CASTER,
            ..thing(id, id, name, item_type::CASTER, 1)
        };
        let state = GameState {
            in_world: true,
            pack: vec![wand(1, "A Wand"), wand(2, "B Wand")],
            combat_mode: 1,
            ..GameState::default()
        };
        let mut out = Outcome::default();
        for t in 0..5 {
            w.follow_cast(&state, f64::from(t) * 2.1, &mut out);
        }
        let tried: Vec<u32> = out
            .requests
            .iter()
            .filter_map(|r| match r {
                UiRequest::DragDrop { item, .. } => Some(item.0),
                _ => None,
            })
            .collect();
        assert_eq!(tried, [1, 2]);
        assert!(w.casting.is_none());
        assert!(matches!(
            out.requests.last(),
            Some(UiRequest::DisplayChatText { .. })
        ));
    }
}
