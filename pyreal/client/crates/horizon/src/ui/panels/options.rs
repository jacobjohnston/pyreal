//! Settings: the pages both other interfaces show, from the shared options sheet
//! ([`pyreal_client_contract::options::sheet`]) as this interface sees it, then this interface's
//! own controls and the key bindings.
//!
//! * **Character**: the character's own options, which the server keeps.
//! * **Chat**: the chat input's style and the log window's opacity, active and inactive, across
//!   the top; under them the five tabs listed on the left, and on the right the chosen tab's name,
//!   whether it shows its unread count, whether it is popped out and (but for the main tab) its
//!   opacity so, kept with this interface's settings, then its chat window's channels, which the
//!   server keeps: the same filter the tab's own menu sets.
//! * **Interface**: this interface's scale (Auto, or one of the steps the window offers, with a
//!   note naming the window a larger one needs), UI Blur and the windows' own settings, then the
//!   HUD's.
//! * **Graphics**: the screen (the window's resolution first), the quality presets with the render
//!   scale, then the world's lighting, sky and surfaces, each effect greyed with its reason where
//!   what it needs is off.
//! * **Sound**: the profile's sounds.
//! * **Camera**: how the movement keys move the character, the field of view, which way the pointer
//!   turns the camera, its speeds and limits, how quickly it comes round behind the character and whether
//!   it leans with the ground (the profile's Align Camera to Slope, which the other interfaces'
//!   cameras follow too), and the pad: whether it is read, its sticks' dead zone and its camera
//!   speed.
//! * **Key Bindings**: every bindable action, rebound by pressing the new key.
//!
//! Every sheet row, its caption and where its value is kept is the sheet's; every value shown is
//! the shared store's or the game's, so a change made in another interface shows here. A choice of
//! several is a dropdown box whose list opens over the window.

use pyreal_client_contract::options::auto_quality;
use pyreal_client_contract::options::fidelity;
use pyreal_client_contract::options::names;
use pyreal_client_contract::options::performance;
use pyreal_client_contract::options::render_scale;
use pyreal_client_contract::options::sheet::{self, Impact, PageId, Row, Value};
use pyreal_client_contract::options::store;
use pyreal_client_contract::view::PrefValue;
use pyreal_client_contract::UiRequest;

use super::file_exchange::{Click, FileRequest, Subject};
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::{GameState, KeyRequest, ITEM_ACTIONS, KEY_GROUPS};
use crate::ui::hud::glyphs::{self, Glyph};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The window's tabs, in order.
pub(crate) const TABS: [&str; 7] = [
    "Character",
    "Chat",
    "Interface",
    "Graphics",
    "Sound",
    "Camera",
    "Key Bindings",
];

/// The tab index of each page.
pub mod tab {
    pub const CHARACTER: usize = 0;
    pub const CHAT: usize = 1;
    pub const INTERFACE: usize = 2;
    pub const GRAPHICS: usize = 3;
    pub const SOUND: usize = 4;
    pub const CAMERA: usize = 5;
    pub const KEYS: usize = 6;
}

/// How many keys a row of the key bindings page shows.
pub const KEY_SLOTS: usize = 3;

/// The caption of the window's size, first under Screen.
pub const RESOLUTION_CAPTION: &str = "Resolution";

/// What the window's size does, for its tooltip.
const RESOLUTION_NOTE: &str = if cfg!(target_os = "macos") {
    "Resize the game window here or drag its edges. Retina displays render at twice the width and \
     height. Full screen uses your display's resolution."
} else {
    "Resize the game window here or drag its edges. Full screen uses your display's resolution."
};

/// The caption of the interface scale's row, first under General.
const SCALE_CAPTION: &str = "Interface Scale";

/// What the interface scale does, for its tooltip.
const SCALE_NOTE: &str = "Resize windows, text and the HUD. Auto uses the largest scale that fits.";

/// The caption of the pointer's size row, under the interface scale, and what it does.
pub const CURSOR_SIZE_CAPTION: &str = "Cursor Size";
const CURSOR_SIZE_NOTE: &str =
    "At 100%, the cursor follows your interface and display scaling. Adjust this to make it larger \
     or smaller.";

/// `steps` as the list names them, and which it shows for `chosen`: a value a settings file holds
/// that is none of them stands last, as itself.
fn steps_with(steps: &[f32], chosen: Option<f32>) -> (Vec<f32>, Option<usize>) {
    let mut listed = steps.to_vec();
    let at = chosen.map(|chosen| {
        steps
            .iter()
            .position(|s| (s - chosen).abs() < 0.005)
            .unwrap_or_else(|| {
                listed.push(chosen);
                steps.len()
            })
    });
    (listed, at)
}

/// The caption of the colour scheme's row, under the interface scale, and what it does.
const COLOUR_SCHEME_CAPTION: &str = "Color Scheme";
const COLOUR_SCHEME_NOTE: &str = "Choose colors for windows, the HUD and chat.";

/// The caption of the pop-out switch's row, under the colour scheme, and what it does.
const POPOUTS_CAPTION: &str = "Allow Window Pop-Outs";
const POPOUTS_NOTE: &str = "Add a title bar button to open a panel in its own desktop window. Turn this off to bring all panels back into the game.";

/// The caption of the switch that keeps each character's windows where it left them, and what it
/// does.
pub const REMEMBER_WINDOWS_CAPTION: &str = "Remember Window Layout";
const REMEMBER_WINDOWS_NOTE: &str = "Save open windows, their positions and their sizes for each character. Restore them at login. Turn this off to stop saving and restoring layouts.";

/// The caption of the Interface page's button that resets the windows and the HUD, and what it
/// does.
pub const RESET_LAYOUT_CAPTION: &str = "Reset Layout";
const RESET_LAYOUT_NOTE: &str = "Close all open windows, and reset the layout of your windows and HUD to the defaults. You will be asked to confirm.";
const RESET_LAYOUT_IN_WORLD: &str =
    "You can use Reset Layout after you enter the world with a character.";

/// What Reset Layout's question says it will do, a list line each. Where windows pop out the first
/// two lines speak of those as well, and the last is for the windows of running Lua scripts.
const RESET_LAYOUT_ASKS: &str = "Resetting the layout will:";
const RESET_CLOSES: &str =
    "Close all open windows, including Settings. Chat windows will stay open.";
const RESET_CLOSES_POPPED: &str = "Close all open windows, including Settings and popped-out windows. Chat windows will stay open.";
const RESET_DOCKS: &str =
    "Make popped-out windows open inside the game window the next time you open them.";
const RESET_LAYOUT_STEPS: [&str; 4] = [
    "Reset window positions and sizes to their defaults.",
    "Reset the positions and sizes of HUD elements and chat windows to their defaults.",
    "Turn off Always on Top for HUD elements and chat windows.",
    "Reset the spell bar and the action bar to one row each. Spells and items in the hidden rows will be kept.",
];
const RESET_SHARED: &str = "All of your characters on this computer share the same chat window layout and the same number of spell bar and action bar rows. The reset will change the chat window layout and the number of rows for all of those characters.";
const RESET_LEAVES_SCRIPTS: &str =
    "Windows opened by Lua scripts will stay open and will not change.";
const RESET_LAYOUT_LAST: &str = "Your current layout cannot be restored after the reset.";

/// The caption of the status bar style's row, first under HUD, and what it does.
const STATUS_STYLE_CAPTION: &str = "Status Bar Style";
const STATUS_STYLE_NOTE: &str = "Choose what appears on your health, stamina and mana bars.";

/// The caption of the party list size's row, under the status bar style, and what it does.
pub const PARTY_SIZE_CAPTION: &str = "Party List Size";
const PARTY_SIZE_NOTE: &str = "Automatic makes the Party List smaller above 5 members and smaller again above 10. Small and Smallest show each member as one bar, with stamina and mana as thin lines under their health.";

/// The caption of the selection highlight's row, under the party list size, and what it does.
pub const SELECTION_HIGHLIGHT_CAPTION: &str = "Selection Highlight";
const SELECTION_HIGHLIGHT_NOTE: &str = "Whatever you select in the world gets an outline and looks brighter. People, monsters and other players also get a ring on the ground, and so does your own character. Off for Your Character removes all of this only while your own character is selected. Off removes it from everything you select. With any choice, selecting works the same and the target bar shows what you selected.";

/// The captions of the navigation arrows' rows, under the status bar style, and what they do.
pub const NAV_CHARACTER_CAPTION: &str = "Show Navigation Arrow on Ground";
const NAV_CHARACTER_NOTE: &str = "Outside dungeons, an arrow at your feet points to the next macro nav point, journey stop or waypoint, in that order. It matches the Navigation compass.";
pub const NAV_RADAR_CAPTION: &str = "Show Navigation Arrow on Radar";
/// The caption of the waypoint beacon's row, under them, and what it does.
pub const BEACON_CAPTION: &str = "Waypoint Beacon";
const BEACON_NOTE: &str = "Mark your outdoor waypoint with a spiral or pillar of light that fades as you approach. The beacon stays at the waypoint while you follow a route or journey.";
/// The caption of the units' row, last under Navigation, and what it does.
pub const UNITS_CAPTION: &str = "Distance Units";
const UNITS_NOTE: &str = "Use meters and kilometers or feet and miles on the map, radar, range rings, route labels and Navigation card.";
const NAV_RADAR_NOTE: &str = "Outside dungeons, show the Navigation compass direction and distance at the edge of the radar. The Navigation card remains visible regardless of this setting.";

/// The caption of the assess on hover row, under the waypoints, and what it does.
const ASSESS_ON_HOVER_CAPTION: &str = "Identify Items on Hover";
const ASSESS_ON_HOVER_NOTE: &str =
    "Hover over an item in your packs, equipment, loot, trade or vendor window to identify it and refresh its tooltip. When disabled, only previously identified items display details.";

/// The caption of the assess looted items row, under assess on hover, and what it does.
const ASSESS_LOOTED_CAPTION: &str = "Automatically Identify Loot";
const ASSESS_LOOTED_NOTE: &str =
    "Identify new items in your packs, and the items on a corpse or in a chest when you open it. Items in a house's storage chest are not identified automatically. Previously identified items are checked again only after a change, such as a new spell or a change in remaining mana.";

/// The caption of the character backup row, under assess looted items, and what it does.
const CHARACTER_BACKUP_CAPTION: &str = "Character Backup";
const CHARACTER_BACKUP_NOTE: &str =
    "Update this character's ZIP backup at login, every minute during play and at logout. The backup includes character data and inventory, with full details for identified items and names for the rest. Find it in the server's folder under Character Backups, beside your settings.";

/// The key a world's policy turns reconnecting off by.
pub const RECONNECT_FEATURE: &str = "reconnect";

/// The caption of the reconnect row, under character backup, and what it does.
const RECONNECT_CAPTION: &str = "Reconnect After a Lost Connection";
const RECONNECT_NOTE: &str =
    "Sign in again and return to your character when the connection to the server is lost, the server restarts or the computer wakes from sleep. Pyreal tries up to nine times over about ten minutes, and you can cancel at any time. You stay signed out when the server logs you off or refuses the sign-in. Turning this on takes effect the next time you sign in.";

/// The caption of the preview updates' row, last under General, and what it does.
pub const PREVIEW_UPDATES_CAPTION: &str = "Get Preview Updates";
const PREVIEW_UPDATES_NOTE: &str =
    "Update to preview builds as well as full releases. Previews arrive sooner and are more experimental, so some features may be unfinished or broken. After you turn this off, you stay on your current build until a newer full release comes out.";

/// The caption of the Experience Tracker's row, under the HUD heading, and what it does.
const XP_TRACKER_CAPTION: &str = "Experience Tracker";
const XP_TRACKER_NOTE: &str =
    "Track XP/hour, luminance/hour, kills, XP per kill and time to level below the Quest Tracker. Right-click to reset or choose rows.";

/// The caption of the Item Counts row, under the waypoints, and what it does.
const ITEM_COUNTS_CAPTION: &str = "Item Counts";
const ITEM_COUNTS_NOTE: &str =
    "Right-click an item and select Count on Screen to turn on tracking. Counts appear below the Quest Tracker.";

/// The caption of the loot sorting row, under Item Counts, and what it does.
const SORT_LOOT_CAPTION: &str = "Sort New Loot into Packs";
const SORT_LOOT_NOTE: &str =
    "After looting or trading, move new items from your main pack to the side packs your rules specify. Works in any stance. Add a rule with Loot Sorting or Sort Into to enable this.";

/// The caption of the worn-item comparison's row, under assess on hover, and what it does.
const COMPARE_WORN_CAPTION: &str = "Compare With Worn Items";
const COMPARE_WORN_NOTE: &str =
    "Compare items with equipped items automatically. When disabled, hold Shift to compare.";

/// The caption of the skill formula row, under the worn-item comparison, and what it does.
const SKILL_FORMULAS_CAPTION: &str = "Show Skill Formulas";
const SKILL_FORMULAS_NOTE: &str =
    "Hover over a skill in the Character window to see its base formula and current attribute contribution, such as (Strength + Coordination) / 3.";

/// The caption of the rarity colors' row, under the worn-item comparison, and what it does.
pub const RARITY_COLOURS_CAPTION: &str = "Color Items by Rarity";
const RARITY_COLOURS_NOTE: &str =
    "Color item stats, spells and effects by roll rarity. Green marks a good roll, followed by blue, purple and orange for the rarest rolls.";

/// The caption of the equipment sets' row, under the skill formulas, and what it does.
pub const EQUIPMENT_SETS_CAPTION: &str = "Equipment Sets";
const EQUIPMENT_SETS_NOTE: &str =
    "Show the Sets tab and equipment shortcuts. Turning this off keeps your sets and reserves their shortcut slots until you put something else there.";

/// The heading over the options of the server the session is on.
pub const SERVER_HEADING: &str = "Server Specific Interfaces";
/// The caption of DreamWeave's row under it, and what it does.
pub const DREAMWEAVE_CAPTION: &str = "Show DreamWeave Interface";
const DREAMWEAVE_NOTE: &str =
    "Show the DreamWeave window, your DreamWeave map pins, quest markers and other players' debuffs on monsters. The window has quests, banking, the mule vault and leaderboards. Turning this off closes it, hides the rest and stops requests for their data.";

/// The caption of the discovered places' row, under the distance units, and what it does.
pub const ANNOUNCE_PLACES_CAPTION: &str = "Announce Discovered Places";
const ANNOUNCE_PLACES_NOTE: &str =
    "Announce new landmarks, dungeons, portals, Lifestones and Bind Stones in chat. Your map updates even when announcements are off.";

/// The caption of the vendor terms' row, under the rarity colors, and what it does.
pub const VENDOR_TERMS_CAPTION: &str = "Show Vendor Terms";
const VENDOR_TERMS_NOTE: &str =
    "Show vendor prices, accepted items and payout limits beside Buy and Sell. Hover for full terms.";

/// The caption of the monster weaknesses' row, under the skill formulas, and what it does.
pub const MONSTER_WEAKNESSES_CAPTION: &str = "Show Monster Weaknesses";
const MONSTER_WEAKNESSES_NOTE: &str =
    "Hover over a monster's target bar or check Spawns in the Journal to see which damage types work best, when known.";

/// The caption of the corpse loot's row, under the monster weaknesses, and what it does.
pub const CORPSE_LOOT_CAPTION: &str = "Show Corpse Loot";
const CORPSE_LOOT_NOTE: &str =
    "Show a bag beside the selected corpse's name. A tied bag indicates an unopened corpse. After opening, the icon shows whether items remained at the last check.";

/// The caption of the spell dimming row, under loot sorting, and what it does.
const SPELL_DIMMING_CAPTION: &str = "Dim Unready Spells";
const SPELL_DIMMING_NOTE: &str =
    "Spells with missing components appear red. Spells appear dimmed when the target is out of range.";

/// The caption of the combat ammunition row, under spell dimming, and what it does.
const COMBAT_AMMO_CAPTION: &str = "Show Ammunition in Combat";
const COMBAT_AMMO_NOTE: &str =
    "In missile combat, show equipped ammunition and the remaining count above the stance button. For thrown weapons, show how many you are holding.";

/// The caption of the bar lock row, under spell dimming, and what it does.
const BARS_LOCKED_CAPTION: &str = "Lock Bars";
const BARS_LOCKED_NOTE: &str =
    "Click to use spells and shortcuts. Hold Shift while dragging to move or remove them. You can still drag new spells and items onto the bars.";

/// The caption of the effects ending soon row, under the worn-item comparison, and what it does.
const EFFECTS_ENDING_CAPTION: &str = "Effects Ending Soon";
const EFFECTS_ENDING_NOTE: &str =
    "Show expiring buffs and their remaining time below the effect icons, and announce which buff is ending. Debuffs stay visible until they expire.";
/// The caption of the low health warning's row, under the comparison, and what it does.
const LOW_HEALTH_CAPTION: &str = "Low Health Warning";
const LOW_HEALTH_NOTE: &str =
    "At this health threshold, the screen edges turn red and your health bar glows.";

/// The caption of the death recap's row, under the low health warning, and what it does.
const DEATH_RECAP_CAPTION: &str = "Open Journal on Death";
const DEATH_RECAP_NOTE: &str =
    "Open Deaths in the Journal when you die. See what killed you and the last hits you took. The Journal keeps your deaths until you remove them.";

/// The caption of the learned spells' row, under the death recap, and what it does.
pub const LEARNED_SPELL_CAPTION: &str = "Open Spellbook for New Spells";
const LEARNED_SPELL_NOTE: &str =
    "Open the Spellbook to a spell when you learn it. New spells are added to your Spellbook even when this is off.";

/// The caption of the row that opens the Inventory window with the Shop window, under Show Vendor
/// Terms, and what it does.
pub const SHOP_INVENTORY_CAPTION: &str = "Open Inventory With Shop";
const SHOP_INVENTORY_NOTE: &str =
    "When you open a vendor's Shop window, the Inventory window also opens and shows your main pack. Closing the Shop window closes the Inventory window again, unless you moved, resized or popped out the Inventory window while shopping. If the Inventory window is already open, it stays open and does not change.";

/// The Interface tab's experimental heading, its warning and its rows; none are drawn while it has
/// no rows.
const EXPERIMENTAL_HEADING: &str = "Experimental Features";
const EXPERIMENTAL_WARNING: &str = "Experimental features may be incomplete or unstable.";
const EXPERIMENTAL_ROWS: &[Line] = &[];

/// The heading at the bottom of the Interface tab, and the RynthSuite row under it.
const BUILT_IN_HEADING: &str = "Built-In Integrations";
pub const RYNTHSUITE_CAPTION: &str = "Enable RynthSuite";
pub const RYNTHSUITE_NOTE: &str =
    "RynthSuite is an integrated suite of tools for automating combat, buffing, healing, looting and navigation. Create custom hunting routes, configure monster-specific combat rules, explore dungeons automatically and run VTank-compatible metas.";

/// The row under Enable RynthSuite, greyed while that is off.
pub const RYNTHSORT_BAGS_CAPTION: &str = "Use RynthSort for Tidy Pack";
const RYNTHSORT_BAGS_NOTE: &str =
    "Tidy Pack, the broom button in your inventory, sorts all your packs by RynthSort's rules. Right-click it to open RynthSort. When this is off, it tidies the pack you have open. Tidy Pack in a pack's own menu always tidies that pack.";

/// Beside the Item Actions group of the Key Bindings page: what its keys act on.
const ITEM_ACTIONS_NOTE: &str = "Acts on the selected item.";

/// The caption of the chat input's row, at the top of the Chat page, and what it does.
const KEY_LAYOUT_CAPTION: &str = "Key Layout";
const KEY_LAYOUT_NOTE: &str = "Modern uses WASD to move and Q/E to strafe. Classic uses the original AC bindings, including Z/C to strafe and X to back up. Use the buttons below to restore either layout.";

/// The caption of Inverted Camera Keys, beside the key layout, and what it does.
pub const INVERTED_CAMERA_KEYS_CAPTION: &str = "Inverted Camera Keys";
const INVERTED_CAMERA_KEYS_NOTE: &str =
    "Reverse camera rotation and tilt for numpad 4, 6, 8 and 2, and with the Modern key layout also for the arrow keys. Camera keys you set yourself are not reversed.";

/// The key page's button that sets every key to `layout`'s defaults.
const fn use_defaults_caption(layout: crate::options::KeyLayout) -> &'static str {
    match layout {
        crate::options::KeyLayout::Modern => "Use Modern Defaults",
        crate::options::KeyLayout::Classic => "Use Classic Defaults",
    }
}

/// The caption of the chat alert row, and what it does.
const ALERT_SOUND_CAPTION: &str = "Alert Sound";
const ALERT_SOUND_NOTE: &str =
    "Enable Chat Alerts under Sound to hear a chime for tells from other players and, optionally, mentions of your name or keywords. Alerts are off by default. Adjust the volume under Sound. The chime plays at most once every three seconds, even in the background.";

/// The Chat page's switch for the rule under the player's target's death line.
const TARGET_DEATH_LINE: &str = "Draw a Line After My Target's Death";

/// The Chat page's switch for the commands listed over the chat line.
const COMMAND_SUGGESTIONS: &str = "Suggest Commands as I Type";

const CHAT_INPUT_CAPTION: &str = "Chat Input";
const CHAT_INPUT_NOTE: &str =
    "Modern keeps the tell recipient in a separate field for your next message. Classic uses the original AC chat input.";

/// The interface scale's first choice: the largest scale the window offers, up to 200%.
pub const AUTOMATIC_SCALE: &str = "Auto";

/// A dropdown box's list, open over the window.
#[derive(Debug, Clone)]
pub struct OpenMenu {
    /// The caption of the row whose box it opened from.
    pub key: String,
    /// The box, where it was last drawn.
    pub anchor: Rect,
    pub names: Vec<String>,
    /// Each name's tooltip, for a choice the window cannot draw now: drawn dim. Empty for none.
    pub tips: Vec<Option<String>>,
    /// The choice the box shows.
    pub at: usize,
    /// The first row shown of a long list.
    pub top: usize,
}

/// The window's own state.
#[derive(Debug, Default)]
pub struct OptionsState {
    pub tab: usize,
    /// Each page's scroll.
    pub scroll: [f32; TABS.len()],
    /// The key bindings page's group.
    key_group: usize,
    /// The interface scale the player chose; `None` for the automatic one.
    pub scale: Option<f32>,
    /// The pointer's size the player chose, times the size the interface and display give it.
    pub cursor_size: f32,
    /// The window's size in pixels, which says which scales are offered.
    pub window: (f32, f32),
    /// The camera's movement scheme and pointer directions as they stand.
    pub orbit: pyreal_client_runtime::orbit::OrbitSettings,
    /// The pad's settings as they stand.
    pub pad: crate::pad::PadSettings,
    /// Whether the minimap turns with the character.
    pub minimap_rotates: bool,
    /// Whether resting the pointer on an item asks the game to assess it.
    pub assess_on_hover: bool,
    /// Whether looted items and an opened corpse's contents are assessed.
    pub assess_looted: bool,
    /// Whether a record of the character is written at each log in and log out.
    pub character_backup: bool,
    /// Whether a lost connection is signed in to again.
    pub reconnect: bool,
    /// Whether preview builds are offered as updates.
    pub preview_updates: bool,
    /// Whether the Experience Tracker shows on the HUD.
    pub experience_tracker: bool,
    /// Whether item details show what is worn in the same place without Shift held.
    pub compare_worn: bool,
    /// Whether a skill's tooltip shows how attributes make its base.
    pub skill_formulas: bool,
    /// Whether item details color what they grade by rarity.
    pub rarity_colours: bool,
    /// Whether the Sets tab and the sets on the bar are shown.
    pub equipment_sets: bool,
    /// Whether a server's own windows and readings are shown.
    pub server_interfaces: bool,
    /// The Show switch of each other custom server's window.
    pub server_windows: super::servers::Switches,
    /// Whether the chat tells of a notable place joining the map.
    pub announce_places: bool,
    /// Whether the Vendor window shows the vendor's terms.
    pub vendor_terms: bool,
    /// Whether monsters' weaknesses are shown.
    pub monster_weaknesses: bool,
    /// Whether a selected corpse's name has its loot icon.
    pub corpse_loot: bool,
    /// Whether a learned spell opens the Spellbook.
    pub learned_spell_opens: bool,
    /// Whether a vendor's Shop window opens the Inventory window too.
    pub shop_opens_inventory: bool,
    /// Whether windows can be popped out, and whether the host offers it at all.
    pub allow_popouts: bool,
    pub popouts_host: bool,
    /// Whether each character's windows open where it left them.
    pub remember_windows: bool,
    /// Whether spell bar slots dim for a missing component or a target out of range.
    pub spell_dimming: bool,
    /// Whether the ammunition slot shows over the stance button in the missile stance.
    pub combat_ammo: bool,
    /// Whether spells stay where they are on the spell bars.
    pub bars_locked: bool,
    /// Whether Item Counts shows on the HUD.
    pub item_counts: bool,
    /// Whether new loot goes into the packs its rules name.
    pub sort_loot: bool,
    /// How long before its end an effect shows on the HUD.
    pub effects_ending: crate::ui::hud::effects_ending::EndingSoon,
    /// Which combat numbers show.
    pub combat_numbers: crate::ui::combat_numbers::Switches,
    /// How low health falls before the low health warning shows.
    pub low_health: crate::ui::low_health::LowHealthAt,
    /// Whether the Journal opens at its Deaths tab on a death.
    pub death_recap_opens: bool,
    /// Whether RynthSuite is on.
    pub rynthsuite: bool,
    /// Whether the inventory's broom sorts by RynthSort's rules.
    pub rynthsort_bags: bool,
    /// What the vitals' bars read.
    pub status_style: crate::ui::hud::StatusStyle,
    /// How large the party list draws its members.
    pub party_size: crate::ui::hud::party::PartySize,
    /// Which selections are marked in the world.
    pub selection_highlight: crate::ring::SelectionHighlight,
    /// The interface's colours.
    pub colour_scheme: crate::ui::scheme::ColourScheme,
    /// The radar's rings, markers and land.
    pub awareness: crate::ui::awareness::Settings,
    /// Where the way to a waypoint is shown.
    pub waypoint_style: crate::ui::waypoint::WaypointStyle,
    /// The light that stands at the waypoint.
    pub waypoint_beacon: crate::ui::waypoint::BeaconStyle,
    /// Whether distances are told in metres or in feet.
    pub distance_units: crate::ui::waypoint::Units,
    /// Whether a route's points are marked on the ground, and how far from the character.
    pub nav_marks: crate::nav_marks::Settings,
    /// RynthSuite's Theme and the player's own colours.
    pub rynth_colours: crate::rynth_colours::Settings,
    /// RynthSuite's views of the land a character can't cross, which its Settings window sets.
    pub land_view: crate::land_view::Settings,
    /// RynthVision's settings.
    pub vision: crate::rynth_vision::Settings,
    /// How the chat input line works.
    pub chat_style: crate::ui::chat::ChatStyle,
    /// The layout the keys start from.
    pub key_layout: crate::options::KeyLayout,
    /// Whether the camera keys turn and tilt the camera the opposite ways.
    pub inverted_camera_keys: bool,
    /// The layout whose defaults the player asked for, while the page asks whether to use them.
    pub key_layout_asked: Option<crate::options::KeyLayout>,
    /// Reset Layout is being asked about, and was answered with Reset.
    pub layout_reset_asked: bool,
    pub(crate) layout_reset: bool,
    /// The log's tabs and windows as they stand.
    pub chat: crate::chat_tabs::ChatTabs,
    /// What the Chat page shows the settings of: General (`None`) or a tab, by its number.
    pub chat_tab: Option<u32>,
    /// How far the Chat page's list is scrolled.
    pub chat_list_scroll: f32,
    /// How the log reads, as it stands.
    pub chat_look: crate::chat_settings::ChatSettings,
    /// The settings folder, which the chat is saved under.
    pub settings_dir: Option<std::path::PathBuf>,
    /// The chat rules as they stand, and how many of the lines kept each acts on.
    pub chat_rules: crate::chat_rules::ChatRules,
    pub chat_rule_counts: std::collections::BTreeMap<u32, usize>,
    /// The Chat page shows the rules, and the rule chosen among them.
    pub chat_rules_open: bool,
    pub chat_rule: Option<u32>,
    pub chat_rules_scroll: f32,
    /// The line typed to try against the rules, and what the rules do with it.
    pub chat_rule_try: String,
    pub chat_rule_said: String,
    /// The quality preset last chosen, shown while the settings still hold it: presets that set
    /// the same values all match them.
    pub preset: Option<usize>,
    /// The dropdown list open over the window, if one is.
    pub menu: Option<OpenMenu>,
    /// A choice made in a dropdown's list this frame, by its row's caption, for its row to act
    /// on.
    menu_choice: Option<(String, usize)>,
    /// Where each control was drawn this frame, by its caption: what a scripted run or a test
    /// clicks.
    pub controls: Vec<(String, Rect)>,
    /// The art packs, while the host offers them: first under Surfaces & Detail.
    pub art_packs: Option<crate::art_packs::ArtPacksView>,
    /// The Interface tab scrolls to the markers when it next draws.
    seek_markers: bool,
    /// What the player asked of them, for the host.
    pub art_pack_requests: Vec<crate::art_packs::ArtPackRequest>,
}

impl OptionsState {
    /// Where the control captioned `label` was drawn this frame.
    #[must_use]
    pub fn control(&self, label: &str) -> Option<Rect> {
        self.controls
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, r)| *r)
    }

    /// Choose the `i`th name of the open dropdown list, as a click on it would: what a scripted run
    /// does.
    pub fn choose_in_open_list(&mut self, i: usize) {
        if let Some(menu) = self.menu.take() {
            self.menu_choice = Some((menu.key, i));
        }
    }
}

impl Windows {
    /// Open the Options window on its Interface tab, scrolled to the markers: what a map's Markers
    /// button does.
    pub fn show_marker_options(&mut self, now: f64) {
        self.open(super::WindowId::Options, now);
        let page = &mut self.options_page;
        page.tab = tab::INTERFACE;
        page.menu = None;
        page.seek_markers = true;
    }

    pub(super) fn options(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        self.options_page.controls.clear();
        // An open dropdown list takes the presses over it before anything under it is drawn,
        // and a press anywhere else closes it.
        let occluders = ctx.input.occluders.len();
        if let Some(menu) = &self.options_page.menu {
            if kit::dropdown_dismissed(p, ctx, menu.anchor, menu.names.len()) {
                self.options_page.menu = None;
            } else {
                let r = kit::dropdown_list_rect(p, menu.anchor, menu.names.len());
                ctx.input.occluders.push(r);
            }
        }
        let tabs = Rect::new(body.x, body.y, body.w, 26.0 * k);
        if kit::tabs_on(
            p,
            ctx,
            tabs,
            kit::window_page(p, body),
            &TABS,
            &mut self.options_page.tab,
        ) {
            self.options_page.menu = None;
        }
        for (label, r) in TABS
            .iter()
            .zip(kit::tab_rects_shown(p, ctx.input, tabs, &TABS))
        {
            let shown = r.map(|r| ((*label).to_owned(), r));
            self.options_page.controls.extend(shown);
        }
        let area = Rect::new(body.x, body.y + 36.0 * k, body.w, body.h - 40.0 * k);
        match self.options_page.tab {
            tab::CHARACTER => self.character_options_tab(p, ctx, state, body, out),
            tab::CHAT => self.chat_options(p, ctx, state, area, out),
            tab::INTERFACE | tab::GRAPHICS | tab::SOUND => {
                self.client_options(p, ctx, state, area, out);
            }
            tab::CAMERA => self.camera_options(p, ctx, area, out),
            tab::KEYS => self.key_bindings(p, ctx, state, area, out),
            _ => {}
        }
        ctx.input.occluders.truncate(occluders);
        // A choice its row was not drawn to take (its page left) is dropped.
        self.options_page.menu_choice = None;
        // The open list, over the page, its choice acted on by its row next frame.
        if let Some(menu) = self.options_page.menu.as_mut() {
            let names: Vec<&str> = menu.names.iter().map(String::as_str).collect();
            let greyed: Vec<bool> = menu.tips.iter().map(Option::is_some).collect();
            let (chosen, over) = kit::dropdown_list_greyed(
                p,
                ctx,
                menu.anchor,
                &names,
                menu.at,
                &mut menu.top,
                &greyed,
            );
            if let Some(i) = over {
                if let Some(Some(tip)) = menu.tips.get(i) {
                    self.tip = Some((menu.names[i].clone(), vec![tip.clone()]));
                }
            }
            if let Some(i) = chosen {
                let key = menu.key.clone();
                self.options_page.menu = None;
                self.options_page.menu_choice = Some((key, i));
            }
        }
    }

    /// A dropdown box over `r` for the row captioned `key`, showing `names[at]`: a click opens
    /// its list over the window (or closes it). The choice made in its list, the frame after,
    /// when it is not the one shown.
    pub(super) fn dropdown(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        key: &str,
        r: Rect,
        names: &[&str],
        at: usize,
    ) -> Option<usize> {
        self.dropdown_with_tips(p, ctx, key, r, names, at, &[])
    }

    /// [`Self::dropdown`], each name with a tooltip in `tips` drawn dim in the list, still to be
    /// chosen.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dropdown_with_tips(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        key: &str,
        r: Rect,
        names: &[&str],
        at: usize,
        tips: &[Option<String>],
    ) -> Option<usize> {
        let page = &mut self.options_page;
        let open = page.menu.as_ref().is_some_and(|m| m.key == key);
        if open {
            if let Some(m) = page.menu.as_mut() {
                // The box moves with its page's scroll; its list goes with it.
                m.anchor = r;
            }
        }
        let shown = names.get(at).copied().unwrap_or("");
        if kit::dropdown_box(p, ctx, r, shown, open, !names.is_empty()) {
            page.menu = Some(OpenMenu {
                key: key.to_owned(),
                anchor: r,
                names: names.iter().map(|n| (*n).to_owned()).collect(),
                tips: tips.to_vec(),
                at,
                top: at.saturating_sub(kit::DROPDOWN_ROWS / 2),
            });
        }
        // Choosing what it already shows changes nothing.
        page.menu_choice
            .take_if(|(k, _)| k == key)
            .map(|(_, i)| i)
            .filter(|i| *i < names.len() && *i != at)
    }

    /// The window's size: a list of the common sizes the screen holds, the dragged size last
    /// when it is none of them, and the screen's size alone, unchangeable, in full screen.
    fn resolution_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        control: Rect,
        out: &mut Outcome,
    ) {
        use pyreal_client_contract::resolution::{self, WindowSizes};
        self.mark(RESOLUTION_CAPTION, control);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let window = state.window_sizes.unwrap_or_else(|| WindowSizes {
            size: (
                self.options_page.window.0.round() as u32,
                self.options_page.window.1.round() as u32,
            ),
            ..WindowSizes::default()
        });
        let (names, sizes, at) = resolution::choices(&window);
        if window.full_screen {
            kit::dropdown_box(p, ctx, control, &names[0], false, false);
            return;
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        if let Some(i) = self.dropdown(p, ctx, RESOLUTION_CAPTION, control, &names, at) {
            let (w, h) = sizes[i];
            set_preference(
                names::DISPLAY_RESOLUTION,
                PrefValue::Int(store::mode_desc(w, h)),
                out,
            );
        }
    }

    /// The preset suggested for the graphics card, with a button that sets it while it is not
    /// the one in use.
    fn suggested_preset(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        adapter: &auto_quality::Adapter,
        (list, y, row_h): (Rect, f32, f32),
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let suggested = auto_quality::suggest(adapter);
        self.caption(
            p,
            ctx,
            Rect::new(list.x + 16.0 * k, y, list.w * 0.53, row_h),
            list,
            auto_quality::SUGGESTION_CAPTION,
            Some(auto_quality::SUGGESTION_NOTE),
            None,
            None,
        );
        let control = Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
        let label = auto_quality::use_label(adapter);
        let unused = !suggested.in_use(store::inq_value);
        if self.button(p, ctx, control, &label, unused) {
            self.options_page.preset = Some(suggested.0);
            for (name, value) in auto_quality::values_choosing(suggested, adapter) {
                set_preference(name, value, out);
            }
        }
    }

    /// A button, its place noted under its caption.
    pub(super) fn button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        label: &str,
        enabled: bool,
    ) -> bool {
        self.options_page.controls.push((label.to_owned(), r));
        kit::button(p, ctx, r, label, enabled)
    }

    /// Note where the control captioned `label` is.
    fn mark(&mut self, label: &str, r: Rect) {
        self.options_page.controls.push((label.to_owned(), r));
    }

    /// Whether a question of the settings' is up, which takes every press and key: the key
    /// bindings page's, while it waits for a key.
    #[must_use]
    pub fn options_modal(&self, state: &GameState) -> bool {
        self.options_page.key_layout_asked.is_some()
            || state
                .key_bindings
                .as_ref()
                .and_then(|k| k.capture.as_ref())
                .is_some_and(|c| c.question.is_some())
    }

    /// The question the key bindings page asks over everything while it waits for a key.
    pub fn options_questions(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        if let Some(layout) = self.options_page.key_layout_asked {
            let text = format!(
                "Reset key bindings to {name}? The {name} defaults will replace all custom bindings.",
                name = layout.name()
            );
            if let Some(b) = crate::ui::pregame::dialog_box(
                p,
                ctx,
                "Key Bindings",
                &text,
                &["Yes", "No"],
                true,
                0,
            ) {
                self.options_page.key_layout_asked = None;
                if b == 0 {
                    // The layout first, then every row to its defaults, the next frame.
                    out.settings
                        .push(("key-layout".into(), layout.word().into()));
                    out.key_requests.push(KeyRequest::RestoreDefaults);
                }
            }
            return;
        }
        let Some(c) = state.key_bindings.as_ref().and_then(|v| v.capture.as_ref()) else {
            return;
        };
        let (text, buttons): (String, &[&str]) = match &c.question {
            Some(q) => (q.clone(), &["Yes", "No"]),
            None => (
                format!(
                    "Press a key or button for {}.\n\nPress Escape to keep the current binding.",
                    c.caption
                ),
                &["Cancel"],
            ),
        };
        // Waiting for a key, the box takes no key itself, so Enter and Escape can be what is
        // pressed; asking, it is the player's answer it waits for.
        let asking = c.question.is_some();
        let keys = (!asking).then(|| std::mem::take(&mut ctx.input.keys));
        let answer =
            crate::ui::pregame::dialog_box(p, ctx, "Key Bindings", &text, buttons, asking, 0);
        if let Some(keys) = keys {
            ctx.input.keys = keys;
        }
        if let Some(b) = answer {
            out.key_requests.push(if asking {
                KeyRequest::Answer(b == 0)
            } else {
                KeyRequest::Cancel
            });
        }
    }

    // -----------------------------------------------------------------------------------------
    // Chat
    // -----------------------------------------------------------------------------------------

    fn chat_options(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        // The list on the left (General, then the tabs); what the chosen one sets, on the right;
        // Defaults, Add Tab and Remove Tab along the foot.
        let left = area.x + 8.0 * k;
        let width = area.w - 16.0 * k;
        let top = area.y + 4.0 * k;
        let split = Rect::new(
            left,
            top,
            width,
            (area.bottom() - 42.0 * k - top).max(60.0 * k),
        );
        let list_w = (190.0 * k).min(split.w * 0.4);
        let list = Rect::new(split.x, split.y, list_w, split.h);
        let panel = Rect::new(
            list.right() + 12.0 * k,
            split.y,
            split.w - list_w - 12.0 * k,
            split.h,
        );
        self.chat_tab_list(p, ctx, list);
        // Add Tab puts a new tab after the chosen one, in its window; Remove Tab takes the chosen
        // one away, but not the docked window's only tab.
        let foot = area.bottom() - 34.0 * k;
        let add = Rect::new(area.x + 12.0 * k + 150.0 * k, foot, 140.0 * k, 30.0 * k);
        let remove = Rect::new(add.right() + 10.0 * k, foot, 140.0 * k, 30.0 * k);
        // A tab chosen that is not there (yet, as a new one's settings are taken) shows General.
        let chosen = self
            .options_page
            .chat_tab
            .filter(|id| self.options_page.chat.tab(*id).is_some());
        if self.button(p, ctx, add, "Add Tab", true) {
            let window = chosen
                .and_then(|id| self.options_page.chat.tab(id))
                .map_or(0, |t| t.window);
            let id = self.options_page.chat.add(chosen, window);
            out.settings.extend(self.options_page.chat.entries());
            self.options_page.chat_tab = Some(id);
            self.options_page.scroll[tab::CHAT] = 0.0;
        }
        let removable = chosen.is_some_and(|id| self.options_page.chat.can_leave(id));
        if self.button(p, ctx, remove, "Remove Tab", removable) {
            if let Some(id) = chosen {
                if self.options_page.chat.remove(id) {
                    out.settings.extend(self.options_page.chat.entries());
                    self.options_page.chat_tab = None;
                }
            }
        }
        match chosen {
            _ if self.options_page.chat_rules_open => {
                self.chat_rules_page(p, ctx, state, panel, out);
            }
            None => self.chat_general(p, ctx, state, panel, out),
            Some(id) => self.chat_tab_panel(p, ctx, state, id, panel, out),
        }
        let defaults = Rect::new(
            area.x + 12.0 * k,
            area.bottom() - 34.0 * k,
            140.0 * k,
            30.0 * k,
        );
        // The five starting tabs with their channels, docked, and the opacities at their first;
        // the docked window keeps its place and size.
        if self.button(p, ctx, defaults, "Defaults", true) {
            let mut tabs = crate::ui::chat::default_tabs();
            let dock = self.options_page.chat.place(0);
            let place = tabs.place_mut(0);
            place.at = dock.at;
            place.size = dock.size;
            out.settings.extend(tabs.entries());
            self.options_page.chat_tab = None;
        }
    }

    /// The Chat page's list: General, then the tabs, the chosen one lit and one in a window of
    /// its own marked so.
    fn chat_tab_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        kit::well(p, r);
        let inner = r.inset(kit::well_rim(p) + 2.0 * k);
        let heading =
            TextStyle::new(Family::Heading, 16.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let row_h = 30.0 * k;
        let tabs: Vec<(u32, String, u32)> = self
            .options_page
            .chat
            .tabs
            .iter()
            .map(|t| (t.id, t.title(), t.window))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * (tabs.len() + 2) as f32 + 2.0 * 34.0 * k;
        let offset = kit::scroll(
            p,
            ctx,
            inner,
            content,
            &mut self.options_page.chat_list_scroll,
        );
        p.list.push_clip(inner);
        let mut y = inner.y - offset;
        let rule = 1.0_f32.max(k);
        let mut pick: Option<Option<u32>> = None;
        let general = Rect::new(inner.x, y, inner.w, 28.0 * k);
        let rules_open = self.options_page.chat_rules_open;
        kit::list_highlight(
            p,
            general,
            self.options_page.chat_tab.is_none() && !rules_open,
        );
        p.text_in(
            &label,
            Rect::new(
                general.x + 10.0 * k,
                general.y,
                general.w - 14.0 * k,
                general.h,
            ),
            Align::Left,
            "General",
        );
        self.mark("Chat General", general);
        if ctx.over(&general) && ctx.input.clicked(&general) {
            pick = Some(None);
        }
        y += row_h;
        p.text_in(
            &heading,
            Rect::new(inner.x + 8.0 * k, y, inner.w - 8.0 * k, 26.0 * k),
            Align::Left,
            "Tabs",
        );
        p.fill(Rect::new(inner.x, y + 27.0 * k, inner.w, rule), 0x60C8_A050);
        y += 32.0 * k;
        for (n, (id, name, window)) in tabs.iter().enumerate() {
            let row = Rect::new(inner.x, y, inner.w, 28.0 * k);
            kit::list_highlight(
                p,
                row,
                self.options_page.chat_tab == Some(*id) && !rules_open,
            );
            let text = Rect::new(row.x + 10.0 * k, row.y, row.w - 14.0 * k, row.h);
            // A tab in a window of its own has a window mark at the right, its name shortened to
            // leave room.
            let apart = *window != 0;
            let mark = Rect::new(
                text.right() - 14.0 * k,
                row.y + (row.h - 12.0 * k) / 2.0,
                14.0 * k,
                12.0 * k,
            );
            let room = if apart {
                text.w - mark.w - 8.0 * k
            } else {
                text.w
            };
            self.cut_text(
                p,
                ctx,
                &label,
                Rect::new(text.x, text.y, room, text.h),
                name,
            );
            if apart {
                undocked_mark(p, mark, ctx.colours.heading());
                self.mark(&format!("Window Mark {}", n + 1), mark);
                if ctx.over_quiet(&mark) {
                    self.tip = Some((
                        crate::chat_tabs::window_name(*window),
                        vec!["This tab is open in a separate window.".to_owned()],
                    ));
                }
            }
            self.mark(&format!("Tab {}", n + 1), row);
            if ctx.over(&row) && ctx.input.clicked(&row) {
                pick = Some(Some(*id));
            }
            y += row_h;
        }
        // The rules, after the tabs.
        p.text_in(
            &heading,
            Rect::new(inner.x + 8.0 * k, y, inner.w - 8.0 * k, 26.0 * k),
            Align::Left,
            "Rules",
        );
        p.fill(Rect::new(inner.x, y + 27.0 * k, inner.w, rule), 0x60C8_A050);
        y += 32.0 * k;
        let row = Rect::new(inner.x, y, inner.w, 28.0 * k);
        kit::list_highlight(p, row, rules_open);
        let count = self.options_page.chat_rules.rules.len();
        let words = if count == 0 {
            "Rules".to_owned()
        } else {
            format!("Rules  {count}")
        };
        p.text_in(
            &label,
            Rect::new(row.x + 10.0 * k, row.y, row.w - 14.0 * k, row.h),
            Align::Left,
            &words,
        );
        self.mark("Chat Rules", row);
        let rules_picked = ctx.over(&row) && ctx.input.clicked(&row);
        p.list.pop_clip();
        if rules_picked && !rules_open {
            self.options_page.chat_rules_open = true;
            self.options_page.chat_tab = None;
            self.options_page.scroll[tab::CHAT] = 0.0;
            self.options_page.menu = None;
        }
        if let Some(pick) = pick.filter(|p| *p != self.options_page.chat_tab || rules_open) {
            self.options_page.chat_tab = pick;
            self.options_page.chat_rules_open = false;
            self.options_page.scroll[tab::CHAT] = 0.0;
            self.options_page.menu = None;
        }
    }

    /// The Chat page's General, scrolled where it is taller than `r`: the input line's style and
    /// the docked window's two opacities; the text's size, timestamps, how many lines are kept and
    /// bad language; the highlight of lines that mention the player; the alerts; and the chat
    /// file. Where the
    /// world turns the chat settings off, those are greyed with the world's note.
    #[allow(clippy::too_many_lines)]
    fn chat_general(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        use crate::chat_settings::{AlertFor, Highlight, Timestamps, LINES_KEPT, TEXT_SIZES};
        let k = p.scale;
        kit::well(p, r);
        let inner = r.inset(kit::well_rim(p) + 2.0 * k);
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = label.colour(ctx.colours.dim());
        let refusal = state.feature_refusal("chat_settings");
        let row_h = 34.0 * k;
        let rows = 20 + usize::from(refusal.is_some());
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows as f32 + 8.0 * k;
        self.mark("list", inner);
        let offset = kit::scroll(
            p,
            ctx,
            inner,
            content,
            &mut self.options_page.scroll[tab::CHAT],
        );
        let x = inner.x + 10.0 * k;
        let w = inner.w - 20.0 * k - kit::scrollbar_width(p).unwrap_or(4.0) * k;
        let control_x = x + w * 0.5;
        let control_w = w * 0.5;
        p.list.push_clip(inner);
        let mut y = inner.y + 4.0 * k - offset;
        let look = self.options_page.chat_look.clone();
        let caption_at = |y: f32| Rect::new(x, y, w * 0.5, row_h);
        let control_at = |y: f32| Rect::new(control_x, y + 4.0 * k, control_w, 26.0 * k);
        p.text_in(
            &heading,
            Rect::new(x, y, w, row_h),
            Align::Left,
            "Chat Line",
        );
        y += row_h;
        self.caption(
            p,
            ctx,
            caption_at(y),
            r,
            CHAT_INPUT_CAPTION,
            Some(CHAT_INPUT_NOTE),
            None,
            None,
        );
        let input = control_at(y);
        self.mark(CHAT_INPUT_CAPTION, input);
        {
            use crate::ui::chat::ChatStyle;
            let names = ChatStyle::ALL.map(ChatStyle::name);
            let shown = ChatStyle::ALL
                .iter()
                .position(|s| *s == self.options_page.chat_style)
                .unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, CHAT_INPUT_CAPTION, input, &names, shown) {
                out.settings
                    .push(("chat-input".into(), ChatStyle::ALL[i].word().into()));
            }
        }
        y += row_h;
        self.mark(COMMAND_SUGGESTIONS, Rect::new(x, y, 20.0 * k, row_h));
        if let Some(now) = kit::check_row(
            p,
            ctx,
            Rect::new(x, y, w, row_h),
            look.command_suggestions,
            &label,
            COMMAND_SUGGESTIONS,
        ) {
            out.settings
                .push(("chat-command-suggestions".into(), now.to_string()));
        }
        y += row_h;
        for active in [true, false] {
            p.text_in(
                &label,
                caption_at(y),
                Align::Left,
                &opacity_caption(0, active),
            );
            self.opacity_slider(p, ctx, control_at(y), 0, active, out);
            y += row_h;
        }
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Text");
        y += row_h;
        let on = refusal.is_none();
        if let Some(why) = &refusal {
            self.cut_text(p, ctx, &dim, Rect::new(x, y, w, row_h), why);
            y += row_h;
        }
        // A setting the world turns off shows its value, greyed.
        let greyed = |p: &mut Painter<'_>, y: f32, caption: &str, value: &str| {
            p.text_in(&dim, caption_at(y), Align::Left, caption);
            p.text_in(&dim, control_at(y), Align::Left, value);
        };
        if on {
            p.text_in(&label, caption_at(y), Align::Left, "Text Size");
            self.mark("Text Size", control_at(y));
            if let Some(v) = kit::slider_whole(
                p,
                ctx,
                control_at(y),
                look.text_size,
                TEXT_SIZES.0,
                TEXT_SIZES.1,
            ) {
                out.settings
                    .push(("chat-text-size".into(), v.round().to_string()));
            }
        } else {
            greyed(p, y, "Text Size", &look.text_size.to_string());
        }
        y += row_h;
        if on {
            p.text_in(&label, caption_at(y), Align::Left, "Timestamps");
            self.mark("Timestamps", control_at(y));
            let names = Timestamps::ALL.map(Timestamps::name);
            let shown = Timestamps::ALL
                .iter()
                .position(|t| *t == look.timestamps)
                .unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "Timestamps", control_at(y), &names, shown) {
                out.settings
                    .push(("chat-timestamps".into(), Timestamps::ALL[i].word().into()));
            }
        } else {
            greyed(p, y, "Timestamps", look.timestamps.name());
        }
        y += row_h;
        #[allow(clippy::cast_precision_loss)]
        let (least, most) = (LINES_KEPT.0 as f32, LINES_KEPT.1 as f32);
        if on {
            p.text_in(&label, caption_at(y), Align::Left, "Lines Kept");
            self.mark("Lines Kept", control_at(y));
            #[allow(clippy::cast_precision_loss)]
            let kept = look.lines_kept as f32;
            if let Some(v) = kit::slider(p, ctx, control_at(y), kept, least, most) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let n = ((v / 100.0).round() * 100.0) as usize;
                out.settings.push(("chat-lines-kept".into(), n.to_string()));
            }
        } else {
            greyed(p, y, "Lines Kept", &look.lines_kept.to_string());
        }
        y += row_h;
        let check = |y: f32| Rect::new(x, y, w, row_h);
        self.mark("Hide Bad Language", Rect::new(x, y, 20.0 * k, row_h));
        if let Some(now) = kit::check_row(
            p,
            ctx,
            check(y),
            look.hide_bad_language,
            &label,
            "Hide Bad Language",
        ) {
            out.settings
                .push(("chat-hide-bad-language".into(), now.to_string()));
        }
        y += row_h;
        if on {
            self.mark(TARGET_DEATH_LINE, Rect::new(x, y, 20.0 * k, row_h));
            if let Some(now) = kit::check_row(
                p,
                ctx,
                check(y),
                look.target_death_line,
                &label,
                TARGET_DEATH_LINE,
            ) {
                out.settings
                    .push(("chat-target-death-line".into(), now.to_string()));
            }
        } else {
            kit::check_row_greyed(p, check(y), look.target_death_line, &dim, TARGET_DEATH_LINE);
        }
        y += row_h;
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Mentions");
        y += row_h;
        if on {
            self.mark("Highlight My Name", Rect::new(x, y, 20.0 * k, row_h));
            if let Some(now) = kit::check_row(
                p,
                ctx,
                check(y),
                look.highlight_name,
                &label,
                "Highlight My Name",
            ) {
                out.settings
                    .push(("chat-highlight-name".into(), now.to_string()));
            }
        } else {
            kit::check_row_greyed(p, check(y), look.highlight_name, &dim, "Highlight My Name");
        }
        y += row_h;
        if on {
            p.text_in(&label, caption_at(y), Align::Left, "Also Highlight");
            let field = control_at(y);
            self.mark("Also Highlight", field);
            let mut text = look.also_highlight.clone();
            kit::text_box(
                p,
                ctx,
                field,
                &mut text,
                &mut self.typing_field,
                ALSO_HIGHLIGHT_FIELD,
            );
            if text != look.also_highlight {
                out.settings.push(("chat-also-highlight".into(), text));
            }
        } else {
            greyed(p, y, "Also Highlight", &look.also_highlight);
        }
        y += row_h;
        if on {
            p.text_in(&label, caption_at(y), Align::Left, "Highlight Color");
            self.mark("Highlight Color", control_at(y));
            let names = Highlight::ALL.map(Highlight::name);
            let shown = Highlight::ALL
                .iter()
                .position(|c| *c == look.highlight)
                .unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "Highlight Color", control_at(y), &names, shown)
            {
                out.settings.push((
                    "chat-highlight-colour".into(),
                    Highlight::ALL[i].word().into(),
                ));
            }
        } else {
            greyed(p, y, "Highlight Color", look.highlight.name());
        }
        y += row_h;
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Alerts");
        y += row_h;
        self.caption(
            p,
            ctx,
            caption_at(y),
            r,
            ALERT_SOUND_CAPTION,
            Some(ALERT_SOUND_NOTE),
            None,
            None,
        );
        self.mark(ALERT_SOUND_CAPTION, control_at(y));
        let names = AlertFor::ALL.map(AlertFor::name);
        let shown = AlertFor::ALL
            .iter()
            .position(|a| *a == look.alert_sound)
            .unwrap_or(0);
        if let Some(i) = self.dropdown(p, ctx, ALERT_SOUND_CAPTION, control_at(y), &names, shown) {
            out.settings
                .push(("chat-alert-sound".into(), AlertFor::ALL[i].word().into()));
        }
        y += row_h;
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Chat Log");
        y += row_h;
        let folder = self
            .options_page
            .settings_dir
            .as_deref()
            .map(crate::ui::chat::ChatLog::log_folder);
        if on {
            self.mark("Save Chat to a File", Rect::new(x, y, 20.0 * k, row_h));
            if let Some(now) = kit::check_row(
                p,
                ctx,
                check(y),
                look.save_log,
                &label,
                "Save Chat to a File",
            ) {
                out.settings.push(("chat-log".into(), now.to_string()));
            }
        } else {
            kit::check_row_greyed(p, check(y), look.save_log, &dim, "Save Chat to a File");
        }
        let open = Rect::new(
            control_x + control_w - 140.0 * k,
            y + 2.0 * k,
            140.0 * k,
            30.0 * k,
        );
        if self.button(p, ctx, open, "Open Folder", folder.is_some()) {
            if let Some(dir) = &folder {
                pyreal_client_runtime::hitch::open_folder(dir);
            }
        }
        y += row_h;
        p.text_in(
            &dim,
            Rect::new(x, y, w, row_h),
            Align::Left,
            "Each character's chat is saved in one file a day.",
        );
        p.list.pop_clip();
    }

    /// The Chat page's Rules: the rules in the order they run, each with its box and what it does,
    /// the one chosen below them to change, and a box to try a line in. Where the world keeps
    /// rules off, the list is greyed with the world's note.
    #[allow(clippy::too_many_lines)]
    fn chat_rules_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        use crate::chat_rules::{Colouring, Find, Rule, Swatch, Then};
        let k = p.scale;
        kit::well(p, r);
        let inner = r.inset(kit::well_rim(p) + 2.0 * k);
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = label.colour(ctx.colours.dim());
        let row_h = 30.0 * k;
        let x = inner.x + 10.0 * k;
        let w = inner.w - 20.0 * k;
        let mut y = inner.y + 4.0 * k;
        let refusal = state.feature_refusal("chat_rules");
        let on = refusal.is_none();
        let rules = self.options_page.chat_rules.clone();
        let tabs = self.options_page.chat.clone();
        let chosen = self
            .options_page
            .chat_rule
            .filter(|id| rules.rule(*id).is_some());
        // Its heading and the buttons that add, remove and move rules.
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Rules");
        let mut bx = inner.right() - 10.0 * k;
        // A button with an arrow in place of its caption shows its tip under the pointer.
        let mut button = |s: &mut Self,
                          p: &mut Painter<'_>,
                          ctx: &mut Ctx<'_>,
                          caption: &str,
                          arrow: Option<(Glyph, &str)>,
                          usable: bool| {
            let bw = if arrow.is_some() {
                64.0
            } else if caption.len() > 6 {
                124.0
            } else {
                74.0
            } * k;
            bx -= bw + 6.0 * k;
            let b = Rect::new(bx, y + 1.0 * k, bw, row_h - 2.0 * k);
            s.mark(caption, b);
            let Some((glyph, tip)) = arrow else {
                return s.button(p, ctx, b, caption, usable && on);
            };
            let pressed = kit::button(p, ctx, b, "", usable && on);
            kit::glyph_label(p, ctx, b, glyph, "", usable && on, false);
            if ctx.input.hover(&b) {
                s.tip = Some((tip.to_owned(), Vec::new()));
            }
            pressed
        };
        let mut changed = None;
        let down = Some((glyphs::DOWN_ARROW, "Move this rule down"));
        if button(self, p, ctx, "Move Rule Down", down, chosen.is_some()) {
            changed = chosen.map(|id| (id, 1));
        }
        let up = Some((glyphs::UP_ARROW, "Move this rule up"));
        if button(self, p, ctx, "Move Rule Up", up, chosen.is_some()) {
            changed = chosen.map(|id| (id, -1));
        }
        let mut edit = self.options_page.chat_rules.clone();
        let mut dirty = false;
        if let Some((id, by)) = changed {
            edit.shift(id, by);
            dirty = true;
        }
        if button(self, p, ctx, "Remove Rule", None, chosen.is_some()) {
            if let Some(id) = chosen {
                edit.remove(id);
                self.options_page.chat_rule = None;
                dirty = true;
            }
        }
        if button(self, p, ctx, "Add Rule", None, true) {
            let id = edit.add(Rule::new(0));
            self.options_page.chat_rule = Some(id);
            dirty = true;
        }
        y += row_h + 4.0 * k;
        if let Some(why) = &refusal {
            self.cut_text(p, ctx, &dim, Rect::new(x, y, w, row_h), why);
            y += row_h;
        } else {
            // The ready-made rules, each added as an ordinary rule.
            p.text_in(
                &label,
                Rect::new(x, y, w * 0.5, row_h),
                Align::Left,
                "Common Rules",
            );
            let pick = Rect::new(x + w * 0.5, y + 2.0 * k, w * 0.5, 26.0 * k);
            self.mark("Common Rules", pick);
            let common = crate::chat_rules::common();
            let mut names: Vec<&str> = vec!["Choose one to add"];
            names.extend(common.iter().map(|(n, _)| *n));
            if let Some(i) = self.dropdown(p, ctx, "Common Rules", pick, &names, 0) {
                if let Some((_, rule)) = i.checked_sub(1).and_then(|i| common.get(i)) {
                    let id = edit.add(rule.clone());
                    self.options_page.chat_rule = Some(id);
                    dirty = true;
                }
            }
            y += row_h + 4.0 * k;
            // Import and Export, with the last result beside them.
            self.chat_files(ctx.time, out);
            let files = Rect::new(x + w * 0.5, y + 2.0 * k, w * 0.5, 26.0 * k);
            let half = (files.w - 6.0 * k) / 2.0;
            self.mark("Import Rules", Rect::new(files.x, files.y, half, files.h));
            self.mark(
                "Export Rules",
                Rect::new(files.right() - half, files.y, half, files.h),
            );
            if let Some(said) = self.exchange.note(Subject::Chat, ctx.time) {
                let said = said.to_owned();
                self.cut_text(
                    p,
                    ctx,
                    &dim,
                    Rect::new(x, y, w * 0.5 - 8.0 * k, row_h),
                    &said,
                );
            }
            match self.exchange.buttons(p, ctx, files) {
                Click::Import => self
                    .exchange
                    .requests
                    .push(FileRequest::Import(Subject::Chat, &["json"])),
                Click::Export => {
                    let page = &self.options_page;
                    let got = crate::interchange::chat_rules::export_settings(
                        &page.chat_rules,
                        &page.chat,
                        &page.chat_look,
                    );
                    let r = &got.report;
                    self.exchange.requests.push(FileRequest::Export {
                        subject: Subject::Chat,
                        text: got.text,
                        name: "chat_settings.json".to_owned(),
                        done: super::file_exchange::exported(r.kept, r.skipped.len(), "rules"),
                    });
                }
                Click::None => {}
            }
            y += row_h + 4.0 * k;
        }
        // The rules, top to bottom, the chosen one lit.
        let list = Rect::new(
            x,
            y,
            w,
            (row_h * 5.0)
                .min(inner.bottom() - y - row_h * 7.0)
                .max(row_h * 2.0),
        );
        kit::well(p, list);
        let list_inner = list.inset(kit::well_rim(p) + 2.0 * k);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rules.rules.len() as f32;
        let offset = kit::scroll(
            p,
            ctx,
            list_inner,
            content,
            &mut self.options_page.chat_rules_scroll,
        );
        p.list.push_clip(list_inner);
        if rules.rules.is_empty() {
            p.text_in(
                &dim,
                Rect::new(list_inner.x + 8.0 * k, list_inner.y, list_inner.w, row_h),
                Align::Left,
                "Add a rule here or right-click a chat line.",
            );
        }
        for (n, rule) in rules.rules.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rr = Rect::new(
                list_inner.x,
                list_inner.y + row_h * n as f32 - offset,
                list_inner.w,
                row_h,
            );
            kit::list_highlight(p, rr, chosen == Some(rule.id));
            let check = Rect::new(rr.x + 6.0 * k, rr.y, 20.0 * k, rr.h);
            self.mark(&format!("Rule {} On", n + 1), check);
            if on {
                if let Some(now) = kit::check_row(p, ctx, check, rule.on, &label, "") {
                    if let Some(e) = edit.rule_mut(rule.id) {
                        e.on = now;
                        dirty = true;
                    }
                }
            } else {
                kit::check_row_greyed(p, check, rule.on, &dim, "");
            }
            let mut words = rule.summary(&tabs);
            if rule.lacks_tab(&tabs) {
                words.push_str(" (its tab is gone)");
            }
            let text = Rect::new(rr.x + 34.0 * k, rr.y, rr.w - 40.0 * k, rr.h);
            let style = if rule.on && !rule.lacks_tab(&tabs) && on {
                &label
            } else {
                &dim
            };
            let shown = p.fit(style, &words, text.w);
            p.text_in(style, text, Align::Left, &shown);
            self.mark(&format!("Rule {}", n + 1), text);
            if on && ctx.over(&text) && ctx.input.clicked(&text) {
                self.options_page.chat_rule = Some(rule.id);
                self.options_page.menu = None;
            }
        }
        p.list.pop_clip();
        y = list.bottom() + 6.0 * k;
        // The chosen rule, to change.
        if let (Some(id), true) = (chosen, on) {
            let Some(rule) = rules.rule(id).cloned() else {
                return;
            };
            let caption_w = 70.0 * k;
            let half = (w - caption_w - 8.0 * k) / 2.0;
            let first = Rect::new(x + caption_w, y + 2.0 * k, half, 26.0 * k);
            let second = Rect::new(first.right() + 8.0 * k, y + 2.0 * k, half, 26.0 * k);
            let mut set = |f: &dyn Fn(&mut Rule)| {
                if let Some(e) = edit.rule_mut(id) {
                    f(e);
                }
            };
            p.text_in(
                &label,
                Rect::new(x, y, caption_w, row_h),
                Align::Left,
                "Find",
            );
            self.mark("Find", first);
            let names: Vec<&str> = Find::ALL.iter().map(|f| f.name()).collect();
            let at = Find::ALL.iter().position(|f| *f == rule.find).unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "Find", first, &names, at) {
                let find = Find::ALL[i];
                set(&|e| e.find = find);
                dirty = true;
            }
            let mut text = rule.text.clone();
            self.mark("Rule Text", second);
            kit::text_box_holding(
                p,
                ctx,
                second,
                &mut text,
                &mut self.typing_field,
                RULE_TEXT_FIELD,
                Align::Left,
                crate::chat_rules::TEXT_MAX,
            );
            if text != rule.text {
                set(&|e| e.text.clone_from(&text));
                dirty = true;
            }
            y += row_h;
            let first = Rect::new(first.x, y + 2.0 * k, first.w, first.h);
            let second = Rect::new(second.x, y + 2.0 * k, second.w, second.h);
            p.text_in(&label, Rect::new(x, y, caption_w, row_h), Align::Left, "In");
            self.mark("In", first);
            let groups = crate::ui::chat::filter_groups(
                pyreal_client_contract::options::sheet::window::FLOATY_1,
                state.era.as_ref(),
            );
            let mut names: Vec<&str> = vec!["Any Line"];
            names.extend(groups.iter().map(|(c, _)| *c));
            // A rule saved before Magic was split keeps showing it until another is chosen.
            let legacy = crate::ui::chat::MAGIC.0;
            if rule
                .within
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(legacy))
            {
                names.push(legacy);
            }
            let at = rule
                .within
                .as_deref()
                .and_then(|c| names.iter().position(|n| n.eq_ignore_ascii_case(c)))
                .unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "In", first, &names, at) {
                let within = (i > 0).then(|| names[i].to_owned());
                set(&|e| {
                    e.within.clone_from(&within);
                    e.types = 0;
                });
                dirty = true;
            }
            if let Some(words) = rule.types_words() {
                self.cut_text(p, ctx, &dim, second, &format!("Only {words}"));
            }
            y += row_h;
            let first = Rect::new(first.x, y + 2.0 * k, first.w, first.h);
            let second = Rect::new(second.x, y + 2.0 * k, second.w, second.h);
            p.text_in(
                &label,
                Rect::new(x, y, caption_w, row_h),
                Align::Left,
                "Then",
            );
            self.mark("Then", first);
            let names: Vec<&str> = Then::ALL.iter().map(|t| t.name()).collect();
            let at = Then::ALL.iter().position(|t| *t == rule.then).unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "Then", first, &names, at) {
                let then = Then::ALL[i];
                set(&|e| e.then = then);
                dirty = true;
            }
            if matches!(rule.then, Then::MoveTo | Then::AlsoShowIn) {
                self.mark("Rule Tab", second);
                let ids: Vec<u32> = tabs.tabs.iter().map(|t| t.id).collect();
                let titles: Vec<String> =
                    tabs.tabs.iter().map(crate::chat_tabs::Tab::title).collect();
                let mut names: Vec<&str> = vec!["Choose a Tab"];
                names.extend(titles.iter().map(String::as_str));
                let at = rule
                    .tab
                    .and_then(|t| ids.iter().position(|i| *i == t))
                    .map_or(0, |i| i + 1);
                if let Some(i) = self.dropdown(p, ctx, "Rule Tab", second, &names, at) {
                    let tab = i.checked_sub(1).map(|i| ids[i]);
                    set(&|e| e.tab = tab);
                    dirty = true;
                }
            }
            y += row_h;
            let first = Rect::new(first.x, y + 2.0 * k, first.w, first.h);
            let second = Rect::new(second.x, y + 2.0 * k, second.w, second.h);
            p.text_in(
                &label,
                Rect::new(x, y, caption_w, row_h),
                Align::Left,
                "Color",
            );
            self.mark("Color", first);
            let names: Vec<&str> = Colouring::ALL.iter().map(|c| c.name()).collect();
            let at = Colouring::ALL
                .iter()
                .position(|c| *c == rule.colouring)
                .unwrap_or(0);
            if let Some(i) = self.dropdown(p, ctx, "Color", first, &names, at) {
                let colouring = Colouring::ALL[i];
                set(&|e| e.colouring = colouring);
                dirty = true;
            }
            if rule.colouring != Colouring::None {
                self.mark("Swatch", second);
                let names: Vec<&str> = Swatch::ALL.iter().map(|s| s.name()).collect();
                let at = Swatch::ALL
                    .iter()
                    .position(|s| *s == rule.swatch)
                    .unwrap_or(0);
                if let Some(i) = self.dropdown(p, ctx, "Swatch", second, &names, at) {
                    let swatch = Swatch::ALL[i];
                    set(&|e| e.swatch = swatch);
                    dirty = true;
                }
            }
            y += row_h;
            // What it is doing, or why it does nothing.
            let status = if rule.text.is_empty() {
                "Type the words this rule looks for.".to_owned()
            } else if let Some(problem) = (rule.find == Find::Pattern)
                .then(|| crate::chat_rules::pattern_problem(&rule.text))
                .flatten()
            {
                problem
            } else if rule.lacks_tab(&tabs) {
                "Choose the tab this rule sends lines to.".to_owned()
            } else {
                let count = self
                    .options_page
                    .chat_rule_counts
                    .get(&id)
                    .copied()
                    .unwrap_or(0);
                match count {
                    0 => "No lines in your chat history match this rule yet.".to_owned(),
                    1 => "1 line in your chat history matches this rule.".to_owned(),
                    n => format!("{n} lines in your chat history match this rule."),
                }
            };
            self.cut_text(p, ctx, &dim, Rect::new(x, y, w, row_h), &status);
            y += row_h;
        }
        // A line tried against the rules, whatever its channel.
        if on {
            let field = Rect::new(x + 70.0 * k, y + 2.0 * k, w - 70.0 * k, 26.0 * k);
            p.text_in(&label, Rect::new(x, y, 70.0 * k, row_h), Align::Left, "Try");
            self.mark("Try", field);
            let mut tried = self.options_page.chat_rule_try.clone();
            kit::text_box_holding(
                p,
                ctx,
                field,
                &mut tried,
                &mut self.typing_field,
                RULE_TRY_FIELD,
                Align::Left,
                300,
            );
            self.options_page.chat_rule_try.clone_from(&tried);
            y += row_h;
            if !tried.trim().is_empty() {
                let v = crate::chat_rules::Compiled::tried(&edit, &tabs, &tried);
                let tab = |t: u32| {
                    tabs.tab(t)
                        .map(crate::chat_tabs::Tab::title)
                        .unwrap_or_default()
                };
                let number = |id: u32| {
                    edit.rules
                        .iter()
                        .position(|r| r.id == id)
                        .map_or(0, |i| i + 1)
                };
                let said = match v.by {
                    None => {
                        "No rule applies. This message appears in every tab that receives its channel.".to_owned()
                    }
                    Some(by) if v.hidden => {
                        format!(
                            "Rule {} matches this line and hides it.",
                            number(v.decided.unwrap_or(by))
                        )
                    }
                    Some(by) => {
                        let mut words = match v.moved {
                            Some(t) => format!(
                                "Rule {} matches this line and moves it to {}.",
                                number(v.decided.unwrap_or(by)),
                                tab(t)
                            ),
                            None => format!("Rule {} matches this line.", number(by)),
                        };
                        if !v.also.is_empty() {
                            let also: Vec<String> = v.also.iter().map(|t| tab(*t)).collect();
                            words.push_str(&format!(" It also shows in {}.", also.join(", ")));
                        }
                        words
                    }
                };
                let said = self.cut_text(p, ctx, &dim, Rect::new(x, y, w, row_h), &said);
                self.mark("Try Result", Rect::new(x, y, w, row_h));
                self.options_page.chat_rule_said = said;
            }
        }
        if dirty {
            self.options_page.chat_rules = edit.clone();
            out.settings.extend(edit.entries());
        }
    }

    /// Tab `id`'s settings, scrolled where they are taller than `r`: its name, its unread count,
    /// its window and that window's opacities, then its channels.
    #[allow(clippy::too_many_lines)]
    fn chat_tab_panel(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        id: u32,
        r: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        kit::well(p, r);
        let inner = r.inset(kit::well_rim(p) + 2.0 * k);
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = label.colour(ctx.colours.dim());
        let Some(tab) = self.options_page.chat.tab(id).cloned() else {
            return;
        };
        // Every tab offers the groups a floating game window had, Spell Words split off Magic.
        let groups = crate::ui::chat::filter_groups(
            pyreal_client_contract::options::sheet::window::FLOATY_1,
            state.era.as_ref(),
        );
        let refusal = state.feature_refusal("chat_windows");
        let columns = if inner.w >= 330.0 * k { 3 } else { 2 };
        let row_h = 30.0 * k;
        let window_rows = if refusal.is_some() {
            2
        } else if tab.window == 0 {
            1
        } else {
            3
        };
        let lines = 4 + window_rows + groups.len().div_ceil(columns);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * lines as f32 + 8.0 * k;
        self.mark("list", inner);
        let offset = kit::scroll(
            p,
            ctx,
            inner,
            content,
            &mut self.options_page.scroll[tab::CHAT],
        );
        let x = inner.x + 10.0 * k;
        let w = inner.w - 20.0 * k - kit::scrollbar_width(p).unwrap_or(4.0) * k;
        let control_x = x + w * 0.5;
        let control_w = w * 0.5;
        p.list.push_clip(inner);
        let mut y = inner.y + 4.0 * k - offset;
        self.cut_text(p, ctx, &heading, Rect::new(x, y, w, row_h), &tab.title());
        y += row_h;
        // Its name, in a text box.
        p.text_in(&label, Rect::new(x, y, w * 0.4, row_h), Align::Left, "Name");
        let field = Rect::new(control_x, y + 2.0 * k, control_w, 26.0 * k);
        self.mark("Tab Name", field);
        let field_id = TAB_NAME_FIELD + id;
        let kept = tab.name.clone();
        let mut text = kept.clone();
        kit::text_box(p, ctx, field, &mut text, &mut self.typing_field, field_id);
        if text != kept {
            self.options_page.chat.rename(id, &text);
            out.settings.push((format!("chat-tab-{id}"), text));
        } else if self.typing_field != field_id && kept.trim().is_empty() {
            // A name left blank is the tab's own again once the box lets go.
            out.settings.push((format!("chat-tab-{id}"), tab.title()));
        }
        y += row_h;
        let check = |y: f32| Rect::new(x, y, w, row_h);
        self.mark("Unread Count", Rect::new(x, y, 20.0 * k, row_h));
        if let Some(on) = kit::check_row(p, ctx, check(y), tab.unread, &label, "Unread Count") {
            self.options_page.chat.set_unread(id, on);
            out.settings
                .push((format!("chat-tab-{id}-unread"), on.to_string()));
        }
        y += row_h;
        // The window it is in: a choice where the world lets tabs stand in windows of their own.
        p.text_in(
            &label,
            Rect::new(x, y, w * 0.4, row_h),
            Align::Left,
            "Window",
        );
        let pick = Rect::new(control_x, y + 2.0 * k, control_w, 26.0 * k);
        if let Some(why) = refusal {
            p.text_in(&dim, pick, Align::Left, &crate::chat_tabs::window_name(0));
            y += row_h;
            self.cut_text(p, ctx, &dim, Rect::new(x, y, w, row_h), &why);
            y += row_h;
        } else {
            let chat = &self.options_page.chat;
            let mut choices: Vec<Option<u32>> = chat.windows().into_iter().map(Some).collect();
            choices.push(None);
            let names: Vec<String> = choices
                .iter()
                .map(|w| w.map_or_else(|| "New Window".to_owned(), crate::chat_tabs::window_name))
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let shown = choices
                .iter()
                .position(|w| *w == Some(tab.window))
                .unwrap_or(0);
            self.mark("Window", pick);
            if let Some(i) = self.dropdown(p, ctx, "Window", pick, &names, shown) {
                let to = choices[i];
                if to != Some(tab.window) && self.options_page.chat.move_to(id, to).is_some() {
                    out.settings.extend(self.options_page.chat.entries());
                }
            }
            y += row_h;
            let window = self.options_page.chat.tab(id).map_or(0, |t| t.window);
            if window != 0 {
                for active in [true, false] {
                    p.text_in(
                        &label,
                        Rect::new(x, y, w * 0.5, row_h),
                        Align::Left,
                        &opacity_caption(window, active),
                    );
                    let control = Rect::new(control_x, y + 2.0 * k, control_w, 26.0 * k);
                    self.opacity_slider(p, ctx, control, window, active, out);
                    y += row_h;
                }
            }
        }
        // The chat types it shows: the same channels its own menu sets.
        p.text_in(&heading, Rect::new(x, y, w, row_h), Align::Left, "Channels");
        y += row_h;
        let channels = tab
            .channels
            .unwrap_or_else(|| crate::ui::chat::kept_channels(state, id));
        #[allow(clippy::cast_precision_loss)]
        let cell = w / columns as f32;
        for (i, (caption, mask)) in groups.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let cx = x + cell * (i % columns) as f32;
            #[allow(clippy::cast_precision_loss)]
            let cy = y + row_h * (i / columns) as f32;
            let cb = Rect::new(cx, cy, cell - 6.0 * k, row_h);
            self.mark(caption, Rect::new(cb.x, cb.y, 20.0 * k, cb.h));
            let on = channels & mask == *mask;
            if let Some(on) = kit::check_row(p, ctx, cb, on, &label, caption) {
                let now = if on {
                    channels | mask
                } else {
                    channels & !mask
                };
                self.options_page.chat.set_channels(id, now);
                out.settings
                    .push((format!("chat-tab-{id}-channels"), format!("{now:x}")));
            }
        }
        p.list.pop_clip();
    }

    /// Window `window`'s opacity, active or not, in a slider over `control`, shown in percent.
    fn opacity_slider(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        control: Rect,
        window: u32,
        active: bool,
        out: &mut Outcome,
    ) {
        self.mark(&opacity_caption(window, active), control);
        let value = self.options_page.chat.place(window).opacity(active) * 100.0;
        if let Some(v) = kit::slider(p, ctx, control, value, 0.0, 100.0) {
            let v = v / 100.0;
            self.options_page.chat.place_mut(window).opacity[usize::from(!active)] = v;
            out.settings
                .push((crate::chat_tabs::opacity_key(window, active), v.to_string()));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Client
    // -----------------------------------------------------------------------------------------

    fn client_options(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let page_tab = self.options_page.tab;
        let mut rows = client_lines(page_tab, state);
        // Marker Visibility's boxes only while it is Custom.
        if !self.options_page.awareness.custom() {
            rows.retain(|l| !matches!(l, Line::RadarShow(Some(_))));
        }
        // A server's own rows under its switch, only while that is on.
        let here = state.server_id.as_deref();
        let on = if here == Some(super::dreamweave::ID) {
            self.options_page.server_interfaces
        } else {
            self.options_page.server_windows.shows(here)
        };
        if page_tab == tab::INTERFACE && on {
            let heading = |l: &Line| matches!(l, Line::Heading(t) if *t == SERVER_HEADING);
            if let (Some((_, under)), Some(at)) =
                (server_options(state), rows.iter().position(heading))
            {
                let under = under.iter().flat_map(|r| awareness_lines(*r, state));
                rows.splice(at + 2..at + 2, under);
            }
        }
        // The art pack heads Surfaces & Detail while the library holds one.
        if page_tab == tab::GRAPHICS
            && self
                .options_page
                .art_packs
                .as_ref()
                .is_some_and(crate::art_packs::ArtPacksView::offers_choice)
        {
            if let Some(at) = rows
                .iter()
                .position(|l| matches!(l, Line::Heading(t) if *t == sheet::SURFACES_HEADING))
            {
                rows.insert(at + 1, Line::ArtPack);
            }
        }
        // Where the host offers windows of their own, the switch for them under the colours.
        if page_tab == tab::INTERFACE && self.options_page.popouts_host {
            if let Some(at) = rows.iter().position(|l| matches!(l, Line::ColourScheme)) {
                rows.insert(at + 1, Line::AllowPopouts);
            }
        }
        let row_h = 34.0 * k;
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let list = Rect::new(area.x, area.y, area.w, area.h - 40.0 * k);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        self.mark("list", list);
        // Opened at the markers: their row at the list's top.
        if page_tab == tab::INTERFACE && std::mem::take(&mut self.options_page.seek_markers) {
            let markers = |l: &Line| matches!(l, Line::Awareness(AwarenessRow::RadarMarkers));
            if let Some(at) = rows.iter().position(markers) {
                #[allow(clippy::cast_precision_loss)]
                let top = row_h * at as f32;
                self.options_page.scroll[page_tab] = top;
            }
        }
        let offset = kit::scroll(
            p,
            ctx,
            list,
            content,
            &mut self.options_page.scroll[page_tab],
        );
        p.list.push_clip(list);
        let mut y = list.y - offset;
        for line in &rows {
            if y + row_h >= list.y && y <= list.bottom() {
                match line {
                    Line::Heading(title) => {
                        p.text_in(
                            &heading,
                            Rect::new(list.x + 8.0 * k, y, list.w * 0.5, row_h),
                            Align::Left,
                            title,
                        );
                    }
                    Line::Row(row) => {
                        let indent = if nested_row(row) { 32.0 } else { 16.0 } * k;
                        let at = Rect::new(list.x + indent, y, list.w * 0.5, row_h);
                        self.caption(p, ctx, at, list, row.caption, row.note, None, row.impact);
                        // What the effect needs and lacks, in red at the tooltip's end.
                        if let Some(why) = effect_box(row)
                            .and_then(|name| effect_blocked(name, state))
                            .filter(|why| why.in_tooltip())
                        {
                            if self.tip.as_ref().is_some_and(|(t, _)| t == row.caption) {
                                self.tip_alert = Some(why.reason().to_owned());
                            }
                        }
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(row.caption, control);
                        self.client_row(p, ctx, row, control, state, out);
                    }
                    Line::Awareness(row) => {
                        let allowed = state.allows_feature(row.feature());
                        let indent = if row.nested() { 32.0 } else { 16.0 } * k;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + indent, y, list.w * 0.5, row_h),
                            list,
                            row.caption(),
                            Some(row.note()),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(row.caption(), control);
                        let (names, at) = row.choices(self.options_page.awareness);
                        if row.ticks() {
                            let on = row.ticked(self.options_page.awareness);
                            if !allowed {
                                kit::checkbox_greyed(p, control, on);
                            } else if let Some(on) = kit::checkbox(p, ctx, control, on) {
                                out.settings.push((row.key().into(), on.to_string()));
                            }
                        } else if allowed {
                            if let Some(i) =
                                self.dropdown(p, ctx, row.caption(), control, &names, at)
                            {
                                out.settings.push((row.key().into(), row.word(i).into()));
                            }
                        } else {
                            let shown = names.get(at).copied().unwrap_or("");
                            kit::dropdown_box(p, ctx, control, shown, false, false);
                        }
                    }
                    &Line::RadarShow(kind) => {
                        use crate::ui::awareness::{self as aw, Visible};
                        let (caption, indent) = match kind {
                            Some(v) => (v.caption(), 54.0),
                            None => (RADAR_SHOW_CAPTION, 16.0),
                        };
                        // The marker before its name, as the radar draws it now.
                        let at = Rect::new(list.x + 30.0 * k, y + 7.0 * k, 20.0 * k, 20.0 * k);
                        let centre = (at.x + at.w / 2.0, at.y + at.h / 2.0);
                        match kind {
                            Some(Visible::Kind(i)) => {
                                let shapes = self.options_page.awareness.shapes(state);
                                aw::draw_sample(p, aw::SHOWN[i].0, centre, 1.5 * k, shapes);
                            }
                            Some(Visible::YourCorpse) => {
                                use crate::ui::corpse as cp;
                                if let Some(stone) =
                                    p.art.cached(cp::MARK_KEY, || Some(cp::mark_image()))
                                {
                                    p.sprite(&stone, at, crate::draw::WHITE);
                                }
                            }
                            Some(v @ (Visible::YourPets | Visible::OtherPets)) => {
                                let shapes = self.options_page.awareness.shapes(state);
                                if v == Visible::YourPets {
                                    aw::own_ring(p, centre, 1.5 * k);
                                }
                                aw::draw_sample(p, aw::Mark::Person, centre, 1.5 * k, shapes);
                            }
                            Some(Visible::JournalEntries) => {
                                use crate::ui::hud::glyphs;
                                let quill = at.inset(2.0 * k);
                                let (orange, edge) =
                                    (super::map::JOURNAL_COLOUR, super::map::JOURNAL_EDGE);
                                glyphs::draw_edged(p, glyphs::QUILL, quill, orange, edge, k, true);
                            }
                            None => {}
                        }
                        if kind.is_some() {
                            self.mark(&format!("{caption} marker"), at);
                        }
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + indent * k, y, list.w * 0.5, row_h),
                            list,
                            caption,
                            Some(RADAR_SHOW_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(caption, control);
                        if let Some(v) = kind {
                            let on = self.options_page.awareness.ticked(v);
                            if let Some(on) = kit::checkbox(p, ctx, control, on) {
                                out.settings.push((v.key().into(), on.to_string()));
                                // Kept Custom, though every box comes to be ticked.
                                let custom = aw::Choice::word(aw::MarkerVisibility::Custom);
                                out.settings
                                    .push((aw::MARKER_VISIBILITY_KEY.into(), custom.into()));
                            }
                        } else {
                            // All shows every marker; Custom lists the boxes under it.
                            use aw::{Choice as _, MarkerVisibility};
                            let names: Vec<&str> =
                                MarkerVisibility::ALL.iter().map(|m| m.name()).collect();
                            let mode = self.options_page.awareness.marker_mode();
                            let at = MarkerVisibility::ALL
                                .iter()
                                .position(|m| *m == mode)
                                .unwrap_or(0);
                            if let Some(i) = self.dropdown(p, ctx, caption, control, &names, at) {
                                let word = MarkerVisibility::ALL[i].word();
                                out.settings
                                    .push((aw::MARKER_VISIBILITY_KEY.into(), word.into()));
                            }
                        }
                    }
                    Line::Refused(feature) => {
                        if let Some(why) = state.feature_refusal(feature) {
                            let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim())
                                .edge(ctx.colours.edge());
                            p.text_in(
                                &dim,
                                Rect::new(list.x + 24.0 * k, y, list.w - 40.0 * k, row_h),
                                Align::Left,
                                &why,
                            );
                        }
                    }
                    Line::Notice(text) => {
                        let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim())
                            .edge(ctx.colours.edge());
                        p.text_in(
                            &dim,
                            Rect::new(list.x + 16.0 * k, y, list.w - 32.0 * k, row_h),
                            Align::Left,
                            text,
                        );
                    }
                    Line::EffectsStatus => {
                        if let Some(status) = effects_status(state) {
                            let shown = format!("Status: {status}");
                            let at = Rect::new(list.x + 16.0 * k, y, list.w - 32.0 * k, row_h);
                            p.text_in(&label, at, Align::Left, &shown);
                            self.mark(&shown, at);
                        }
                    }
                    Line::ArtPack => {
                        self.art_pack_choice(p, ctx, Rect::new(list.x, y, list.w, row_h), list);
                    }
                    Line::Preset => {
                        let at = Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h);
                        self.caption(
                            p,
                            ctx,
                            at,
                            list,
                            fidelity::PRESET_CAPTION,
                            Some(fidelity::PRESET_NOTE),
                            None,
                            Some(Impact::Preset),
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(fidelity::PRESET_CAPTION, control);
                        let in_use = self
                            .options_page
                            .preset
                            .map(fidelity::Preset)
                            .filter(|preset| preset.in_use(store::inq_value))
                            .or_else(|| fidelity::preset_in_use(store::inq_value));
                        let names_shown: Vec<&str> = fidelity::PRESET_NAMES
                            .into_iter()
                            .chain(in_use.is_none().then_some(fidelity::CUSTOM_PRESET))
                            .collect();
                        let at_choice = in_use.map_or(fidelity::PRESETS.len(), |preset| preset.0);
                        if let Some(i) = self.dropdown(
                            p,
                            ctx,
                            fidelity::PRESET_CAPTION,
                            control,
                            &names_shown,
                            at_choice,
                        ) {
                            if let Some(preset) = fidelity::PRESETS.get(i) {
                                self.options_page.preset = Some(i);
                                for (name, value) in preset.values() {
                                    set_preference(name, value, out);
                                }
                            }
                        }
                    }
                    Line::Suggested => {
                        if let Some(adapter) = state.graphics_adapter.as_ref() {
                            self.suggested_preset(p, ctx, adapter, (list, y, row_h), out);
                        }
                    }
                    Line::SuggestedFor => {
                        if let Some(adapter) = state.graphics_adapter.as_ref() {
                            let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim())
                                .edge(ctx.colours.edge());
                            let at = Rect::new(list.x + list.w * 0.55, y, list.w * 0.42, row_h);
                            let name = adapter.short_name();
                            p.text_in(&dim, at, Align::Centre, &name);
                            self.mark(&name, at);
                        }
                    }
                    Line::WindowSize => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            RESOLUTION_CAPTION,
                            Some(RESOLUTION_NOTE),
                            None,
                            Some(Impact::High),
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.resolution_row(p, ctx, state, control, out);
                    }
                    Line::Scale => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            SCALE_CAPTION,
                            Some(SCALE_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(SCALE_CAPTION, control);
                        // Auto, then every step; one the window does not offer is dim, its
                        // tooltip says what it needs, and chosen it is drawn at the largest that
                        // fits.
                        let window = self.options_page.window;
                        let (steps, at) = steps_with(&crate::scale::STEPS, self.options_page.scale);
                        let labels: Vec<String> =
                            steps.iter().copied().map(crate::scale::label).collect();
                        let names: Vec<&str> = std::iter::once(AUTOMATIC_SCALE)
                            .chain(labels.iter().map(String::as_str))
                            .collect();
                        let tips: Vec<Option<String>> = std::iter::once(None)
                            .chain(
                                steps
                                    .iter()
                                    .map(|s| crate::scale::withheld_because(*s, window)),
                            )
                            .collect();
                        let at = at.map_or(0, |at| at + 1);
                        if let Some(i) = self.dropdown_with_tips(
                            p,
                            ctx,
                            SCALE_CAPTION,
                            control,
                            &names,
                            at,
                            &tips,
                        ) {
                            let value = i
                                .checked_sub(1)
                                .and_then(|i| steps.get(i))
                                .map_or_else(|| "auto".to_owned(), |s| format!("{s:.2}"));
                            out.settings.push(("scale".into(), value));
                        }
                    }
                    Line::CursorSize => {
                        use crate::options::{CURSOR_SIZES, CURSOR_SIZE_KEY};
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            CURSOR_SIZE_CAPTION,
                            Some(CURSOR_SIZE_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(CURSOR_SIZE_CAPTION, control);
                        let (sizes, at) =
                            steps_with(&CURSOR_SIZES, Some(self.options_page.cursor_size));
                        let labels: Vec<String> =
                            sizes.iter().copied().map(crate::scale::label).collect();
                        let names: Vec<&str> = labels.iter().map(String::as_str).collect();
                        let at = at.unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, CURSOR_SIZE_CAPTION, control, &names, at)
                        {
                            out.settings
                                .push((CURSOR_SIZE_KEY.into(), format!("{:.2}", sizes[i])));
                        }
                    }
                    Line::ColourScheme => {
                        use crate::ui::scheme::ColourScheme;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            COLOUR_SCHEME_CAPTION,
                            Some(COLOUR_SCHEME_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(COLOUR_SCHEME_CAPTION, control);
                        let names = ColourScheme::ALL.map(ColourScheme::name);
                        let at = ColourScheme::ALL
                            .iter()
                            .position(|s| *s == self.options_page.colour_scheme)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, COLOUR_SCHEME_CAPTION, control, &names, at)
                        {
                            out.settings
                                .push(("colour-scheme".into(), ColourScheme::ALL[i].word().into()));
                        }
                    }
                    Line::AllowPopouts => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            POPOUTS_CAPTION,
                            Some(POPOUTS_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(POPOUTS_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.allow_popouts)
                        {
                            out.settings
                                .push((crate::options::POPOUTS_KEY.into(), on.to_string()));
                        }
                    }
                    Line::RememberWindows => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            REMEMBER_WINDOWS_CAPTION,
                            Some(REMEMBER_WINDOWS_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(REMEMBER_WINDOWS_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.remember_windows)
                        {
                            out.settings.push((
                                crate::options::REMEMBER_WINDOWS_KEY.into(),
                                on.to_string(),
                            ));
                        }
                    }
                    Line::StatusStyle => {
                        use crate::ui::hud::StatusStyle;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            STATUS_STYLE_CAPTION,
                            Some(STATUS_STYLE_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(STATUS_STYLE_CAPTION, control);
                        let names = StatusStyle::ALL.map(StatusStyle::name);
                        let at = StatusStyle::ALL
                            .iter()
                            .position(|s| *s == self.options_page.status_style)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, STATUS_STYLE_CAPTION, control, &names, at)
                        {
                            out.settings.push((
                                "status-bar-style".into(),
                                StatusStyle::ALL[i].word().into(),
                            ));
                        }
                    }
                    Line::PartySize => {
                        use crate::ui::hud::party::PartySize;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            PARTY_SIZE_CAPTION,
                            Some(PARTY_SIZE_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(PARTY_SIZE_CAPTION, control);
                        let names = PartySize::ALL.map(PartySize::name);
                        let at = PartySize::ALL
                            .iter()
                            .position(|s| *s == self.options_page.party_size)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, PARTY_SIZE_CAPTION, control, &names, at)
                        {
                            out.settings
                                .push(("party-list-size".into(), PartySize::ALL[i].word().into()));
                        }
                    }
                    Line::SelectionHighlight => {
                        use crate::ring::{SelectionHighlight, HIGHLIGHT_KEY};
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            SELECTION_HIGHLIGHT_CAPTION,
                            Some(SELECTION_HIGHLIGHT_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(SELECTION_HIGHLIGHT_CAPTION, control);
                        let names = SelectionHighlight::ALL.map(SelectionHighlight::name);
                        let at = SelectionHighlight::ALL
                            .iter()
                            .position(|s| *s == self.options_page.selection_highlight)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, SELECTION_HIGHLIGHT_CAPTION, control, &names, at)
                        {
                            out.settings.push((
                                HIGHLIGHT_KEY.into(),
                                SelectionHighlight::ALL[i].word().into(),
                            ));
                        }
                    }
                    Line::NavOnCharacter | Line::NavOnRadar => {
                        use crate::ui::waypoint::WaypointStyle;
                        let style = self.options_page.waypoint_style;
                        let character = matches!(line, Line::NavOnCharacter);
                        let (caption, note, on) = if character {
                            (
                                NAV_CHARACTER_CAPTION,
                                NAV_CHARACTER_NOTE,
                                style.on_character(),
                            )
                        } else {
                            (NAV_RADAR_CAPTION, NAV_RADAR_NOTE, style.on_radar())
                        };
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            caption,
                            Some(note),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(caption, control);
                        if let Some(on) = kit::checkbox(p, ctx, control, on) {
                            let style = if character {
                                WaypointStyle::of(style.on_radar(), on)
                            } else {
                                WaypointStyle::of(on, style.on_character())
                            };
                            self.options_page.waypoint_style = style;
                            out.settings.push(("waypoints".into(), style.word().into()));
                        }
                    }
                    Line::WaypointBeacon => {
                        use crate::ui::waypoint::BeaconStyle;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            BEACON_CAPTION,
                            Some(BEACON_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(BEACON_CAPTION, control);
                        let names = BeaconStyle::ALL.map(BeaconStyle::name);
                        let at = BeaconStyle::ALL
                            .iter()
                            .position(|s| *s == self.options_page.waypoint_beacon)
                            .unwrap_or(0);
                        if let Some(i) = self.dropdown(p, ctx, BEACON_CAPTION, control, &names, at)
                        {
                            self.options_page.waypoint_beacon = BeaconStyle::ALL[i];
                            out.settings.push((
                                crate::options::WAYPOINT_BEACON_KEY.into(),
                                BeaconStyle::ALL[i].word().into(),
                            ));
                        }
                    }
                    Line::DistanceUnits => {
                        use crate::ui::waypoint::Units;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            UNITS_CAPTION,
                            Some(UNITS_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(UNITS_CAPTION, control);
                        let names = Units::ALL.map(Units::name);
                        let at = Units::ALL
                            .iter()
                            .position(|u| *u == self.options_page.distance_units)
                            .unwrap_or(0);
                        if let Some(i) = self.dropdown(p, ctx, UNITS_CAPTION, control, &names, at) {
                            self.options_page.distance_units = Units::ALL[i];
                            out.settings.push((
                                crate::ui::waypoint::UNITS_KEY.into(),
                                Units::ALL[i].word().into(),
                            ));
                        }
                    }
                    Line::AssessOnHover => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            ASSESS_ON_HOVER_CAPTION,
                            Some(ASSESS_ON_HOVER_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(ASSESS_ON_HOVER_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.assess_on_hover)
                        {
                            out.settings
                                .push(("assess-on-hover".into(), on.to_string()));
                        }
                    }
                    Line::AssessLooted => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            ASSESS_LOOTED_CAPTION,
                            Some(ASSESS_LOOTED_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(ASSESS_LOOTED_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.assess_looted)
                        {
                            out.settings.push(("assess-looted".into(), on.to_string()));
                        }
                    }
                    Line::CharacterBackup => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            CHARACTER_BACKUP_CAPTION,
                            Some(CHARACTER_BACKUP_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(CHARACTER_BACKUP_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.character_backup)
                        {
                            out.settings.push((
                                crate::options::CHARACTER_BACKUP_KEY.into(),
                                on.to_string(),
                            ));
                        }
                    }
                    Line::Reconnect => {
                        let refusal = state.feature_refusal(RECONNECT_FEATURE);
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            RECONNECT_CAPTION,
                            Some(refusal.as_deref().unwrap_or(RECONNECT_NOTE)),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(RECONNECT_CAPTION, control);
                        self.feature_check(
                            p,
                            ctx,
                            state,
                            control,
                            RECONNECT_FEATURE,
                            self.options_page.reconnect,
                            crate::options::RECONNECT_KEY,
                            out,
                        );
                    }
                    Line::PreviewUpdates => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            PREVIEW_UPDATES_CAPTION,
                            Some(PREVIEW_UPDATES_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(PREVIEW_UPDATES_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.preview_updates)
                        {
                            out.settings
                                .push((crate::options::PREVIEW_UPDATES_KEY.into(), on.to_string()));
                        }
                    }
                    Line::ExperienceTracker => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            XP_TRACKER_CAPTION,
                            Some(XP_TRACKER_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(XP_TRACKER_CAPTION, control);
                        self.feature_check(
                            p,
                            ctx,
                            state,
                            control,
                            crate::ui::session_rates::FEATURE,
                            self.options_page.experience_tracker,
                            crate::ui::panels::xp_tracker::ON_KEY,
                            out,
                        );
                    }
                    Line::ItemCounts => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            ITEM_COUNTS_CAPTION,
                            Some(ITEM_COUNTS_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(ITEM_COUNTS_CAPTION, control);
                        let on = self.options_page.item_counts;
                        if state.allows_feature(super::item_counts::FEATURE) {
                            if let Some(on) = kit::checkbox(p, ctx, control, on) {
                                out.settings.push(("item-counts".into(), on.to_string()));
                            }
                        } else {
                            kit::checkbox_greyed(p, control, on);
                        }
                    }
                    Line::SortLoot => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            SORT_LOOT_CAPTION,
                            Some(SORT_LOOT_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(SORT_LOOT_CAPTION, control);
                        let on = self.options_page.sort_loot;
                        if super::sort::refusal(state).is_none() {
                            if let Some(on) = kit::checkbox(p, ctx, control, on) {
                                out.settings.push(("sort-loot".into(), on.to_string()));
                            }
                        } else {
                            kit::checkbox_greyed(p, control, on);
                        }
                    }
                    Line::FeatureNote(key) => {
                        let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim())
                            .edge(ctx.colours.edge());
                        p.text_in(
                            &dim,
                            Rect::new(list.x + 16.0 * k, y, list.w - 32.0 * k, row_h),
                            Align::Left,
                            &if *key == super::sort::FEATURE {
                                super::sort::refusal(state)
                            } else {
                                state.feature_refusal(key)
                            }
                            .unwrap_or_default(),
                        );
                    }
                    Line::SpellDimming => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            SPELL_DIMMING_CAPTION,
                            Some(SPELL_DIMMING_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(SPELL_DIMMING_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.spell_dimming)
                        {
                            out.settings.push(("spell-dimming".into(), on.to_string()));
                        }
                    }
                    Line::BarsLocked => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            BARS_LOCKED_CAPTION,
                            Some(BARS_LOCKED_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(BARS_LOCKED_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.bars_locked)
                        {
                            out.settings
                                .push((crate::options::BARS_LOCKED_KEY.into(), on.to_string()));
                        }
                    }
                    Line::CombatAmmo => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            COMBAT_AMMO_CAPTION,
                            Some(COMBAT_AMMO_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(COMBAT_AMMO_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.combat_ammo)
                        {
                            out.settings.push(("combat-ammo".into(), on.to_string()));
                        }
                    }
                    Line::CompareWorn => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            COMPARE_WORN_CAPTION,
                            Some(COMPARE_WORN_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(COMPARE_WORN_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.compare_worn)
                        {
                            out.settings.push(("compare-worn".into(), on.to_string()));
                        }
                    }
                    Line::SkillFormulas => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            SKILL_FORMULAS_CAPTION,
                            Some(SKILL_FORMULAS_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(SKILL_FORMULAS_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.skill_formulas)
                        {
                            out.settings
                                .push((crate::options::SKILL_FORMULAS_KEY.into(), on.to_string()));
                        }
                    }
                    Line::RarityColours
                    | Line::EquipmentSets
                    | Line::DreamWeaveInterface
                    | Line::ServerInterface(_)
                    | Line::AnnouncePlaces
                    | Line::VendorTerms
                    | Line::MonsterWeaknesses
                    | Line::CorpseLoot
                    | Line::ShopInventory
                    | Line::LearnedSpell => {
                        let page = &self.options_page;
                        let (caption, note, key, was) = match line {
                            Line::ServerInterface(show) => (
                                show.1,
                                show.2,
                                show.0,
                                page.server_windows.shows(state.server_id.as_deref()),
                            ),
                            Line::RarityColours => (
                                RARITY_COLOURS_CAPTION,
                                RARITY_COLOURS_NOTE,
                                crate::options::RARITY_COLOURS_KEY,
                                page.rarity_colours,
                            ),
                            Line::EquipmentSets => (
                                EQUIPMENT_SETS_CAPTION,
                                EQUIPMENT_SETS_NOTE,
                                crate::options::EQUIPMENT_SETS_KEY,
                                page.equipment_sets,
                            ),
                            Line::AnnouncePlaces => (
                                ANNOUNCE_PLACES_CAPTION,
                                ANNOUNCE_PLACES_NOTE,
                                crate::options::ANNOUNCE_PLACES_KEY,
                                page.announce_places,
                            ),
                            Line::VendorTerms => (
                                VENDOR_TERMS_CAPTION,
                                VENDOR_TERMS_NOTE,
                                crate::options::VENDOR_TERMS_KEY,
                                page.vendor_terms,
                            ),
                            Line::ShopInventory => (
                                SHOP_INVENTORY_CAPTION,
                                SHOP_INVENTORY_NOTE,
                                crate::options::SHOP_OPENS_INVENTORY_KEY,
                                page.shop_opens_inventory,
                            ),
                            Line::MonsterWeaknesses => (
                                MONSTER_WEAKNESSES_CAPTION,
                                MONSTER_WEAKNESSES_NOTE,
                                crate::options::MONSTER_WEAKNESSES_KEY,
                                page.monster_weaknesses,
                            ),
                            Line::CorpseLoot => (
                                CORPSE_LOOT_CAPTION,
                                CORPSE_LOOT_NOTE,
                                crate::options::CORPSE_LOOT_KEY,
                                page.corpse_loot,
                            ),
                            Line::LearnedSpell => (
                                LEARNED_SPELL_CAPTION,
                                LEARNED_SPELL_NOTE,
                                crate::options::LEARNED_SPELL_OPENS_KEY,
                                page.learned_spell_opens,
                            ),
                            _ => (
                                DREAMWEAVE_CAPTION,
                                DREAMWEAVE_NOTE,
                                crate::options::SERVER_INTERFACES_KEY,
                                page.server_interfaces,
                            ),
                        };
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            caption,
                            Some(note),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(caption, control);
                        if let Some(on) = kit::checkbox(p, ctx, control, was) {
                            out.settings.push((key.into(), on.to_string()));
                        }
                    }
                    Line::EffectsEnding => {
                        use crate::ui::hud::effects_ending::EndingSoon;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            EFFECTS_ENDING_CAPTION,
                            Some(EFFECTS_ENDING_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(EFFECTS_ENDING_CAPTION, control);
                        let names = EndingSoon::ALL.map(EndingSoon::name);
                        let at = EndingSoon::ALL
                            .iter()
                            .position(|s| *s == self.options_page.effects_ending)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, EFFECTS_ENDING_CAPTION, control, &names, at)
                        {
                            out.settings
                                .push(("effects-ending".into(), EndingSoon::ALL[i].word().into()));
                        }
                    }
                    &Line::CombatNumbers(i) => {
                        use crate::ui::combat_numbers::{KEYS, ROWS};
                        let (caption, note) = ROWS[i];
                        let indent = if i == 0 { 16.0 } else { 32.0 } * k;
                        let at = Rect::new(list.x + indent, y, list.w * 0.5, row_h);
                        self.caption(p, ctx, at, list, caption, Some(note), None, None);
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(caption, control);
                        let was = self
                            .options_page
                            .combat_numbers
                            .get(KEYS[i])
                            .unwrap_or(true);
                        if let Some(on) = kit::checkbox(p, ctx, control, was) {
                            out.settings.push((KEYS[i].into(), on.to_string()));
                        }
                    }
                    Line::LowHealth => {
                        use crate::ui::low_health::LowHealthAt;
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            LOW_HEALTH_CAPTION,
                            Some(LOW_HEALTH_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(LOW_HEALTH_CAPTION, control);
                        let names = LowHealthAt::ALL.map(LowHealthAt::name);
                        let at = LowHealthAt::ALL
                            .iter()
                            .position(|a| *a == self.options_page.low_health)
                            .unwrap_or(0);
                        if let Some(i) =
                            self.dropdown(p, ctx, LOW_HEALTH_CAPTION, control, &names, at)
                        {
                            out.settings
                                .push(("low-health".into(), LowHealthAt::ALL[i].word().into()));
                        }
                    }
                    Line::DeathRecap => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            DEATH_RECAP_CAPTION,
                            Some(DEATH_RECAP_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(DEATH_RECAP_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.death_recap_opens)
                        {
                            out.settings
                                .push((crate::ui::death_recap::OPENS_KEY.into(), on.to_string()));
                        }
                    }
                    Line::RynthSuite => {
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 16.0 * k, y, list.w * 0.5, row_h),
                            list,
                            RYNTHSUITE_CAPTION,
                            Some(RYNTHSUITE_NOTE),
                            None,
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(RYNTHSUITE_CAPTION, control);
                        if let Some(on) =
                            kit::checkbox(p, ctx, control, self.options_page.rynthsuite)
                        {
                            out.settings
                                .push((crate::options::RYNTHSUITE_KEY.into(), on.to_string()));
                        }
                    }
                    Line::RynthSortBags => {
                        let refused = state.feature_refusal(super::sort::FEATURE);
                        self.caption(
                            p,
                            ctx,
                            Rect::new(list.x + 34.0 * k, y, list.w * 0.5, row_h),
                            list,
                            RYNTHSORT_BAGS_CAPTION,
                            Some(RYNTHSORT_BAGS_NOTE),
                            refused.as_deref(),
                            None,
                        );
                        let control =
                            Rect::new(list.x + list.w * 0.55, y + 3.0 * k, list.w * 0.42, 28.0 * k);
                        self.mark(RYNTHSORT_BAGS_CAPTION, control);
                        let on = self.options_page.rynthsort_bags;
                        if refused.is_some() || !self.options_page.rynthsuite {
                            kit::checkbox_greyed(p, control, on);
                        } else if let Some(on) = kit::checkbox(p, ctx, control, on) {
                            out.settings
                                .push((crate::options::RYNTHSORT_BAGS_KEY.into(), on.to_string()));
                        }
                    }
                    Line::ExperimentalWarning => {
                        let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim())
                            .edge(ctx.colours.edge());
                        let at = Rect::new(list.x + 16.0 * k, y, list.w - 32.0 * k, row_h);
                        p.text_in(&dim, at, Align::Left, EXPERIMENTAL_WARNING);
                        self.mark(EXPERIMENTAL_WARNING, at);
                    }
                }
            }
            y += row_h;
        }
        p.list.pop_clip();
        let defaults = Rect::new(
            area.x + 12.0 * k,
            area.bottom() - 34.0 * k,
            140.0 * k,
            30.0 * k,
        );
        if page_tab == tab::INTERFACE {
            let reset = defaults.offset(defaults.w + 10.0 * k, 0.0);
            self.reset_layout_button(p, ctx, state, reset);
        }
        if self.button(p, ctx, defaults, "Defaults", true) {
            for (name, value) in sheet::defaults(PageId::Client) {
                if !on_camera_tab(name)
                    && sheet::topic_of_preference(name).and_then(tab_of) == Some(page_tab)
                {
                    set_preference(name, PrefValue::from(value), out);
                }
            }
            if page_tab == tab::INTERFACE {
                // A server's own options stay as they are while the page does not show them.
                let here = state.server_id.as_deref().filter(|_| state.connected);
                let dreamweave = here == Some(super::dreamweave::ID);
                let own = super::servers::about(here).map(|a| a.show.0);
                let kept = |key: &str| {
                    (!dreamweave && crate::options::SERVER_KEYS.contains(&key))
                        || (super::servers::is_switch(key) && own != Some(key))
                        || (key == crate::ui::awareness::NEARBY_HEALTH_KEY
                            && here != Some(super::servers::leaftide::ID))
                };
                out.settings.extend(
                    crate::options::HorizonOptions::interface_defaults()
                        .into_iter()
                        .filter(|(k, _)| !kept(k)),
                );
            }
        }
    }

    /// The Interface page's Reset Layout, over `r`: it asks first. The layout is a character's, so
    /// it waits for one.
    fn reset_layout_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
    ) {
        if self.button(p, ctx, r, RESET_LAYOUT_CAPTION, state.in_world) {
            self.options_page.layout_reset_asked = true;
        }
        if ctx.input.hover(&r) {
            let note = if state.in_world {
                RESET_LAYOUT_NOTE
            } else {
                RESET_LAYOUT_IN_WORLD
            };
            self.tip = Some((RESET_LAYOUT_CAPTION.to_owned(), vec![note.to_owned()]));
        }
    }

    /// The question before the layout is reset, which says all it will do.
    pub(super) fn layout_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        use crate::ui::pregame::BULLET;
        if !self.options_page.layout_reset_asked {
            return;
        }
        let mut steps = match self.options_page.popouts_host {
            true => vec![RESET_CLOSES_POPPED, RESET_DOCKS],
            false => vec![RESET_CLOSES],
        };
        steps.extend(RESET_LAYOUT_STEPS);
        let steps: Vec<String> = steps.iter().map(|s| format!("{BULLET}{s}")).collect();
        let scripts = match self.lua.windows.is_empty() {
            true => String::new(),
            false => format!("{RESET_LEAVES_SCRIPTS}\n\n"),
        };
        let text = format!(
            "{RESET_LAYOUT_ASKS}\n{}\n\n{scripts}{RESET_SHARED}\n\n{RESET_LAYOUT_LAST}",
            steps.join("\n")
        );
        if let Some(b) = crate::ui::pregame::dialog_box(
            p,
            ctx,
            RESET_LAYOUT_CAPTION,
            &text,
            &[RESET_LAYOUT_CAPTION, "Cancel"],
            true,
            0,
        ) {
            self.options_page.layout_reset_asked = false;
            self.options_page.layout_reset = b == 0;
        }
    }

    /// One Client page row's control, and what a change to it asks for.
    fn client_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        row: &Row,
        control: Rect,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        match row.value {
            Value::Check(name) => {
                if let Some(PrefValue::Bool(stored)) = store::inq_value(name) {
                    // A box that names what stays on is ticked while its preference is off.
                    let inverted = fidelity::find(name).is_some_and(|o| o.inverted);
                    let on = stored != inverted;
                    // An effect whose prerequisite is off keeps its tick, greyed, and cannot be
                    // changed until it can draw.
                    if effect_box(row).is_some() && effect_greyed(name, state) {
                        kit::checkbox_greyed(p, control, on);
                        return;
                    }
                    // The detailed panel keeps its tick, greyed, while the panel is off.
                    if name == performance::DETAILED && !performance::shown() {
                        kit::checkbox_greyed(p, control, on);
                        return;
                    }
                    if let Some(on) = kit::checkbox(p, ctx, control, on) {
                        set_preference(name, PrefValue::Bool(on != inverted), out);
                    }
                }
            }
            Value::Sound { on, volume } => {
                // The sound's switch is "on" when the preference says the sound is on.
                if let Some(PrefValue::Bool(lit)) = store::inq_value(on) {
                    let cb = Rect::new(control.x, control.y, 28.0 * k, control.h);
                    if let Some(lit) = kit::checkbox(p, ctx, cb, lit) {
                        set_preference(on, PrefValue::Bool(lit), out);
                    }
                }
                if let Some(PrefValue::Float(v)) = store::inq_value(volume) {
                    let s = Rect::new(
                        control.x + 36.0 * k,
                        control.y,
                        control.w - 36.0 * k,
                        control.h,
                    );
                    if let Some(v) = kit::slider(p, ctx, s, v, 0.0, 1.0) {
                        set_preference(volume, PrefValue::Float(v), out);
                    }
                }
            }
            Value::Slider(name) => {
                let (lo, hi) = self.range_of(name);
                match store::inq_value(name) {
                    Some(PrefValue::Float(v)) => {
                        if let Some(v) = kit::slider(p, ctx, control, v, lo, hi) {
                            set_preference(name, PrefValue::Float(v), out);
                        }
                    }
                    Some(PrefValue::Int(v)) => {
                        #[allow(clippy::cast_precision_loss)]
                        let f = v as f32;
                        if let Some(f) = kit::slider(p, ctx, control, f, lo, hi) {
                            let v = pyreal_primitives::num::to_i32(f.round());
                            set_preference(name, PrefValue::Int(v), out);
                        }
                    }
                    _ => {}
                }
            }
            Value::Menu(name) => {
                let Some(PrefValue::Int(v)) = store::inq_value(name) else {
                    return;
                };
                let choices = self.choices_of(name);
                if choices.is_empty() {
                    return;
                }
                let own = render_scale::off_menu_label(name, v);
                let mut names: Vec<&str> = choices.iter().map(|(_, n)| n.as_str()).collect();
                // A value saved off the menu's choices shows as Custom, a render scale as itself.
                let at = choices
                    .iter()
                    .position(|(cv, _)| *cv == v)
                    .unwrap_or_else(|| {
                        names.push(own.as_deref().unwrap_or(fidelity::CUSTOM_PRESET));
                        names.len() - 1
                    });
                // An effect whose prerequisite is off shows its choice, greyed.
                if effect_box(row).is_some() && effect_greyed(name, state) {
                    let shown = names.get(at).copied().unwrap_or("");
                    kit::dropdown_box(p, ctx, control, shown, false, false);
                    return;
                }
                if let Some(i) = self.dropdown(p, ctx, name, control, &names, at) {
                    if let Some((value, _)) = choices.get(i) {
                        set_preference(name, PrefValue::Int(*value), out);
                    }
                }
            }
            // One of the character's options, sent to the server as it changes.
            Value::Option(o) => {
                let on = state.option(o) != row.inverted;
                if let Some(on) = kit::checkbox(p, ctx, control, on) {
                    out.requests
                        .push(UiRequest::SetPlayerOption(o, on != row.inverted));
                }
            }
            _ => {}
        }
    }

    /// A row's caption in `at` with an "i" mark after it, where it has a tooltip: `note`, then
    /// `extra`, then what it costs, shown while the pointer is over either inside `list`.
    /// A feature's check box at `control`, which sets `key`; greyed when the world turns `feature`
    /// off, its reason on the line under it ([`Line::FeatureNote`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn feature_check(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        control: Rect,
        feature: &str,
        on: bool,
        key: &str,
        out: &mut Outcome,
    ) {
        if !state.allows_feature(feature) {
            kit::checkbox_greyed(p, control, on);
        } else if let Some(on) = kit::checkbox(p, ctx, control, on) {
            out.settings.push((key.into(), on.to_string()));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn caption(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: Rect,
        list: Rect,
        caption: &str,
        note: Option<&str>,
        extra: Option<&str>,
        impact: Option<Impact>,
    ) {
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        p.text_in(&label, at, Align::Left, caption);
        let lines: Vec<String> = note
            .into_iter()
            .chain(extra)
            .chain(impact.and_then(Impact::line))
            .map(str::to_owned)
            .collect();
        if lines.is_empty() {
            return;
        }
        let x = at.x + p.measure(&label, caption) + 13.0 * k;
        let on_mark = kit::info_mark(p, ctx, x, at.y + at.h / 2.0);
        let (mx, my) = ctx.input.mouse;
        let shown = list.contains(mx, my);
        let on_caption = at.intersect(&list).is_some_and(|a| ctx.over(&a));
        // Drawn after every row, over the rows under it.
        if shown && (on_mark || on_caption) {
            self.tip = Some((caption.to_owned(), lines));
        }
    }

    /// A slider's ends: the registered preference's, else the shared table's.
    fn range_of(&self, name: &str) -> (f32, f32) {
        self.options
            .iter()
            .find(|o| o.name == name)
            .and_then(|o| o.range)
            .unwrap_or_else(|| sheet::preference_range(name))
    }

    /// A menu's choices: the registered preference's, in the game's words, else the store's own
    /// list (the display's modes, the interface choice).
    fn choices_of(&self, name: &str) -> Vec<(i32, String)> {
        if let Some(o) = self.options.iter().find(|o| o.name == name) {
            if !o.choices.is_empty() {
                return o.choices.clone();
            }
        }
        store::choice_rows(name)
            .unwrap_or_default()
            .into_iter()
            .map(|c| (c.value, store::choice_caption(&c.label).to_owned()))
            .collect()
    }

    // -----------------------------------------------------------------------------------------
    // Key bindings
    // -----------------------------------------------------------------------------------------

    fn key_bindings(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let Some(view) = state.key_bindings.as_ref() else {
            p.text(
                &dim,
                area.x + 8.0 * k,
                area.y + 8.0 * k,
                "The key bindings are not loaded.",
            );
            return;
        };
        // The groups the rows fall in, in their order.
        let groups: Vec<usize> = (0..KEY_GROUPS.len())
            .filter(|g| view.rows.iter().any(|r| r.group == *g))
            .collect();
        if groups.is_empty() {
            return;
        }
        // The layout the keys start from, above the groups.
        let caption = Rect::new(area.x + 8.0 * k, area.y, 140.0 * k, 28.0 * k);
        self.caption(
            p,
            ctx,
            caption,
            area,
            KEY_LAYOUT_CAPTION,
            Some(KEY_LAYOUT_NOTE),
            None,
            None,
        );
        let layout = Rect::new(area.x + 150.0 * k, area.y, 200.0 * k, 28.0 * k);
        self.mark(KEY_LAYOUT_CAPTION, layout);
        p.text_in(
            &label,
            layout,
            Align::Left,
            self.options_page.key_layout.name(),
        );
        // Inverted Camera Keys, on the layout's line at the right.
        let caption = Rect::new(area.right() - 240.0 * k, area.y, 200.0 * k, 28.0 * k);
        self.caption(
            p,
            ctx,
            caption,
            area,
            INVERTED_CAMERA_KEYS_CAPTION,
            Some(INVERTED_CAMERA_KEYS_NOTE),
            None,
            None,
        );
        let check = Rect::new(
            area.right() - 36.0 * k,
            area.y + 2.0 * k,
            26.0 * k,
            24.0 * k,
        );
        self.mark(INVERTED_CAMERA_KEYS_CAPTION, check);
        if let Some(on) = kit::checkbox(p, ctx, check, self.options_page.inverted_camera_keys) {
            out.settings
                .push((crate::options::INVERTED_CAMERA_KEYS.into(), on.to_string()));
        }
        let area = Rect::new(area.x, area.y + 36.0 * k, area.w, area.h - 36.0 * k);
        let names: Vec<&str> = groups.iter().map(|g| KEY_GROUPS[*g]).collect();
        let at = groups
            .iter()
            .position(|g| *g == self.options_page.key_group)
            .unwrap_or(0);
        let picker = Rect::new(area.x + 8.0 * k, area.y, 260.0 * k, 28.0 * k);
        self.mark("Key Group", picker);
        if let Some(i) = self.dropdown(p, ctx, "Key Group", picker, &names, at) {
            self.options_page.key_group = groups[i];
            self.options_page.scroll[tab::KEYS] = 0.0;
        } else {
            self.options_page.key_group = groups[at];
        }
        if KEY_GROUPS[self.options_page.key_group] == ITEM_ACTIONS {
            let beside = Rect::new(
                picker.right() + 12.0 * k,
                picker.y,
                area.right() - picker.right() - 20.0 * k,
                picker.h,
            );
            let note = p.fit(&dim, ITEM_ACTIONS_NOTE, beside.w);
            p.text_in(&dim, beside, Align::Left, &note);
        }
        let group = self.options_page.key_group;
        let rows: Vec<_> = view.rows.iter().filter(|r| r.group == group).collect();
        let row_h = 30.0 * k;
        let list = Rect::new(area.x, area.y + 36.0 * k, area.w, area.h - 80.0 * k);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        self.mark("list", list);
        let offset = kit::scroll(
            p,
            ctx,
            list,
            content,
            &mut self.options_page.scroll[tab::KEYS],
        );
        p.list.push_clip(list);
        let mut y = list.y - offset;
        let key_w = (list.w * 0.55 - 16.0 * k) / 3.0;
        let capturing = view.capture.is_some();
        for row in rows {
            if y + row_h >= list.y && y <= list.bottom() {
                let style = if row.changed { &label } else { &dim };
                p.text_in(
                    style,
                    Rect::new(list.x + 12.0 * k, y, list.w * 0.42, row_h),
                    Align::Left,
                    &row.caption,
                );
                for slot in 0..KEY_SLOTS {
                    let r = Rect::new(
                        list.x
                            + list.w * 0.44
                            + (key_w + 4.0 * k) * f32::from(u8::try_from(slot).unwrap_or(0)),
                        y + 2.0 * k,
                        key_w,
                        row_h - 4.0 * k,
                    );
                    self.mark(&format!("{}#{slot}", row.caption), r);
                    let name = row.keys.get(slot).map_or("", String::as_str);
                    if self.button(p, ctx, r, name, !capturing) {
                        out.key_requests.push(KeyRequest::Capture {
                            map: row.map,
                            action: row.action,
                            slot: (slot < row.keys.len()).then_some(slot),
                        });
                    }
                    // A right click takes the key off the action.
                    if !capturing
                        && slot < row.keys.len()
                        && ctx.input.hover(&r)
                        && ctx.input.pressed[1]
                    {
                        ctx.input.pressed[1] = false;
                        out.key_requests.push(KeyRequest::Clear {
                            map: row.map,
                            action: row.action,
                            slot,
                        });
                    }
                }
            }
            y += row_h;
        }
        p.list.pop_clip();
        let defaults = Rect::new(
            area.x + 12.0 * k,
            area.bottom() - 34.0 * k,
            210.0 * k,
            30.0 * k,
        );
        // Each layout's defaults, after the page asks.
        let mut right = defaults.x;
        for layout in crate::options::KeyLayout::ALL {
            let r = Rect::new(right, defaults.y, defaults.w, defaults.h);
            right = r.right() + 12.0 * k;
            if self.button(p, ctx, r, use_defaults_caption(layout), !capturing) {
                self.options_page.key_layout_asked = Some(layout);
            }
        }
        if let Some(why) = &view.refused {
            p.text_in(
                &dim,
                Rect::new(right, defaults.y, area.right() - right, defaults.h),
                Align::Left,
                why,
            );
        }
    }

    // -----------------------------------------------------------------------------------------
    // Camera
    // -----------------------------------------------------------------------------------------

    /// The camera: how the movement keys move the character, which way the pointer turns it, its
    /// speeds and limits, and how quickly it comes round behind the character; then the pad.
    fn camera_options(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
        out: &mut Outcome,
    ) {
        use pyreal_client_runtime::orbit::MovementMode;
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let row_h = 28.0 * k;
        // Below the note at the top, down to the foot of the pad's last slider, the last row, 21.4
        // rows down.
        let first = 8.0 * k + 1.2 * row_h;
        let content = first + 22.4 * row_h;
        self.mark("list", area);
        let offset = kit::scroll(
            p,
            ctx,
            area,
            content,
            &mut self.options_page.scroll[tab::CAMERA],
        );
        p.list.push_clip(area);
        let note = Rect::new(
            area.x + 16.0 * k,
            area.y - offset + 8.0 * k,
            area.w - 32.0 * k,
            row_h,
        );
        self.mark(RESET_NOTE, note);
        let dim = label.colour(ctx.colours.dim());
        p.text_in(&dim, note, Align::Left, RESET_NOTE);
        let row = |i: f32| {
            let y = area.y - offset + first + i * row_h;
            (
                Rect::new(area.x + 16.0 * k, y, area.w * 0.5, row_h),
                Rect::new(area.x + area.w * 0.55, y + 2.0 * k, area.w * 0.42, 26.0 * k),
            )
        };
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let value_style =
            TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let slope = names::CAMERA_ALIGN_TO_SLOPE;
        let orbit = self.options_page.orbit;
        // A right click on a row sets its option back to its default.
        let reset = |ctx: &mut Ctx<'_>, (l, c): (Rect, Rect), key: &str, out: &mut Outcome| {
            if right_clicked(ctx, l, c) {
                let usual = crate::options::HorizonOptions::camera_defaults;
                out.settings.extend(usual(orbit.movement, &[key]));
            }
        };
        let (l, c) = row(0.0);
        self.mark(CONFIGURATION, c);
        p.text_in(&label, l, Align::Left, CONFIGURATION);
        // Its default goes with the keys, as a new player's does.
        let usual = self.options_page.key_layout.movement();
        if right_clicked(ctx, l, c) && usual != orbit.movement {
            let word = crate::options::movement_word(usual);
            out.settings.push(("movement".into(), word.into()));
        }
        let schemes = MovementMode::ALL;
        let at = schemes
            .iter()
            .position(|m| *m == orbit.movement)
            .unwrap_or(0);
        let names = MOVEMENT_NAMES;
        if let Some(i) = self.dropdown(p, ctx, CONFIGURATION, c, &names, at) {
            out.settings.push((
                "movement".into(),
                crate::options::movement_word(schemes[i]).into(),
            ));
        }
        // The rest of the camera's settings, with a button that sets them all to the
        // configuration's defaults.
        let (l, c) = row(1.2);
        self.mark(MOVEMENT_OPTIONS, l);
        p.text_in(&heading, l, Align::Left, MOVEMENT_OPTIONS);
        // Wide enough that a pad's step down from it lands on the slider under it.
        let defaults = Rect::new(c.right() - 140.0 * k, c.y, 140.0 * k, c.h);
        if self.button(p, ctx, defaults, "Defaults", true) {
            out.settings
                .extend(crate::options::HorizonOptions::movement_defaults(
                    orbit.movement,
                ));
            for name in CAMERA_PREFERENCES.into_iter().chain([slope]) {
                if let Some(v) = preference_default(name) {
                    set_preference(name, v, out);
                }
            }
        }
        if ctx.input.hover(&defaults) {
            self.tip = Some((
                format!("{} Defaults", names[at]),
                vec![DEFAULTS_NOTE.to_owned()],
            ));
        }
        // The field of view, and what an ultrawide screen does with it.
        for (i, name) in CAMERA_PREFERENCES.into_iter().enumerate() {
            let Some(sheet_row) = sheet::row_of_preference(PageId::Client, name) else {
                continue;
            };
            #[allow(clippy::cast_precision_loss)]
            let (l, c) = row(3.2 + i as f32);
            self.mark(sheet_row.caption, c);
            let (caption, note, impact) = (sheet_row.caption, sheet_row.note, sheet_row.impact);
            self.caption(p, ctx, l, area, caption, note, None, impact);
            if right_clicked(ctx, l, c) {
                if let Some(v) = preference_default(name) {
                    set_preference(name, v, out);
                }
            }
            match store::inq_value(name) {
                Some(PrefValue::Float(v)) => {
                    let (lo, hi) = self.range_of(name);
                    let track = Rect::new(c.x, c.y, c.w - 64.0 * k, c.h);
                    let v = kit::track_slider(p, ctx, track, (v - lo) / (hi - lo)).map_or(v, |t| {
                        let v = lo + t * (hi - lo);
                        set_preference(name, PrefValue::Float(v), out);
                        v
                    });
                    p.text_in(
                        &value_style,
                        Rect::new(track.right() + 8.0 * k, c.y, 56.0 * k, c.h),
                        Align::Right,
                        &format!("{v:.0}°"),
                    );
                }
                Some(PrefValue::Bool(on)) => {
                    if let Some(on) = kit::checkbox(p, ctx, c, on) {
                        set_preference(name, PrefValue::Bool(on), out);
                    }
                }
                _ => {}
            }
        }
        for (i, (caption, name, on)) in [
            ("Reverse Horizontal Turning", "reverse-x", orbit.reverse_x),
            ("Reverse Vertical Turning", "reverse-y", orbit.reverse_y),
            ("Sidestep Instead of Running", "sidestep", orbit.sidestep),
            (
                "Zoom In to First Person",
                "first-person",
                orbit.first_person,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)]
            let (l, c) = row(5.2 + i as f32);
            self.mark(caption, c);
            p.text_in(&label, l, Align::Left, caption);
            if let Some(v) = kit::checkbox(p, ctx, c, on) {
                out.settings.push((name.into(), v.to_string()));
            }
            reset(ctx, (l, c), name, out);
        }
        // The camera's own speeds and limits, each a slider over its range, its value beside it.
        {
            use pyreal_client_runtime::orbit::limits;
            let sliders: [CameraSlider; 7] = [
                (
                    "Camera Distance",
                    crate::options::CAMERA_DISTANCE_KEY,
                    orbit.distance,
                    limits::DISTANCE,
                    |v| format!("{v:.2} m"),
                    false,
                ),
                (
                    "Mouse Turning Speed",
                    "mouse-turn",
                    orbit.mouse_turn,
                    limits::MOUSE_TURN,
                    |v| format!("{:.0}%", v / 0.005 * 100.0),
                    false,
                ),
                (
                    "Key Turning Speed",
                    "key-turn",
                    orbit.key_turn,
                    limits::KEY_TURN,
                    |v| format!("{:.0}%", v / 1.6 * 100.0),
                    false,
                ),
                (
                    "Lowest Tilt",
                    "tilt-min",
                    orbit.pitch_min,
                    limits::PITCH_MIN,
                    |v| format!("{:.0}°", v.to_degrees()),
                    false,
                ),
                (
                    "Highest Tilt",
                    "tilt-max",
                    orbit.pitch_max,
                    limits::PITCH_MAX,
                    |v| format!("{:.0}°", v.to_degrees()),
                    false,
                ),
                (
                    "Camera Height",
                    "camera-height",
                    orbit.height,
                    limits::HEIGHT,
                    |v| format!("{v:+.1} m"),
                    false,
                ),
                // The time it takes, as a speed: quicker to the right, at once at the right end.
                (
                    "Camera Recenter Speed",
                    "camera-recentre",
                    orbit.recentre,
                    limits::RECENTRE,
                    |v| {
                        if v < 0.005 {
                            "Instant".to_owned()
                        } else {
                            format!("{v:.2} s")
                        }
                    },
                    true,
                ),
            ];
            for (i, (caption, name, v, (lo, hi), show, quicker_right)) in
                sliders.into_iter().enumerate()
            {
                #[allow(clippy::cast_precision_loss)]
                let (l, c) = row(if i == 0 { 2.2 } else { 8.2 + i as f32 });
                self.mark(caption, c);
                // Classic's keys turn it as fast as the original game's: they have no speed to set.
                if name == "key-turn" && orbit.classic() {
                    let dim = label.colour(ctx.colours.dim());
                    p.text_in(&dim, l, Align::Left, caption);
                    p.text_in(&dim, c, Align::Left, "The original game's");
                    continue;
                }
                reset(ctx, (l, c), name, out);
                p.text_in(&label, l, Align::Left, caption);
                let track = Rect::new(c.x, c.y, c.w - 64.0 * k, c.h);
                let flip = |t: f32| if quicker_right { 1.0 - t } else { t };
                if let Some(t) = kit::track_slider(p, ctx, track, flip((v - lo) / (hi - lo))) {
                    out.settings
                        .push((name.into(), (lo + flip(t) * (hi - lo)).to_string()));
                }
                p.text_in(
                    &value_style,
                    Rect::new(track.right() + 8.0 * k, c.y, 56.0 * k, c.h),
                    Align::Right,
                    &show(v),
                );
            }
        }
        // Whether the camera leans with the ground: the profile's own setting, which the other
        // interfaces' cameras follow too.
        let (l, c) = row(15.2);
        self.mark(ALIGN_TO_SLOPE, c);
        p.text_in(&label, l, Align::Left, ALIGN_TO_SLOPE);
        if let Some(v) = preference_default(slope).filter(|_| right_clicked(ctx, l, c)) {
            set_preference(slope, v, out);
        }
        if let Some(PrefValue::Bool(on)) = store::inq_value(slope) {
            if let Some(on) = kit::checkbox(p, ctx, c, on) {
                set_preference(slope, PrefValue::Bool(on), out);
            }
        }
        // The minimap: north up (the arrow showing the character's facing), or turning with them.
        let (l, c) = row(16.2);
        self.mark("Lock Minimap North", c);
        reset(ctx, (l, c), "minimap-rotates", out);
        p.text_in(&label, l, Align::Left, "Lock Minimap North");
        if let Some(v) = kit::checkbox(p, ctx, c, !self.options_page.minimap_rotates) {
            out.settings
                .push(("minimap-rotates".into(), (!v).to_string()));
        }
        // The pad, under a heading of its own.
        let (l, _) = row(17.4);
        p.text_in(&heading, l, Align::Left, "Gamepad (Experimental)");
        let pad = self.options_page.pad;
        let (l, c) = row(18.4);
        self.mark("Gamepad Mode", c);
        reset(ctx, (l, c), "gamepad", out);
        p.text_in(&label, l, Align::Left, "Gamepad Mode");
        if let Some(v) = kit::checkbox(p, ctx, c, pad.enabled) {
            out.settings.push(("gamepad".into(), v.to_string()));
        }
        // Ticked with no pad connected, the box says why nothing has changed.
        if pad.enabled && !ctx.input.pad.connected {
            let dim = label.colour(ctx.colours.dim());
            let side = (p.art.palette().check_side * k).round() + 10.0 * k;
            let at = Rect::new(c.x + side, c.y, c.w - side, c.h);
            self.mark(NO_PAD, at);
            p.text_in(&dim, at, Align::Left, NO_PAD);
        }
        {
            let (l, c) = row(19.4);
            self.mark("Movement in Gamepad Mode", c);
            reset(ctx, (l, c), "gamepad-movement", out);
            p.text_in(&label, l, Align::Left, "Movement in Gamepad Mode");
            let schemes = MovementMode::ALL;
            let at = schemes.iter().position(|m| *m == pad.movement).unwrap_or(0);
            let names = MOVEMENT_NAMES;
            if let Some(i) = self.dropdown(p, ctx, "Movement in Gamepad Mode", c, &names, at) {
                out.settings.push((
                    "gamepad-movement".into(),
                    crate::options::movement_word(schemes[i]).into(),
                ));
            }
        }
        for (i, (caption, name, value, (lo, hi))) in [
            (
                "Stick Dead Zone",
                "gamepad-dead-zone",
                pad.dead_zone,
                crate::pad::DEAD_ZONE_RANGE,
            ),
            (
                "Camera Speed",
                "gamepad-camera-speed",
                pad.camera_speed,
                crate::pad::CAMERA_SPEED_RANGE,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)]
            let (l, c) = row(20.4 + i as f32);
            self.mark(caption, c);
            reset(ctx, (l, c), name, out);
            p.text_in(&label, l, Align::Left, caption);
            if let Some(v) = kit::slider(p, ctx, c, value, lo, hi) {
                out.settings.push((name.into(), format!("{v:.2}")));
            }
        }
        p.list.pop_clip();
    }
}

/// A right click on a Camera row's caption or control, taken.
fn right_clicked(ctx: &mut Ctx<'_>, l: Rect, c: Rect) -> bool {
    let row = Rect::new(l.x, l.y, c.right() - l.x, l.h);
    let clicked = ctx.input.pressed[1] && ctx.input.hover(&row);
    if clicked {
        ctx.input.pressed[1] = false;
    }
    clicked
}

/// A camera setting's slider: its caption, its settings name, its value, its range, how its
/// value is shown beside it, and whether its value runs the other way, from the top of its range
/// at the left (a time shown as a speed).
type CameraSlider = (
    &'static str,
    &'static str,
    f32,
    (f32, f32),
    fn(f32) -> String,
    bool,
);

/// A line of a page: a heading, or a row under it.
#[derive(Debug, Clone, Copy)]
enum Line {
    Heading(&'static str),
    /// The experimental effects' quality presets.
    Preset,
    /// The preset suggested for the graphics card, and a button that sets it.
    Suggested,
    /// The graphics card's name, under the suggested preset's button.
    SuggestedFor,
    Row(&'static Row),
    /// A line of plain words under a heading or a row: the experimental effects' warning, or why
    /// an effect's box is greyed.
    Notice(&'static str),
    /// Where the experimental effects stand on the device, when there is something to say.
    EffectsStatus,
    /// The Resolution row: the window's size, from a list or by its edges.
    WindowSize,
    /// This interface's scale, under the window's size.
    Scale,
    /// The mouse pointer's size, under the interface's scale.
    CursorSize,
    /// The interface's colour scheme, under its scale.
    ColourScheme,
    /// Whether windows can be popped out, under the colour scheme.
    AllowPopouts,
    /// Whether each character's windows open where it left them, under the colour scheme.
    RememberWindows,
    /// What the vitals' bars read.
    StatusStyle,
    /// How large the party list draws its members.
    PartySize,
    /// Which selections are marked in the world.
    SelectionHighlight,
    /// Whether the ring with the navigation arrow lies round the character.
    NavOnCharacter,
    /// Whether the radar carries the navigation arrow.
    NavOnRadar,
    /// The light that stands at the waypoint.
    WaypointBeacon,
    /// Whether distances are told in metres or in feet.
    DistanceUnits,
    /// Whether resting the pointer on an item assesses it.
    AssessOnHover,
    /// Whether looted items are assessed.
    AssessLooted,
    /// Whether the character is backed up at each log in and log out.
    CharacterBackup,
    /// Whether a lost connection is signed in to again.
    Reconnect,
    PreviewUpdates,
    /// Whether item details compare with what is worn without Shift held.
    CompareWorn,
    /// Whether a skill's tooltip shows its formula.
    SkillFormulas,
    /// Whether item details color what they grade by rarity.
    RarityColours,
    /// Whether the Sets tab and the sets on the bar are shown.
    EquipmentSets,
    /// Whether DreamWeave's own windows and readings are shown.
    DreamWeaveInterface,
    /// Whether another custom server's window is shown: its switch's key, caption and note.
    ServerInterface(&'static (&'static str, &'static str, &'static str)),
    /// Whether the chat tells of a notable place joining the map.
    AnnouncePlaces,
    /// Whether the Vendor window shows the vendor's terms.
    VendorTerms,
    /// Whether the Shop window opens the Inventory window too.
    ShopInventory,
    /// Whether monsters' weaknesses are shown.
    MonsterWeaknesses,
    /// Whether a selected corpse's name has its loot icon.
    CorpseLoot,
    /// Whether a learned spell opens the Spellbook.
    LearnedSpell,
    /// Whether spell bar slots dim when a spell cannot be cast.
    SpellDimming,
    /// Whether the ammunition slot shows over the stance button.
    CombatAmmo,
    /// Whether spells stay where they are on the spell bars.
    BarsLocked,
    /// Whether the Experience Tracker shows on the HUD.
    ExperienceTracker,
    /// Whether Item Counts shows on the HUD.
    ItemCounts,
    /// Whether new loot is sorted into packs.
    SortLoot,
    /// Why the world turns the feature with this key off, under its greyed row.
    FeatureNote(&'static str),
    /// How long before its end an effect shows on the HUD.
    EffectsEnding,
    /// A combat numbers switch: all of them, then outgoing, incoming and healing.
    CombatNumbers(usize),
    /// How low health falls before the low health warning shows.
    LowHealth,
    /// Whether the Journal opens at its Deaths tab on a death.
    DeathRecap,
    /// Whether RynthSuite is on.
    RynthSuite,
    /// Whether the inventory's broom sorts by RynthSort's rules.
    RynthSortBags,
    /// Under the Experimental Features heading, that these features are unfinished.
    ExperimentalWarning,
    /// A Maps and Awareness setting.
    Awareness(AwarenessRow),
    /// Marker Visibility, then a box for each kind of marker by its place in
    /// [`crate::ui::awareness::Visible::ALL`], its marker before its name.
    RadarShow(Option<crate::ui::awareness::Visible>),
    /// Why the world turns the feature of this key off, under its greyed row.
    Refused(&'static str),
    /// The pack drawn, first under Surfaces & Detail while the library holds one.
    ArtPack,
}

/// The caption of an opacity's row: the docked window's, or another window's.
fn opacity_caption(window: u32, active: bool) -> String {
    let which = if active { "Active" } else { "Inactive" };
    if window == 0 {
        format!("{which} Opacity")
    } else {
        format!(
            "{} Opacity ({which})",
            crate::chat_tabs::window_name(window)
        )
    }
}

/// A small window standing out from another behind it over `r`: the Chat page's mark for a tab
/// in a window of its own.
fn undocked_mark(p: &mut Painter<'_>, r: Rect, colour: u32) {
    let k = p.scale;
    let line = 1.0_f32.max(k);
    let (w, h) = (r.w * 0.7, r.h * 0.68);
    let back = Rect::new(r.x, r.bottom() - h, w, h);
    let front = Rect::new(r.right() - w, r.y, w, h);
    p.outline(back, line, crate::draw::with_alpha(colour, 0.55));
    p.fill(front, 0xFF14_1A1E);
    p.outline(front, line, colour);
    p.fill(Rect::new(front.x, front.y, front.w, 2.5 * k), colour);
}

/// The id of the first tab name's text box; each tab's is this and its number.
const TAB_NAME_FIELD: u32 = 0x0C4A_7200;

/// The ids of the chosen rule's text box and of the box a line is tried in.
const RULE_TEXT_FIELD: u32 = 0x0C4A_7190;
const RULE_TRY_FIELD: u32 = 0x0C4A_7191;

/// The id of the Also Highlight text box.
const ALSO_HIGHLIGHT_FIELD: u32 = 0x0C4A_7180;

/// The game's settings this interface leaves off its pages: what its own HUD, camera, chat
/// and pick-ups do their own way, so the setting would change nothing here. The channels the
/// world sends are always all of them ([`crate::ui::chat::LISTENING`]): the tabs choose what
/// shows. Timestamps and bad language are the chat's own settings
/// ([`crate::chat_settings`]).
const HIDDEN_ROWS: [&str; 21] = [
    "Keep Combat Targets in View",
    "Use Main Pack as Default for Picking Up Items",
    "Vivid Targeting Indicator",
    "Display Tooltips",
    "Show Coordinates By the Radar",
    "Side By Side Vitals",
    "Display Spell Durations",
    "Stay in Chat Mode After Sending a Message",
    "Display Timestamps",
    "Filter Language",
    "Chat Font",
    "Chat Font Size",
    "Advanced Combat Interface",
    "Listen to Allegiance Chat",
    "Listen to General Chat",
    "Listen to Trade Chat",
    "Listen to LFG Chat",
    "Listen to Roleplay Chat",
    "Listen to Society Chat",
    "Listen to PK Death Messages",
    "Show Allegiance Logons",
];

/// Full Screen's caption: on a Mac the window's own button makes it full screen, and the page
/// leaves the box off.
const FULL_SCREEN: &str = "Full Screen";

/// The game camera's heading; this interface has its own camera, with its own settings. The one
/// setting under it this camera follows, [`ALIGN_TO_SLOPE`], is on the Camera page.
const HIDDEN_HEADINGS: [&str; 1] = ["Camera and Mouse"];

/// The movement scheme's caption on the Camera page, and the heading of the settings under it.
pub const CONFIGURATION: &str = "Camera Movement Configuration";
pub const MOVEMENT_OPTIONS: &str = "Movement Options";
/// At the top of the Camera page.
pub const RESET_NOTE: &str =
    "Right click on the slider settings to reset to their individual default values.";
/// The profile's settings the Camera page shows under its distance, which the sheet has under the
/// screen's.
const CAMERA_PREFERENCES: [&str; 2] = [names::FIELD_OF_VIEW, names::WIDE_SCREEN_VIEW];

/// Whether `preference` is shown on the Camera page and so left off the Graphics one.
fn on_camera_tab(preference: &str) -> bool {
    CAMERA_PREFERENCES.contains(&preference)
}

/// The value a profile setting's reset gives it.
fn preference_default(name: &str) -> Option<PrefValue> {
    let row = sheet::row_of_preference(PageId::Client, name)?;
    row.default_for(name).map(PrefValue::from)
}

const DEFAULTS_NOTE: &str =
    "Reset the Movement Options to the defaults for this configuration. Right-click an option to reset only that one.";

/// The movement schemes' names, in [`MovementMode::ALL`]'s order.
///
/// [`MovementMode::ALL`]: pyreal_client_runtime::orbit::MovementMode::ALL
const MOVEMENT_NAMES: [&str; 3] = ["Classic", "Character-based", "Camera-based"];

/// The caption of the Camera page's box for the profile's Align Camera to Slope, as the game
/// camera's own heading captions it.
const ALIGN_TO_SLOPE: &str = "Align Camera to Slope";

/// Beside the ticked Gamepad Mode box while no pad is connected.
pub const NO_PAD: &str = "No controller is connected.";

/// Whether this interface leaves `row` off its pages: a row of [`HIDDEN_ROWS`], or a chat window's
/// opacity, which its chat does not draw with.
pub(crate) fn hidden_row(row: &Row) -> bool {
    HIDDEN_ROWS.contains(&row.caption)
        || matches!(row.value, Value::Opacity(_))
        || (cfg!(target_os = "macos") && row.caption == FULL_SCREEN)
}

/// Whether `row` stands indented under the row before it, which it needs on.
fn nested_row(row: &Row) -> bool {
    matches!(row.value, Value::Check(performance::DETAILED))
}

/// Whether a world speaking the November 1999 client's protocol keeps what the row changes: of
/// the character's options, those [`option_on_1999_wire`] names.
pub(crate) fn row_on_1999_wire(row: &Row) -> bool {
    match row.value {
        Value::Option(o) => option_on_1999_wire(o),
        Value::Bit { .. } => false,
        _ => true,
    }
}

/// Whether a character's option is one of the twelve the 1999 options word has.
pub(crate) fn option_on_1999_wire(o: pyreal_client_contract::view::PlayerOption) -> bool {
    use pyreal_client_contract::view::PlayerOption as O;
    matches!(
        o,
        O::AutoRepeatAttack
            | O::IgnoreAllegianceRequests
            | O::IgnoreFellowshipRequests
            | O::AllowGive
            | O::ViewCombatTarget
            | O::ShowTooltips
            | O::UseDeception
            | O::ToggleRun
            | O::StayInChatMode
            | O::AdvancedCombatUI
            | O::AutoTarget
            | O::VividTargetingIndicator
    )
}

/// The tab a Client page topic is shown on.
const fn tab_of(topic: sheet::Topic) -> Option<usize> {
    match topic {
        sheet::Topic::Sound => Some(tab::SOUND),
        sheet::Topic::Interface => Some(tab::INTERFACE),
        sheet::Topic::Graphics => Some(tab::GRAPHICS),
        // The game camera's heading is hidden: this interface has its own camera.
        sheet::Topic::Camera => None,
    }
}

/// The heading over the HUD's own settings, under the windows' on the Interface tab.
const HUD_HEADING: &str = "HUD";
/// The heading of the radar's and the map's rows, under the HUD's, and of the health bars'.
const MAPS_HEADING: &str = "Radar and Map";
const NAV_HEADING: &str = "Navigation";
const CREATURES_HEADING: &str = "Over Creatures";
/// The caption over the boxes for each kind of marker, and their note.
const RADAR_SHOW_CAPTION: &str = "Marker Visibility";
const RADAR_SHOW_NOTE: &str =
    "All shows every kind of marker on the radar and the maps. Custom lets you choose which kinds show.";

/// A Maps and Awareness row of the Interface tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AwarenessRow {
    RadarRings,
    RadarMarkers,
    MiniMap,
    HealthBars,
    BarDebuffs,
    QuestMarkers,
    AllDebuffs,
    OwnBars,
    ActivityCard,
    EventNotices,
    EventSound,
    NearbyHealth,
}

impl AwarenessRow {
    /// The rows of every server; a server's own are in [`server_options`].
    const ALL: [Self; 6] = [
        Self::RadarRings,
        Self::RadarMarkers,
        Self::MiniMap,
        Self::HealthBars,
        Self::BarDebuffs,
        Self::OwnBars,
    ];

    /// The heading that opens a group of rows, before its first.
    const fn heading(self) -> Option<&'static str> {
        match self {
            Self::RadarRings => Some(MAPS_HEADING),
            Self::HealthBars => Some(CREATURES_HEADING),
            _ => None,
        }
    }

    /// Whether the row stands under a server's own switch.
    const fn nested(self) -> bool {
        matches!(
            self,
            Self::QuestMarkers
                | Self::AllDebuffs
                | Self::ActivityCard
                | Self::EventNotices
                | Self::EventSound
                | Self::NearbyHealth
        )
    }

    /// Whether the row is a box to tick, rather than a list of choices.
    const fn ticks(self) -> bool {
        matches!(self, Self::BarDebuffs | Self::OwnBars) || self.nested()
    }

    /// Whether its box is ticked.
    const fn ticked(self, s: crate::ui::awareness::Settings) -> bool {
        match self {
            Self::BarDebuffs => s.bar_debuffs,
            Self::QuestMarkers => s.quest_markers,
            Self::AllDebuffs => s.all_debuffs,
            Self::OwnBars => s.own_bars,
            Self::ActivityCard => s.activity_card,
            Self::EventNotices => s.event_notices,
            Self::EventSound => s.event_sound,
            Self::NearbyHealth => s.nearby_health,
            _ => false,
        }
    }

    const fn caption(self) -> &'static str {
        match self {
            Self::RadarRings => "Radar Rings",
            Self::RadarMarkers => "Markers",
            Self::MiniMap => "Mini Map",
            Self::HealthBars => "Health Bars",
            Self::BarDebuffs => "Creature Debuff Bars",
            Self::QuestMarkers => "Show Quest Markers on NPCs",
            Self::AllDebuffs => "Show Debuffs on All Monsters",
            Self::OwnBars => "Player Vitality Bars",
            Self::ActivityCard => "Show Activity Card",
            Self::EventNotices => "Show World Event Notices",
            Self::EventSound => "Play a Sound for World Events",
            Self::NearbyHealth => "Show Health of Nearby Creatures",
        }
    }

    const fn note(self) -> &'static str {
        match self {
            Self::RadarRings => "Draws faint rings on the radar at these distances, each with its distance beside it.",
            Self::RadarMarkers => "How the markers on the radar are stylized.",
            Self::MiniMap => "Draws the map under the radar's markers, with its roads, rivers and buildings, and lets the radar zoom out to sixteen times its reach.",
            Self::HealthBars => "Shows a health bar under the names of creatures. Target and Attackers covers your target, all the monsters near you and players who hit you. All Nearby adds pets, and other players on Empyrean worlds. DreamWeave and Empyrean worlds send the health of all the creatures near you. Most other worlds send your selection's alone, so other creatures there show their name and level.",
            Self::BarDebuffs => "Show your debuffs and their remaining durations above the creature's name and below the target bar. Requires Health Bars.",
            Self::QuestMarkers => "Mark nearby quest givers with a gold ! for available quests, a silver ? for active quests and a check mark for quests ready to turn in.",
            Self::AllDebuffs => "Shows the debuffs other players put on the monsters near you as well as your own, with the time left under each. Turn this off to see only the ones you cast. It needs Health Bars and Creature Debuff Bars on.",
            Self::OwnBars => "Shows your health, stamina and mana as three thin bars under the middle of the screen.",
            Self::ActivityCard => "Shows a card under the radar with where your Thread or a World Event stands: monsters killed, the boss, entries left on your gem, the time left and the reward to claim. Your kill tasks in progress are listed on it too.",
            Self::EventNotices => "Shows a notice when a World Event is announced, with its town on the Activity card as a link that sets your waypoint. The daily World Event is counted down to in its last 30 minutes.",
            Self::EventSound => "Plays the chat alert chime when a World Event is announced. It needs Show World Event Notices on, and Enable Chat Alerts on under Sound.",
            Self::NearbyHealth => "Asks the server for the health of the 20 creatures nearest you, and shows it in the bars under their names. It needs Health Bars on.",
        }
    }

    const fn key(self) -> &'static str {
        use crate::ui::awareness as a;
        match self {
            Self::ActivityCard => a::ACTIVITY_CARD_KEY,
            Self::EventNotices => a::EVENT_NOTICES_KEY,
            Self::EventSound => a::EVENT_SOUND_KEY,
            Self::NearbyHealth => a::NEARBY_HEALTH_KEY,
            _ => a::KEYS[self as usize],
        }
    }

    const fn feature(self) -> &'static str {
        use crate::ui::awareness as a;
        match self {
            Self::RadarRings => a::RINGS_FEATURE,
            Self::RadarMarkers => a::MARKERS_FEATURE,
            Self::MiniMap => a::LAND_FEATURE,
            Self::HealthBars
            | Self::BarDebuffs
            | Self::QuestMarkers
            | Self::AllDebuffs
            | Self::OwnBars
            | Self::NearbyHealth => a::PLATES_FEATURE,
            Self::ActivityCard | Self::EventNotices | Self::EventSound => {
                crate::ui::activity::FEATURE
            }
        }
    }

    /// The choices' names, and which the settings hold.
    fn choices(self, s: crate::ui::awareness::Settings) -> (Vec<&'static str>, usize) {
        use crate::ui::awareness::{Choice, RadarRings};
        fn of<C: Choice>(at: C) -> (Vec<&'static str>, usize) {
            (
                C::ALL.iter().map(|c| c.name()).collect(),
                C::ALL.iter().position(|c| *c == at).unwrap_or(0),
            )
        }
        match self {
            Self::RadarRings => (
                RadarRings::ALL
                    .iter()
                    .map(|r| r.name_in(crate::ui::waypoint::units()))
                    .collect(),
                RadarRings::ALL
                    .iter()
                    .position(|r| *r == s.radar_rings)
                    .unwrap_or(0),
            ),
            Self::RadarMarkers => of(s.radar_markers),
            Self::MiniMap => of(s.mini_map),
            Self::HealthBars => of(s.health_bars),
            Self::BarDebuffs
            | Self::QuestMarkers
            | Self::AllDebuffs
            | Self::OwnBars
            | Self::ActivityCard
            | Self::EventNotices
            | Self::EventSound
            | Self::NearbyHealth => (Vec::new(), 0),
        }
    }

    /// The settings file's word for choice `i`.
    fn word(self, i: usize) -> &'static str {
        use crate::ui::awareness::{Choice, HealthBars, MiniMap, RadarMarkers, RadarRings};
        fn of<C: Choice>(i: usize) -> &'static str {
            C::ALL.get(i).map_or("", |c| c.word())
        }
        match self {
            Self::RadarRings => of::<RadarRings>(i),
            Self::RadarMarkers => of::<RadarMarkers>(i),
            Self::MiniMap => of::<MiniMap>(i),
            Self::HealthBars => of::<HealthBars>(i),
            Self::BarDebuffs
            | Self::QuestMarkers
            | Self::AllDebuffs
            | Self::OwnBars
            | Self::ActivityCard
            | Self::EventNotices
            | Self::EventSound
            | Self::NearbyHealth => "",
        }
    }
}

/// The Interface, Graphics or Sound tab's lines.
fn client_lines(tab_at: usize, state: &GameState) -> Vec<Line> {
    sheet_lines(PageId::Client, state)
        .into_iter()
        .filter(|(t, _)| *t == tab_at)
        .map(|(_, l)| l)
        .collect()
}

/// A page's headings and rows as this interface shows them, leaving out what the world's era does
/// not have and what this interface does its own way.
fn sheet_lines(page: PageId, state: &GameState) -> Vec<(usize, Line)> {
    let mut out = Vec::new();
    for (heading, rows) in sheet::headings_for(page) {
        if HIDDEN_HEADINGS.contains(&heading.title) {
            continue;
        }
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|r| r.needs.met(state.era.as_ref()) && !hidden_row(r))
            .filter(|r| !r.preference().is_some_and(on_camera_tab))
            .filter(|r| !state.wire_1999 || row_on_1999_wire(r))
            .filter(|r| !effect_left_out(r, state))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let Some(at) = tab_of(sheet::topic(heading.title)) else {
            continue;
        };
        let mut push = |line| out.push((at, line));
        push(Line::Heading(heading.title));
        match heading.title {
            // The interface's scale opens the Interface tab.
            sheet::GENERAL_HEADING => {
                push(Line::Scale);
                push(Line::CursorSize);
                push(Line::ColourScheme);
                push(Line::RememberWindows);
            }
            // The window's size, which its own edges set, opens the Graphics tab.
            sheet::SCREEN_HEADING => push(Line::WindowSize),
            // The presets lead the Quality heading, with what stops the effects when something
            // does.
            sheet::QUALITY_HEADING => {
                push(Line::Preset);
                if state.graphics_adapter.is_some() {
                    push(Line::Suggested);
                    push(Line::SuggestedFor);
                }
                if effects_status(state).is_some() {
                    push(Line::EffectsStatus);
                }
            }
            _ => {}
        }
        for row in rows {
            push(Line::Row(row));
            if let Some(why) = effect_box(row)
                .filter(|_| effects(state).offered())
                .and_then(|name| effect_blocked(name, state))
                .filter(|why| !why.in_tooltip())
            {
                push(Line::Notice(why.reason()));
            }
        }
        if heading.title == sheet::GENERAL_HEADING {
            for line in [
                Line::AssessOnHover,
                Line::AssessLooted,
                Line::CharacterBackup,
                Line::Reconnect,
                Line::CompareWorn,
                Line::RarityColours,
                Line::VendorTerms,
                Line::ShopInventory,
                Line::SkillFormulas,
                Line::MonsterWeaknesses,
                Line::CorpseLoot,
                Line::EquipmentSets,
                Line::DeathRecap,
                Line::LearnedSpell,
                Line::PreviewUpdates,
                Line::Heading(HUD_HEADING),
                Line::StatusStyle,
                Line::PartySize,
                Line::SelectionHighlight,
                Line::ExperienceTracker,
                Line::EffectsEnding,
                Line::LowHealth,
                Line::ItemCounts,
                Line::SortLoot,
                Line::SpellDimming,
                Line::BarsLocked,
                Line::CombatAmmo,
            ]
            .into_iter()
            .chain((0..crate::ui::combat_numbers::KEYS.len()).map(Line::CombatNumbers))
            {
                push(line);
                if matches!(line, Line::ItemCounts)
                    && state.feature_refusal(super::item_counts::FEATURE).is_some()
                {
                    push(Line::FeatureNote(super::item_counts::FEATURE));
                }
                if matches!(line, Line::SortLoot) && super::sort::refusal(state).is_some() {
                    push(Line::FeatureNote(super::sort::FEATURE));
                }
                if matches!(line, Line::ExperienceTracker)
                    && !state.allows_feature(crate::ui::session_rates::FEATURE)
                {
                    push(Line::FeatureNote(crate::ui::session_rates::FEATURE));
                }
            }
            for line in [
                Line::Heading(NAV_HEADING),
                Line::NavOnCharacter,
                Line::NavOnRadar,
                Line::WaypointBeacon,
                Line::DistanceUnits,
                Line::AnnouncePlaces,
            ] {
                push(line);
            }
            for row in AwarenessRow::ALL {
                if let Some(heading) = row.heading() {
                    push(Line::Heading(heading));
                }
                awareness_lines(row, state).for_each(&mut push);
                if row == AwarenessRow::RadarMarkers {
                    push(Line::RadarShow(None));
                    for v in crate::ui::awareness::Visible::ALL {
                        push(Line::RadarShow(Some(v)));
                    }
                }
            }
        }
    }
    if page == PageId::Client {
        if let Some((switch, _)) = server_options(state) {
            out.push((tab::INTERFACE, Line::Heading(SERVER_HEADING)));
            out.push((tab::INTERFACE, switch));
        }
        out.extend(experimental_lines(EXPERIMENTAL_ROWS).map(|l| (tab::INTERFACE, l)));
        out.push((tab::INTERFACE, Line::Heading(BUILT_IN_HEADING)));
        out.push((tab::INTERFACE, Line::RynthSuite));
        out.push((tab::INTERFACE, Line::RynthSortBags));
    }
    out
}

/// The options only the server the session is on has: its switch, and the rows under it while that
/// is on. `None` off a server, and on one with none. Another server's go here.
fn server_options(state: &GameState) -> Option<(Line, &'static [AwarenessRow])> {
    match state.server_id.as_deref().filter(|_| state.connected)? {
        super::dreamweave::ID => Some((
            Line::DreamWeaveInterface,
            &[
                AwarenessRow::QuestMarkers,
                AwarenessRow::AllDebuffs,
                AwarenessRow::ActivityCard,
                AwarenessRow::EventNotices,
                AwarenessRow::EventSound,
            ],
        )),
        id => {
            let rows: &[AwarenessRow] = if id == super::servers::leaftide::ID {
                &[AwarenessRow::NearbyHealth]
            } else {
                &[]
            };
            super::servers::about(Some(id)).map(|a| (Line::ServerInterface(&a.show), rows))
        }
    }
}

/// `row`, and under it why the world turns its feature off, where it does.
fn awareness_lines(row: AwarenessRow, state: &GameState) -> impl Iterator<Item = Line> {
    let refused = state.feature_refusal(row.feature()).is_some();
    std::iter::once(Line::Awareness(row)).chain(refused.then_some(Line::Refused(row.feature())))
}

/// The experimental heading and its warning over `rows`; nothing where there are none.
fn experimental_lines(rows: &[Line]) -> impl Iterator<Item = Line> + '_ {
    [
        Line::Heading(EXPERIMENTAL_HEADING),
        Line::ExperimentalWarning,
    ]
    .into_iter()
    .filter(|_| !rows.is_empty())
    .chain(rows.iter().copied())
}

/// Whether the page leaves `row` out: another box's choice makes the effect mean nothing, or the
/// render scale is not Dynamic, whose frame rate it is.
fn effect_left_out(row: &Row, state: &GameState) -> bool {
    let dynamic = i32::try_from(pyreal_client_contract::options::render_scale::DYNAMIC)
        .ok()
        .map(PrefValue::Int);
    let unasked = row.preference() == Some(names::fidelity::DYNAMIC_RESOLUTION)
        && store::inq_value(names::fidelity::RENDER_SCALE) != dynamic;
    unasked
        || effect_box(row)
            .and_then(|name| effect_blocked(name, state))
            .is_some_and(fidelity::Blocked::hides_the_row)
}

/// The preference of `row` when it is one of the experimental effects' boxes or menus.
fn effect_box(row: &Row) -> Option<&'static str> {
    match row.value {
        Value::Check(name) if fidelity::find(name).is_some() => Some(name),
        Value::Menu(name) if fidelity::is_a_menu(name) => Some(name),
        _ => None,
    }
}

/// Whether the box `name` is ticked, or the menu `name` is off its first choice.
fn ticked(name: &str) -> bool {
    match store::inq_value(name) {
        Some(PrefValue::Bool(on)) => on,
        Some(PrefValue::Int(choice)) => choice != 0,
        _ => false,
    }
}

/// Why the effect `name` draws nothing however it is ticked: what it needs is off, or the
/// device does not trace rays.
fn effect_blocked(name: &str, state: &GameState) -> Option<fidelity::Blocked> {
    fidelity::blocked(name, ticked, state.hifi.rays)
}

/// Whether the effect's box `name` is shown greyed, its tick kept but not changeable: the effects
/// are not offered here, or what the effect needs is off.
fn effect_greyed(name: &str, state: &GameState) -> bool {
    !effects(state).offered() || effect_blocked(name, state).is_some()
}

/// Where the experimental effects stand on the device.
fn effects(state: &GameState) -> fidelity::Availability {
    state.hifi.clone()
}

/// The effects' status line, when something stops them.
fn effects_status(state: &GameState) -> Option<String> {
    let a = effects(state);
    if a.active && a.failed.is_none() {
        return None;
    }
    a.status(fidelity::OPTIONS.iter().any(|o| ticked(o.name)))
}

/// Set a profile preference: shown at once, applied and kept by the game's own preference chain.
fn set_preference(name: &'static str, value: PrefValue, out: &mut Outcome) {
    store::set_value(name, value.clone());
    out.requests.push(UiRequest::SetPreference(name, value));
}

impl Windows {
    /// Chat rules the host read, added after the rules there are with the tabs they need and the
    /// small settings, and a save's result.
    fn chat_files(&mut self, now: f64, out: &mut Outcome) {
        self.exchange.follow_save(Subject::Chat, now);
        let Some(read) = self.exchange.take_reply(Subject::Chat) else {
            return;
        };
        let page = &mut self.options_page;
        let line =
            match read.and_then(|text| crate::interchange::chat_rules::import(&text, &page.chat)) {
                Ok(got) => {
                    let mut rules = page.chat_rules.clone();
                    let mut added = 0;
                    for rule in got.rules {
                        let same = |r: &crate::chat_rules::Rule| crate::chat_rules::Rule {
                            id: 0,
                            ..r.clone()
                        };
                        if !rules.rules.iter().any(|r| same(r) == same(&rule)) {
                            rules.add(rule);
                            added += 1;
                        }
                    }
                    if got.tabs != page.chat {
                        page.chat = got.tabs;
                        out.settings.extend(page.chat.entries());
                    }
                    if added > 0 {
                        out.settings.extend(rules.entries());
                        page.chat_rules = rules;
                    }
                    let look = got.small.applied(&page.chat_look);
                    if look != page.chat_look {
                        out.settings.extend(look.entries());
                        page.chat_look = look;
                    }
                    if added == 0 && got.report.skipped.is_empty() {
                        "Those rules are here already.".to_owned()
                    } else {
                        super::file_exchange::imported(added, got.report.skipped.len(), "rules")
                    }
                }
                Err(why) => why,
            };
        self.exchange.tell(Subject::Chat, line, now);
    }
}

#[cfg(test)]
mod hidden_tests {
    use super::*;

    #[test]
    fn the_interface_tab_opens_with_general_and_ends_with_the_built_in_integrations() {
        let lines: Vec<Line> = sheet_lines(PageId::Client, &GameState::default())
            .into_iter()
            .filter(|(t, _)| *t == tab::INTERFACE)
            .map(|(_, l)| l)
            .collect();
        assert!(matches!(lines[0], Line::Heading("General")), "{lines:?}");
        assert!(!lines.iter().any(|l| matches!(l, Line::Heading("Windows"))));
        let n = lines.len();
        assert!(
            matches!(lines[n - 3], Line::Heading("Built-In Integrations")),
            "{lines:?}"
        );
        assert!(matches!(lines[n - 2], Line::RynthSuite), "{lines:?}");
        assert!(matches!(lines[n - 1], Line::RynthSortBags), "{lines:?}");
        assert_eq!(RYNTHSUITE_CAPTION, "Enable RynthSuite");
    }

    #[test]
    fn the_experimental_features_are_headed_and_warned_of_only_while_there_are_some() {
        assert!(!sheet_lines(PageId::Client, &GameState::default())
            .iter()
            .any(|(_, l)| matches!(
                l,
                Line::Heading("Experimental Features") | Line::ExperimentalWarning
            )));
        assert_eq!(experimental_lines(&[]).count(), 0);
        let lines: Vec<Line> = experimental_lines(&[Line::DeathRecap]).collect();
        assert!(
            matches!(
                lines[..],
                [
                    Line::Heading("Experimental Features"),
                    Line::ExperimentalWarning,
                    Line::DeathRecap
                ]
            ),
            "{lines:?}"
        );
        assert_eq!(
            EXPERIMENTAL_WARNING,
            "Experimental features may be incomplete or unstable."
        );
    }

    #[test]
    fn the_rynthsuite_box_follows_the_options_not_its_own_default() {
        // The page's copy is set from the options every frame; the options start it on.
        assert!(!OptionsState::default().rynthsuite);
        assert!(crate::options::HorizonOptions::default().rynthsuite);
    }

    #[test]
    fn a_1999_world_shows_the_twelve_options_its_word_has_and_the_local_settings() {
        let pages = [PageId::Character, PageId::Chat, PageId::Client];
        let option_rows: Vec<&Row> = pages
            .iter()
            .flat_map(|&p| sheet::rows_for(p))
            .filter(|r| matches!(r.value, Value::Option(_)))
            .collect();
        let kept = option_rows.iter().filter(|r| row_on_1999_wire(r)).count();
        assert!(kept <= 12, "{kept}");
        assert!(kept >= 10, "the sheet names most of the twelve: {kept}");
        assert!(option_on_1999_wire(
            pyreal_client_contract::view::PlayerOption::VividTargetingIndicator
        ));
        assert!(!option_on_1999_wire(
            pyreal_client_contract::view::PlayerOption::PersistentAtDay
        ));
        let local = sheet::rows_for(PageId::Client).find(|r| matches!(r.value, Value::Check(_)));
        assert!(
            local.is_none_or(row_on_1999_wire),
            "a profile preference stays"
        );
    }

    /// The salvage setting is the one behaviour row the Character tab shows.
    #[test]
    fn the_character_tab_shows_the_salvage_row_alone_of_the_behaviour_rows() {
        let behaviour = sheet::page(PageId::Character)
            .headings
            .iter()
            .find(|h| h.text.token == Some("ID_CharacterOption_UIBehavior_Section"))
            .unwrap();
        for r in behaviour.rows {
            let salvage = r.value
                == Value::Option(pyreal_client_contract::view::PlayerOption::SalvageMultiple);
            assert_eq!(hidden_row(r), !salvage, "{}", r.caption);
        }
    }

    #[test]
    fn every_setting_left_off_is_one_the_pages_have_so_none_comes_back_renamed() {
        let pages = [PageId::Character, PageId::Chat, PageId::Client];
        for caption in HIDDEN_ROWS {
            assert!(
                pages
                    .iter()
                    .flat_map(|p| sheet::rows_for(*p))
                    .any(|r| r.caption == caption),
                "{caption}"
            );
        }
        for title in HIDDEN_HEADINGS {
            assert!(
                pages
                    .iter()
                    .flat_map(|p| sheet::headings_for(*p))
                    .any(|(h, _)| h.title == title),
                "{title}"
            );
        }
        // The one camera setting brought onto the Camera page keeps the sheet's caption.
        let slope = pyreal_client_contract::options::names::CAMERA_ALIGN_TO_SLOPE;
        assert!(sheet::rows_for(PageId::Client)
            .any(|r| r.value == Value::Check(slope) && r.caption == ALIGN_TO_SLOPE));
    }
}
