//! The windows the HUD opens:
//!
//! * **Character**: the figure, wearing what is worn, between the equipment slots, and beside
//!   them the attributes, vitals and skills;
//! * **Inventory**: the pack column (the main pack, the side packs and foci), and the open
//!   pack's grid;
//! * **Spellbook**: the spells by school, the spell components, and Create Spell;
//! * **Social** and **Allegiance** (the allegiance window);
//! * **Map**, **Settings** and **HUD Layout**;
//! * **Admin**, for an administrator alone.

use crate::art::AcArt as _;
use pyreal_client_contract::UiRequest;

use crate::art::{Family, Sprite};
use crate::draw::{Rect, WHITE};
use crate::ui::game::{GameState, Item};
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx, WindowState};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::surface;
use crate::ui::Outcome;
use pyreal_client_contract::view::ItemRunKind;

mod active_gear;
pub mod admin;
mod art_packs;
mod augments;
pub mod automation;
pub mod away_report;
pub mod bug_report;
pub mod camp;
pub mod cast_warning;
pub mod chest;
pub mod command_buttons;
pub(crate) mod commerce;
pub mod component_watch;
pub mod crafting;
pub mod day_night;
pub mod dirty_fighting;
pub mod dreamweave;
pub mod dungeon_atlas;
pub mod dungeon_window;
mod enlighten;
pub mod equipment_sets;
mod examine;
pub mod exploration_tab;
pub mod fellowship_tools;
pub mod file_exchange;
pub mod find_feature;
pub mod gear_mods;
pub mod global_inventory;
pub mod group;
pub(crate) mod hotkey_actions;
pub mod info;
pub mod item_counts;
pub mod item_keys;
pub mod item_rules;
pub mod item_tip;
mod items;
pub mod shop;
mod shop_bag;
pub mod timed_commands;
pub mod trade_shop;
pub mod translate;
pub use items::loot_all_request;
pub mod dailies;
mod journal;
pub use journal::{timer_rows, timer_rows_with, JournalTab, TimerAction, TimerRow};
pub use reading::{
    component_columns, component_filter_rect, component_list_rect, ComponentColumns,
};
pub use spells::{
    level_icon_power, spell_all_filter_rect, spell_filter_rects, spell_level_row, spell_list_rect,
};
pub mod loot_editor;
pub mod lua_window;
pub mod map;
pub mod map_pins;
mod map_spawns;
pub mod map_teleport;
pub mod marks;
pub mod meta_face;
pub mod monster_rules;
pub mod monsters_tab;
mod navigate;
pub mod navigation;
mod notebook;
pub mod options;
pub mod pack_filter;
pub mod pack_names;
pub mod pack_search;
pub mod pad_items;
pub mod places;
pub mod popout;
pub mod ra_windows;
mod reading;
mod reading_pane;
pub mod recap;
pub mod rynth_bar;
pub mod rynth_oracle;
pub mod rynth_settings;
pub mod rynth_sort;
pub mod rynth_vision;
pub mod rynthai;
pub mod salvage_multiple;
pub mod scribe;
mod sense;
pub mod servers;
mod social;
pub mod spell_filters;
pub use social::ALLEGIANCE_REFRESH_SECONDS;
pub mod sizes;
pub mod sort;
mod spells;
mod split;
mod stats;
mod taker_links;
pub mod tidy;
pub mod titles;
pub mod tracker;
pub mod world;
pub mod xp_tracker;

/// The windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WindowId {
    Character,
    Inventory,
    Actions,
    Social,
    Allegiance,
    Map,
    Options,
    Layout,
    Examine,
    Loot,
    Vendor,
    Trade,
    Journal,
    Book,
    Salvage,
    /// Buying a dwelling and paying its maintenance, at its deed.
    Maintenance,
    /// The player's own house.
    House,
    /// Chess.
    GameCenter,
    /// The barber.
    Barber,
    /// A spell's details, identified by a right-click.
    SpellInfo,
    /// The vitae penalty, from its lamp.
    Vitae,
    /// The load carried, from its lamp.
    Burden,
    /// An administrator's commands.
    Admin,
    /// Report a Bug.
    BugReport,
    /// Loot sorting's rules.
    LootSorting,
    /// The inventory's filter by attributes.
    FilterItems,
    /// The enlightenment planner.
    Enlightenment,
    /// What a run of Keep Hunting While I Am Away did.
    AwayReport,
    /// Another player's Shop, as their Pyreal lists it.
    PlayerShop,
    /// RynthAi's dashboard, over the run controller.
    RynthAi,
    /// RynthAi's Monsters panel, over Auto-Combat's monster rules.
    Monsters,
    /// RynthAi's Navigation tab, over the route Hunting a route follows.
    Navigation,
    /// RynthAi's Items panel: the weapons and consumables automation uses.
    Items,
    /// RynthAi's Loot Editor, over Auto-Loot's loot profiles.
    LootEditor,
    /// RynthAi's Settings, with a row for everything it has: ported rows work, the rest say they
    /// are not ported yet.
    RynthSettings,
    /// Level VIII scroll crafting: kept for its number, it opens the Spellbook's Research tab.
    Scribe,
    /// RynthAi's dungeon map and its route editor.
    DungeonMap,
    /// Buttons that each send a chat line, in RynthSuite's look.
    CommandButtons,
    /// The DreamWeave window, only on DreamWeave, whether RynthSuite is on or not.
    DreamWeave,
    /// The window of another custom server, only on that server ([`servers`]).
    Server,
    /// RynthSuite's Meta panel: the meta chosen, its switch, and its rules by state.
    Meta,
    /// RynthSuite's Edit Meta Rule window: the Meta panel's rule editor on its own.
    MetaRule,
    /// RynthSuite's Timed Commands: chat commands said every so many seconds.
    TimedCommands,
    /// RynthSuite's Active Gear: the worn items' magic, mana and time left.
    ActiveGear,
    /// RynthSuite's Dirty Fighting: the rotation of attack heights and how it stands.
    DirtyFighting,
    /// RynthSuite's Camp: this dungeon's spots, and how far Camp fights and loots.
    Camp,
    /// RynthSuite's Crafting window: Auto-confirm crafting and Make Kits.
    Crafting,
    /// RynthSuite's Find a Feature: a search of the features and where each lives.
    FindFeature,
    /// RynthSuite's Global Inventory: every character's items in one search.
    GlobalInventory,
    /// RynthSuite's Chat Translate: chat translated through the player's own service.
    Translate,
    /// RynthSuite's Trade Shop: the player's own shop run from tells.
    TradeShop,
    /// RynthSuite's RynthSort: the packs kept tidy by rules.
    RynthSort,
    /// RynthSuite's RynthVision: ground overlays, light, markers and gains.
    RynthVision,
    /// RynthSuite's RynthOracle: the quest list, the wiki's guide and the character.
    RynthOracle,
    /// RynthOracle's small window of the quests tracked.
    QuestTimers,
    /// RynthOracle's small window of the target's Void spells.
    VoidTimers,
    /// RynthSuite's Dungeon Atlas: the map of any dungeon, looked up by name.
    DungeonAtlas,
    /// The luminance auras and augmentations the character has.
    Augmentations,
    /// RynthLua's window: the scripts, their editor and their consoles.
    Lua,
    /// A plugin's window, by its number in the plugins' seat
    /// ([`crate::ui::plugins::PluginSeat::number_of`]).
    Plugin(u32),
}

impl WindowId {
    pub const ALL: [Self; 59] = [
        Self::Character,
        Self::Inventory,
        Self::Actions,
        Self::Social,
        Self::Allegiance,
        Self::Map,
        Self::Options,
        Self::Layout,
        Self::Examine,
        Self::Loot,
        Self::Vendor,
        Self::Trade,
        Self::Journal,
        Self::Book,
        Self::Salvage,
        Self::Maintenance,
        Self::House,
        Self::GameCenter,
        Self::Barber,
        Self::SpellInfo,
        Self::Vitae,
        Self::Burden,
        Self::Admin,
        Self::BugReport,
        Self::Enlightenment,
        Self::LootSorting,
        Self::FilterItems,
        Self::AwayReport,
        Self::PlayerShop,
        Self::RynthAi,
        Self::Monsters,
        Self::Navigation,
        Self::Items,
        Self::LootEditor,
        Self::RynthSettings,
        Self::Scribe,
        Self::DungeonMap,
        Self::CommandButtons,
        Self::DreamWeave,
        // Last, so the pop-out windows kept by number keep theirs.
        Self::Meta,
        Self::MetaRule,
        Self::TimedCommands,
        Self::Crafting,
        Self::FindFeature,
        Self::GlobalInventory,
        Self::Translate,
        Self::TradeShop,
        Self::Augmentations,
        Self::Lua,
        Self::Server,
        Self::RynthSort,
        Self::ActiveGear,
        Self::DirtyFighting,
        Self::Camp,
        Self::RynthOracle,
        Self::QuestTimers,
        Self::VoidTimers,
        Self::RynthVision,
        Self::DungeonAtlas,
    ];

    /// RynthSuite's windows, which the Enable RynthSuite switch shows and hides.
    #[must_use]
    pub const fn is_rynthsuite(self) -> bool {
        matches!(
            self,
            Self::RynthAi
                | Self::Monsters
                | Self::Navigation
                | Self::Items
                | Self::LootEditor
                | Self::RynthSettings
                | Self::DungeonMap
                | Self::DungeonAtlas
                | Self::CommandButtons
                | Self::Meta
                | Self::MetaRule
                | Self::TimedCommands
                | Self::ActiveGear
                | Self::DirtyFighting
                | Self::Camp
                | Self::Crafting
                | Self::FindFeature
                | Self::GlobalInventory
                | Self::Translate
                | Self::TradeShop
                | Self::RynthSort
                | Self::RynthOracle
                | Self::QuestTimers
                | Self::VoidTimers
                | Self::RynthVision
        )
    }

    /// The name `--horizon-open` uses.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "character" => Self::Character,
            "inventory" => Self::Inventory,
            "actions" | "spells" => Self::Actions,
            "social" => Self::Social,
            "allegiance" | "fc" => Self::Allegiance,
            "map" => Self::Map,
            "options" | "config" => Self::Options,
            "layout" | "hud" => Self::Layout,
            "examine" => Self::Examine,
            "journal" | "duty" => Self::Journal,
            "house" => Self::House,
            "chess" | "game-center" => Self::GameCenter,
            "admin" => Self::Admin,
            "bug-report" | "report-a-bug" => Self::BugReport,
            "enlightenment" => Self::Enlightenment,
            "augmentations" => Self::Augmentations,
            "rynthai" | "rynth" => Self::RynthAi,
            "monsters" | "monster-rules" => Self::Monsters,
            "navigation" | "nav" | "routes" => Self::Navigation,
            "dungeon-map" | "dungeonmap" => Self::DungeonMap,
            "dungeon-atlas" | "atlas" => Self::DungeonAtlas,
            "items" | "item-rules" => Self::Items,
            "loot-editor" | "loot-rules" => Self::LootEditor,
            "rynth-settings" | "rynthai-settings" | "advanced-settings" => Self::RynthSettings,
            "away-report" | "while-you-were-away" => Self::AwayReport,
            "player-shop" => Self::PlayerShop,
            "loot-sorting" => Self::LootSorting,
            "scribe" | "scrolls" => Self::Scribe,
            "filter-items" | "filter" => Self::FilterItems,
            "command-buttons" | "buttons" => Self::CommandButtons,
            "meta" | "metas" => Self::Meta,
            "meta-rule" => Self::MetaRule,
            "lua" => Self::Lua,
            "timed-commands" | "timed" => Self::TimedCommands,
            "active-gear" | "gear" => Self::ActiveGear,
            "dirty-fighting" => Self::DirtyFighting,
            "camp" => Self::Camp,
            "crafting" | "kits" => Self::Crafting,
            "find-feature" | "find" => Self::FindFeature,
            "global-inventory" | "ginv" => Self::GlobalInventory,
            "translate" => Self::Translate,
            "trade-shop" | "tradeshop" => Self::TradeShop,
            "rynth-sort" | "rynthsort" => Self::RynthSort,
            "rynth-vision" | "vision" => Self::RynthVision,
            "rynth-oracle" | "rynthoracle" | "oracle" => Self::RynthOracle,
            "quest-timers" => Self::QuestTimers,
            "void-timers" => Self::VoidTimers,
            "dreamweave" => Self::DreamWeave,
            "server" => Self::Server,
            _ => return None,
        })
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Character => "Character",
            Self::Inventory => "Inventory",
            Self::Actions => "Spellbook",
            Self::Social => "Social",
            Self::Allegiance => "Allegiance",
            Self::Map => "Map",
            Self::Options => "Settings",
            Self::Layout => "HUD Layout",
            Self::Examine => "Examine",
            Self::Loot => "Loot",
            Self::Vendor => "Shop",
            Self::Trade => "Trade",
            Self::Journal => "Journal",
            Self::Book => "Book",
            Self::Salvage => "Salvage",
            Self::Maintenance => "Housing",
            Self::House => "House",
            Self::GameCenter => "Game Center",
            Self::Barber => "Barber",
            Self::SpellInfo => "Spell",
            Self::Vitae => "Vitae",
            Self::Burden => "Burden",
            Self::Admin => "Admin",
            Self::BugReport => "Report a Bug",
            Self::Enlightenment => "Enlightenment",
            Self::Augmentations => "Augmentations",
            Self::AwayReport => "While You Were Away",
            Self::PlayerShop => "Player Shop",
            Self::RynthAi => "RynthAi",
            Self::LootSorting => "Loot Sorting",
            Self::FilterItems => "Filter Items",
            Self::Monsters => "Monsters",
            Self::Navigation => "Navigation",
            Self::DungeonMap => "Dungeon Map",
            Self::DungeonAtlas => "Dungeon Atlas",
            Self::Items => "Items",
            Self::LootEditor => "Loot Editor",
            Self::RynthSettings => "RynthSuite Settings",
            Self::Scribe => "Level VIII Scrolls",
            Self::CommandButtons => "Command Buttons",
            Self::Meta => "Meta",
            Self::MetaRule => "Edit Meta Rule",
            Self::Lua => "Lua",
            Self::TimedCommands => "Timed Commands",
            Self::ActiveGear => "Active Gear",
            Self::DirtyFighting => "Dirty Fighting",
            Self::Camp => "Camp",
            Self::Crafting => "Crafting",
            Self::FindFeature => "Find a Feature",
            Self::GlobalInventory => "Global Inventory",
            Self::Translate => "Chat Translate",
            Self::TradeShop => "Trade Shop",
            Self::RynthSort => "RynthSort",
            Self::RynthVision => "RynthVision",
            Self::RynthOracle => "RynthOracle",
            Self::QuestTimers => "Quest Timers",
            Self::VoidTimers => "Void",
            Self::DreamWeave => "DreamWeave",
            // Its bar carries the server's name ([`Windows::window_title`]).
            Self::Server => "Server",
            Self::Plugin(_) => "Plugin",
        }
    }

    /// The window's size in layout units, and where it opens. Its height is the room its title
    /// bar keeps ([`kit::BODY_TOP`]) over the rest of it: its contents and its bottom frame,
    /// which keep their size whatever the title bar's.
    pub fn geometry(self) -> ((f32, f32), (f32, f32)) {
        let ((w, below), at) = match self {
            // Wide enough for its five tabs' names.
            Self::Character => ((850.0, 594.0), (240.0, 150.0)),
            // Tall enough for the main pack and eight side packs: [`MOST_SIDE_PACKS`].
            Self::Inventory => ((540.0, 542.0), (1080.0, 220.0)),
            // Wide enough for the Research tab's list beside the chosen spell's steps.
            Self::Actions => ((855.0, 554.0), (420.0, 120.0)),
            Self::Social => ((600.0, 454.0), (560.0, 200.0)),
            Self::Allegiance => ((520.0, 474.0), (640.0, 160.0)),
            Self::Map => ((562.0, 594.0), (680.0, 120.0)),
            // Wide enough for its seven tabs' names.
            // Tall enough to show the Markers row and every Marker Visibility box together.
            Self::Options => ((840.0, 566.0), (560.0, 180.0)),
            Self::Layout => ((420.0, 254.0), (760.0, 300.0)),
            Self::Examine => ((440.0, 514.0), (1180.0, 160.0)),
            Self::Loot => ((440.0, 374.0), (560.0, 260.0)),
            Self::Vendor => ((820.0, 574.0), (240.0, 140.0)),
            Self::Trade => ((640.0, 434.0), (480.0, 200.0)),
            // As large as the Character window: wide enough for its seven tabs' names.
            Self::Journal => ((850.0, 594.0), (480.0, 140.0)),
            Self::Book => ((520.0, 554.0), (700.0, 120.0)),
            Self::Salvage => ((380.0, 294.0), (740.0, 260.0)),
            Self::Maintenance => ((480.0, 254.0), (700.0, 260.0)),
            Self::House => ((460.0, 374.0), (640.0, 180.0)),
            Self::GameCenter => ((420.0, 454.0), (720.0, 140.0)),
            Self::Barber => ((420.0, 374.0), (300.0, 160.0)),
            Self::SpellInfo => ((400.0, 394.0), (1040.0, 180.0)),
            Self::Vitae => ((420.0, 434.0), (1240.0, 120.0)),
            Self::Burden => ((420.0, 334.0), (1240.0, 120.0)),
            Self::Admin => ((880.0, 654.0), (300.0, 100.0)),
            Self::BugReport => ((600.0, 494.0), (420.0, 130.0)),
            Self::Enlightenment => ((520.0, 520.0), (660.0, 120.0)),
            // Tall enough for the auras without a scrollbar.
            Self::Augmentations => ((600.0, 440.0), (640.0, 140.0)),
            Self::AwayReport => ((600.0, 580.0), (20.0, 150.0)),
            Self::PlayerShop => ((520.0, 420.0), (300.0, 160.0)),
            // Sized by its panel and drawers: [`Windows::geometry_of`].
            // Room on its left for the widest drawer to slide out.
            Self::RynthAi => ((340.0, 230.0), (340.0, 120.0)),
            // Wide enough for the table's thirteen columns, as RynthAi's Damage panel.
            Self::Monsters => ((1100.0, 540.0), (350.0, 150.0)),
            // Wide enough for the add bar's tiles in a row, tall enough for a dozen steps.
            Self::Navigation => ((700.0, 520.0), (380.0, 90.0)),
            Self::DungeonMap => ((620.0, 640.0), (40.0, 120.0)),
            // The list of dungeons beside a map as wide as it is tall, clear of the dashboard.
            Self::DungeonAtlas => ((860.0, 680.0), (700.0, 90.0)),
            // A row's name, its arrows, its element and its switches at the RynthAi panel's size.
            Self::Items => ((600.0, 740.0), (700.0, 60.0)),
            // Wide enough for a rule's requirements in words beside its name and action.
            Self::LootEditor => ((1000.0, 640.0), (300.0, 120.0)),
            // RynthAi's sidebar of fourteen tabs and, beside it, rows with room for a badge.
            Self::RynthSettings => ((900.0, 700.0), (330.0, 70.0)),
            Self::LootSorting => ((520.0, 360.0), (550.0, 220.0)),
            // Room for its four pages' buttons and a dozen scrolls.
            Self::Scribe => ((560.0, 620.0), (420.0, 90.0)),
            // Opened from the inventory, it first stands beside it: [`Windows::filter_button`].
            Self::FilterItems => ((480.0, 300.0), (592.0, 220.0)),
            // A few rows of buttons, or their edit rows; at the RynthAi panel's size.
            Self::CommandButtons => ((520.0, 300.0), (560.0, 220.0)),
            // A few rows of commands, at the RynthAi panel's size.
            Self::TimedCommands => ((640.0, 300.0), (540.0, 240.0)),
            // RynthAi's own size for it: the summary and a dozen worn items.
            Self::ActiveGear => ((640.0, 320.0), (560.0, 280.0)),
            // RynthAi's own width for it, and room for all it says.
            Self::DirtyFighting => ((420.0, 390.0), (600.0, 260.0)),
            // RynthAi's own width for it, and room for half a dozen spots.
            Self::Camp => ((500.0, 440.0), (560.0, 220.0)),
            // Auto-confirm, the kits table and Make kits when low, or the tinkering calculator's
            // longest bench, at the RynthAi panel's size.
            Self::Crafting => ((640.0, 470.0), (520.0, 260.0)),
            // RynthAi's own size for it: the box, the count and a few results.
            Self::FindFeature => ((560.0, 460.0), (560.0, 160.0)),
            // RynthInventory's own size: the search, its switches and a page of results.
            Self::GlobalInventory => ((620.0, 520.0), (480.0, 300.0)),
            // RynthAi's own size for it: the languages, the tabs and a few lines of the log.
            Self::Translate => ((520.0, 420.0), (440.0, 280.0)),
            // RynthAi's own size for it: the sale, the listings, payment and adverts.
            Self::TradeShop => ((600.0, 560.0), (560.0, 320.0)),
            // The main pack, two side packs abreast and the plan beside them.
            Self::RynthSort => ((980.0, 640.0), (380.0, 120.0)),
            Self::RynthVision => ((380.0, 460.0), (420.0, 200.0)),
            // RynthOracle's own sizes for its three.
            Self::RynthOracle => ((700.0, 600.0), (420.0, 120.0)),
            Self::QuestTimers => ((310.0, 220.0), (60.0, 300.0)),
            Self::VoidTimers => ((220.0, 150.0), (60.0, 540.0)),
            // RynthSuite's Meta panel's size: the file bar, and room for a condition and its action.
            Self::Meta => ((560.0, 560.0), (600.0, 120.0)),
            // RynthSuite's Edit Meta Rule window's size, beside the Meta panel.
            Self::MetaRule => ((480.0, 420.0), (640.0, 180.0)),
            // RynthCore's Lua window's size.
            Self::Lua => ((420.0, 560.0), (620.0, 140.0)),
            // The card's commands with their words beside them, and room for its nine tabs.
            Self::DreamWeave | Self::Server => ((900.0, 620.0), (500.0, 110.0)),
            // Sized by its nodes and placed in turn: [`Windows::geometry_of`].
            Self::Plugin(n) => {
                #[allow(clippy::cast_precision_loss)]
                let step = (n % 8) as f32 * 32.0;
                ((400.0, 254.0), (320.0 + step, 200.0 + step))
            }
        };
        ((w, kit::BODY_TOP + below), at)
    }
}

/// The inventory's search box.
const PACK_SEARCH_FIELD: u32 = 110;

/// The wash over an item or pack the inventory's search does not match, and the mark on a pack
/// that holds a match.
const SEARCH_DIM: u32 = 0xC010_0C08;
const SEARCH_MATCH: u32 = 0xFFF0_C860;

/// The most side packs a character carries: seven, and an eighth with the Shadow of the Seventh
/// Mule. The pack column shows them all and the main pack without scrolling.
pub const MOST_SIDE_PACKS: usize = 8;

/// The slots of a character's main pack.
const MAIN_PACK_SLOTS: usize = 102;

/// The room the inventory keeps under its grid, in layout units: the stack splitter, the count
/// and the burden gauge.
const FOOT_ROOM: f32 = 76.0;

/// A burden as the game words it: its share of what the character can carry, in percent.
#[must_use]
pub fn burden_percent(burden: f32) -> String {
    format!(
        "{}%",
        pyreal_primitives::num::to_i32((burden * 100.0).round())
    )
}

/// The burden as the Profile tab says it: what is carried, what can be, and the share in percent.
fn burden_words(state: &GameState) -> Option<String> {
    use pyreal_presentation::character::num;
    let share = state.burden.map(burden_percent);
    let Some(c) = &state.character_info else {
        return share;
    };
    let carried = format!("{} / {}", num(c.encumbrance), num(c.capacity));
    Some(share.map_or(carried.clone(), |s| format!("{carried} ({s})")))
}

/// The colour a burden over what can be carried is shown in.
pub const OVER_BURDEN: crate::draw::Argb = 0xFFFF_9040;

/// The equipment slots of the character window, each one location of the game's paper doll
/// (its own bits, so a shirt and chest armour are two slots), with its name. Over the head: the
/// trinket, the head and the cloak.
const TOP_SLOTS: [(&str, u32); 3] = {
    use pyreal_rules::slots::loc;
    [
        ("Trinket", loc::TRINKET_ONE),
        ("Head", loc::HEAD_WEAR),
        ("Cloak", loc::CLOAK),
    ]
};
/// Down the figure's left, the armour from the shoulders down: the arms and hands, then the
/// abdomen, legs and feet.
const LEFT_SLOTS: [(&str, u32); 8] = {
    use pyreal_rules::slots::loc;
    [
        ("Chest Armor", loc::CHEST_ARMOR),
        ("Upper Arm Armor", loc::UPPER_ARM_ARMOR),
        ("Lower Arm Armor", loc::LOWER_ARM_ARMOR),
        ("Hands", loc::HAND_WEAR),
        ("Abdomen Armor", loc::ABDOMEN_ARMOR),
        ("Upper Leg Armor", loc::UPPER_LEG_ARMOR),
        ("Lower Leg Armor", loc::LOWER_LEG_ARMOR),
        ("Feet", loc::FOOT_WEAR),
    ]
};
/// Down the figure's right: the necklace and the clothes, a row's space, then the bracelets and
/// the rings, left above right.
const RIGHT_SLOTS: [Option<(&str, u32)>; 8] = {
    use pyreal_rules::slots::loc;
    [
        Some(("Necklace", loc::NECK_WEAR)),
        Some(("Shirt", loc::CHEST_WEAR)),
        Some(("Trousers", loc::UPPER_LEG_WEAR)),
        None,
        Some(("Bracelet (L)", loc::WRIST_WEAR_LEFT)),
        Some(("Bracelet (R)", loc::WRIST_WEAR_RIGHT)),
        Some(("Ring (L)", loc::FINGER_WEAR_LEFT)),
        Some(("Ring (R)", loc::FINGER_WEAR_RIGHT)),
    ]
};
/// The placeholder an empty slot of `mask` shows, and its tint: each sigil in its own colour.
fn placeholder(mask: u32) -> Option<(&'static str, u32)> {
    use pyreal_rules::slots::loc;
    let plain = WHITE;
    Some(match mask {
        loc::HEAD_WEAR => ("head", plain),
        loc::CHEST_ARMOR => ("chest", plain),
        loc::UPPER_ARM_ARMOR => ("upper-arm", plain),
        loc::LOWER_ARM_ARMOR => ("lower-arm", plain),
        loc::HAND_WEAR => ("hands", plain),
        loc::ABDOMEN_ARMOR => ("abdomen", plain),
        loc::UPPER_LEG_ARMOR => ("upper-leg", plain),
        loc::LOWER_LEG_ARMOR => ("lower-leg", plain),
        loc::FOOT_WEAR => ("feet", plain),
        loc::CHEST_WEAR => ("shirt", plain),
        loc::UPPER_LEG_WEAR => ("trousers", plain),
        loc::NECK_WEAR => ("necklace", plain),
        loc::WRIST_WEAR_LEFT | loc::WRIST_WEAR_RIGHT => ("bracelet", plain),
        loc::FINGER_WEAR_LEFT | loc::FINGER_WEAR_RIGHT => ("ring", plain),
        loc::TRINKET_ONE => ("trinket", plain),
        loc::CLOAK => ("cloak", plain),
        loc::SIGIL_ONE => ("sigil", 0xFF8C_B8FF),
        loc::SIGIL_TWO => ("sigil", 0xFFFF_E080),
        loc::SIGIL_THREE => ("sigil", 0xFFFF_8C80),
        loc::WEAPON_READY_SLOT => ("weapon", plain),
        loc::SHIELD => ("shield", plain),
        loc::MISSILE_AMMO => ("ammo", plain),
        _ => return None,
    })
}

/// The drop a character window slot of `mask` takes for an item that goes in `places`: the slot
/// itself, on its own side, for jewellery, sigils and what is held when the item goes there. A
/// shield's slot also takes a weapon for the other hand. Anything else falls to the figure, which
/// wears clothing and armour where they go and refuses the rest.
#[must_use]
pub fn slot_drop(mask: u32, places: u32) -> Option<pyreal_client_contract::view::DropTarget> {
    use pyreal_rules::slots::{loc, PAPERDOLL_REGIONS};
    let takes = if mask == loc::SHIELD {
        loc::SHIELD | loc::MELEE_WEAPON
    } else {
        mask
    };
    if mask & loc::WEARABLE != 0 || places & takes == 0 {
        return None;
    }
    let side = PAPERDOLL_REGIONS
        .iter()
        .find(|(_, m, _)| *m == mask)
        .map_or(0, |(_, _, s)| *s as u32);
    Some(pyreal_client_contract::view::DropTarget::EquipLocation { mask, side })
}

/// The slots the inventory draws for a pack: its capacity, and everything in one holding more. A
/// pack that says no number, or no limit, is filled out to whole rows of `cols`.
fn pack_slots(capacity: Option<u32>, items: usize, cols: usize) -> usize {
    capacity.map_or(items.div_ceil(cols).max(1) * cols, |c| {
        (c as usize).max(items)
    })
}

/// The space between the Character window's figure and its slots and the sheet beside them.
const DOLL_GAP: f32 = 12.0;

/// What is held, in a row of its own at the foot.
const HELD_SLOTS: [(&str, u32); 3] = {
    use pyreal_rules::slots::loc;
    [
        ("Weapon", loc::WEAPON_READY_SLOT),
        ("Shield", loc::SHIELD),
        ("Ammunition", loc::MISSILE_AMMO),
    ]
};
const SIGIL_SLOTS: [(&str, u32); 3] = {
    use pyreal_rules::slots::loc;
    [
        ("Sigil (Blue)", loc::SIGIL_ONE),
        ("Sigil (Yellow)", loc::SIGIL_TWO),
        ("Sigil (Red)", loc::SIGIL_THREE),
    ]
};

/// One setting of the Options window: the preference, its label in the game's own words, its kind
/// (2 a choice, 3 a number, 4 a switch), its range and its choices.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionRow {
    pub name: &'static str,
    pub label: String,
    pub kind: u32,
    pub range: Option<(f32, f32)>,
    /// `(stored value, label)` for a choice.
    pub choices: Vec<(i32, String)>,
}

/// One of the character's own options, as the Options window offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterOption {
    pub option: pyreal_client_contract::view::PlayerOption,
    pub label: String,
    pub help: String,
    /// What it needs of the world's era to mean anything.
    pub needs: pyreal_client_contract::options::sheet::Needs,
}

/// Every window's state.
#[derive(Debug, Default)]
pub struct Windows {
    /// The Journal's Timers asked for the character's quests, for the HUD to send.
    pub ask_quests: bool,
    /// That ask's reply shows in the chat.
    pub ask_quests_shown: bool,
    /// That ask is waiting for its answer, and whether it went quietly.
    pub asking_quests: bool,
    pub asked_quiet: bool,
    /// The character's quests as the world last answered `/myquests`, and what the Timers tab
    /// says of the last ask.
    pub asked_quests: Vec<pyreal_client_contract::journal::QuestTimerView>,
    pub asked_note: Option<String>,
    /// Whether the player can pop panels out into windows of their own here ([`popout`]), the
    /// panels they have, where their windows last stood and what is kept of both for the
    /// character; and where each panel's Pop Out or Dock pip was last drawn, for tests.
    pub popouts_offered: bool,
    pub popped: std::collections::BTreeSet<WindowId>,
    pub popout_places: std::collections::BTreeMap<WindowId, (i32, i32)>,
    popout_saved: popout::saved::Saved,
    /// Where each window in the game's window was left and whether it was open, kept for the
    /// character ([`places`]).
    places: places::Places,
    pub popout_buttons: std::collections::BTreeMap<WindowId, Rect>,
    /// The windows a plugin hides ([`crate::retail_ui`]): open still, but neither drawn nor
    /// taking the pointer while it does.
    pub retail_hidden: std::collections::BTreeSet<WindowId>,
    /// The windows a plugin puts at a place of its own, their top-left corner on the screen;
    /// where the player left each is kept for when the plugin lets go.
    pub retail_at: std::collections::BTreeMap<WindowId, (f32, f32)>,
    /// The pad's item menu, open on an item.
    pub item_menu: Option<pad_items::ItemMenu>,
    /// The game actions bound to the open item menu's rows that can be chosen, as last drawn.
    pub menu_keys: Vec<u32>,
    /// One of those pressed, to choose its row on the menu's own item.
    pub menu_key_pressed: Option<u32>,
    /// The window being drawn, while one is.
    drawing: Option<WindowId>,
    /// Where a mouse button went down this frame, seen before any window took the press: a press
    /// outside an open item menu closes it.
    press_at: Option<(f32, f32)>,
    /// The selection last frame: a new one closes the item menu and the Sort Into list.
    menu_selection: Option<pyreal_primitives::ObjectId>,
    /// The pad's split box: the stack, and how many to split off.
    pub split_box: Option<(Item, u32)>,
    /// Where the item options or the split box stood last frame: over every window.
    pub pad_box: Option<Rect>,
    /// Where the parts of the HUD kept always on top have the pointer from the windows.
    pub on_top: Vec<Rect>,
    /// A spell was chosen with the pad: the focus goes on to what acts on it.
    pub focus_spell_details: bool,
    /// The things to salvage, waiting for the salvage window the Ust was used to open, and when
    /// it was used.
    pub salvage_waiting: Vec<pyreal_primitives::ObjectId>,
    salvage_asked_at: f64,
    /// A thing to put on once what is worn in its places has come off.
    pub equip_waiting: Option<pad_items::EquipWaiting>,
    /// A pack picked up with the pad to be put down at another place among the packs, and its
    /// picture as last drawn.
    pub moving_pack: Option<pyreal_primitives::ObjectId>,
    moving_icon: Option<Sprite>,
    /// Where the pad's menu stood last frame: over every window.
    pub pad_menu: Option<Rect>,
    /// How far the inventory's grid and its pack column are scrolled, in pixels.
    inventory_scroll: f32,
    /// What is typed in the inventory's search box.
    pub pack_search: String,
    /// The inventory's filter by attributes, how far the Filter Items window's rules are
    /// scrolled, which of its lists is open and the first row that list shows, and whether it is
    /// assessing what it cannot judge.
    pub pack_filter: pack_filter::Filter,
    filter_scroll: f32,
    filter_list: Option<pack_filter::FilterList>,
    filter_list_top: usize,
    pub filter_assessing: bool,
    filter_asked_at: f64,
    /// The character's Keep and Junk marks, the requests held back to ask about a Keep item or a
    /// set's piece, and those the player said yes to.
    pub marks: marks::Marks,
    pub keep_asked: Vec<marks::KeepAsked>,
    /// The line of a command button waiting for the player's yes.
    pub button_asked: Option<String>,
    /// The marks of the items carried, for Auto-Loot and Auto-Sell, and how often they changed.
    pub automation_marks: (u64, std::collections::BTreeMap<u32, marks::Mark>),
    /// What Auto-Loot picked up by a Sell rule, to be marked Junk.
    pub to_junk: Vec<u32>,
    /// Auto-Loot asked for the main pack to be tidied.
    pub auto_tidy: bool,
    keep_released: Vec<(pyreal_client_contract::UiRequest, (f32, f32))>,
    /// A Give Selected or Drop Selected key the player said yes to, and the item it was for.
    keep_key_released: Option<(u32, pyreal_primitives::ObjectId)>,
    /// When Add Junk last asked for a Junk item's appraisal.
    junk_asked_at: f64,
    /// Each cooling item's countdown, run down every frame between the game's reports.
    item_cooldowns: std::collections::HashMap<pyreal_primitives::ObjectId, (f64, f64)>,
    packs_scroll: f32,
    /// Where the Character window shows the paper doll this frame, and how many quads of the
    /// draw list are under it.
    pub doll: Option<(Rect, usize)>,
    /// How far the player has turned the paper doll.
    pub doll_turn: crate::ui::turn::Turn,
    /// The settings the Options window offers.
    pub options: Vec<OptionRow>,
    /// The character's own options, the server keeps: each section's heading and its switches,
    /// with their labels and help in the game's words.
    pub character_options: Vec<(String, Vec<CharacterOption>)>,
    /// How far the character options are scrolled.
    character_scroll: f32,
    states: std::collections::HashMap<WindowId, WindowState>,
    /// Windows asked for by name before the world was up.
    pending: Vec<WindowId>,
    /// The pack the Inventory window shows: 0 the main pack, then the side packs in order.
    pub inventory_bag: usize,
    /// The pack a tidy was asked for, and whether the game has begun it.
    tidying: Option<(pyreal_primitives::ObjectId, bool)>,
    actions_tab: usize,
    character_tab: usize,
    social_tab: usize,
    /// The front-to-back order windows are drawn in, last on top.
    order: Vec<WindowId>,
    /// The selected stack, how many of it a drag moves, and its size; and what is typed in the
    /// splitter's box.
    split: Option<split::Split>,
    split_typed: String,
    /// Whether the player asked to split the selected stack (the Split Selected key): the
    /// splitter shows only then, and a drag moves the whole stack otherwise.
    split_asked: bool,
    /// The items picked as a group in the packs, in the order picked ([`group`]); the one a
    /// Shift click picks the run from; the open pack's items in grid order; whether the Move to
    /// Pack list is open; and the question before the group is given or dropped.
    pub picked: Vec<pyreal_primitives::ObjectId>,
    /// The selection glow's breath this frame ([`kit::select_pulse`]).
    pub select_pulse: f32,
    pick_anchor: Option<pyreal_primitives::ObjectId>,
    shown_order: Vec<pyreal_primitives::ObjectId>,
    group_menu: bool,
    pub group_asked: Option<group::GroupAsked>,
    /// The vendor window: whether it is up for the game's shop, its tab, type filter and search,
    /// the stock row chosen and how many of it, the basket row chosen, the lists' scrolls, and the
    /// stock rows' stack sizes as last sent.
    vendor_shown: bool,
    vendor_tab: usize,
    vendor_filter: usize,
    vendor_search: String,
    /// The vendor's category list while it is open: the box it hangs from and its first row shown.
    vendor_filter_menu: Option<(Rect, usize)>,
    vendor_selected: Option<pyreal_primitives::ObjectId>,
    vendor_quantity: u32,
    vendor_scroll: f32,
    basket_selected: Option<pyreal_primitives::ObjectId>,
    basket_scroll: f32,
    /// The items on the Sell list as last seen, and whether each is a stack; whether the picked
    /// stack's number to sell takes the keyboard (or the pad's focus) when it is next drawn; and
    /// where that number was drawn this frame.
    sell_listed: Vec<(pyreal_primitives::ObjectId, bool)>,
    sell_number_wanted: bool,
    pub sell_number: Option<Rect>,
    /// The trade window: whether it is up for the game's trade, and its two lists' scrolls.
    trade_shown: bool,
    trade_scroll: (f32, f32),
    /// The spell bar the spellbook adds to: the second bar's current tab.
    pub spell_tab: usize,
    /// The spellbook's scroll, its chosen spell, and the spell whose forgetting is being asked.
    actions_scroll: f32,
    /// How far the Spellbook's list of plugin commands is scrolled.
    plugin_commands_scroll: f32,
    actions_selected: Option<u32>,
    /// The chosen spell's words in the Spellbook, and the spell information window's.
    spell_pane: reading_pane::ReadingPane,
    spell_info_pane: reading_pane::ReadingPane,
    /// The spells the character knew last frame, in the book's order, once the spellbook has come:
    /// a spell new to it opens the Spellbook on it.
    known_spells: Option<Vec<u32>>,
    forget_asked: Option<u32>,
    /// The social windows: whether the game is keeping the fellowship and the allegiance up to
    /// date, what is being typed for a new fellowship and a new friend, which text box has the
    /// keyboard, and the rows chosen.
    fellowship_updates: bool,
    /// DreamWeave's fellowship finder and its leader's tools.
    pub fellowship_tools: fellowship_tools::Tools,
    /// Whether the HUD shows its party bars, which need the fellowship's updates.
    pub party_bars: bool,
    allegiance_updates: bool,
    /// When the allegiance was last asked for, on the game's clock.
    allegiance_asked: f64,
    fellowship_name: String,
    friend_name: String,
    typing_field: u32,
    /// A number in a window was being typed into when this frame began ([`kit::number_field`]).
    number_typing: bool,
    fellow_selected: Option<pyreal_primitives::ObjectId>,
    friend_selected: Option<pyreal_primitives::ObjectId>,
    allegiance_selected: Option<pyreal_primitives::ObjectId>,
    /// The allegiance's name being changed, while its box is open.
    allegiance_naming: Option<social::NameEdit>,
    /// The vassals whose branch the Allegiance window shows opened.
    allegiance_open: std::collections::BTreeSet<pyreal_primitives::ObjectId>,
    /// How far the fellowship's members, the friends, the squelches and the vassals are scrolled.
    fellows_scroll: f32,
    friends_scroll: f32,
    squelch_scroll: f32,
    vassals_scroll: f32,
    /// How far the Journal's contracts and the loot window's grid are scrolled.
    contracts_scroll: f32,
    loot_scroll: f32,
    /// The book window: the opening it shows; whether the salvage window is up, and its
    /// scroll; the components' scroll.
    book_opening: Option<u64>,
    /// The page being written on, while the page has the keyboard.
    book_writing: Option<i32>,
    salvage_shown: bool,
    salvage_scroll: f32,
    components_scroll: f32,
    /// The Spellbook turns to its Components tab when next drawn.
    actions_to_components: bool,
    /// The Spellbook turns to its Research tab of level VIII scrolls when next drawn.
    actions_to_research: bool,
    /// The Journal's chosen contract, the one whose abandoning is being asked, and the titles'
    /// scroll.
    contract_selected: Option<u32>,
    /// The chosen contract's notes.
    contract_pane: reading_pane::ReadingPane,
    abandon_asked: Option<(u32, String)>,
    titles_scroll: f32,
    /// The Augmentations window's tab, and how far its list is scrolled.
    augments_tab: usize,
    augments_scroll: f32,
    /// The Titles tab's search, sort, the title chosen in it, and when each title came.
    title_search: String,
    title_sort: titles::TitleSort,
    title_chosen: Option<u32>,
    pub title_dates: titles::TitleDates,
    /// The Experience Tracker.
    pub xp_tracker: xp_tracker::XpTracker,
    /// The observed monsters, and the Spawns tab's own state.
    pub monsters: crate::ui::monsters::Monsters,
    /// The world allows the Spawns tab.
    pub monsters_allowed: bool,
    monsters_view: monsters_tab::View,
    /// The Exploration Markers found, whether the world has them, and the Exploration tab's own
    /// state.
    pub exploration: crate::ui::exploration::Exploration,
    pub exploration_shown: bool,
    exploration_view: exploration_tab::View,
    /// The rows whose raises are waiting for the game's answer, by key: the price then, and when.
    raise_wait: std::collections::BTreeMap<(bool, u32), (u32, f64)>,
    /// The skill whose training is being asked.
    train_asked: Option<stats::TrainAsked>,
    /// How far the skills list is scrolled.
    skills_scroll: f32,
    /// The chest the loot window shows, while it is open.
    loot_open: Option<pyreal_primitives::ObjectId>,
    /// The chest the player closed the loot window on, until the game closes it.
    loot_closed: Option<pyreal_primitives::ObjectId>,
    /// The loot window's size while the open container holds too few items to fill it, or packs.
    loot_size: Option<(f32, f32)>,
    /// The pack in the chest whose contents the loot window shows, and how far its pack column
    /// is scrolled.
    loot_bag: Option<pyreal_primitives::ObjectId>,
    loot_packs_scroll: f32,
    /// The room the pack column's scroll bar took beside its tiles when last drawn, in layout
    /// units: none while its tiles fit.
    loot_column_bar: f32,
    /// The thing a right-click in the world asked the menu for, and the frames it waits to be
    /// the selection.
    world_menu_asked: Option<(pyreal_primitives::ObjectId, u8)>,
    /// What the inventory and the loot window held last frame, while each was open: a
    /// selection among them is let go when its window closes.
    shown_items: [Option<Vec<pyreal_primitives::ObjectId>>; 2],
    /// How far the examine window's text is scrolled, and the selection it last followed.
    examine_scroll: f32,
    examine_last_target: Option<pyreal_primitives::ObjectId>,
    /// The inscription being written, the item it is for, and whether its box had the keyboard
    /// last frame (it is committed when the box lets the keyboard go).
    inscription_edit: String,
    /// How far the inscription box is scrolled, in pixels.
    inscription_scroll: f32,
    inscription_for: Option<pyreal_primitives::ObjectId>,
    inscription_was_focused: bool,
    /// The examine window's command that cannot be undone, waiting for the administrator to
    /// confirm it: the command, and the object it is for and its name.
    examine_confirm: Option<(
        pyreal_client_model::cmd::admin::Offer,
        pyreal_primitives::ObjectId,
        String,
    )>,
    /// The examine window's command buttons this frame: each one's line, and where it is.
    examine_commands: Vec<(String, Rect)>,
    /// The inscription last committed: its object, its words and its scribe, shown without
    /// waiting for the server.
    inscribed: Option<examine::Inscribed>,
    tip: Option<(String, Vec<String>)>,
    /// A last line for the tip, drawn in red: what the row's effect needs and lacks.
    tip_alert: Option<String>,
    /// The colours of the tip's lines, for a tip that has as many; 0 keeps the tooltip's own.
    tip_colours: Vec<u32>,
    /// The appraisals asked for as the pointer rests on items, for item details on hover.
    pub appraisals: crate::ui::appraisals::Appraisals,
    /// The log-in [`Self::appraisals`] belongs to, as the player description's count names it.
    appraisals_login: Option<u64>,
    /// The item the pointer rests on, and the details drawn for it this frame.
    item_hover: Option<item_tip::Hover>,
    /// The item keys pressed this frame, and what the last one said when it did nothing.
    item_keys_pressed: Vec<u32>,
    pub item_key_said: Option<String>,
    /// The item of the shortcut the HUD's pointer is on this frame, for its details.
    shortcut_item: Option<Item>,
    /// What this window's pointer rests on, for asking the game about it.
    hover_rest: Option<crate::ui::appraisals::Resting>,
    item_details: Vec<item_tip::DetailPanel>,
    /// Details kept from an earlier assessment of an item not in view, to draw this frame.
    kept_detail: Option<item_tip::DetailPanel>,
    /// What an item is good for and who takes it, for the end of its details.
    item_notes: crate::ui::item_notes::ItemNotes,
    /// The ways to the people named in the examine window's item, and the names drawn as links
    /// this frame, for tests.
    taker_ways: crate::ui::item_notes::takers::TakerWays,
    pub taker_links: Vec<(Rect, crate::ui::waypoint::Waypoint)>,
    /// An item Paste to Chat waits on the assess of, and since when.
    paste_waiting: Option<(Item, f64)>,
    /// Resting the pointer on an item asks the game to assess it.
    pub assess_on_hover: bool,
    /// Items that reach the packs, and an opened corpse's contents, are assessed one by one.
    pub assess_looted: bool,
    pub auto_assess: crate::ui::auto_assess::AutoAssess,
    /// Item details show what is worn in the same place without Shift held.
    pub compare_worn: bool,
    /// A skill's tooltip shows how attributes make its base.
    pub skill_formulas: bool,
    /// Color Items by Rarity: item details color what they grade.
    pub rarity_colours: bool,
    /// Equipment Sets: the Sets tab and the sets on the shortcut bar are shown.
    pub sets_shown: bool,
    /// Show DreamWeave Interface: a server's own window and readings, such as DreamWeave's.
    pub server_interfaces: bool,
    /// Show Vendor Terms: the Vendor window's line of the vendor's terms.
    pub vendor_terms: bool,
    /// Show Monster Weaknesses: the target bar's and the Spawns tab's weakness line.
    pub monster_weaknesses: bool,
    /// Show Corpse Loot: the loot icon beside a selected corpse's name.
    pub corpse_loot: bool,
    /// Open Spellbook for New Spells: a learned spell opens the Spellbook with it chosen.
    pub learned_spell_opens: bool,
    /// Open Inventory With Shop, and what was done for the shop open now.
    pub shop_opens_inventory: bool,
    shop_bag: shop_bag::ShopBag,
    /// The items on Item Counts, whether the setting shows it, and where the Quest Tracker's
    /// foot was last drawn, which it stands under.
    pub item_counts: item_counts::ItemCounts,
    pub show_item_counts: bool,
    /// The spell component warnings, and the wanted counts where the server keeps none.
    pub component_watch: component_watch::ComponentWatch,
    /// Loot sorting: the rules, what the sorter watches, whether the setting sorts new loot, the
    /// Sort Into list open on an item, how far the Loot Sorting window's rules are scrolled, its
    /// open list and where that list is scrolled, and the rule the pointer rested on.
    pub sort_rules: sort::SortRules,
    /// What the run controller says, the player's requests and the Low-Power switch.
    pub automation: automation::Automation,
    /// The Enable RynthSuite switch: off, RynthSuite's windows stay shut and leave the menu.
    pub rynthsuite: bool,
    /// A number box of the RynthAi dashboard had the keyboard when it was last drawn.
    dash_typing: bool,
    /// What the While You Were Away window drew this frame, for tests.
    pub away_drawn: away_report::AwayDrawn,
    /// The RynthAi window: its panel's state and size.
    pub rynthai: rynthai::RynthAiWindow,
    /// The Monsters window: RynthAi's panel over the monster rules.
    pub monster_rules: monster_rules::MonsterRulesPanel,
    /// The Navigation window: RynthAi's Navigation tab over the route open in it.
    pub navigation: navigation::NavigationPanel,
    /// The Dungeon Map window: the route open in the Navigation window on the dungeon's floors.
    pub dungeon_window: dungeon_window::DungeonWindow,
    /// The Dungeon Atlas window: the map of any dungeon.
    pub dungeon_atlas: dungeon_atlas::DungeonAtlas,
    /// The Items window: RynthAi's panel over the weapons and consumables automation uses.
    pub item_rules: item_rules::ItemRulesPanel,
    /// The Loot Editor window: RynthAi's editor over the loot profiles.
    pub loot_editor: loot_editor::LootEditorPanel,
    /// The RynthSuite Settings window: RynthAi's Settings with a row for each of its settings.
    pub rynth_settings: rynth_settings::RynthSettingsPanel,
    /// Whether the RynthSuite windows show what isn't ported yet: the build's `rynth-unported`.
    pub rynth_unported: pyreal_rynthai_panel::Unported,
    /// The player's hotkeys, which the Settings window's Hotkeys tab edits.
    pub hotkeys: crate::ui::hotkeys::Hotkeys,
    /// The Spellbook's Research tab of level VIII scrolls.
    pub scribe: scribe::ScribePanel,
    /// The buyer's Player Shop window: what the host handed over, what the player asked of it,
    /// how far it is scrolled, the item chosen and how many, and what it drew, for tests.
    pub player_shop: Option<shop::PlayerShopView>,
    pub player_shop_requests: Vec<shop::PlayerShopRequest>,
    player_shop_scroll: f32,
    pub player_shop_chosen: Option<u32>,
    pub player_shop_count: u32,
    pub player_shop_drawn: shop::PlayerShopDrawn,
    /// The Command Buttons window's lists, whether it is editing, how far it is scrolled, and its
    /// open list and where that list was last drawn.
    pub command_buttons: command_buttons::CommandButtons,
    /// The character's equipment sets and the Sets tab's state, and the name being typed for
    /// the set being edited.
    pub equipment_sets: equipment_sets::EquipmentSets,
    set_name_typed: String,
    /// The DreamWeave window's Mods page.
    gear_mods: gear_mods::GearMods,
    /// The DreamWeave window and what DreamWeave has said this login.
    pub dreamweave: dreamweave::DreamWeave,
    /// The session is on DreamWeave, in the world: its window is offered.
    pub on_dreamweave: bool,
    /// The window of another custom server, and what that server has said this login.
    pub server_window: servers::ServerWindow,
    pub buttons_editing: bool,
    buttons_scroll: f32,
    buttons_list: Option<command_buttons::ScopeList>,
    buttons_list_at: Option<Rect>,
    /// The button whose colour is being picked.
    pub buttons_picking: Option<(command_buttons::Scope, usize)>,
    /// The Command Buttons window's controls this frame by name, for tests.
    pub buttons_controls: Vec<(String, Rect)>,
    /// The Timed Commands window: the list shown, how far it is scrolled, the box being typed
    /// into, and its controls this frame by name, for tests.
    pub timed_tab: usize,
    timed_scroll: f32,
    timed_typing: Option<timed_commands::TimedTyping>,
    pub timed_controls: Vec<(String, Rect)>,
    /// The Active Gear window: how far it is scrolled, and its controls and texts this frame, for
    /// tests.
    gear_scroll: f32,
    pub gear_controls: Vec<(String, Rect)>,
    pub gear_texts: Vec<String>,
    /// The Dirty Fighting window.
    pub dirty_fighting: dirty_fighting::DirtyFightingWindow,
    /// The Camp window.
    pub camp: camp::CampWindow,
    pub cast_warning: cast_warning::CastWarningWindow,
    /// The Crafting window: the number box being typed into, Make Kits waiting for its second
    /// press, and its controls this frame by name, for tests.
    crafting_typing: Option<crafting::CraftTyping>,
    pub crafting_confirm: bool,
    pub crafting_controls: Vec<(String, Rect)>,
    /// The Crafting window's page: 0 Kits, 1 Tinkering.
    pub crafting_tab: usize,
    /// Apply on the Tinkering page waiting for its second press.
    pub tinker_confirm: bool,
    /// The Find a Feature window.
    pub find_feature: find_feature::FindFeature,
    /// Global Inventory: the recorder and the window.
    pub global_inventory: global_inventory::GlobalInventory,
    /// Chat Translate: the translator and the window.
    pub translate: translate::Translate,
    /// The Trade Shop window.
    pub trade_shop: trade_shop::TradeShopWindow,
    /// RynthVision's window and markers.
    pub vision: rynth_vision::VisionWindow,
    /// RynthCore's bar on the HUD: its grip's menu.
    pub rynth_bar: rynth_bar::RynthBar,
    /// RynthSort's window.
    pub rynth_sort: rynth_sort::RynthSortWindow,
    /// RynthOracle and its three windows.
    pub rynth_oracle: rynth_oracle::RynthOracle,
    /// RynthLua's window.
    pub lua: lua_window::LuaWindow,
    /// The Meta panel, RynthCore's MetaFace, and the Edit Meta Rule window, a second one that
    /// only shows its rule editor.
    meta_face: meta_face::MetaFace,
    meta_rule: meta_face::MetaFace,
    /// The Meta window's controls this frame by name, for tests.
    pub meta_controls: Vec<(String, Rect)>,
    /// The Edit Meta Rule window's controls this frame by name, for tests.
    pub meta_rule_controls: Vec<(String, Rect)>,
    pub sorter: sort::Sorter,
    pub sort_loot: bool,
    /// The inventory's broom sorts by RynthSort's rules.
    pub rynthsort_bags: bool,
    pub sort_menu: Option<sort::SortMenu>,
    sort_scroll: f32,
    sort_list: Option<sort::SortList>,
    sort_list_top: usize,
    sort_lit: Option<usize>,
    /// The Import and Export buttons' files: asked of the host, read back, and the last result.
    pub exchange: file_exchange::Exchange,
    /// The names the player gave side packs, and the Rename box while it is open.
    pub pack_names: pack_names::PackNames,
    pub rename_box: Option<pack_names::RenameBox>,
    /// Where the last panel under the radar ended this frame (the Quest Tracker, then the
    /// Experience Tracker), for the next to stand under.
    pub tracker_bottom: Option<f32>,
    /// Where the waypoint card ended this frame, while it shows at its own place: the trackers
    /// under the radar start under it.
    pub waypoint_card_bottom: Option<f32>,
    /// The settings window's own state.
    pub options_page: options::OptionsState,
    /// The blacklist: the name being typed, and the row chosen.
    squelch_name: String,
    squelch_selected: Option<usize>,
    /// The Journal's tab; whether the game has been told the notebook is on screen; what is
    /// typed into its search, the tag it is narrowed to, how it is sorted and scrolled.
    journal_tab: usize,
    /// The DreamWeave window's Dailies view.
    pub dailies: dailies::View,
    notebook_shown: bool,
    notebook_search: String,
    notebook_tag: Option<String>,
    notebook_sort: notebook::Sort,
    notebook_scroll: f32,
    /// The page whose deleting is being asked: its number and name.
    delete_asked: Option<(u32, String)>,
    /// How far the Journal's timers are scrolled.
    timers_scroll: f32,
    /// The Timers tab's view, and when Refresh last sent `/myquests`.
    timers_view: journal::TimersView,
    /// The Timers tab's notice for every quest timer, as the settings hold it.
    pub quest_notices_all: bool,
    my_quests_asked: Option<f64>,
    /// Where the Timers tab drew its views, Refresh, its status and its setting this frame.
    pub timers_parts: Vec<(String, Rect)>,
    /// The places written on the open page this frame, each a link to the map: where, and which.
    pub notebook_links: Vec<(Rect, (f64, f64))>,
    /// The chosen contract's places this frame, each a link that sets the waypoint: where, and which.
    pub contract_places: Vec<(Rect, (f64, f64))>,
    /// The Admin window's own state.
    pub admin: admin::AdminWindow,
    /// The Report a Bug window's own state, and its ways to the client.
    pub bug_report: bug_report::BugReportWindow,
    /// The world's services' windows.
    pub world: world::WorldWindows,
    /// The plugins' windows, HUDs, bar and marks.
    pub plugins: crate::ui::plugins::PluginSeat,
    /// Each plugin window's size, in layout units, as its nodes need it this frame.
    plugin_sizes: std::collections::HashMap<u32, (f32, f32)>,
    /// The screen in layout units, which no window of the dashboard's Size may outgrow on a touch
    /// screen: its close button would be off it. `None` for no limit.
    pub canvas: Option<(f32, f32)>,
    /// What a finger was held on in the world, whose wheel is to open.
    #[cfg(feature = "tablet")]
    pub wheel_asked: Option<crate::ui::wheel::Held>,
    /// What is typed into the spellbook's search.
    spell_search: String,
    /// Which of the Spellbook's filters are off on each school's tab.
    pub spell_filters: spell_filters::SpellFilters,
    /// The salvage setting, which starts on, and whether the player turned it off.
    pub salvage_multiple: salvage_multiple::SalvageMultiple,
    /// The spell the spell information window shows, and whether it is an effect in force.
    info_spell: Option<(u32, bool)>,
    /// Where the map window's picture of the world was drawn this frame, while it is open.
    pub map_picture: Option<Rect>,
    /// Which part of the picture the map window shows.
    pub map_view: map::MapView,
    /// The sizes the player gave the windows.
    pub sizes: sizes::Sizes,
    /// Navigate's plan waited for.
    pub navigate: crate::ui::travel::Navigate,
    /// Sense's names and what it has told.
    pub sense: crate::ui::sense::Sense,
    /// The dungeon map: the floors of the dungeon the player is in, and its view.
    pub dungeon: crate::ui::dungeon::DungeonMap,
    /// The places the player has come across, which the map shows them.
    pub discovery: crate::ui::discovery::Discovery,
    /// What the recall, summoning and tie spells' tooltips say of where they lead.
    pub spell_lines: crate::ui::spell_places::SpellLines,
    /// Where the Character tab drew the Share Discovered Places box this frame.
    pub share_found_box: Option<Rect>,
    /// The waypoint followed, which the map, the notebook and the minimap set and clear.
    pub waypoints: crate::ui::waypoint::Waypoints,
    /// The quest tracker's pins and notices.
    pub tracker: tracker::Tracker,
    /// The rolling record of hits taken and the last deaths' recaps.
    pub death_recap: crate::ui::death_recap::DeathRecap,
    /// The Deaths tab's chosen death, the newest being 0, and how far its list and the chosen
    /// one's hits are scrolled.
    death_selected: usize,
    deaths_scroll: f32,
    death_recap_scroll: f32,
}

impl Windows {
    /// Open the window named `name` (as `--horizon-open` spells it) once the world is up. The
    /// Journal's Deaths tab is `deaths` and its Sense tab `sense`; the Crafting window's Tinkering
    /// page is `tinkering`.
    pub fn open_by_name(&mut self, name: &str) {
        if matches!(name, "tinkering" | "tinker") {
            self.pending.push(WindowId::Crafting);
            self.crafting_tab = 1;
        } else if matches!(name, "deaths" | "death-recap") {
            self.pending.push(WindowId::Journal);
            self.show_journal_tab(JournalTab::Deaths);
        } else if name == "sense" {
            self.pending.push(WindowId::Journal);
            self.show_journal_tab(JournalTab::Sense);
        } else if let Some(id) = WindowId::from_name(name) {
            if id == WindowId::FilterItems {
                self.pending.push(WindowId::Inventory);
            }
            self.pending.push(id);
        }
    }

    /// Open window `id`. A window of a system the world lacks stays shut, whichever key, button
    /// or notice from the game asks.
    pub fn open(&mut self, id: WindowId, now: f64) {
        // The Level VIII Scrolls window is the Spellbook's Research tab now.
        if id == WindowId::Scribe {
            self.actions_to_research = true;
            return self.open(WindowId::Actions, now);
        }
        if !self.offers(id) {
            return;
        }
        let s = self.states.entry(id).or_default();
        if !s.open {
            s.open = true;
            s.opened_at = now;
        }
        if id == WindowId::RynthAi {
            self.meet_rynth_bar();
        }
        self.order.retain(|w| *w != id);
        self.order.push(id);
    }

    /// Opens window `id` behind every other window, out of the way of the one in use: the loot
    /// window for a corpse Auto-Loot opens, every few seconds. A click raises it as any other.
    /// One already open keeps its place.
    pub fn open_behind(&mut self, id: WindowId, now: f64) {
        if !self.offers(id) || self.is_open(id) {
            return;
        }
        let s = self.states.entry(id).or_default();
        s.open = true;
        s.opened_at = now;
        self.order.retain(|w| *w != id);
        self.order.insert(0, id);
    }

    /// Where each open window is on screen, bottom first, as last placed.
    #[must_use]
    pub fn rects(&self, scale: f32) -> Vec<(WindowId, Rect)> {
        self.order
            .iter()
            .filter(|id| {
                self.is_open(**id)
                    && **id != WindowId::Layout
                    && !self.retail_hidden.contains(id)
                    && !self.is_popped(**id)
            })
            .map(|id| {
                let ((w, h), (x, y)) = self.geometry_of(*id);
                let (x, y) = self
                    .retail_at
                    .get(id)
                    .copied()
                    .or_else(|| self.states.get(id).and_then(|s| s.pos))
                    .unwrap_or((x * scale, y * scale));
                (*id, Rect::new(x, y, w * scale, h * scale))
            })
            .collect()
    }

    /// What each open window covers, bottom first: [`Self::rects`], but the dashboard only where it,
    /// its tabs and its drawers are drawn. What lies between them is not the dashboard's.
    #[must_use]
    pub fn covers(&self, scale: f32) -> Vec<(WindowId, Rect)> {
        let parts = self.dashboard_parts();
        let of = |(id, r)| match id {
            WindowId::RynthAi
                if !rynthai::FRAMED && !parts.is_empty() && !self.retail_at.contains_key(&id) =>
            {
                parts.iter().map(|r| (id, *r)).collect()
            }
            _ => vec![(id, r)],
        };
        self.rects(scale).into_iter().flat_map(of).collect()
    }

    /// [`Self::covers`] by each window's surface.
    #[must_use]
    pub fn surfaces(&self, scale: f32) -> Vec<(u64, Rect)> {
        let rects = self.covers(scale).into_iter();
        rects
            .map(|(id, r)| (surface::window(id, 0).key, r))
            .collect()
    }

    /// The size window `id` is drawn at, in percent: the dashboard's, or the largest it fits the
    /// screen at.
    fn size_of(&self, id: WindowId) -> u32 {
        let size = self.rynthai.state.prefs.size;
        let ((w, h), _) = id.geometry();
        match self.canvas {
            Some((cw, ch)) if rynthai::follows_size(id) && !self.is_popped(id) => {
                let fits = (cw / w.max(1.0)).min(ch / h.max(1.0)) * 100.0;
                size.min(
                    u32::try_from(pyreal_primitives::num::to_i32(fits.floor())).unwrap_or(size),
                )
            }
            _ => size,
        }
    }

    /// [`Self::size_of`] window `id`, of the interface's.
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a percent.
    fn own_scale(&self, id: WindowId) -> f32 {
        self.size_of(id).clamp(50, 200) as f32 / 100.0
    }

    /// [`Self::size_of`] the window being drawn.
    pub(super) fn drawn_size(&self) -> u32 {
        self.drawing
            .map_or(self.rynthai.state.prefs.size, |id| self.size_of(id))
    }

    /// Window `id`'s size in layout units and where it opens: a plugin window's as its nodes
    /// need it this frame.
    fn geometry_of(&self, id: WindowId) -> ((f32, f32), (f32, f32)) {
        let (size, pos) = id.geometry();
        match id {
            WindowId::Plugin(n) => (self.plugin_sizes.get(&n).copied().unwrap_or(size), pos),
            WindowId::Loot => (self.loot_size.unwrap_or(size), pos),
            WindowId::RynthAi => (self.rynthai.size.unwrap_or(size), pos),
            id if sizes::least(id).is_some() => (self.sizes.shown(id, self.is_popped(id)), pos),
            // Beside the half moon, clear of the vitals and the chat.
            WindowId::DungeonMap if self.dungeon_window.settings.small() => {
                (dungeon_window::SMALL, (268.0, 40.0))
            }
            // Its body draws at the dashboard's size, so it grows and shrinks with it.
            id if rynthai::follows_size(id) => {
                let k = self.own_scale(id);
                let prefs = &self.rynthai.state.prefs;
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a window's size.
                let left = |at: (i32, i32)| (at.0 as f32, at.1 as f32);
                let size = match id {
                    WindowId::Lua => prefs.lua.map_or(size, |s| lua_window::at_least(left(s))),
                    WindowId::RynthSort => {
                        prefs.sort.map_or(size, |s| rynth_sort::at_least(left(s)))
                    }
                    id => match rynth_oracle::pane_of(id) {
                        Some(pane) => {
                            prefs.oracle[pane as usize].map_or(size, |s| pane.at_least(left(s)))
                        }
                        None => size,
                    },
                };
                ((size.0 * k, size.1 * k), pos)
            }
            _ => (size, pos),
        }
    }

    /// Bring the plugin windows in line with the plugins' this frame: one the host opened is
    /// opened (where the player last left it), one it closed is closed, and each is sized as
    /// its nodes need.
    pub fn follow_plugins(&mut self, p: &Painter<'_>, ctx: &Ctx<'_>) {
        let open = self.plugins.open_windows();
        let shown: Vec<WindowId> = self
            .order
            .iter()
            .copied()
            .filter(|id| matches!(id, WindowId::Plugin(_)) && self.is_open(*id))
            .collect();
        for id in shown {
            if let WindowId::Plugin(n) = id {
                if !open.contains(&n) {
                    self.close(id);
                    self.order.retain(|w| *w != id);
                }
            }
        }
        self.plugin_sizes.clear();
        for n in open {
            let Some(view) = self.plugins.view(n).cloned() else {
                continue;
            };
            let size = self.plugins.ui.outer_size(p, &ctx.kit, &view);
            self.plugin_sizes.insert(n, size);
            let id = WindowId::Plugin(n);
            if !self.is_open(id) {
                self.open(id, ctx.time - 1.0);
                let placed = self
                    .plugins
                    .ui
                    .places()
                    .into_iter()
                    .find(|(k, _)| k.0 == view.plugin && k.1 == view.window);
                if let Some((_, at)) = placed {
                    if let Some(s) = self.states.get_mut(&id) {
                        s.pos = Some(at);
                    }
                }
            }
        }
    }

    /// Where each plugin window stands, `((plugin, window), (x, y))` in screen pixels, for the
    /// host to remember.
    #[must_use]
    pub fn plugin_places(&self) -> pyreal_plugin_ui::Places {
        self.states
            .iter()
            .filter_map(|(id, s)| match id {
                WindowId::Plugin(n) => {
                    let v = self.plugins.view(*n)?;
                    Some(((v.plugin.clone(), v.window.clone()), s.pos?))
                }
                _ => None,
            })
            .collect()
    }

    /// The plugins' own window `n`'s nodes, in its body, unless it is rolled up to its title bar; a
    /// close of its frame is the plugin's to carry out.
    fn plugin_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, n: u32, body: Rect) {
        let Some(view) = self.plugins.view(n).cloned() else {
            return;
        };
        if !pyreal_plugin_ui::window::rolled_up(&view) {
            self.plugins.ui.body(p, &mut ctx.kit, &view, body);
        }
    }

    /// A press on a window, or on a list or menu it opened, brings it to the top, before anything
    /// sees the press, so the press lands on it and on nothing under it. A press on what stands
    /// over every window, or on a part of the HUD kept on top of them, raises none.
    fn raise_pressed(&mut self, input: &crate::ui::input::InputFrame, scale: f32) {
        if !(input.pressed[0] || input.pressed[1]) {
            return;
        }
        let (mx, my) = input.mouse;
        let on_popup = |key: u64| {
            input
                .popups_last
                .iter()
                .any(|p| p.by.key == key && p.rect.contains(mx, my))
        };
        let over_windows = input
            .popups_last
            .iter()
            .any(|p| p.by.z >= surface::OVER_WINDOWS.z && p.rect.contains(mx, my));
        if over_windows || self.on_top.iter().any(|r| r.contains(mx, my)) {
            return;
        }
        if let Some((top, _)) = self
            .covers(scale)
            .into_iter()
            .rev()
            .find(|(id, r)| r.contains(mx, my) || on_popup(surface::window(*id, 0).key))
        {
            self.order.retain(|w| *w != top);
            self.order.push(top);
        }
    }

    /// Bring the window drawn over `r` (the pad's focus is in it) to the top.
    fn raise_at(&mut self, r: Rect, scale: f32) {
        let same = |a: &Rect| (a.x - r.x).abs() < 2.0 && (a.y - r.y).abs() < 2.0;
        if let Some((id, _)) = self.rects(scale).into_iter().find(|(_, w)| same(w)) {
            if self.order.last() != Some(&id) {
                self.order.retain(|w| *w != id);
                self.order.push(id);
            }
        }
    }

    pub fn close(&mut self, id: WindowId) {
        if let Some(s) = self.states.get_mut(&id) {
            s.open = false;
        }
    }

    /// Close window `id` as the player's own press of its close button does. A plugin's window is
    /// closed by its plugin, which hears the player's close.
    fn close_by_player(&mut self, id: WindowId) {
        let WindowId::Plugin(n) = id else {
            return self.close(id);
        };
        if let Some(v) = self.plugins.view(n) {
            let input = pyreal_plugin_ui::Input::Close {
                plugin: v.plugin.clone(),
                window: v.window.clone(),
            };
            self.plugins.push_input(input);
        }
    }

    /// Close all open windows, and the lists and menus over them, as the player does.
    pub(crate) fn close_all(&mut self) {
        self.pending.clear();
        self.close_menus();
        let open = self.states.iter().filter(|(_, s)| s.open);
        let open: Vec<WindowId> = open.map(|(id, _)| *id).collect();
        for id in open {
            self.close_by_player(id);
        }
    }

    pub fn toggle(&mut self, id: WindowId, now: f64) {
        if self.is_open(id) {
            if let Some(s) = self.states.get_mut(&id) {
                s.open = false;
            }
        } else {
            self.open(id, now);
        }
    }

    /// A window's state, for a window drawn elsewhere.
    #[must_use]
    pub fn state(&self, id: WindowId) -> WindowState {
        self.states.get(&id).copied().unwrap_or_default()
    }

    pub fn set_state(&mut self, id: WindowId, state: WindowState) {
        self.states.insert(id, state);
    }

    /// The administrator's command buttons the examine window drew this frame: each one's line,
    /// and where it is.
    #[must_use]
    pub fn examine_commands(&self) -> &[(String, Rect)] {
        &self.examine_commands
    }

    /// The tooltip the windows showed this frame: its title and lines.
    #[must_use]
    pub fn tip(&self) -> Option<&(String, Vec<String>)> {
        self.tip.as_ref()
    }

    /// The colours of that tooltip's lines, in order, when it has its own; 0 keeps the tooltip's.
    #[must_use]
    pub fn tip_line_colours(&self) -> &[u32] {
        let lines = self.tip.as_ref().map_or(0, |(_, l)| l.len());
        if self.tip_colours.len() == lines {
            &self.tip_colours
        } else {
            &[]
        }
    }

    /// `text` at the left of `r`, cut at the end to fit, and whole in a tooltip while the pointer
    /// is on it cut. What was drawn.
    pub(super) fn cut_text(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        style: &TextStyle,
        r: Rect,
        text: &str,
    ) -> String {
        let (shown, cut) = kit::end_ellipsis(p, style, text, r.w);
        p.text_in(style, r, Align::Left, &shown);
        self.tip_when_cut(ctx, r, text, cut);
        shown
    }

    /// The whole of `text` in a tooltip while the pointer is on `r`, where it was drawn cut.
    pub(super) fn tip_when_cut(&mut self, ctx: &Ctx<'_>, r: Rect, text: &str, cut: bool) {
        if cut && ctx.input.hover(&r) {
            self.tip = Some((text.to_owned(), Vec::new()));
        }
    }

    /// Note whether a number in a window is being typed into, as this frame begins.
    pub fn note_number_typing(&mut self, ctx: &Ctx<'_>) {
        self.number_typing = pyreal_ui_kit::number::typing(ctx.input, ctx.time);
    }

    /// Whether one of the windows' text boxes has the keyboard.
    #[must_use]
    pub fn has_text_focus(&self) -> bool {
        self.typing_field != 0
            || self.number_typing
            || self.book_writing.is_some()
            || (self.is_open(WindowId::Monsters) && self.monster_rules.typing())
            || (self.is_open(WindowId::Navigation) && self.navigation.typing())
            || (self.is_open(WindowId::Items) && self.item_rules.typing())
            || (self.is_open(WindowId::LootEditor) && self.loot_editor.typing())
            || (self.is_open(WindowId::RynthSettings) && self.rynth_settings.typing())
            || (self.is_open(WindowId::RynthAi) && self.dash_typing)
            || (self.is_open(WindowId::Meta) && self.meta_face.typing())
            || (self.is_open(WindowId::MetaRule) && self.meta_rule.typing())
            || (self.is_open(WindowId::Lua) && self.lua.typing())
    }

    /// Escape taken by what stands over every window: a key the key bindings page is waiting
    /// for, a dropdown list open in the settings, Filter Items' list or Command Buttons' list.
    fn escape_held(&self, state: &GameState) -> bool {
        state
            .key_bindings
            .as_ref()
            .is_some_and(|k| k.capture.is_some())
            || self.options_page.menu.is_some()
            || self.filter_list.is_some()
            || self.buttons_list_open()
            || self.meta_list_open()
    }

    /// Whether window `id` takes Escape itself, for a list, menu, question or box open in it,
    /// docked or popped out.
    #[must_use]
    pub fn keeps_escape(&self, id: WindowId) -> bool {
        match id {
            WindowId::RynthAi => self.rynthai.state.popup.is_some() || self.dash_typing,
            WindowId::Monsters => self.monster_rules.takes_escape(),
            WindowId::Navigation => self.navigation.takes_escape(),
            WindowId::DungeonMap => self.dungeon_window.takes_escape(),
            WindowId::Items => self.item_rules.takes_escape(),
            WindowId::LootEditor => self.loot_editor.takes_escape(),
            WindowId::RynthSettings => self.rynth_settings.takes_escape(),
            WindowId::Meta => self.meta_face.takes_escape(),
            WindowId::MetaRule => self.meta_rule.takes_escape(),
            WindowId::Lua => self.lua.takes_escape(),
            WindowId::RynthSort => self.rynth_sort.takes_escape(),
            WindowId::RynthVision => self.vision.takes_escape(),
            WindowId::RynthOracle => self.rynth_oracle.takes_escape(),
            WindowId::DirtyFighting => self.dirty_fighting.takes_escape(),
            WindowId::Camp => self.camp.takes_escape(),
            WindowId::Journal => {
                self.exploration_view.sort_open && self.journal_page() == JournalTab::Exploration
            }
            WindowId::Map => {
                self.map_view.menu.is_some()
                    || self.map_view.route_ask.is_some()
                    || self.dungeon.menu.is_some()
            }
            _ => false,
        }
    }

    /// Escape for window `id`, on top or popped out, leaves the page or selection it rests on.
    /// Whether it did.
    fn leave_page(&mut self, id: WindowId) -> bool {
        match id {
            WindowId::Monsters => self.monster_rules.leave_page(),
            WindowId::LootEditor => self.loot_editor.leave_page(),
            WindowId::DungeonMap => self.dungeon_window.leave_page(),
            WindowId::RynthVision => self.vision_escape(),
            _ => false,
        }
    }

    /// Whether `key` going down, with Ctrl held or not, is the windows' own and not the game's:
    /// every key while a text box has the keyboard, and the step list's own keys while it does.
    #[must_use]
    pub fn keeps_key(&self, key: usize, ctrl: bool) -> bool {
        self.has_text_focus()
            || (self.is_open(WindowId::Navigation)
                && !self.is_popped(WindowId::Navigation)
                && self.navigation.takes_key(key, ctrl))
    }

    /// Which of the windows' text boxes has the keyboard, taken before the windows are drawn.
    #[must_use]
    pub const fn text_focus_mark(&self) -> (u32, Option<i32>) {
        (self.typing_field, self.book_writing)
    }

    /// The text box that had the keyboard at `mark` lets it go when no focused box was `drawn`:
    /// its window closed or no longer shows it.
    pub fn let_go_undrawn_text(&mut self, mark: (u32, Option<i32>), drawn: bool) {
        if !drawn && self.text_focus_mark() == mark {
            self.typing_field = 0;
            self.book_writing = None;
            self.trade_shop.typing.clear();
            self.timed_typing = None;
        }
    }

    /// Whether any window is open.
    /// Where a stack no open window shows is split, unless the HUD layout moves it: a box over
    /// the main menu, clear of the hotbars.
    #[must_use]
    pub fn ground_split_rect(scale: f32, screen: (f32, f32)) -> Rect {
        Rect::new(
            screen.0 - 376.0 * scale,
            screen.1 - 110.0 * scale,
            360.0 * scale,
            40.0 * scale,
        )
    }

    /// The box a stack no open window shows is split in (on the ground or in a closed pack): the
    /// tooltip's plain ground, the splitter in it. A HUD element; while the layout is being
    /// arranged it shows empty, to be moved.
    pub fn ground_split(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let shown = self.is_open(WindowId::Inventory)
            || (self.is_open(WindowId::Loot)
                && self
                    .loot_shown(state)
                    .is_some_and(|(_, items, _)| self.splitting_one_of(items)));
        let r = Self::ground_split_rect(p.scale, p.screen);
        let k = p.scale;
        if self.part_of_stack().is_none() || shown {
            if self.is_open(WindowId::Layout) {
                crate::ui::layout::stand_in(p, r);
            }
            return;
        }
        kit::plain_ground(p, r);
        if ctx.over(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        self.split_row(
            p,
            ctx,
            Rect::new(r.x + 10.0 * k, r.y + 8.0 * k, r.w - 20.0 * k, 24.0 * k),
            out,
        );
    }

    /// A selection inside the inventory or a chest or corpse is let go when that window closes.
    fn follow_container_selection(&mut self, state: &GameState, out: &mut Outcome) {
        let target = state.target.as_ref().map(|t| t.id);
        let was = std::mem::take(&mut self.shown_items);
        let open = [
            self.is_open(WindowId::Inventory),
            self.is_open(WindowId::Loot),
        ];
        for (held, open) in was.iter().zip(open) {
            if let (Some(held), false, Some(t)) = (held, open, target) {
                if held.contains(&t) {
                    out.requests
                        .push(UiRequest::Select(pyreal_primitives::ObjectId(0)));
                }
            }
        }
        self.shown_items = [
            open[0].then(|| {
                state
                    .pack
                    .iter()
                    .chain(
                        state
                            .side_packs
                            .iter()
                            .flat_map(|(pack, items)| std::iter::once(pack).chain(items.iter())),
                    )
                    .map(|i| i.id)
                    .collect()
            }),
            open[1].then(|| state.loot_items().map(|i| i.id).collect()),
        ];
    }

    /// When the most lately opened of the open windows was opened, if any is open.
    #[must_use]
    pub fn latest_opened_at(&self) -> Option<f64> {
        self.states
            .values()
            .filter(|s| s.open)
            .map(|s| s.opened_at)
            .max_by(f64::total_cmp)
    }

    /// Whether any window is open over the game's window: one popped out is not.
    #[must_use]
    pub fn any_open(&self) -> bool {
        self.states
            .iter()
            .any(|(id, s)| s.open && !self.is_popped(*id))
    }

    #[must_use]
    pub fn is_open(&self, id: WindowId) -> bool {
        self.states.get(&id).is_some_and(|s| s.open)
    }

    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        self.frame_windows(p, ctx, state, out);
        self.frame_over(p, ctx, state, out);
    }

    /// The open windows, bottom first, without what stands over them.
    pub fn frame_windows(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        // Before anything the game holds open asks for its window.
        self.world.features = state.in_world.then_some(state.world_services.features);
        // The game's answers start over at each log-in, so what was asked starts over too.
        if state.player_desc_serial.is_some() && state.player_desc_serial != self.appraisals_login {
            self.appraisals = crate::ui::appraisals::Appraisals::default();
            self.hover_rest = None;
            self.appraisals_login = state.player_desc_serial;
        }
        self.follow_examine(ctx, state, out);
        self.follow_loot(ctx, state, out);
        self.follow_meta();
        self.follow_container_selection(state, out);
        self.follow_split(state, out);
        self.follow_picks(state);
        self.follow_tidy(state, out);
        self.follow_auto_loot(state, out);
        self.follow_filter_assess(state, ctx.time, out);
        // The Shop window opens over the Inventory window opened for it.
        self.follow_shop_bag(p, state, ctx.time);
        self.follow_commerce(ctx, state, out);
        self.follow_social(state, out);
        self.follow_reading(ctx, state, out);
        self.follow_notebook(out);
        self.follow_dailies(ctx.time, state, out);
        self.follow_world(ctx, state, out);
        self.follow_learned_spells(ctx, state);
        self.follow_admin(ctx, state);
        self.follow_bug_report(state);
        for id in std::mem::take(&mut self.pending) {
            // Kept for when the flag comes: it reaches the client after the world does.
            if id == WindowId::Admin && !state.is_admin {
                self.pending.push(id);
                continue;
            }
            // Staggered, so a capture that opens several shows each one.
            self.open(id, ctx.time - 1.0);
        }
        self.tip = None;
        self.tip_alert = None;
        self.tip_colours.clear();
        self.world_teleport(ctx, state, out);
        self.item_notes.follow(p.art, state.era_id);
        self.begin_item_hover();
        if let Some(item) = self.shortcut_item.take() {
            self.hover_item(ctx, &item);
        }
        if !self.is_open(WindowId::LootSorting) {
            self.sort_lit = None;
        }
        // Filter Items belongs to the inventory and closes with it.
        if !self.is_open(WindowId::Inventory) {
            self.close(WindowId::FilterItems);
        }
        self.press_at = (ctx.input.pressed[0] || ctx.input.pressed[1]).then_some(ctx.input.mouse);
        let selected = state.target.as_ref().map(|t| t.id);
        if selected != self.menu_selection {
            self.menu_selection = selected;
            self.item_menu = None;
            self.sort_menu = None;
        }
        // Escape closes the window on top, or leaves the page it rests on, but for what takes it
        // itself: a list, menu, question or text box open in a window here, or what
        // `escape_held` names.
        self.note_number_typing(ctx);
        let capturing = self.escape_held(state)
            || self.has_text_focus()
            || self
                .order
                .iter()
                .any(|w| self.is_open(*w) && !self.is_popped(*w) && self.keeps_escape(*w));
        if !capturing && self.menu_open() && ctx.input.take_key(vk::ESCAPE) {
            // An item menu, its Sort Into list and the split box close before any window.
            self.close_menus();
        } else if !capturing && ctx.input.take_key(vk::ESCAPE) {
            let top = self
                .order
                .iter()
                .rev()
                .find(|w| self.is_open(**w) && !self.is_popped(**w))
                .copied();
            if let Some(top) = top.filter(|w| !self.leave_page(*w)) {
                self.close_by_player(top);
            }
        }
        self.follow_sizes(p);
        self.raise_pressed(ctx.input, p.scale);
        if let Some(r) = ctx.input.pad.raise.take() {
            self.raise_at(r, p.scale);
        }
        let rects = self.rects(p.scale);
        let covers = self.covers(p.scale);
        // Last frame's lists and menus stand where the windows that opened them stand now.
        for popup in &mut ctx.input.popups_last {
            if let Some(at) = rects
                .iter()
                .position(|(w, _)| surface::window(*w, 0).key == popup.by.key)
            {
                popup.by.z = surface::window(rects[at].0, at).z;
            }
        }
        let order: Vec<WindowId> = self.order.clone();
        if !self.is_open(WindowId::Monsters) {
            self.monster_rules.closed();
        }
        if !self.is_open(WindowId::Navigation) {
            self.navigation.closed();
        }
        if !self.is_open(WindowId::DungeonMap) {
            self.dungeon_window.closed();
        }
        if !self.is_open(WindowId::Items) {
            self.item_rules.closed();
        }
        if !self.is_open(WindowId::LootEditor) {
            self.loot_editor.closed();
        }
        if !self.is_open(WindowId::RynthSettings) {
            self.rynth_settings.closed();
        }
        if !self.is_open(WindowId::DirtyFighting) {
            self.dirty_fighting.closed();
        }
        if !self.is_open(WindowId::Camp) {
            self.camp.closed();
        }
        if !self.is_open(WindowId::RynthAi) {
            self.dash_typing = false;
        }
        self.map_picture = None;
        if !self.is_open(WindowId::Map) {
            self.map_closed(p);
        }
        for id in order {
            self.drawing = None;
            // The HUD draws its own layout window, over the element outlines; a window a plugin
            // hides is not drawn.
            if !self.is_open(id) || id == WindowId::Layout || self.retail_hidden.contains(&id) {
                continue;
            }
            // One popped out is drawn on its own window ([`popout`]).
            if self.is_popped(id) {
                continue;
            }
            // The windows over this one take the pointer where they cover it.
            let at = rects
                .iter()
                .position(|(w, _)| *w == id)
                .unwrap_or(rects.len());
            let over = covers.iter().rposition(|(w, _)| *w == id);
            let over = over.map_or(covers.len(), |i| i + 1);
            ctx.input.occluders = covers[over..].iter().map(|(_, r)| *r).collect();
            ctx.input.surface = surface::window(id, at);
            // So do the parts of the HUD kept always on top.
            ctx.input.occluders.extend_from_slice(&self.on_top);
            // The pad's item options and split box are over every window.
            ctx.input.occluders.extend(self.over_boxes());
            ctx.input.occluders.extend(self.pad_menu);
            // An open plugin choice's list is over every window.
            ctx.input.occluders.extend(self.plugins.ui.choice_rect(p));
            let (size, pos) = self.geometry_of(id);
            let k = p.scale;
            let mut s = self.states.get(&id).copied().unwrap_or_default();
            let title = match id {
                WindowId::Plugin(n) => self
                    .plugins
                    .view(n)
                    .map(|v| v.tree.text("title").to_owned())
                    .unwrap_or_default(),
                _ => Self::window_title(p, state, id, size.0 * k),
            };
            let was_open = s.open;
            // A window a plugin put somewhere stands there, the player's own place kept.
            let pinned = self.retail_at.get(&id).copied();
            let left = s.pos;
            if pinned.is_some() {
                s.pos = pinned;
                s.grab = None;
            }
            // A plugin's window takes the size the player gives it by its edges and corners, and
            // has a minimize button where it asks for one.
            let size = match id {
                WindowId::Plugin(n) => match self.plugins.view(n).cloned() {
                    Some(view) => {
                        s.minimize = pyreal_plugin_ui::window::minimizable(&view);
                        s.minimized = view.minimized;
                        let at = (pos.0 * k, pos.1 * k);
                        let size = self.plugins.ui.resize(p, &mut ctx.kit, &view, &mut s, at);
                        self.plugin_sizes.insert(n, size);
                        size
                    }
                    None => size,
                },
                WindowId::Lua => self.lua_resize(ctx, &s, size, (pos.0 * k, pos.1 * k), k),
                WindowId::RynthSort => {
                    self.rynth_sort_resize(ctx, &s, size, (pos.0 * k, pos.1 * k), k)
                }
                WindowId::RynthOracle | WindowId::QuestTimers | WindowId::VoidTimers => {
                    self.rynth_oracle_resize(id, ctx, &s, size, (pos.0 * k, pos.1 * k), k)
                }
                id if sizes::least(id).is_some() && pinned.is_none() => {
                    self.size_by_hand(id, p, ctx, &mut s, (pos.0 * k, pos.1 * k))
                }
                _ => size,
            };
            s.pop_out = self.can_pop_out(id);
            // The small map, whose frame shows what is under it, keeps below the vitals.
            if id == WindowId::DungeonMap && self.dungeon_window.settings.small() {
                if let Some(at) = &mut s.pos {
                    at.1 = at.1.max(40.0 * k);
                }
            }
            let win = if id == WindowId::RynthAi && !rynthai::FRAMED {
                let saved = self.rynthai.state.prefs.at;
                let keep = rynthai::keep(&self.rynthai.state);
                rynthai::bare_window(
                    p,
                    ctx,
                    &mut s,
                    size,
                    (pos.0 * k, pos.1 * k),
                    saved,
                    keep,
                    &mut self.rynthai.down,
                )
            } else if let Some(glyph) = rynthai::flat_glyph(id) {
                let frame = pyreal_rynthai_panel::flat::Frame {
                    title: &title,
                    glyph,
                    // The small map's frame is hardly there: only the map stands over the game.
                    opacity: if id == WindowId::DungeonMap && self.dungeon_window.settings.small() {
                        0.05
                    } else {
                        self.rynthai.state.prefs.opacity
                    },
                    size: if rynthai::follows_size(id) {
                        self.size_of(id)
                    } else {
                        100
                    },
                };
                let theme = pyreal_rynthai_panel::theme::Theme::of(
                    ctx,
                    self.options_page.rynth_colours.custom(),
                );
                pyreal_rynthai_panel::flat::window(
                    p,
                    ctx,
                    &mut s,
                    theme,
                    frame,
                    size,
                    (pos.0 * k, pos.1 * k),
                )
            } else {
                kit::window(p, ctx, &mut s, &title, size, (pos.0 * k, pos.1 * k))
            };
            if pinned.is_some() {
                s.pos = left;
            }
            if win.title_doubled {
                self.sizes.own(id);
                if let WindowId::Plugin(n) = id {
                    if let Some(view) = self.plugins.view(n).cloned() {
                        self.plugins.ui.own_size(p, &ctx.kit, &view);
                    }
                }
            }
            // Known to the pad's focus by what the window is, whatever its title says now.
            match id {
                WindowId::Plugin(n) => {
                    ctx.input.nav.rename(&format!("Plugin {n}"));
                    // One its plugin opened of its own accord does not take the pad's focus.
                    if self.plugins.view(n).is_some_and(|v| !v.by_player) {
                        ctx.input.nav.quiet();
                    }
                }
                _ => ctx.input.nav.rename(id.title()),
            }
            // The Shop window takes the pad's focus, not the Inventory window opened for it.
            if self.is_shop_bag(id) {
                ctx.input.nav.quiet();
            }
            // A plugin's window is rolled up and shown whole by its host, which tells its plugin.
            if let (WindowId::Plugin(n), true) = (id, win.minimize) {
                if let Some(v) = self.plugins.view(n) {
                    let input = pyreal_plugin_ui::Input::Minimize {
                        plugin: v.plugin.clone(),
                        window: v.window.clone(),
                        minimized: !v.minimized,
                    };
                    self.plugins.push_input(input);
                }
            }
            // A plugin's window is closed by its plugin: the player's close is the plugin's to
            // hear, and the window stays until the plugin closes it.
            if let (WindowId::Plugin(n), true, false) = (id, was_open, s.open) {
                if let Some(v) = self.plugins.view(n) {
                    let input = pyreal_plugin_ui::Input::Close {
                        plugin: v.plugin.clone(),
                        window: v.window.clone(),
                    };
                    self.plugins.push_input(input);
                }
                s.open = true;
            }
            self.states.insert(id, s);
            if let Some(pip) = win.pop_out_at {
                self.popout_buttons.insert(id, pip);
                if ctx.input.hover(&pip) {
                    self.tip = Some(("Pop Out".to_owned(), Vec::new()));
                }
            }
            self.whole_window_drop(ctx, state, id, win.rect);
            let first = p.list.mark();
            self.window_body(p, ctx, state, id, win.body, out);
            if id == WindowId::DungeonMap && std::mem::take(&mut self.dungeon_window.carried) {
                let (mx, my) = ctx.input.mouse;
                if let Some(s) = self.states.get_mut(&id) {
                    s.grab = Some((mx - win.rect.x, my - win.rect.y));
                }
            }
            if pinned.is_none() {
                self.sizes.drawn(id, &mut p.list.quads[first..]);
                self.size_marks(id, p, ctx, win.rect, false);
            }
            if win.pop_out {
                self.pop_out(id);
            }
        }
        ctx.input.occluders.clear();
        ctx.input.surface = surface::OVER_WINDOWS;
    }

    /// What an item of the player's let go anywhere on window `id`, `rect` big, does, under what
    /// the places in it take themselves: on the shop's, and on the DreamWeave window's Mule page
    /// while a mule is open, it goes on the sell list, which is turned to.
    fn whole_window_drop(
        &mut self,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        id: WindowId,
        rect: Rect,
    ) {
        let own = |d: &crate::ui::Drag| {
            d.lands_in_world()
                && !state
                    .shop
                    .iter()
                    .flat_map(|s| &s.stock)
                    .any(|r| r.item == d.item)
        };
        if !ctx.drag.as_ref().is_some_and(own) {
            return;
        }
        let onto = match id {
            WindowId::Vendor => kit::Drop::Sell,
            WindowId::DreamWeave => self.dreamweave.drop_on(state),
            _ => return,
        };
        if onto == kit::Drop::Sell && self.vendor_tab != 1 && ctx.over(&rect) {
            self.vendor_tab = 1;
            self.vendor_filter_menu = None;
        }
        ctx.drops.push((rect, Some(onto)));
    }

    /// Window `id`'s contents in `body`, on the game's window or its own.
    fn window_body(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        id: WindowId,
        body: Rect,
        out: &mut Outcome,
    ) {
        self.drawing = Some(id);
        match id {
            WindowId::Character => self.character(p, ctx, state, body, out),
            WindowId::Inventory => self.inventory(p, ctx, state, body, out),
            WindowId::Actions => self.actions(p, ctx, state, body, out),
            WindowId::Social => self.social(p, ctx, state, body, out),
            WindowId::Allegiance => self.allegiance(p, ctx, state, body, out),
            WindowId::Map => self.map(p, ctx, state, body, out),
            WindowId::Options => self.options(p, ctx, state, body, out),
            WindowId::Layout => {}
            WindowId::Examine => self.examine(p, ctx, state, body, out),
            WindowId::Loot => self.loot(p, ctx, state, body, out),
            WindowId::Vendor => self.vendor(p, ctx, state, body, out),
            WindowId::Trade => self.trade(p, ctx, state, body, out),
            WindowId::Journal => self.journal(p, ctx, state, body, out),
            WindowId::Book => self.book(p, ctx, state, body, out),
            WindowId::Salvage => self.salvage(p, ctx, state, body, out),
            WindowId::Maintenance => self.maintenance(p, ctx, state, body, out),
            WindowId::House => self.house(p, ctx, state, body, out),
            WindowId::GameCenter => self.chess(p, ctx, state, body, out),
            WindowId::Barber => self.barber(p, ctx, state, body, out),
            WindowId::SpellInfo => self.spell_info(p, ctx, state, body, out),
            WindowId::Vitae => self.vitae(p, ctx, state, body),
            WindowId::Burden => self.burden(p, ctx, state, body),
            WindowId::Admin => self.admin_window(p, ctx, state, body, out),
            WindowId::BugReport => self.bug_report_window(p, ctx, body),
            WindowId::LootSorting => self.loot_sorting_window(p, ctx, state, body, out),
            WindowId::FilterItems => self.filter_items_window(p, ctx, state, body),
            WindowId::Enlightenment => self.enlightenment_window(p, ctx, state, body),
            WindowId::Augmentations => self.augmentations_window(p, ctx, state, body),
            WindowId::AwayReport => self.away_report_window(p, ctx, body),
            WindowId::PlayerShop => self.player_shop_window(p, ctx, body),
            WindowId::RynthAi => {
                self.rynthai_window(p, ctx, state, body, out);
                self.dash_typing = pyreal_rynthai_panel::drawers::typing(ctx.time)
                    || pyreal_rynthai_panel::hunt::typing(ctx.time);
            }
            WindowId::Monsters => self.monster_rules_window(p, ctx, state, body),
            WindowId::Navigation => self.navigation_window(p, ctx, state, body),
            WindowId::DungeonMap => self.dungeon_map_window(p, ctx, state, body, out),
            WindowId::DungeonAtlas => self.dungeon_atlas_window(p, ctx, state, body),
            WindowId::Items => self.item_rules_window(p, ctx, state, body, out),
            WindowId::LootEditor => self.loot_editor_window(p, ctx, state, body),
            WindowId::RynthSettings => self.rynth_settings_window(p, ctx, state, body, out),
            // Never open: [`Windows::open`] turns to the Spellbook's Research tab.
            WindowId::Scribe => {}
            WindowId::CommandButtons => self.command_buttons_window(p, ctx, state, body),
            WindowId::TimedCommands => self.timed_commands_window(p, ctx, body),
            WindowId::ActiveGear => self.active_gear_window(p, ctx, body),
            WindowId::DirtyFighting => self.dirty_fighting_window(p, ctx, state, body),
            WindowId::Camp => self.camp_window(p, ctx, state, body),
            WindowId::Crafting => self.crafting_window(p, ctx, body),
            WindowId::FindFeature => self.find_feature_window(p, ctx, state, body),
            WindowId::GlobalInventory => self.global_inventory_window(p, ctx, state, body),
            WindowId::Translate => self.translate_window(p, ctx, body),
            WindowId::TradeShop => self.trade_shop_window(p, ctx, body),
            WindowId::RynthSort => self.rynth_sort_window(p, ctx, state, body, out),
            WindowId::RynthVision => self.rynth_vision_window(p, ctx, state, body, out),
            WindowId::RynthOracle | WindowId::QuestTimers | WindowId::VoidTimers => {
                self.rynth_oracle_window(id, p, ctx, state, body, out);
            }
            WindowId::Meta => self.meta_window(p, ctx, state, body),
            WindowId::MetaRule => self.meta_rule_window(p, ctx, state, body),
            WindowId::Lua => self.lua_window(p, ctx, body),
            WindowId::DreamWeave => self.dreamweave_window(p, ctx, state, body, out),
            WindowId::Server => self.server_panel(p, ctx, state, body, out),
            WindowId::Plugin(n) => self.plugin_window(p, ctx, n, body),
        }
    }

    /// What stands over every window: the item menu, the split box, a pack being moved and the
    /// windows' tooltip.
    pub fn frame_over(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        self.cast_warning_window(p, ctx);
        let middle = (p.screen.0 / 2.0, p.screen.1 / 2.0);
        self.follow_item_keys(ctx, state, middle, out);
        self.pad_item_boxes(p, ctx, state, out);
        // A pack being moved, carried where the pad's focus is.
        if self.moving_pack.is_none() {
            self.moving_icon = None;
        }
        if let (Some(icon), Some(r)) = (self.moving_icon, ctx.input.pad.focus) {
            crate::ui::draw_lifted(p, &icon, (r.x + r.w / 2.0, r.y + r.h / 2.0));
        }
        // A finger has no pointer to move aside: a tip would lie over the open menu's rows.
        let covers = crate::scale::touch() && self.item_menu.is_some();
        if !self.draw_item_details(p, ctx, state, out) && !covers {
            if let Some((title, lines)) = &self.tip {
                // The windows' own says more than a control's in it.
                ctx.input.tip = None;
                match &self.tip_alert {
                    Some(alert) => {
                        let mut all = lines.clone();
                        all.push(alert.clone());
                        let mut colours = self.tip_line_colours().to_vec();
                        colours.resize(lines.len(), 0);
                        colours.push(crate::ui::colours::ALERT);
                        kit::tooltip_coloured(p, ctx, title, &all, &colours);
                    }
                    None => {
                        let colours = self.tip_line_colours();
                        kit::tooltip_coloured(p, ctx, title, lines, colours);
                    }
                }
            }
        }
    }

    /// The title on window `id`'s bar, `width` wide: its name, but for a book, which carries the
    /// title of the work, and a custom server's window, cut to fit between the bar's ends.
    fn window_title(p: &Painter<'_>, state: &GameState, id: WindowId, width: f32) -> String {
        let work = match id {
            WindowId::Book => state
                .book
                .as_ref()
                .map(|b| b.title.trim())
                .filter(|t| !t.is_empty()),
            WindowId::Server => servers::about(state.server_id.as_deref()).map(|a| a.name),
            _ => None,
        };
        work.map_or_else(
            || id.title().to_owned(),
            |t| {
                let heading = TextStyle::new(Family::Heading, kit::TITLE_POINTS, WHITE);
                p.fit(&heading, t, width - 120.0 * p.scale)
            },
        )
    }

    fn item_slot(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        item: Option<&Item>,
    ) -> bool {
        // The game's own tile, composed as its item lists compose it.
        let icon: Option<Sprite> = item.and_then(|i| p.art.ac_item(i));
        let clicked = kit::icon_slot(p, ctx, r, icon.as_ref(), WHITE);
        if let Some(i) = item {
            // The item's cooldown, swept over its tile as the hotbar sweeps it, for as long as
            // the game holds it.
            if let Some((left, length)) = i.cooldown {
                let seen = self.item_cooldowns.entry(i.id).or_insert((left, ctx.time));
                let left = crate::ui::hud::run_down(seen, left, ctx.time).max(0.0);
                crate::ui::hud::recast_sweep(p, Rect::new(r.x, r.y, r.w, r.w), left, length);
            } else {
                self.item_cooldowns.remove(&i.id);
            }
            if ctx.input.hover(&r) {
                // The whole count, where the tile shows it short.
                let lines = i
                    .stack
                    .filter(|n| *n >= 1000)
                    .map(|n| vec![crate::ui::hud::grouped(u64::from(n))])
                    .unwrap_or_default();
                self.tip = Some((i.name.clone(), lines));
            }
        }
        clicked
    }

    // -----------------------------------------------------------------------------------------
    // Character
    // -----------------------------------------------------------------------------------------

    /// The Character window's tabs, in their order: Titles where the character holds some, and
    /// Sets unless Equipment Sets is turned off.
    #[must_use]
    pub fn character_tabs(&self, state: &GameState) -> Vec<&'static str> {
        let mut labels = vec!["Attributes", "Skills", "Profile"];
        if self.titles_tab_shown(state) {
            labels.push("Titles");
        }
        if self.sets_shown {
            labels.push("Sets");
        }
        labels
    }

    fn character(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        // The figure with its slots around it; the character's sheet on
        // the right.
        // The figure's column at the window's left edge, the sheet taking the rest; the whole of
        // it stood in the middle of the window's height, made smaller to fit there.
        // Each sigil the character has unlocked; with none, no row is kept for them.
        let sigils: Vec<&(&str, u32)> = SIGIL_SLOTS
            .iter()
            .enumerate()
            .filter(|(i, _)| state.sigil_slots & (1 << i) != 0)
            .map(|(_, s)| s)
            .collect();
        // The column's height in layout units: the top row and eight rows of slots, the sigils,
        // then what is held and the gamepad shortcuts, each under its heading.
        let sigil_units = if sigils.is_empty() { 0.0 } else { 42.0 };
        let units = 9.0 * 48.0 - 6.0 + 10.0 + sigil_units + 2.0 * (30.0 + 42.0);
        let u = k.min(body.h / units);
        let slot = 42.0 * u;
        let gap = 6.0 * u;
        let step = slot + gap;
        let rows = 8.0;
        let figure_w = 212.0 * u;
        let gear_w = figure_w + 2.0 * (slot + 10.0 * u);
        let held_gap = 30.0 * u;
        let sigil_row = sigil_units * u;
        let tall = units * u;
        let gear = Rect::new(
            body.x,
            body.y + ((body.h - tall) / 2.0).max(0.0),
            gear_w,
            tall,
        );
        // An item dropped anywhere on the figure or its slots is worn where it goes, as the
        // game's paper doll takes a drop on the figure.
        ctx.drops.push((
            gear,
            Some(pyreal_client_contract::view::DropTarget::EquipCanvas.into()),
        ));
        // The top row over the figure, a column down each side of it, the sigils under it,
        // and what is held in a row of its own at the foot.
        let figure = Rect::new(
            gear.x + slot + 10.0 * u,
            gear.y + step,
            figure_w,
            rows * step - gap,
        );
        kit::figure_ground(p, figure);
        // The doll stands on the window, under whatever is drawn over it, and is seen only
        // inside the frame's bars.
        let inside = kit::figure_inside(p, figure);
        self.doll = Some((inside, p.list.mark()));
        // Dragging the figure turns it; with an item in hand the press is the item's, which a
        // release here wears.
        let free = ctx.drag.is_none();
        let turning = self.doll_turn.step(ctx, k, inside, 0, free);
        if !turning && free && ctx.over_quiet(&inside) {
            self.tip = Some((crate::ui::turn::HINT.to_owned(), Vec::new()));
        }
        let features = state.world_services.features;
        let mut tiles: Vec<(Rect, &(&str, u32))> = Vec::new();
        // The cloak and the trinket only where the world has them.
        let top: Vec<&(&str, u32)> = TOP_SLOTS
            .iter()
            .filter(|(_, mask)| world::doll_slot_surface(*mask).is_none_or(|s| s.offered(features)))
            .collect();
        let centred_row = |n: usize, gap: f32| {
            #[allow(clippy::cast_precision_loss)]
            let w = n as f32 * slot + n.saturating_sub(1) as f32 * gap;
            gear.x + (gear.w - w) / 2.0
        };
        let mut x = centred_row(top.len(), 10.0 * u);
        for s in top {
            tiles.push((Rect::new(x, gear.y, slot, slot), s));
            x += slot + 10.0 * u;
        }
        for (i, s) in LEFT_SLOTS.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = gear.y + (i as f32 + 1.0) * step;
            tiles.push((Rect::new(gear.x, y, slot, slot), s));
        }
        for (i, s) in RIGHT_SLOTS.iter().enumerate() {
            if let Some(s) = s {
                #[allow(clippy::cast_precision_loss)]
                let y = gear.y + (i as f32 + 1.0) * step;
                tiles.push((Rect::new(gear.right() - slot, y, slot, slot), s));
            }
        }
        let sigil_y = figure.bottom() + 10.0 * u;
        let mut x = centred_row(sigils.len(), gap);
        for s in sigils {
            tiles.push((Rect::new(x, sigil_y, slot, slot), s));
            x += step;
        }
        // What is held, spread apart, each under a small heading of its own.
        let held_y = sigil_y + sigil_row + held_gap;
        let heading =
            TextStyle::new(Family::Heading, 15.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let spread = 34.0 * u;
        let mut x = centred_row(HELD_SLOTS.len(), spread);
        for (s, label) in HELD_SLOTS.iter().zip(["WEAPON", "SHIELD", "AMMO"]) {
            p.text_in(
                &heading,
                Rect::new(x - spread / 2.0, held_y - 20.0 * u, slot + spread, 16.0 * u),
                Align::Centre,
                label,
            );
            tiles.push((Rect::new(x, held_y, slot, slot), s));
            x += slot + spread;
        }
        // Under them, the fighting stance's controls to put on the gamepad's hotbars.
        let shortcuts_y = held_y + slot + held_gap;
        p.text_in(
            &heading,
            Rect::new(gear.x, shortcuts_y - 20.0 * u, gear.w, 16.0 * u),
            Align::Centre,
            "GAMEPAD SHORTCUTS",
        );
        stance_controls(
            p,
            ctx,
            state,
            Rect::new(gear.x, shortcuts_y, gear.w, slot),
            out,
            &mut self.tip,
        );
        // Where the item being dragged goes, for the slots that take it themselves.
        let dragged = ctx
            .drag
            .as_ref()
            .filter(|d| d.button.is_none())
            .and_then(|d| d.look.as_ref())
            .map_or(0, |i| i.equip_locations);
        for (r, (name, mask)) in tiles {
            let worn = state.equipped.iter().find(|e| e.worn & mask != 0);
            // A ring, bracelet, necklace, trinket, sigil or what is held goes in the slot it is
            // dropped on, as the game's rules allow there. Elsewhere the figure takes the drop.
            if let Some(target) = slot_drop(*mask, dragged) {
                ctx.drops.push((r, Some(target.into())));
            }
            self.item_tile(p, ctx, state, r, worn, out);
            // With the pad, what is worn is not picked up: confirming on it selects it, and its
            // options (X) take it off.
            if ctx.input.pad.mode.is_some() {
                if let Some(w) = worn {
                    if ctx
                        .drag
                        .as_ref()
                        .is_some_and(|d| d.item == w.id && !d.active)
                    {
                        if let Some(d) = ctx.drag.take() {
                            out.requests.extend(d.on_click);
                        }
                    }
                }
            }
            // An empty slot shows faintly what goes in it.
            if worn.is_none() {
                if let Some((kind, tint)) = placeholder(*mask) {
                    if let Some(ghost) = p.piece(&format!("slot.placeholder.{kind}")) {
                        let at = p
                            .art
                            .piece_value("slot.icon")
                            .filter(|v| v.len() == 3)
                            .unwrap_or_else(|| vec![4.0, 4.0, 40.0]);
                        let u = r.w / 48.0;
                        let icon =
                            Rect::new(r.x + at[0] * u, r.y + at[1] * u, at[2] * u, at[2] * u);
                        p.sprite(&ghost, icon, crate::draw::with_alpha(tint, 0.6));
                    }
                }
            }
            if ctx.input.hover(&r) {
                // The slot's name over what is in it, filled or not.
                let what = worn.map_or_else(|| "Empty".to_owned(), |w| w.name.clone());
                self.tip = Some(((*name).to_owned(), vec![what]));
            }
        }
        // The character's sheet beside the figure's column, taking the rest of the width.
        let sheet_x = gear.right() + DOLL_GAP * k;
        let mid = Rect::new(sheet_x, body.y, body.right() - sheet_x, body.h);
        kit::panel(p, mid, 0.5);
        let head =
            TextStyle::new(Family::Heading, 34.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let body_style =
            TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.text_in(
            &head,
            Rect::new(mid.x, mid.y + 8.0 * k, mid.w, 40.0 * k),
            Align::Centre,
            &state.name,
        );
        let sub = [state.title.as_str(), state.heritage.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("  ·  ");
        p.text_in(
            &small,
            Rect::new(mid.x, mid.y + 50.0 * k, mid.w, 18.0 * k),
            Align::Centre,
            &sub,
        );
        p.text_in(
            &body_style,
            Rect::new(mid.x, mid.y + 70.0 * k, mid.w, 20.0 * k),
            Align::Centre,
            &format!("Level {}", state.level),
        );
        // The tabs keep as far from the panel's sides as its lists do; the tabs overlap each
        // other by a little, which the row's width makes up so the last ends on the margin.
        let labels = self.character_tabs(state);
        let sets_tab = labels.iter().position(|l| *l == "Sets");
        if let Some(t) = sets_tab {
            if std::mem::take(&mut self.equipment_sets.show_tab) {
                self.character_tab = t;
            }
        } else {
            self.equipment_sets.show_tab = false;
        }
        self.character_tab = self.character_tab.min(labels.len() - 1);
        let margin = 12.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let overlap = 4.0 * k * (labels.len() - 1) as f32;
        let tabs = Rect::new(
            mid.x + margin,
            mid.y + 98.0 * k,
            mid.w - 2.0 * margin + overlap,
            26.0 * k,
        );
        kit::tabs_filling_on(
            p,
            ctx,
            tabs,
            kit::panel_page(p, mid),
            &labels,
            &mut self.character_tab,
        );
        let mut y = tabs.bottom() + 14.0 * k;
        let row = |p: &mut Painter<'_>, y: f32, label: &str, value: String| {
            stats::label_and_value(
                p,
                Rect::new(mid.x, y - 3.0 * k, mid.w, 20.0 * k),
                &small,
                mid.x + 20.0 * k,
                label,
                &body_style,
                mid.right() - 20.0 * k,
                &value,
            );
        };
        // Down to the sheet's foot, as the skills' list is, so both footers stand alike.
        let tab_area = Rect::new(mid.x, y - 6.0 * k, mid.w, mid.bottom() - (y - 6.0 * k));
        match self.character_tab {
            0 => self.attributes_tab(p, ctx, state, tab_area, out),
            // The skills' list stands just under the tabs.
            1 => self.skills_tab(
                p,
                ctx,
                state,
                Rect::new(
                    mid.x,
                    tabs.bottom() + 3.0 * k,
                    mid.w,
                    mid.bottom() - tabs.bottom() - 3.0 * k,
                ),
                out,
            ),
            t if Some(t) == sets_tab => self.sets_tab(p, ctx, state, tab_area, out),
            titles::TAB => self.titles_tab(p, ctx, state, tab_area, out),
            _ => {
                row(p, y, "Experience", crate::ui::hud::grouped(state.total_xp));
                y += 20.0 * k;
                row(
                    p,
                    y,
                    "Unassigned",
                    crate::ui::hud::grouped(state.unassigned_xp),
                );
                y += 20.0 * k;
                row(p, y, "Pyreals", crate::ui::hud::grouped(state.pyreals));
                let coins = Rect::new(mid.x, y - 3.0 * k, mid.w, 20.0 * k);
                if let Some(note) = state.pyreals_note().filter(|_| ctx.input.hover(&coins)) {
                    self.tip = Some(("Pyreals".to_owned(), vec![note.to_owned()]));
                }
                y += 20.0 * k;
                if let Some(b) = burden_words(state) {
                    row(p, y, "Burden", b);
                }
                y += 30.0 * k;
                let rest = Rect::new(mid.x, y, mid.w, mid.bottom() - y - 8.0 * k);
                self.profile_extra(p, ctx, state, rest, out);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Inventory
    // -----------------------------------------------------------------------------------------

    fn inventory(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        // The packs down the left, as the game's pack column: the main pack, each side pack and
        // focus in the order they are carried, then the character's free pack places.
        let packs: Vec<(Option<pyreal_primitives::ObjectId>, Option<&Item>)> =
            std::iter::once((state.player_id, None))
                .chain(
                    state
                        .side_packs
                        .iter()
                        .map(|(pack, _)| (Some(pack.id), Some(pack))),
                )
                .collect();
        if self.inventory_bag >= packs.len() {
            self.inventory_bag = 0;
        }
        let slot = 44.0 * k;
        let pitch = sizes::SLOT_PITCH * k;
        let gap = pitch - slot;
        let foot_top = body.bottom() - FOOT_ROOM * k;
        let free = state
            .side_pack_places
            .map_or(0, |c| c.saturating_sub(state.side_packs.len()));
        #[allow(clippy::cast_precision_loss)]
        let column_content = (packs.len() + free) as f32 * pitch - gap;
        // Down to the foot, clear of the splitter; while it scrolls, its bar stands beside its
        // tiles.
        let scroll_bar = (kit::scrollbar_width(p).unwrap_or(4.0) + 2.0) * k;
        let column_h = foot_top - 4.0 * k - body.y;
        let (beside, apart) = if column_content > column_h {
            (scroll_bar + 2.0 * k, 6.0 * k)
        } else {
            (8.0 * k, 14.0 * k)
        };
        let column = Rect::new(body.x, body.y, slot + beside, column_h);
        let column_offset = kit::scroll(p, ctx, column, column_content, &mut self.packs_scroll);
        // The clip leaves the tiles' frames, which stand a little outside them, whole.
        let margin = 4.0 * k;
        p.list.push_clip(Rect::new(
            column.x - margin,
            column.y - margin,
            column.w + 2.0 * margin,
            column.h + 2.0 * margin,
        ));
        let mut pack_rects = Vec::with_capacity(packs.len());
        // A side pack being dragged along the column is put down at the place it is let go on.
        let dragged_pack = ctx
            .drag
            .as_ref()
            .map(|d| d.item)
            .filter(|d| state.side_packs.iter().any(|(p, _)| p.id == *d));
        for (i, (id, pack)) in packs.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                column.x,
                column.y + i as f32 * pitch - column_offset,
                slot,
                slot,
            );
            pack_rects.push(r);
            if r.bottom() < column.y || r.y > column.bottom() {
                ctx.input.nav.note_hidden(r);
                continue;
            }
            // A drop on a pack puts the item in it; a pack, at that place among the packs.
            if let Some(moving) = dragged_pack {
                ctx.drops
                    .push((r, Some(pack_place(state, moving, i).into())));
            } else if let Some(id) = id {
                ctx.drops.push((
                    r,
                    Some(pyreal_client_contract::view::DropTarget::Container(*id).into()),
                ));
            }
            self.pack_tile(p, ctx, state, r, i, *pack, out);
            // While searching or filtering, a pack holding a match is marked and the rest are
            // dimmed.
            if !self.pack_search.trim().is_empty() || self.filtering(state) {
                let (held, _) = self.bag(state, i);
                let matched = held.iter().any(|it| {
                    pack_search::matches(it, self.marks.get(it), &self.pack_search)
                        && self.filter_verdict(state, it) == pack_filter::Verdict::Pass
                });
                if matched {
                    p.fill(
                        Rect::new(r.x + 2.0 * k, r.y + 2.0 * k, 8.0 * k, 8.0 * k),
                        SEARCH_MATCH,
                    );
                } else {
                    p.fill(r, SEARCH_DIM);
                }
            }
        }
        for i in packs.len()..packs.len() + free {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                column.x,
                column.y + i as f32 * pitch - column_offset,
                slot,
                slot,
            );
            if r.bottom() < column.y || r.y > column.bottom() {
                ctx.input.nav.note_hidden(r);
                continue;
            }
            self.free_pack_place(p, ctx, state, r, i, out);
        }
        p.list.pop_clip();
        // The pad's shoulder buttons step through the packs.
        let shown_icon = pack_rects.get(self.inventory_bag).copied();
        ctx.input.nav.steps(pack_rects, self.inventory_bag);
        let pack_id = packs.get(self.inventory_bag).and_then(|(id, _)| *id);
        let (items, capacity) = self.bag(state, self.inventory_bag);
        self.shown_order = items.iter().map(|i| i.id).collect();
        // The open pack's name over its grid.
        let grid_x = column.right() + apart;
        let heading =
            TextStyle::new(Family::Body, 15.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let open_pack = packs.get(self.inventory_bag).and_then(|(_, pack)| *pack);
        let name = open_pack.map_or_else(
            || "Main Pack".to_owned(),
            |pack| self.pack_label(state, pack.id),
        );
        let name = name.as_str();
        // Filter at the heading's right, the search box before it, and the pack's name at the
        // left.
        let filter = Rect::new(
            body.right() - 34.0 * k,
            body.y - 3.0 * k,
            34.0 * k,
            26.0 * k,
        );
        // A narrow window takes from the search box before the name.
        let search_w = (body.right() - grid_x - 282.0 * k).clamp(90.0 * k, 150.0 * k);
        let search = Rect::new(filter.x - 6.0 * k - search_w, filter.y, search_w, filter.h);
        self.filter_button(p, ctx, state, filter);
        // Keep and Junk before the search box: they mark the selection, or the group.
        let junk = Rect::new(search.x - 40.0 * k, search.y, 34.0 * k, search.h);
        let keep = Rect::new(junk.x - 38.0 * k, search.y, 34.0 * k, search.h);
        self.mark_button(p, ctx, state, keep, marks::Mark::Keep);
        self.mark_button(p, ctx, state, junk, marks::Mark::Junk);
        // Tidy before them, where the world allows it.
        let tidy = Rect::new(keep.x - 38.0 * k, search.y, 34.0 * k, search.h);
        let name_end = if self.tidy_button(p, ctx, state, tidy, out) {
            tidy.x
        } else {
            keep.x
        };
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.pack_search,
            &mut self.typing_field,
            PACK_SEARCH_FIELD,
            "Search",
        );
        // The Clear button's own tooltip shows over it.
        let on_clear = !self.pack_search.is_empty() && ctx.input.hover(&kit::clear_rect(search));
        if ctx.input.hover(&search) && !on_clear {
            self.tip = Some((
                "Search".into(),
                vec![
                    "Type part of a name, or a kind such as armor, weapon, salvage, keep or junk."
                        .into(),
                    "Mark an item with the Keep and Junk buttons beside the search box.".into(),
                    "A Keep item shows a green check and a Junk item a red trash can.".into(),
                ],
            ));
        }
        let name_w = name_end - grid_x - 6.0 * k;
        let name_r = Rect::new(grid_x, body.y, name_w, 22.0 * k);
        self.cut_text(p, ctx, &heading, name_r, name);
        // As many columns as fit, the scroll bar's room kept clear beside them.
        let room = body.right() - grid_x - 2.0 * (scroll_bar - gap).max(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a window's columns.
        let cols = (room / pitch).floor().max(1.0) as usize;
        let largest = (0..packs.len())
            .map(|i| self.bag(state, i))
            .map(|(held, capacity)| held.len().max(capacity.unwrap_or(0) as usize))
            .max();
        self.sizes
            .note_inventory(cols, largest.unwrap_or(0).max(MAIN_PACK_SLOTS));
        #[allow(clippy::cast_precision_loss)]
        let grid_w = cols as f32 * pitch;
        let x0 = grid_x + ((body.right() - grid_x) - grid_w).max(0.0) / 2.0;
        let y0 = body.y + 30.0 * k;
        let slots = pack_slots(capacity, items.len(), cols);
        // A pack with no room (a focus) draws no slots, and says so.
        let rows = slots.div_ceil(cols);
        if rows == 0 {
            let note =
                TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
            p.text(
                &note,
                grid_x + 4.0 * k,
                y0 + 6.0 * k,
                "This holds no items.",
            );
        }
        // Whole rows only: the grid stops above the foot, and scrolls through the rest.
        let room = (foot_top - y0).max(pitch);
        let shown_rows = ((room + gap) / pitch).floor().max(1.0);
        let area = Rect::new(grid_x, y0, body.right() - grid_x, shown_rows * pitch - gap);
        #[allow(clippy::cast_precision_loss)]
        let offset = kit::scroll(
            p,
            ctx,
            area,
            rows as f32 * pitch - gap,
            &mut self.inventory_scroll,
        );
        // For the pad the pack's contents are what the window is for: it opens inside them, and
        // a step back goes to the pack's icon.
        if rows > 0 {
            let input = &mut *ctx.input;
            input.nav.list_inside(area, shown_icon, &input.occluders);
        }
        // A drop in the grid's empty space goes into this pack.
        if let Some(pack) = pack_id {
            ctx.drops.push((
                area,
                Some(pyreal_client_contract::view::DropTarget::Container(pack).into()),
            ));
        }
        let margin = 4.0 * k;
        p.list.push_clip(Rect::new(
            area.x - margin,
            area.y - margin,
            area.w + 2.0 * margin,
            area.h + 2.0 * margin,
        ));
        for i in 0..slots {
            let (c, r) = (i % cols, i / cols);
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::new(
                x0 + c as f32 * pitch,
                y0 + r as f32 * pitch - offset,
                slot,
                slot + 2.0 * k,
            );
            if rect.bottom() < area.y {
                ctx.input.nav.note_hidden(rect);
                continue;
            }
            if rect.y > area.bottom() {
                ctx.input.nav.note_hidden(rect);
                break;
            }
            if let Some(pack) = pack_id {
                ctx.drops.push((
                    rect,
                    Some(Self::slot_drop(ctx, state, pack, items, i).into()),
                ));
            }
            // The pad's focus starts on the first thing in the pack.
            if i == 0 {
                ctx.input.nav.home(rect);
            }
            self.item_tile(p, ctx, state, rect, items.get(i), out);
            if let Some(it) = items.get(i) {
                let verdict = self.filter_verdict(state, it);
                let tile = Rect::new(rect.x, rect.y, rect.w, rect.w);
                if !pack_search::matches(it, self.marks.get(it), &self.pack_search)
                    || verdict != pack_filter::Verdict::Pass
                {
                    p.fill(tile, SEARCH_DIM);
                }
                if verdict == pack_filter::Verdict::Unknown {
                    pack_filter::unknown_mark(p, tile);
                }
            }
        }
        p.list.pop_clip();
        // The splitter, while a stack is selected, wherever it is; a picked group's bar in its
        // place.
        let row = Rect::new(
            body.x + 8.0 * k,
            body.bottom() - 64.0 * k,
            body.w - 16.0 * k,
            24.0 * k,
        );
        if !self.group_bar(p, ctx, state, row, out) {
            self.split_row(p, ctx, row, out);
        }
        // The burden gauge and the count at the foot, clear of the window's frame.
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let foot = body.bottom() - 30.0 * k;
        // The filter's tally while it is on; while a search is typed, how many of what
        // matches are carried.
        let sorting = state.item_run.filter(|r| r.kind == ItemRunKind::Sort);
        let count = if let Some(run) = sorting {
            format!(
                "Sorting new loot: {} left",
                run.total.saturating_sub(run.done)
            )
        } else if let Some(tally) = self.filter_foot(state) {
            tally
        } else if self.pack_search.trim().is_empty() {
            capacity.map_or_else(
                || format!("{} items", items.len()),
                |c| format!("Items {} of {c}", items.len()),
            )
        } else {
            item_counts::search_total(
                state
                    .pack
                    .iter()
                    .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
                    .filter(|i| pack_search::matches(i, self.marks.get(i), &self.pack_search)),
            )
        };
        // The Loot Sorting button under the packs, on the count's line, and the count from the
        // grid's edge.
        let lh = p.line_height(&small);
        let sort_button = Rect::new(
            body.x + (slot - 34.0 * k) / 2.0,
            foot + lh / 2.0 - 13.0 * k,
            34.0 * k,
            26.0 * k,
        );
        self.sort_button(p, ctx, state, sort_button);
        let count_x = grid_x;
        // The gauge gives way in a narrow window before the count does.
        let gauge_w = (body.w - 330.0 * k).clamp(80.0 * k, 180.0 * k);
        let burden_x = body.right() - gauge_w - 70.0 * k;
        let count_end = if state.burden.is_some() {
            burden_x - 10.0 * k
        } else {
            body.right() - 8.0 * k
        };
        let count_r = Rect::new(count_x, foot, count_end - count_x, lh);
        let count = self.cut_text(p, ctx, &small, count_r, &count);
        let count_w = p.measure(&small, &count);
        // An open side pack with rules says what it takes after the count; a click opens Loot
        // Sorting.
        if let Some(takes) = open_pack
            .filter(|_| self.inventory_bag > 0)
            .and_then(|pack| self.pack_takes(state, pack.id))
        {
            let x = count_x + count_w + 14.0 * k;
            let room = count_end - x;
            let text = p.fit(&small, &format!("Takes {takes}."), room);
            let r = Rect::new(x, foot, p.measure(&small, &text), lh);
            let over = ctx.input.hover(&r);
            let style = if over {
                small.colour(ctx.colours.text())
            } else {
                small
            };
            p.text(&style, x, foot, &text);
            if over {
                self.tip = Some((
                    "Loot Sorting".into(),
                    vec!["Click to see and change the rules.".into()],
                ));
                if ctx.input.clicked(&r) {
                    self.open(WindowId::LootSorting, ctx.time);
                }
            }
        }
        if let Some(b) = state.burden {
            p.text(&small, burden_x, foot, "Burden");
            // The gauge centred on the label's line.
            let gauge = Rect::new(
                body.right() - 10.0 * k - gauge_w,
                foot + (lh - 12.0 * k) / 2.0,
                gauge_w,
                12.0 * k,
            );
            kit::gauge(
                p,
                gauge,
                b / 3.0,
                if b > 1.0 { OVER_BURDEN } else { 0xFF6E_CB5C },
            );
            if ctx.input.hover(&gauge) {
                self.tip = Some(("Burden".into(), vec![burden_percent(b)]));
            }
        }
    }

    /// Bag `index`'s items and capacity as the game has it: the player's own for the main pack
    /// (bag 0), each side pack's or focus's for itself.
    fn bag<'s>(&self, state: &'s GameState, index: usize) -> (&'s [Item], Option<u32>) {
        if index == 0 {
            return (&state.pack, state.pack_capacity);
        }
        state
            .side_packs
            .get(index - 1)
            .map_or((&[][..], None), |(pack, items)| {
                let capacity = pack
                    .decoration
                    .and_then(|d| u32::try_from(d.items_capacity).ok());
                (items.as_slice(), capacity)
            })
    }

    /// One pack in the pack column: its own picture (the main pack's word on an empty tile),
    /// how full it is along its foot, and a frame while it is the one open. A click opens it, a
    /// drag carries it (to the shortcut bar, a vendor, the salvage window, another pack), a
    /// double-click uses it and a right-click opens its menu.
    #[allow(clippy::too_many_arguments)]
    fn pack_tile(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        index: usize,
        pack: Option<&Item>,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (items, capacity) = self.bag(state, index);
        let held = items.len();
        // The main pack is the player, drawn as the game's backpack and carried like any pack.
        let pack = pack.or(if index == 0 {
            state.main_pack.as_ref()
        } else {
            None
        });
        let icon: Option<Sprite> = pack.and_then(|i| p.art.ac_item(i));
        // A pack being moved is carried: its place stands empty, and it is drawn lifted where
        // the focus is.
        let moving = pack.is_some_and(|it| self.moving_pack == Some(it.id));
        let pressed = kit::icon_slot(p, ctx, r, icon.as_ref().filter(|_| !moving), WHITE)
            // With the pad, confirming on a pack that holds nothing (a focus) does nothing.
            && !(ctx.input.pad.mode.is_some() && capacity == Some(0) && self.moving_pack.is_none());
        if moving {
            self.moving_icon = icon;
        }
        if pack.is_some_and(items::waiting) {
            p.fill(r, items::WAITING_WASH);
        }
        if icon.is_none() && index == 0 {
            let word =
                TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
            p.text_in(&word, r, Align::Centre, "Main");
        }
        if let Some(c) = capacity.filter(|c| *c > 0) {
            #[allow(clippy::cast_precision_loss)]
            let full = (held as f32 / c as f32).min(1.0);
            let bar = Rect::new(r.x + 4.0 * k, r.bottom() - 6.0 * k, r.w - 8.0 * k, 3.0 * k);
            p.fill(bar, 0xC000_0000);
            p.fill(
                Rect::new(bar.x, bar.y, bar.w * full, bar.h),
                if full >= 1.0 {
                    0xFFE0_6040
                } else {
                    0xFFC8_B27A
                },
            );
        }
        if index == self.inventory_bag {
            p.outline(r, 2.0 * k, 0xFFF0_C860);
        }
        // The pack the rule the pointer rests on in Loot Sorting sends items to.
        if pack.is_some_and(|it| index > 0 && self.sort_lights_pack(it.id)) {
            p.outline(r.inset(-2.0 * k), 2.0 * k, sort::RULED_MARK);
        }

        if let Some(it) = pack.filter(|_| index > 0) {
            self.pack_rule_mark(p, state, it.id, r);
            let lines = self.pack_rule_lines(state, it.id);
            if !lines.is_empty() && ctx.input.hover(&r) {
                let fill = capacity.map_or_else(|| format!("{held}"), |c| format!("{held} of {c}"));
                self.tip = Some((
                    self.pack_label(state, it.id),
                    std::iter::once(fill).chain(lines).collect(),
                ));
            }
        }
        if let Some(it) = pack {
            if state.target.as_ref().is_some_and(|t| t.id == it.id) {
                kit::select_glow(p, r, self.select_pulse, 1.0);
            }
            if ctx.input.double_clicked(&r) {
                *ctx.drag = None;
                // The main pack is the player, who is not used.
                if index != 0 {
                    out.requests.push(UiRequest::Use(it.id));
                }
            } else if ctx.input.right_clicked(&r) {
                // A right-click on a pack, or X in gamepad mode, opens what can be done with it.
                self.open_item_menu(it, Self::menu_anchor(ctx, r));
            }
        }
        // A pack being moved is put down at the place pressed, as a drop on the row of packs.
        if pressed {
            if let Some(moving) = self.moving_pack.take() {
                out.requests.push(pack_move(state, moving, index));
                return;
            }
        }
        if pressed {
            self.inventory_bag = index;
            self.inventory_scroll = 0.0;
            if let Some(it) = pack {
                if state.targeting {
                    out.requests.push(UiRequest::ExecuteTargetItem(it.id));
                } else if ctx.input.pad.mode.is_none() {
                    // With the pad, confirming on a pack shows it; only the mouse drags it.
                    *ctx.drag = Some(crate::ui::Drag {
                        item: it.id,
                        look: Some(it.clone()),
                        spell_look: None,
                        from_shortcut: None,
                        icon: it.ac_icon,
                        origin: ctx.input.mouse,
                        active: false,
                        on_click: Some(UiRequest::Select(it.id)),
                        spell: None,
                        from_spell_slot: None,
                        component: false,
                        stance: None,
                        command: None,
                        button: None,
                    });
                }
            }
        }
        if ctx.input.hover(&r) {
            let name = if index == 0 {
                "Main Pack".to_owned()
            } else {
                pack.map_or_else(String::new, |it| it.name.clone())
            };
            let line = match capacity.filter(|c| *c > 0) {
                Some(c) => format!("{held} / {c}"),
                None if held == 0 => "Holds nothing".to_owned(),
                None => format!("{held} items"),
            };
            self.tip = Some((name, vec![line]));
        }
    }

    /// A free place at `index` of the pack column: a pack let go on it is carried last, and
    /// anything else goes in the main pack.
    fn free_pack_place(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        index: usize,
        out: &mut Outcome,
    ) {
        use pyreal_client_contract::view::DropTarget;
        let pack = ctx
            .drag
            .as_ref()
            .filter(|d| d.look.as_ref().is_some_and(|l| l.container))
            .map(|d| d.item);
        let target = pack.map_or(
            DropTarget::Container(state.player_id.unwrap_or_default()),
            |pack| pack_place(state, pack, index),
        );
        ctx.drops.push((r, Some(target.into())));
        if kit::icon_slot(p, ctx, r, None, WHITE) {
            if let Some(moving) = self.moving_pack.take() {
                out.requests.push(pack_move(state, moving, index));
            }
        }
        if ctx.input.hover(&r) {
            self.tip = Some((
                "Empty pack slot".to_owned(),
                vec!["Drop a pack here to carry it.".to_owned()],
            ));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Spellbook
    // -----------------------------------------------------------------------------------------

    // -----------------------------------------------------------------------------------------
    // Social, allegiance, map
    // -----------------------------------------------------------------------------------------
}

/// What the Character tab shows before a character is in the world.
pub const NO_CHARACTER_NOTE: &str = "The settings on this tab belong to each character. To change them, enter the world with a character.";

/// The Character tab's heading over the client's own switch for the character's map.
pub const MAP_OPTIONS_HEADING: &str = "Map";
/// The switch that pools the character's places found with the world's other characters'.
pub const SHARE_FOUND: &str = "Share Discovered Places";
const SHARE_FOUND_HELP: &str = "All characters sharing maps on this server see each other's \
     discoveries, even across accounts.";

impl Windows {
    /// The character's own options: a switch for each, under its section's heading, each sent to
    /// the server as it changes, with the game's help on hover; then the client's switch for
    /// sharing the character's places found. Out of the world, a note in their place.
    fn character_options_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let area = Rect::new(body.x, body.y + 36.0 * k, body.w, body.h - 40.0 * k);
        let row_h = 28.0 * k;
        // With no character in the world there is nothing to set.
        if !state.in_world {
            self.share_found_box = None;
            let w = area.w - 16.0 * k;
            for (y, line) in (0_u8..).zip(p.wrap(&label, NO_CHARACTER_NOTE, w)) {
                let y = area.y + 4.0 * k + f32::from(y) * 20.0 * k;
                let r = Rect::new(area.x + 8.0 * k, y, w, 20.0 * k);
                p.text_in(&label, r, Align::Left, &line);
            }
            return;
        }
        // The options the world's era has, under the headings that keep any.
        let sections: Vec<(String, Vec<CharacterOption>)> = self
            .character_options
            .iter()
            .map(|(h, options)| {
                let shown: Vec<CharacterOption> = options
                    .iter()
                    .filter(|o| o.needs.met(state.era.as_ref()))
                    .filter(|o| !state.wire_1999 || options::option_on_1999_wire(o.option))
                    .cloned()
                    .collect();
                (h.clone(), shown)
            })
            .filter(|(_, options)| !options.is_empty())
            .collect();
        // The client's own switch for the character, kept with its places found.
        let share = self.discovery.can_share();
        self.share_found_box = None;
        let rows: usize =
            sections.iter().map(|(_, o)| o.len() + 1).sum::<usize>() + if share { 2 } else { 0 };
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.character_scroll);
        p.list.push_clip(area);
        let mut y = area.y - offset;
        for (heading, options) in &sections {
            if y + row_h >= area.y && y <= area.bottom() {
                p.text(&section, area.x + 8.0 * k, y + 4.0 * k, heading);
            }
            y += row_h;
            for o in options {
                if y + row_h >= area.y && y <= area.bottom() {
                    let cb = Rect::new(area.x + 16.0 * k, y + 2.0 * k, 24.0 * k, 24.0 * k);
                    self.options_page.controls.push((o.label.clone(), cb));
                    if let Some(on) = kit::checkbox(p, ctx, cb, state.option(o.option)) {
                        out.requests.push(UiRequest::SetPlayerOption(o.option, on));
                    }
                    let text = Rect::new(cb.right() + 10.0 * k, y, area.w - 60.0 * k, row_h);
                    // The fellowship's option names luminance only on a world that has it.
                    let caption = if o.option
                        == pyreal_client_contract::view::PlayerOption::FellowshipShareXP
                    {
                        pyreal_client_contract::era::fellowship_share_caption(
                            state.era.unwrap_or_default(),
                        )
                        .fallback
                        .to_owned()
                    } else {
                        o.label.clone()
                    };
                    p.text_in(&label, text, Align::Left, &caption);
                    if ctx.input.hover(&text) && !o.help.is_empty() {
                        self.tip = Some((caption, vec![o.help.clone()]));
                    }
                }
                y += row_h;
            }
        }
        if share {
            if y + row_h >= area.y && y <= area.bottom() {
                p.text(&section, area.x + 8.0 * k, y + 4.0 * k, MAP_OPTIONS_HEADING);
            }
            y += row_h;
            if y + row_h >= area.y && y <= area.bottom() {
                let cb = Rect::new(area.x + 16.0 * k, y + 2.0 * k, 24.0 * k, 24.0 * k);
                self.share_found_box = Some(cb);
                if let Some(on) = kit::checkbox(p, ctx, cb, self.discovery.share()) {
                    self.discovery.set_share(on);
                }
                let text = Rect::new(cb.right() + 10.0 * k, y, area.w - 60.0 * k, row_h);
                p.text_in(&label, text, Align::Left, SHARE_FOUND);
                if ctx.input.hover(&text) {
                    self.tip = Some((SHARE_FOUND.to_owned(), vec![SHARE_FOUND_HELP.to_owned()]));
                }
            }
        }
        p.list.pop_clip();
    }
}

/// The fighting stance's five controls in a row over `r`, each to be put on a cross hotbar slot:
/// confirming one starts the bind-to-hotbar notice, and the mouse drags it onto a slot. Each
/// names itself (for the weapon in hand) while the pointer is over it.
fn stance_controls(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    state: &GameState,
    r: Rect,
    out: &mut Outcome,
    tip: &mut Option<(String, Vec<String>)>,
) {
    use crate::ui::hud::cross::{self, CrossBind, PowerAct};
    let k = p.scale;
    let missile = state.combat_mode == pyreal_client_contract::combat_mode::MISSILE;
    let side = r.h;
    let gap = 10.0 * k;
    // The row of tiles stands centred across `r`.
    #[allow(clippy::cast_precision_loss)]
    let count = PowerAct::ALL.len() as f32;
    let left = r.x + ((r.w - (count * side + (count - 1.0) * gap)) / 2.0).max(0.0);
    for (i, act) in PowerAct::ALL.into_iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let tile = Rect::new(
            left + i as f32 * (side + gap),
            r.y + (r.h - side) / 2.0,
            side,
            side,
        );
        if tile.right() > r.right() {
            break;
        }
        let bind = CrossBind::Power(act);
        let pressed = cross::draw_slot(p, ctx, tile, None, Some(bind), missile, false, false);
        if ctx.input.hover(&tile) {
            *tip = Some((act.name(missile).to_owned(), Vec::new()));
        }
        if !pressed {
            continue;
        }
        if ctx.input.pad.mode.is_some() {
            out.bind_to_hotbar = Some(bind);
        } else {
            // Pressed, it can be dragged onto a cross hotbar slot.
            *ctx.drag = Some(crate::ui::Drag {
                item: pyreal_primitives::ObjectId(0),
                look: None,
                spell_look: None,
                from_shortcut: None,
                icon: None,
                origin: ctx.input.mouse,
                active: false,
                on_click: None,
                spell: None,
                from_spell_slot: None,
                component: false,
                stance: Some(act),
                command: None,
                button: None,
            });
        }
    }
}

#[cfg(test)]
mod layering_tests {
    use super::*;
    use crate::ui::input::InputFrame;

    #[test]
    fn a_press_on_a_window_under_another_brings_it_to_the_top() {
        let mut w = Windows::default();
        w.open(WindowId::Inventory, 0.0);
        w.open(WindowId::Character, 0.0);
        let rects = w.rects(1.0);
        assert_eq!(rects.last().map(|(id, _)| *id), Some(WindowId::Character));
        let (_, inv) = rects[0];
        let (_, chara) = rects[1];
        // A point of the inventory that the character window does not cover.
        let x = if inv.right() > chara.right() {
            inv.right() - 2.0
        } else {
            inv.x + 2.0
        };
        let input = InputFrame {
            mouse: (x, inv.y + 50.0),
            pressed: [true, false, false],
            ..InputFrame::default()
        };
        w.raise_pressed(&input, 1.0);
        assert_eq!(
            w.rects(1.0).last().map(|(id, _)| *id),
            Some(WindowId::Inventory)
        );
        // A press on no window changes nothing.
        let input = InputFrame {
            mouse: (-500.0, -500.0),
            pressed: [true, false, false],
            ..InputFrame::default()
        };
        w.raise_pressed(&input, 1.0);
        assert_eq!(
            w.rects(1.0).last().map(|(id, _)| *id),
            Some(WindowId::Inventory)
        );
    }
}

/// A stack's size at the foot of its slot `r`, on the right; nothing for a single thing.
pub fn stack_count(p: &mut Painter<'_>, r: Rect, item: &Item, edge: u32) {
    let Some(n) = item.stack.filter(|n| *n > 1) else {
        return;
    };
    let style = TextStyle::new(Family::Numerals, 10.0, 0xFFFF_FFFF).edge(edge);
    let s = short_count(n);
    let w = p.measure(&style, &s);
    p.text(
        &style,
        r.right() - w - 3.0 * p.scale,
        r.bottom() - 14.0 * p.scale,
        &s,
    );
}

/// A stack's count as a tile shows it: whole up to 999, then in thousands (`1.5K`, `25K`) and
/// millions (`1.2M`).
#[must_use]
pub fn short_count(n: u32) -> String {
    let short = |v: u32, unit: u32, suffix: &str| {
        if v < 10 * unit {
            let tenths = v / (unit / 10);
            if tenths.is_multiple_of(10) {
                format!("{}{suffix}", tenths / 10)
            } else {
                format!("{}.{}{suffix}", tenths / 10, tenths % 10)
            }
        } else {
            format!("{}{suffix}", v / unit)
        }
    };
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => short(n, 1_000, "K"),
        _ => short(n, 1_000_000, "M"),
    }
}

#[cfg(test)]
mod count_tests {
    use super::short_count;

    #[test]
    fn a_stack_of_four_digits_or_more_shows_in_thousands_or_millions() {
        for (n, shown) in [
            (1, "1"),
            (999, "999"),
            (1_000, "1K"),
            (1_500, "1.5K"),
            (9_999, "9.9K"),
            (10_000, "10K"),
            (25_431, "25K"),
            (999_999, "999K"),
            (1_234_567, "1.2M"),
            (12_000_000, "12M"),
        ] {
            assert_eq!(short_count(n), shown, "{n}");
        }
    }
}

#[cfg(test)]
mod slot_tests {
    use super::{placeholder, HELD_SLOTS, LEFT_SLOTS, RIGHT_SLOTS, SIGIL_SLOTS, TOP_SLOTS};
    use pyreal_rules::slots::loc;

    fn slots_of(worn: u32) -> Vec<&'static str> {
        LEFT_SLOTS
            .iter()
            .chain(RIGHT_SLOTS.iter().flatten())
            .chain(TOP_SLOTS.iter())
            .chain(HELD_SLOTS.iter())
            .chain(SIGIL_SLOTS.iter())
            .filter(|(_, mask)| worn & mask != 0)
            .map(|(name, _)| *name)
            .collect()
    }

    #[test]
    fn the_slots_are_the_paper_doll_s_locations_and_a_shirt_is_not_chest_armour() {
        let mut ours: Vec<u32> = LEFT_SLOTS
            .iter()
            .chain(RIGHT_SLOTS.iter().flatten())
            .chain(TOP_SLOTS.iter())
            .chain(HELD_SLOTS.iter())
            .chain(SIGIL_SLOTS.iter())
            .map(|(_, m)| *m)
            .collect();
        let mut doll: Vec<u32> = pyreal_rules::slots::PAPERDOLL_REGIONS
            .iter()
            .map(|(_, m, _)| *m)
            .collect();
        ours.sort_unstable();
        doll.sort_unstable();
        assert_eq!(ours, doll);
        assert_eq!(slots_of(loc::CHEST_WEAR | loc::UPPER_ARM_WEAR), ["Shirt"]);
        assert_eq!(slots_of(loc::CHEST_ARMOR), ["Chest Armor"]);
    }

    #[test]
    fn every_slot_shows_a_placeholder_while_empty() {
        for (name, mask) in LEFT_SLOTS
            .iter()
            .chain(RIGHT_SLOTS.iter().flatten())
            .chain(TOP_SLOTS.iter())
            .chain(HELD_SLOTS.iter())
            .chain(SIGIL_SLOTS.iter())
        {
            assert!(placeholder(*mask).is_some(), "{name}");
        }
    }
}

/// The request that puts pack `moving` down at place `index` of the pack column (0 the main
/// pack's, then the packs beside it): a drop on the row of packs at that place, as the game takes
/// a pack dragged along it, which asks the server to put the pack in the character at that place
/// among its packs.
#[must_use]
pub fn pack_move(
    state: &GameState,
    moving: pyreal_primitives::ObjectId,
    index: usize,
) -> UiRequest {
    UiRequest::DragDrop {
        item: moving,
        target: pack_place(state, moving, index),
    }
}

/// Where pack `moving` is put down at place `index` of the pack column: see [`pack_move`].
#[must_use]
pub fn pack_place(
    state: &GameState,
    moving: pyreal_primitives::ObjectId,
    index: usize,
) -> pyreal_client_contract::view::DropTarget {
    let packs: Vec<pyreal_primitives::ObjectId> =
        state.side_packs.iter().map(|(p, _)| p.id).collect();
    let at = index.saturating_sub(1).min(packs.len());
    // Moved further along, it takes the place it is put on, the packs between moving up: the
    // game puts a pack in front of the one it is dropped on once it has left its old place.
    let old = packs.iter().position(|p| *p == moving);
    let place = if old.is_some_and(|o| o < at) {
        (at + 1).min(packs.len())
    } else {
        at
    };
    pyreal_client_contract::view::DropTarget::ItemListSlot {
        container: state.player_id.unwrap_or_default(),
        under: packs.get(at).copied(),
        index: u32::try_from(place).unwrap_or(0),
        num_ui_items: u32::try_from(packs.len()).unwrap_or(0),
        dragged_is_container: true,
        container_list: true,
    }
}

#[cfg(test)]
mod fit_tests {
    use super::{WindowId, Windows};

    /// A tablet's screen at 200%, with the dashboard's Size as large as it goes: every window,
    /// its close button with it, stays on the screen.
    #[test]
    fn no_window_outgrows_a_touch_screen_whatever_the_dashboards_size() {
        let mut w = Windows {
            canvas: Some((1280.0, 800.0)),
            ..Windows::default()
        };
        w.rynthai.state.prefs.size = 200;
        for id in WindowId::ALL {
            let ((width, height), _) = w.geometry_of(id);
            assert!(
                width <= 1280.0 && height <= 800.0,
                "{id:?}: {width} by {height}"
            );
        }
        // What is drawn in the Lua window is as large as its frame.
        let ((width, _), _) = w.geometry_of(WindowId::Lua);
        w.drawing = Some(WindowId::Lua);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a percent.
        let drawn = WindowId::Lua.geometry().0 .0 * w.drawn_size() as f32 / 100.0;
        assert!((width - drawn).abs() < 0.01, "{width} and {drawn}");
        w.canvas = None;
        let ((width, _), _) = w.geometry_of(WindowId::RynthSettings);
        assert!(
            width > 1280.0,
            "elsewhere the Size is the player's: {width}"
        );
    }
}
