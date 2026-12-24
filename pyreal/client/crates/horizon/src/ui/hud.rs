//! The in-game HUD, laid out at 1080 lines and scaled to the screen:
//!
//! * the parameter bar (health, mana and stamina) at the top centre, as wide as the hotbars;
//! * the hotbars of twelve: the shortcut bar, and over it in the magic stance (or while a spell is
//!   dragged) the spell bar's rows;
//! * the EXP bar along the foot under the hotbars, as wide as they are;
//! * the target bar at the top centre, under the parameter bar;
//! * the status row (enchantments with their time left) at the top right;
//! * the minimap (the radar) in the top-right corner, with the server-info line above it;
//! * the party list (the player and the fellowship) at the left;
//! * the log window (chat, with tabs and an input line) at the bottom left;
//! * the main menu at the bottom right.

use crate::art::AcArt as _;
use pyreal_client_contract::UiRequest;

use crate::art::{Family, Sprite};
use crate::draw::{with_alpha, Anchor, Argb, Rect, WHITE};
use crate::ui::colours;
use crate::ui::game::{BlipKind, GameState, Item, Relation};
use crate::ui::kit::{self, Ctx};
use crate::ui::layout;
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::{WindowId, Windows};
use crate::ui::Outcome;

pub mod ammo;
mod corpse;
pub mod corpse_loot;
pub mod cross;
pub mod effects_ending;
pub(crate) mod glyphs;
mod lamps;
pub mod pad;
mod rounded_tab;
pub mod sense_marks;
pub mod spell_slots;
pub mod waypoint_card;

/// The chat type of the game's own feedback to the player: refusals and warnings.
const FEEDBACK_CHAT_TYPE: u8 = 0x1A;

/// How far left of the screen's middle what is centred along its foot reaches at most, in layout
/// units: the spell bar's tab keys, or in gamepad mode the left cross hotbar held up. The log
/// window docked at the bottom left stops short of it.
pub const FOOT_REACH: f32 = 380.0;

/// The radar's reach where the world names none, in metres, and how many reaches it may zoom out
/// to while it draws the land.
const RADAR_REACH: f32 = 75.0;
const RADAR_LAND_MOST: f32 = 4.0;

/// The most metres across the radar shows: zoomed all the way out over the land.
#[must_use]
pub fn radar_widest(state: &GameState) -> f32 {
    let reach = if state.radar_range > 0.0 {
        state.radar_range
    } else {
        RADAR_REACH
    };
    2.0 * reach * RADAR_LAND_MOST
}

/// The hotbars' slots across the screen, the same for every row: their left edge and width,
/// centred on the middle. The parameter bar and the EXP bar share them.
fn slot_span(sw: f32, k: f32) -> (f32, f32) {
    let w = 12.0 * 46.0 * k - 2.0 * k;
    (sw / 2.0 - w / 2.0, w)
}

/// How tall a vital's bar is, its label and number inside it.
const VITAL_HEIGHT: f32 = 24.0;

/// What the vitals' bars read, centred in each: the name and the current value, the current
/// value and the maximum, or the name with both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusStyle {
    #[default]
    NameCurrent,
    CurrentMax,
    NameCurrentMax,
}

impl StatusStyle {
    /// Every style, in the order Settings lists them.
    pub const ALL: [Self; 3] = [Self::NameCurrent, Self::CurrentMax, Self::NameCurrentMax];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NameCurrent => "Name & Remaining",
            Self::CurrentMax => "Remaining / Maximum",
            Self::NameCurrentMax => "Name & Remaining / Maximum",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NameCurrent => "name-current",
            Self::CurrentMax => "current-max",
            Self::NameCurrentMax => "name-current-max",
        }
    }

    /// The style a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }
}

/// A vital's number as its bar shows it: whole below 1000, else in tenths of a thousand
/// (`1.2k`), of a million (`3.4M`) or of a billion (`1.2B`), cut down and never rounded up, so a
/// bar never shows more than is left. The tooltip keeps it whole.
#[must_use]
pub fn short_number(n: u32) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let (tenths, unit) = match n {
        ..1_000_000 => (n / 100, "k"),
        1_000_000..1_000_000_000 => (n / 100_000, "M"),
        _ => (n / 100_000_000, "B"),
    };
    format!("{}.{}{unit}", tenths / 10, tenths % 10)
}

/// The fewest and the most rows the spell bar shows.
pub const SPELL_ROWS: (usize, usize) = (1, 5);

/// What the HUD Layout window's spell bar row count does.
const SPELL_ROWS_NOTE: &str = "Set how many rows appear on the spell bar in magic mode. Each row \
     shows the next 12 spells in the tab.";

/// A bar row's slots, and how far one row stands above the next.
const ROW_SLOTS: usize = 12;
const ROW_STEP: f32 = 48.0;

/// How far the spell bar stands up off the shortcut bar, so its plate clears it.
const SPELL_LIFT: f32 = 10.0;
/// How far the spell bar's plate reaches past its slots' frames on every side.
const PLATE_PAD: f32 = 6.0;
/// How far a slot's frame stands above the slot.
const FRAME_RISE: f32 = 2.0;
/// The spell bar's tabs on its plate's top edge: their height, the gap between two and how round
/// their top corners are.
const TAB: (f32, f32, f32) = (16.0, 2.0, 7.0);
/// The spell bar's plate: its ground, its edge and the faint line inside the edge.
const PLATE: (u32, u32, u32) = (0xC014_2448, 0xE070_A8F0, 0x5070_A8F0);
/// The spell bar's plate's edge dims and comes back: how far it dims, and its pace.
const PULSE: (f32, f64) = (0.5, 1.6);
/// The spell bar's slots: deep blue recesses, cooled frames and a pale rim.
const SPELL_SLOT: kit::SlotLook = kit::SlotLook {
    well: 0xF014_2040,
    frame: 0xFF90_B0FF,
    rim: Some(0xB0A0_C8FF),
};

/// How long a feedback line floats at the top of the screen.
const NOTICE_SECONDS: f64 = 4.0;

/// What an effect with no end shows for its time left: the infinity sign.
pub const LASTING: &str = "\u{221E}";

/// The tint over a spell whose components the player lacks: dark, leaning a little red.
pub const LACKING_TINT: u32 = 0xFF78_3C3C;
/// The tint over a spell whose target is out of its range: its own colours at a fifth opacity.
pub const OUT_OF_RANGE_TINT: u32 = 0x33FF_FFFF;
/// The colour of a spell tooltip's line naming the component the player lacks: red.
pub const LACKING_TEXT: u32 = 0xFFFF_5A4A;
/// The colour of a spell tooltip's line saying its target is out of range: yellow.
pub const OUT_OF_RANGE_TEXT: u32 = 0xFFFF_E060;
/// The colour of a spell's line saying its school is untrained: red.
pub const UNTRAINED_TEXT: u32 = LACKING_TEXT;

/// The tint a spell bar slot draws its spell in for why it cannot be cast.
#[must_use]
pub fn unready_tint(why: &pyreal_client_contract::spellbook::SpellUnready) -> u32 {
    use pyreal_client_contract::spellbook::SpellUnready;
    match why {
        SpellUnready::MissingComponent(_) => LACKING_TINT,
        SpellUnready::OutOfRange => OUT_OF_RANGE_TINT,
    }
}

/// The colour a spell's tooltip says why it cannot be cast in.
#[must_use]
pub fn unready_text(why: &pyreal_client_contract::spellbook::SpellUnready) -> u32 {
    use pyreal_client_contract::spellbook::SpellUnready;
    match why {
        SpellUnready::MissingComponent(_) => LACKING_TEXT,
        SpellUnready::OutOfRange => OUT_OF_RANGE_TEXT,
    }
}

/// A pending tooltip, drawn last.
#[derive(Debug, Clone)]
struct Tip {
    title: String,
    lines: Vec<String>,
    /// Line `i`'s own colour, where it has one.
    colours: Vec<u32>,
    /// The item of the shortcut it is for, whose details stand in for it once drawn.
    item: Option<pyreal_primitives::ObjectId>,
}

/// The icon at the top of the screen while panels are out in windows of their own, and its list.
#[derive(Debug, Default, Clone)]
pub struct PoppedOut {
    /// Whether the list is open.
    pub open: bool,
    /// When it was last opened or closed.
    pub opened_at: f64,
    /// The icon, while it shows, before the layout places it.
    pub icon: Option<Rect>,
    /// Each panel's Bring Back button in the list.
    pub rows: Vec<(WindowId, Rect)>,
    /// The list's Bring All Back button.
    pub all: Option<Rect>,
}

/// The HUD's state across frames.
#[derive(Debug, Default)]
pub struct Hud {
    /// The log window.
    pub log: crate::ui::chat::ChatLog,
    /// The commands asked quietly for the windows, whose answers stay out of the log.
    pub quiet: crate::ui::quiet::QuietAsks,
    /// The Timers' quests asked once a sign-in.
    pub sign_in_ask: crate::ui::quiet::SignInAsk,
    /// The damage and healing numbers over bodies in the world.
    pub combat_numbers: crate::ui::combat_numbers::CombatNumbers,
    /// What attacks set off, and the player's Dirty Fighting effects still up.
    pub procs: crate::ui::procs::Procs,
    /// The text over a route's points near the character, with where each falls on screen.
    pub nav_labels: Vec<(f32, f32, String)>,
    /// The Navigation card's route lines, while a route is walked or recorded.
    pub nav_card: Option<crate::nav_marks::NavCard>,
    /// The main menu entry whose sub-menu is open.
    menu_open: Option<usize>,
    /// The open sub-menu's rows as drawn this frame: each entry's name and its key.
    menu_rows: Vec<(String, Option<String>)>,
    /// Where the server's line begins at its own place, which the popped-out windows' icon
    /// stands left of.
    server_left: f32,
    /// The popped-out windows' icon and list, as last drawn.
    popped: PoppedOut,
    /// The low health warning.
    pub low_health: crate::ui::low_health::LowHealth,
    /// The selected creature's weakness table row in a sentence, for its tooltip.
    pub target_weakness: Option<(pyreal_primitives::ObjectId, String)>,
    tip: Option<Tip>,
    /// Smoothed vitals, for the delayed "damage chunk".
    shown: [f32; 3],
    /// Each shortcut slot's cooldown as last told: its seconds left and when it was told, so
    /// the sweep runs down every frame between the game's updates.
    cooldowns: std::collections::HashMap<usize, (f64, f64)>,
    /// The game's feedback lines floating at the top of the screen, with when each arrived.
    notices: Vec<(String, f64)>,
    /// When the player's level last changed, for the banner.
    level_seen: u32,
    level_banner_at: Option<f64>,
    /// Where the player has put each element.
    pub layout: crate::ui::layout::HudLayout,
    /// The elements a plugin hides ([`crate::retail_ui`]), by their layout names.
    pub retail_hidden: std::collections::BTreeSet<&'static str>,
    /// The shortcut slots a drag can land on, on screen, with their slot numbers.
    pub drop_slots: Vec<(Rect, u32)>,
    /// The carried item of the shortcut the pointer is on this frame, for the windows to show.
    shortcut_item: Option<Item>,
    /// The world and character the layout was loaded for.
    layout_for: Option<String>,
    /// The HUD Layout window was open last frame.
    layout_open: bool,
    /// The folder the layout files live in.
    pub settings_dir: Option<std::path::PathBuf>,
    /// The spell tab the spell bar shows, and the spell the cast key casts.
    spell_tab: usize,
    spell_index: usize,
    /// The tab's row (of twelve) the spell bar's first row shows, and the tab and spell it was
    /// last fitted to, so a new selection scrolls into view and a scroll keeps it.
    spell_top: usize,
    spell_fitted: Option<(usize, usize)>,
    /// A spell is being dragged, so the spell bar is up in any stance to take it.
    spell_drag: bool,
    /// The tab a drag is held over, and since when, to turn the spell bar to it.
    tab_held: Option<(usize, f64)>,
    /// A press on the spell bars or the shortcut bar uses what is there; only a Shift-drag picks
    /// it up.
    pub bars_locked: bool,
    /// Where each spell stands on the spell bar, by tab.
    pub spell_slots: spell_slots::SpellSlots,
    /// The shape of the spell bar's tabs.
    tab_shape: rounded_tab::RoundedTab,
    /// The log-out question is up.
    log_out_asked: bool,
    /// Its words, from the game's string table.
    pub log_out_text: String,
    /// A window's text box has the keyboard.
    pub other_text_focus: bool,
    /// The attack power notch is being dragged.
    power_drag: bool,
    /// The effects list open under its icon: `Some(true)` the harmful ones, `Some(false)` the
    /// beneficial ones; and how far it is scrolled.
    effects_open: Option<bool>,
    /// When the effects list was opened, and whether a window has opened since (which then
    /// takes Escape before the list does).
    effects_opened_at: f64,
    window_over_effects: bool,
    effects_scroll: f32,
    /// The effects ending soon, shown as icons of their own.
    pub ending: effects_ending::EffectsEnding,
    /// How far the radar is zoomed in: 1 its full reach, down to a quarter; 0 is unset (full).
    radar_zoom: f32,
    /// The heading the radar shows, easing after the character's, and when it was last moved.
    radar_heading: Option<(f32, f64)>,
    /// How far the waypoint is as the radar showed it this frame, and where.
    pub waypoint_distance: Option<(String, Rect)>,
    /// Where the corpse's stone stood on the radar's rim this frame.
    pub corpse_stone: Option<Rect>,
    /// The minimap turns with the character; otherwise it stands north up.
    pub minimap_rotates: bool,
    /// Spell bar slots stay lit whatever keeps their spells from being cast.
    pub keep_spells_lit: bool,
    /// The ammunition slot shows over the stance button in the missile stance.
    pub combat_ammo: bool,
    /// Dual wield attacks swing only the main hand.
    pub main_hand: bool,
    /// The radar's rings, markers and land, as the player chose them.
    pub awareness: crate::ui::awareness::Settings,
    /// The land drawn under the radar.
    ground: crate::ui::awareness::Ground,
    /// The world from above the radar asks the presentation for this frame, and the ask it
    /// keeps while that still serves.
    pub above_ask: Option<pyreal_client_contract::overlay::AboveAsk>,
    above_last: Option<pyreal_client_contract::overlay::AboveAsk>,
    /// What the health bars over creatures remember.
    pub plates: crate::ui::plates::Plates,
    /// The game was last told the health bars are off; it takes them as on until told.
    health_bars_off_told: bool,
    /// The corpses of the player's kills, for the radar.
    pub kills: crate::ui::awareness::Kills,
    /// How far the radar may zoom out, in its reaches: 1, or 4 while it draws the land.
    radar_most: f32,
    /// How many rows the spell bar shows, as the player chose.
    pub spell_rows: usize,
    /// The keys the interface plays with: Classic gives F1 to F9 to windows.
    pub key_layout: crate::options::KeyLayout,
    /// The row count the HUD Layout window shows while it is unsaved, and one just saved, for the
    /// settings to keep.
    rows_edit: Option<usize>,
    pub rows_saved: Option<usize>,
    /// What the vitals' bars read, as the player chose.
    pub status_style: StatusStyle,
    /// Where the way to a waypoint is shown.
    pub waypoint_style: crate::ui::waypoint::WaypointStyle,
    /// The plugins' blips for the minimap this frame.
    pub plugin_radar: Vec<pyreal_plugin_ui::RadarMark>,
    /// What the HUD's clicks asked the information windows to show this frame.
    asks: Vec<crate::ui::panels::info::Ask>,
    /// The pad's cross hotbars, their sets and what is bound to them.
    pub cross: cross::CrossBars,
    /// The pad's alternate selection: what it rests on, cycled apart from the selection.
    pub alt: Option<pyreal_primitives::ObjectId>,
    /// Something was selected, as the last frame had it.
    pub has_target: bool,
    /// An item's use waits for what it goes on (the game's targeting).
    pub targeting: bool,
    /// The middle of the screen across, in pixels, as last drawn: where the alternate selection
    /// starts from.
    pub screen_middle: f32,
    /// Where the pad's menu stood last frame, while it is open.
    pub pad_menu_rect: Option<Rect>,
    /// How each of Sense's finds was marked over the world this frame.
    sense_drawn: Vec<(pyreal_primitives::ObjectId, sense_marks::Drawn)>,
}

/// What a new player is asked about the keys, once in the world.
pub const KEY_LAYOUT_QUESTION: &str = "Which keys would you like to play with? Modern uses W, A, S and D to move and Q and E to sidestep. Classic uses the original game's keys, with Z and C to sidestep and X to walk backwards. You can change this later in Settings under Key Bindings.";

/// The action that logs the character out (Shift+Escape), and the one that also quits.
pub const ACTION_LOG_OUT: u32 = 0x1000_0026;
pub const ACTION_QUIT: u32 = 0x1000_0027;

/// Escape as the key bindings page names it, beside Log Out in the System menu.
pub const ESCAPE_KEY_NAME: &str = "Esc";
/// The game's use-the-selection action, which the interface answers itself: pick up, use, or
/// find the nearest thing.
pub const ACTION_USE: u32 = 0x1000_0025;
/// The game's own actions the use key hands on: pick up the selection, and select the nearest
/// thing on the compass.
pub const ACTION_PICK_UP: u32 = 0x1000_002C;
pub const ACTION_CLOSEST_THING: u32 = 0x1000_002F;
/// The game's next- and previous-monster actions, which the interface answers itself by
/// distance ([`tab_target`]).
pub const ACTION_PREVIOUS_MONSTER: u32 = 0x1000_0036;
pub const ACTION_NEXT_MONSTER: u32 = 0x1000_0037;
/// The game's map action, which opens and closes the Map window.
pub const ACTION_MAP: u32 = 0x1000_0017;
/// The player's first key for `action`, as the key bindings page names it.
#[must_use]
pub fn bound_key(keys: Option<&crate::ui::game::KeyBindingsView>, action: u32) -> Option<String> {
    keys?
        .rows
        .iter()
        .find(|r| r.action == action)
        .and_then(|r| r.keys.iter().find(|k| !k.is_empty()).cloned())
}

/// `name` with the player's first key for the first of `actions` that has one, as the key
/// bindings page names the key: "Character (C)". With no key bound, or no key map yet, just the
/// name.
#[must_use]
pub fn with_shortcut(
    name: &str,
    keys: Option<&crate::ui::game::KeyBindingsView>,
    actions: impl IntoIterator<Item = Option<u32>>,
) -> String {
    let key = keys.and_then(|k| {
        actions.into_iter().flatten().find_map(|a| {
            k.rows
                .iter()
                .find(|r| r.action == a)
                .and_then(|r| r.keys.iter().find(|k| !k.is_empty()))
        })
    });
    match key {
        Some(key) => format!("{name} ({key})"),
        None => name.to_owned(),
    }
}

/// The menu bar's buttons' side, layout units.
const MENU_BUTTON: f32 = 34.0;

/// How far the menu bar stands from the screen's right edge and its foot, layout units.
const MENU_MARGIN: f32 = 14.0;

/// The side of the icon left of each sub-menu entry's name, layout units.
const MENU_ROW_ICON: f32 = 20.0;

/// The menu bar in the lower right for `count` buttons close together, with room above and below
/// them and its ground drawn: the bar, and each button's place on it, each on a whole pixel.
pub(crate) fn menu_bar(p: &mut Painter<'_>, count: usize) -> (Rect, Vec<Rect>) {
    let k = p.scale;
    let (sw, sh) = p.screen;
    let size = (MENU_BUTTON * k).round();
    let gap = (2.0 * k).round().max(1.0);
    let (pad_x, pad_y) = ((6.0 * k).round(), (7.0 * k).round());
    let margin = (MENU_MARGIN * k).round();
    #[allow(clippy::cast_precision_loss)]
    let n = count as f32;
    let bar_w = n * size + (n - 1.0).max(0.0) * gap + 2.0 * pad_x;
    let bar = Rect::new(
        sw - margin - bar_w,
        sh - margin - size - 2.0 * pad_y,
        bar_w,
        size + 2.0 * pad_y,
    );
    if p.art.has_piece("window.tl") {
        // So the gold reads against any ground.
        kit::plain_ground(p, bar);
    }
    #[allow(clippy::cast_precision_loss)]
    let places = (0..count)
        .map(|i| {
            Rect::new(
                bar.x + pad_x + i as f32 * (size + gap),
                bar.y + pad_y,
                size,
                size,
            )
        })
        .collect();
    (bar, places)
}

/// A menu bar button's own icon `icon` at `r`, brighter and backed while `lit`.
pub(crate) fn menu_icon(p: &mut Painter<'_>, r: Rect, icon: &str, lit: bool) {
    if lit && p.art.has_piece("window.tl") {
        p.fill(r, 0x30C8_9646);
    }
    if let Some(icon) = p.piece(icon) {
        p.sprite(&icon, r, if lit { WHITE } else { 0xFFD0_D0D0 });
    }
}

/// The monster to select for Tab: the nearest first, then each further one in turn (`nearer_first`),
/// or the furthest first, then each nearer one (Shift+Tab), round again at the end. Monsters only:
/// the creatures the radar shows to fight.
#[must_use]
pub fn tab_target(state: &GameState, nearer_first: bool) -> Option<pyreal_primitives::ObjectId> {
    let selected = state.target.as_ref();
    let mut monsters: Vec<(f32, pyreal_primitives::ObjectId)> = state
        .blips
        .iter()
        .filter(|b| match b.kind {
            BlipKind::Creature => true,
            BlipKind::Selected => selected.is_some_and(|t| {
                t.id == b.id && matches!(t.relation, Relation::Hostile | Relation::Engaged)
            }),
            _ => false,
        })
        .map(|b| (b.dx * b.dx + b.dy * b.dy, b.id))
        // No further than the radar reaches.
        .filter(|(d2, _)| *d2 <= state.radar_range * state.radar_range)
        .collect();
    monsters.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1 .0.cmp(&b.1 .0)));
    let n = monsters.len();
    if n == 0 {
        return None;
    }
    let at = selected.and_then(|t| monsters.iter().position(|(_, id)| *id == t.id));
    let i = match (at, nearer_first) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    Some(monsters[i].1)
}

/// What the game says when a log-off is refused in the air.
const AIRBORNE_REFUSAL: &str = "Cannot log off while in mid-air.";

/// The window a window key opens and closes: the game's panel keys, on the windows that carry
/// those panels here.
#[must_use]
pub fn window_for_action(action: u32) -> Option<WindowId> {
    Some(match action {
        // Allegiance, fellowship.
        0x1000_000E => WindowId::Allegiance,
        0x1000_000F => WindowId::Social,
        // Spellbook, spell components.
        0x1000_0011 | 0x1000_0012 => WindowId::Actions,
        // Attributes, skills.
        0x1000_0014 | 0x1000_0015 => WindowId::Character,
        // World and map.
        0x1000_0016 | 0x1000_0017 => WindowId::Map,
        // Inventory.
        0x1000_0019 => WindowId::Inventory,
        // Options, and the gameplay options Escape opens with nothing selected.
        0x1000_001A | 0x1000_001B => WindowId::Options,
        // The social panel; spell management; skill management; titles.
        0x1000_000D => WindowId::Social,
        0x1000_0010 => WindowId::Actions,
        0x1000_0013 | 0x1000_011A => WindowId::Character,
        // Vitae; the house; the option and key pages; contracts.
        0x1000_000C => WindowId::Vitae,
        0x1000_0018 => WindowId::House,
        0x1000_001C | 0x1000_001D | 0x1000_001F => WindowId::Options,
        0x1000_012E => WindowId::Journal,
        // Character information; friends; the quest journal.
        0x1000_0005 => WindowId::Character,
        0x1000_0118 => WindowId::Social,
        0x1000_0128 => WindowId::Journal,
        // This client's own key for the Admin window.
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_ADMIN_WINDOW.0 => WindowId::Admin,
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_BUG_REPORT.0 => {
            WindowId::BugReport
        }
        // Navigate's key, offered with RynthSuite's Navigation window.
        a if a == pyreal_client_contract::actions::pyreal::NAVIGATE.0 => WindowId::Navigation,
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_RYNTHSUITE.0 => WindowId::RynthAi,
        // Offered only on DreamWeave, so the key does nothing elsewhere.
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE.0 => {
            WindowId::DreamWeave
        }
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_COMMAND_BUTTONS.0 => {
            WindowId::CommandButtons
        }
        // The death recap's and Sense's keys, for the Journal's Deaths and Sense tabs.
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_DEATH_RECAP.0 => {
            WindowId::Journal
        }
        a if a == pyreal_client_contract::actions::pyreal::TOGGLE_SENSE.0 => WindowId::Journal,
        _ => return None,
    })
}

/// The key page's rows, without the keys of RynthSuite's windows while it is off.
pub fn offer_rynthsuite_keys(keys: &mut crate::ui::game::KeyBindingsView, rynthsuite: bool) {
    if !rynthsuite {
        keys.rows
            .retain(|r| !window_for_action(r.action).is_some_and(WindowId::is_rynthsuite));
    }
}

/// The key page's rows, without the DreamWeave window's key while its window is not offered.
pub fn offer_dreamweave_key(keys: &mut crate::ui::game::KeyBindingsView, shown: bool) {
    if !shown {
        let dreamweave = pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE.0;
        keys.rows.retain(|r| r.action != dreamweave);
    }
}

/// The system a window key belongs to, where its window holds more than that system.
#[must_use]
pub const fn key_surface(action: u32) -> Option<pyreal_client_contract::era::EraSurface> {
    use pyreal_client_contract::era::EraSurface as S;
    match action {
        // The contract key; the journal's two keys; the titles key.
        0x1000_012E => Some(S::Contracts),
        0x1000_0128 | 0x1000_0129 => Some(S::Journal),
        0x1000_011A => Some(S::Titles),
        _ => None,
    }
}

/// The HUD Layout window's size, in layout units: the room its title bar keeps over its contents
/// and bottom frame.
const LAYOUT_SIZE: (f32, f32) = (480.0, kit::BODY_TOP + 190.0);

/// The target bar's health for `t`: how full its channel is drawn and the number over it, or
/// `None` for no bar. A player, a person or a creature has health, as the selection's ring marks
/// them; a thing has none. A health the game has not told is no bar either, rather than a guess:
/// the alternate selection's, a selection's before the server answers for it, or one a world
/// never sends.
#[must_use]
pub fn target_health(t: &crate::ui::game::Target) -> Option<(f32, String)> {
    if !crate::ring::ringed(t.relation) {
        return None;
    }
    let h = t.health?.clamp(0.0, 1.0);
    Some((
        h,
        format!("{}%", pyreal_primitives::num::to_i32((h * 100.0).round())),
    ))
}

/// How long a debuff has left, in its tooltip's words: "It has 1 minute 5 seconds left."
#[must_use]
pub fn left_words(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = seconds.max(0.0).ceil() as u64;
    let unit = |n: u64, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    let parts: Vec<String> = [(h, "hour"), (m, "minute"), (s, "second")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, one)| unit(n, one))
        .collect();
    if parts.is_empty() {
        "It is about to end.".to_owned()
    } else {
        format!("It has {} left.", parts.join(" "))
    }
}

/// The target bar's health channel, under the parameter bar, before the HUD Layout's placement.
fn target_channel(k: f32, (sw, _): (f32, f32)) -> Rect {
    let w = 440.0 * k;
    Rect::new(sw / 2.0 - w / 2.0, 78.0 * k, w, 14.0 * k)
}

/// Where the target bar's `n` debuff icons stand under `bar`, left to right in rows as wide as the
/// bar: large while one row holds them, smaller past that.
#[must_use]
pub fn debuff_cells(bar: Rect, n: usize, k: f32) -> Vec<Rect> {
    let gap = 3.0 * k;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a count.
    let fits = |s: f32| (((bar.w + gap) / (s + gap)).floor().max(1.0)) as usize;
    let large = 24.0 * k;
    let s = if n <= fits(large) { large } else { 18.0 * k };
    let per_row = fits(s);
    (0..n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few icons.
            let (col, row) = ((i % per_row) as f32, (i / per_row) as f32);
            Rect::new(
                bar.x + col * (s + gap),
                bar.bottom() + 6.0 * k + row * (s + gap),
                s,
                s,
            )
        })
        .collect()
}

/// A debuff's icon in `r` with the share of its time left along its foot.
fn debuff_icon(p: &mut Painter<'_>, d: &crate::ui::plates::Shown, r: Rect, fade: f32) {
    let k = p.scale;
    p.fill(r.inset(-1.0), with_alpha(0xFF00_0000, fade));
    if let Some(sprite) = p.art.ac_component(d.icon) {
        p.sprite(&sprite, r, with_alpha(WHITE, fade));
    }
    let h = (r.h / 8.0).max(2.0 * k);
    p.fill(
        Rect::new(r.x, r.bottom() - h, r.w * d.left, h),
        with_alpha(0xFFF3_D36C, fade),
    );
}

impl Hud {
    /// The game's actions that are the interface's: the shortcut keys, the window keys and
    /// logging out; and the spell keys, on the second bar.
    pub fn game_keys(
        &mut self,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
        out: &mut Outcome,
    ) {
        use pyreal_ui_logic::shortcuts::{shortcut_action, ShortcutAction};
        for action in std::mem::take(&mut ctx.input.actions) {
            // A later spell bar row's key casts from that row, in the magic stance and while the
            // row is shown.
            if let Some((row, col)) = spell_row_slot(action) {
                let magic = state.combat_mode == pyreal_client_contract::combat_mode::MAGIC;
                if magic && row < self.rows_shown() {
                    let at = (self.spell_top + row) * ROW_SLOTS + col;
                    if let Some(id) = self.spell_at(at) {
                        self.spell_index = at;
                        out.requests.push(UiRequest::CastSpell { spell_id: id });
                    }
                }
                continue;
            }
            if let Some(a) = shortcut_action(action) {
                match a {
                    ShortcutAction::Use { slot, primary } => {
                        let Some(s) = state.shortcuts.iter().find(|s| s.index == slot) else {
                            // A set there is put on.
                            if let Some(set) = windows.bar_set(slot).filter(|_| primary) {
                                if state.in_world && state.connected {
                                    out.requests.push(UiRequest::EquipSet(set.request()));
                                }
                                continue;
                            }
                            // A command button there sends its one line.
                            let button = windows.bar_button(slot);
                            if let Some(b) = button.filter(|_| primary) {
                                let line = b.line.trim();
                                if state.in_world && state.connected && !line.is_empty() {
                                    out.send_button(line.to_owned(), b.ask);
                                }
                            }
                            continue;
                        };
                        let request = match (s.spell, s.object) {
                            (_, Some(item)) if state.targeting => {
                                Some(UiRequest::ExecuteTargetItem(item))
                            }
                            (Some(spell_id), _) if primary => {
                                Some(UiRequest::CastSpell { spell_id })
                            }
                            (_, Some(item)) if primary => Some(UiRequest::Use(item)),
                            (_, Some(item)) => Some(UiRequest::Select(item)),
                            _ => None,
                        };
                        out.requests.extend(request);
                    }
                    ShortcutAction::CreateToSelected => {
                        if let Some(t) = &state.target {
                            out.requests.push(UiRequest::CreateShortcut(t.id));
                        }
                    }
                }
            } else if let Some(id) = window_for_action(action) {
                // A key for a system the world lacks does nothing.
                if action == pyreal_client_contract::actions::pyreal::TOGGLE_DEATH_RECAP.0 {
                    windows.toggle_deaths(ctx.time);
                } else if action == pyreal_client_contract::actions::pyreal::TOGGLE_SENSE.0 {
                    windows.toggle_sense(ctx.time);
                } else if action == pyreal_client_contract::actions::pyreal::NAVIGATE.0 {
                    if let Some(w) = &windows.waypoints.active {
                        windows.navigate_pressed(w.into(), state, ctx.time, out);
                    }
                } else if (id != WindowId::Admin || state.is_admin)
                    && !key_surface(action).is_some_and(|s| windows.refuses(s))
                {
                    windows.toggle(id, ctx.time);
                }
            } else if crate::ui::chat::is_chat_action(action) {
                // A window's text box with the keyboard keeps the chat keys for itself.
                if !self.other_text_focus {
                    let was_typing = self.log.typing();
                    self.log.action(action, state, out);
                    // The Enter that opened the line does not also send it.
                    if !was_typing && self.log.typing() {
                        ctx.input.take_key(crate::ui::input::vk::ENTER);
                    }
                }
            } else if action == ACTION_NEXT_MONSTER || action == ACTION_PREVIOUS_MONSTER {
                if let Some(id) = tab_target(state, action == ACTION_NEXT_MONSTER) {
                    out.requests.push(UiRequest::Select(id));
                }
            } else if action == pyreal_client_contract::actions::pyreal::LOOT_ALL.0 {
                if let Some(r) = crate::ui::panels::loot_all_request(state) {
                    out.requests.push(r);
                }
            } else if action == pyreal_client_contract::actions::pyreal::TIDY_PACK.0 {
                windows.tidy_key(state, ctx.time, out);
            } else if action == pyreal_client_contract::actions::pyreal::STOP_ALL_AUTOMATION.0 {
                windows
                    .automation
                    .request(crate::ui::panels::automation::AutomationRequest::StopAll);
            } else if action == pyreal_client_contract::actions::pyreal::AUTOMATION_PANIC.0 {
                windows
                    .automation
                    .request(crate::ui::panels::automation::AutomationRequest::Panic);
            } else if let Some(mark) = crate::ui::panels::marks::mark_for_action(action) {
                windows.mark_key(state, mark);
            } else if action == ACTION_USE {
                Self::use_key(state, out);
            } else if action == ACTION_LOG_OUT {
                self.ask_log_out(ctx);
            } else if action == ACTION_QUIT {
                out.quit = true;
            }
        }
        // The keys the interface keeps for itself, while nothing is being typed: F1 to F9 select
        // the fellowship's members in turn (with Shift in the Classic layout, whose F-keys open
        // windows), T opens the stack splitter and puts the keyboard in its number,
        // and Escape with nothing open lets go of the selection, and with nothing selected either
        // asks to log out. None of them while the HUD is being laid out.
        let typing = self.log.has_text_focus() || self.other_text_focus;
        if !typing && !windows.is_open(WindowId::Layout) {
            let fellow_keys =
                self.key_layout == crate::options::KeyLayout::Modern || ctx.input.shift;
            for n in 0..9u8 {
                if fellow_keys && ctx.input.take_key(0x70 + usize::from(n)) {
                    if let Some(id) = fellow_in_reach(state, usize::from(n)) {
                        out.requests.push(UiRequest::Select(id));
                    }
                }
            }
            if ctx.input.take_key(0x54) {
                windows.focus_splitter();
            }
            // Escape closes what is open first: a window, the list of effects, or an armed teleport.
            let open = windows.any_open()
                || windows.menu_open()
                || self.effects_open.is_some()
                || windows.admin.map_armed;
            if escape_deselects(state, open) && ctx.input.take_key(crate::ui::input::vk::ESCAPE) {
                out.requests
                    .push(UiRequest::Select(pyreal_primitives::ObjectId(0)));
            } else if escape_logs_out(state, open)
                && ctx.input.take_key(crate::ui::input::vk::ESCAPE)
            {
                self.ask_log_out(ctx);
            }
        }
        let tabs = state.spell_tabs.len().max(1);
        self.spell_tab = self.spell_tab.min(tabs - 1);
        // The character's own slots, before they are brought to its lists.
        self.spell_slots
            .load_for(self.settings_dir.as_deref(), &state.address, &state.name);
        self.spell_slots.reconcile(&state.spell_tabs);
        for notice in std::mem::take(&mut ctx.magic) {
            use pyreal_client_contract::view::MagicNotice as M;
            // The slots the tab fills, which the selection steps through.
            let filled = self.spell_slots.filled(self.spell_tab);
            let step = |back: bool, from: usize| {
                let next = if back {
                    filled.iter().rev().find(|s| **s < from)
                } else {
                    filled.iter().find(|s| **s > from)
                };
                next.or(if back { filled.last() } else { filled.first() })
                    .copied()
            };
            match notice {
                M::CastCurrentSpell => {
                    if let Some(id) = self.spell_at(self.spell_index) {
                        out.requests.push(UiRequest::CastSpell { spell_id: id });
                    }
                }
                M::CastQuickslotSpell { slot } => {
                    // The slot on the bar's first row shown.
                    let slot = self.spell_top * SPELL_PAGE + slot;
                    if let Some(id) = self.spell_at(slot) {
                        self.spell_index = slot;
                        out.requests.push(UiRequest::CastSpell { spell_id: id });
                    }
                }
                M::NextSpellSelection | M::PrevSpellSelection => {
                    let back = matches!(notice, M::PrevSpellSelection);
                    if let Some(at) = step(back, self.spell_index) {
                        self.spell_index = at;
                    }
                }
                M::FirstSpellSelection => {
                    self.spell_index = filled.first().copied().unwrap_or(0);
                }
                M::LastSpellSelection => {
                    self.spell_index = filled.last().copied().unwrap_or(0);
                }
                M::NextSpellTab => {
                    self.spell_tab = (self.spell_tab + 1) % tabs;
                    self.spell_index = 0;
                }
                M::PrevSpellTab => {
                    self.spell_tab = (self.spell_tab + tabs - 1) % tabs;
                    self.spell_index = 0;
                }
                M::FirstSpellTab => {
                    self.spell_tab = 0;
                    self.spell_index = 0;
                }
                M::LastSpellTab => {
                    self.spell_tab = tabs - 1;
                    self.spell_index = 0;
                }
            }
        }
    }

    /// The use key: an item on the ground or in the chest or corpse open is picked up; anything
    /// else selected but a creature or a player is used; with nothing (or a creature or a player)
    /// selected, the nearest thing is selected instead.
    fn use_key(state: &GameState, out: &mut Outcome) {
        let in_loot = |id| state.loot_items().any(|i| i.id == id);
        match &state.target {
            // Use first: a thing used where it stands (a pack on the ground opens), a person; then
            // a thing to pick up. The pick-up key picks up a pack.
            Some(t) if state.target_usable_here || t.relation == Relation::Npc => {
                out.requests.push(UiRequest::Use(t.id));
            }
            Some(t) if state.target_pickable || in_loot(t.id) => {
                out.actions.push(ACTION_PICK_UP);
            }
            Some(t) if t.relation == Relation::Object => {
                out.requests.push(UiRequest::Use(t.id));
            }
            // A creature or a player selected stays selected: there is nothing to use.
            Some(_) => {}
            None => out.actions.push(ACTION_CLOSEST_THING),
        }
    }

    /// Out of the world: the next character's level is not a level gained.
    pub(crate) fn forget_character(&mut self) {
        self.level_seen = 0;
        self.level_banner_at = None;
        self.low_health = crate::ui::low_health::LowHealth::default();
        self.plates.left_world();
        self.procs.left_world();
    }

    /// Whether the log-out question is up.
    #[must_use]
    pub fn log_out_asked(&self) -> bool {
        self.log_out_asked
    }

    /// Log out, as the game asks it: refused in the air, and otherwise a question first.
    fn ask_log_out(&mut self, ctx: &Ctx<'_>) {
        if ctx.airborne {
            push_notice(&mut self.notices, AIRBORNE_REFUSAL, ctx.time);
        } else {
            self.log_out_asked = true;
        }
    }

    /// The log-out question, while it is up.
    pub fn log_out_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, out: &mut Outcome) {
        if !self.log_out_asked {
            return;
        }
        let text = if self.log_out_text.is_empty() {
            "This will exit your character from the game world. Are you sure?"
        } else {
            self.log_out_text.as_str()
        };
        if let Some(b) =
            crate::ui::pregame::dialog_box(p, ctx, "Log Out", text, &["Yes", "No"], true, 0)
        {
            self.log_out_asked = false;
            if b == 0 {
                out.log_off = true;
            }
        }
    }

    /// The question a new player is asked once in the world, until they answer: which keys to
    /// play with.
    pub fn key_layout_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        out: &mut Outcome,
    ) {
        use crate::options::KeyLayout;
        if self.log_out_asked {
            return;
        }
        let names = KeyLayout::ALL.map(KeyLayout::name);
        let enter = KeyLayout::ALL
            .iter()
            .position(|l| *l == KeyLayout::default())
            .unwrap_or(0);
        if let (Some(b), _) = crate::ui::pregame::dialog_box_keyed(
            p,
            ctx,
            ("Key Layout", KEY_LAYOUT_QUESTION),
            &names,
            true,
            0,
            enter,
        ) {
            out.settings
                .push(("key-layout".into(), KeyLayout::ALL[b].word().into()));
        }
    }

    /// Open the chat line with `text` already typed.
    pub fn open_chat(&mut self, text: String) {
        self.log.open(text);
    }

    /// The radar's zoom: its full reach until the player zooms in.
    fn zoom(&self) -> f32 {
        if self.radar_zoom > 0.0 {
            self.radar_zoom.clamp(0.25, self.radar_most.max(1.0))
        } else {
            1.0
        }
    }

    /// The spell tab the second bar shows.
    #[must_use]
    pub const fn spell_tab(&self) -> usize {
        self.spell_tab
    }

    /// Whether the log-out question is up.
    #[must_use]
    pub const fn log_out_open(&self) -> bool {
        self.log_out_asked
    }

    /// Whether the HUD has something open that Escape closes.
    #[must_use]
    pub fn wants_escape(&self) -> bool {
        self.log.wants_escape()
            || self.menu_open.is_some()
            || self.log_out_asked
            || self.effects_open.is_some()
    }
}

/// Thousands separators.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A time left in the status row's style: seconds, then minutes, then hours.
#[must_use]
pub fn time_left(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = seconds.max(0.0).ceil() as u64;
    if s < 60 {
        format!("{s}")
    } else if s <= 3600 {
        format!("{}m", s.div_ceil(60))
    } else {
        format!("{}h", s.div_ceil(3600))
    }
}

impl Hud {
    #[allow(clippy::too_many_lines)]
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
        out: &mut Outcome,
    ) {
        self.tip = None;
        self.has_target = state.target.is_some();
        self.targeting = state.targeting;
        if std::mem::take(&mut ctx.input.pad.cancel_targeting) && state.targeting {
            out.requests.push(UiRequest::SetTargetMode(
                pyreal_client_contract::view::TargetMode::None,
            ));
        }
        self.screen_middle = p.screen.0 / 2.0;
        // The game's own feedback ("you cannot do that", the portal-space line) floats at the
        // top of the screen, where error messages go. The game shows that type in its
        // floating line only, never in a chat window.
        self.notices
            .retain(|(_, at)| ctx.time - at < NOTICE_SECONDS);
        for line in &state.new_chat {
            if line.chat_type == FEEDBACK_CHAT_TYPE {
                push_notice(&mut self.notices, &line.text, ctx.time);
            }
        }
        // A window's quiet ask is sent, the lines of open asks' answers are taken from this
        // frame's, and an ask that ended gives its window the answer. The Timers ask once a
        // sign-in.
        if self.sign_in_ask.due(state, ctx.time) {
            windows.ask_quests = true;
        }
        if std::mem::take(&mut windows.ask_quests) {
            let quiet = state.allows_feature("quiet_replies");
            if self
                .quiet
                .ask(crate::ui::quiet::Ask::Quests, ctx.time, quiet, out)
            {
                windows.asked_quiet = quiet;
            }
        }
        // The DreamWeave window's asks go one at a time, while the character stands in the world.
        let dreamweave = windows.dreamweave_shown(state);
        let dw_open = |q: &crate::ui::quiet::QuietAsks| {
            q.open_asks().any(|a| a != crate::ui::quiet::Ask::Quests)
        };
        if dreamweave && state.in_world && !state.teleporting {
            if let Some((a, text)) = windows.dreamweave.next_ask(ctx.time, dw_open(&self.quiet)) {
                let quiet = state.allows_feature("quiet_replies");
                if self.quiet.ask_as(a, &text, ctx.time, quiet, out) {
                    windows.dreamweave.sent(a, ctx.time);
                }
            }
        }
        let quiet = self.quiet.sort(&state.new_chat, ctx.time);
        if dreamweave {
            windows.hear_dreamweave(state, ctx.time, out);
        }
        for answer in self.quiet.finished(ctx.time) {
            self.sign_in_ask.answered(&state.address, &answer);
            windows.answered(&answer, state);
            windows.dreamweave.answered(answer.ask, answer.gave_up);
        }
        windows.asking_quests = self.quiet.asking(crate::ui::quiet::Ask::Quests);
        windows.dreamweave.asking = self
            .quiet
            .open_asks()
            .find(|a| *a != crate::ui::quiet::Ask::Quests);
        let taken = |line: &crate::ui::game::ChatLine| {
            quiet.iter().any(|i| {
                state
                    .new_chat
                    .get(*i)
                    .is_some_and(|l| std::ptr::eq(l, line))
            })
        };
        let dw = &windows.dreamweave;
        let alert = self.log.take(
            state,
            ctx.time,
            |line| {
                line.chat_type != FEEDBACK_CHAT_TYPE
                    && !taken(line)
                    && !crate::ui::panels::dreamweave::secret(state, line)
                    && !(dreamweave && crate::ui::panels::dreamweave::realm_notice(state, line))
                    && !crate::ui::panels::commerce::vendor_notice(line)
            },
            |line| dw.retold(state, line).filter(|_| dreamweave),
        );
        out.requests.extend(alert);
        if let Some(text) = self.ending.step(&state.effects, ctx.time) {
            push_notice(&mut self.notices, &text, ctx.time);
        }
        if self.notices.len() > 3 {
            let extra = self.notices.len() - 3;
            self.notices.drain(..extra);
        }
        if state.level != self.level_seen {
            if self.level_seen != 0 && state.level > self.level_seen {
                self.level_banner_at = Some(ctx.time);
            }
            self.level_seen = state.level;
        }
        // The layout of the character in the world, loaded once per world and character. One
        // kept by the character's name alone, as layouts once were, is carried over.
        let layout_for = format!("{}/{}", state.address, state.name);
        if self.layout_for.as_deref() != Some(layout_for.as_str()) && !state.name.is_empty() {
            use crate::ui::layout::{earlier_file_name, file_name, HudLayout};
            if let Some(dir) = &self.settings_dir {
                self.layout = HudLayout::load_carrying(
                    dir.join(file_name(&state.address, &state.name)),
                    &dir.join(earlier_file_name(&state.name)),
                );
            }
            self.spell_slots
                .load_for(self.settings_dir.as_deref(), &state.address, &state.name);
            windows.component_watch.load_for(
                self.settings_dir.as_deref(),
                &state.address,
                &state.name,
            );
            windows.rynthai.load_from(self.settings_dir.as_deref());
            self.layout_for = Some(layout_for);
        }
        self.spell_slots.reconcile(&state.spell_tabs);
        // A 1999 world's server keeps no wanted component counts: Pyreal keeps them.
        out.requests.extend(windows.component_watch.follow_wanted(
            state.wire_1999,
            state.player_desc_serial,
            &state.desired_components,
        ));
        let editing = windows.is_open(WindowId::Layout);
        self.layout.editing = editing;
        self.layout.outlines.clear();
        // The names in the world first, under everything of the HUD.
        // A world that sends every creature's health stops while the bars are off.
        let bars = state.allows_feature(crate::ui::awareness::PLATES_FEATURE)
            && self.awareness.health_bars != crate::ui::awareness::HealthBars::Off;
        if self.health_bars_off_told == bars {
            self.health_bars_off_told = !bars;
            out.requests.push(UiRequest::HealthBars(bars));
        }
        self.procs.take(state, ctx.time);
        self.plates.follow(state, ctx.time, p.art);
        self.plates.landed(&self.procs.landed, ctx.time, p.art);
        self.kills.follow(state, ctx.time);
        if !state.teleporting {
            self.nameplates(p, ctx, state);
            self.nav_labels(p);
        }
        self.combat_numbers.take(state, ctx.time);
        self.combat_numbers.procs(&self.procs.landed, ctx.time);
        self.combat_numbers.draw(p, state, ctx.time);
        // An element a plugin hides is not drawn at all, and takes no pointer.
        macro_rules! element {
            ($name:literal, $call:expr) => {{
                if !self.retail_hidden.contains($name) {
                    let open = self.layout.begin($name, p, ctx, editing);
                    $call;
                    self.layout.end(open, p, ctx);
                }
            }};
        }
        element!("server", self.server_info(p, ctx, state));
        element!("popouts", self.popped_out(p, ctx, windows, editing));
        self.waypoint_distance = None;
        self.corpse_stone = None;
        element!("minimap", self.minimap(p, ctx, state, windows, out));
        windows.waypoint_card_bottom = None;
        element!(
            "waypoint",
            self.waypoint_card(p, ctx, state, windows, editing, out)
        );
        // The trackers under the radar stand under the card while it is at its own place.
        if self
            .layout
            .placements
            .get("waypoint")
            .is_some_and(|p| !p.is_default())
            || self.layout.pinned.contains_key("waypoint")
        {
            windows.waypoint_card_bottom = None;
        }
        self.window_over_effects = windows
            .latest_opened_at()
            .is_some_and(|t| t > self.effects_opened_at);
        element!("ending", self.effects_ending(p, ctx, editing));
        element!("ownbars", self.own_bars(p, state));
        element!("status", self.status_row(p, ctx, state));
        element!("target", self.target_bar(p, ctx, state, windows));
        element!("party", self.party_list(p, ctx, state, out));
        let sent_from = out.requests.len();
        element!("chat", self.log.frame(p, ctx, state, out));
        // A command the player sent that a quiet ask is waiting on shows its answer.
        for r in &out.requests[sent_from..] {
            if let UiRequest::ChatLine { text, .. } = r {
                self.quiet.typed(text);
                if windows.dreamweave_shown(state) {
                    windows.dreamweave.typed(text, ctx.time);
                }
            }
        }
        self.log.dock = self.layout.map_rect("chat", self.log.dock, p.scale);
        element!("parameter", self.parameter_bar(p, ctx, state));
        windows.follow_away_report(ctx.time);
        windows.follow_profile_import(state, ctx.time, out);
        self.spell_drag = ctx
            .drag
            .as_ref()
            .is_some_and(|d| d.active && d.spell.is_some());
        element!("stance", self.stance_gauge(p, ctx, state, windows, out));
        self.drop_slots.clear();
        // In gamepad mode the cross hotbars stand where the shortcut bar would.
        if ctx.input.pad.mode.is_some() {
            self.cross_bars(p, ctx, state, out);
        } else {
            element!("hotbars", self.hotbars(p, ctx, state, windows, out));
            if let Some(item) = self.shortcut_item.take() {
                windows.hover_shortcut(item);
            }
        }
        element!(
            "jump",
            self.jump_bar(p, state, ctx.input.pad.mode.is_some())
        );
        let placed: Vec<(Rect, u32)> = self
            .drop_slots
            .iter()
            .map(|(r, s)| (self.layout.map_rect("hotbars", *r, p.scale), *s))
            .collect();
        self.drop_slots = placed;
        let rate_line = windows
            .session_rates(state, ctx.time)
            .and_then(|r| crate::ui::session_rates::tooltip_line(&r, state.level + 1));
        element!("exp", self.exp_bar(p, ctx, state, rate_line.as_deref()));
        element!("split", windows.ground_split(p, ctx, state, out));
        element!("menu", self.main_menu(p, ctx, state, windows, out));
        let dir = self.settings_dir.clone();
        element!("tracker", {
            if let Some((title, lines)) = windows.quest_tracker(p, ctx, state, dir.as_deref(), out)
            {
                self.tip(title, lines);
            }
        });
        element!("xp-tracker", {
            if let Some((title, lines)) = windows.experience_tracker(p, ctx, state, out) {
                self.tip(title, lines);
            }
        });
        element!("counts", {
            if let Some((title, lines)) = windows.item_counts(p, ctx, state, dir.as_deref()) {
                self.tip(title, lines);
            }
        });
        for ask in self.asks.drain(..) {
            windows.ask(ask, ctx.time);
        }
        self.level_banner(p, ctx, state);
        // Over every element, as it hangs from its icon wherever the layout put that.
        self.popped_out_list(p, ctx, windows);
    }

    /// The warnings and notices at the top of the screen: over every window, under the menus and
    /// tooltips over them. Only drawn, they take no pointer.
    pub fn warnings(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>, windows: &Windows) {
        self.feedback_notices(p, ctx);
        windows.tracker_notices(p, ctx.time);
    }

    /// While the HUD Layout window is open, the elements' outlines to move them by and the
    /// window itself, drawn over the log window's popped-out tabs and under the other windows.
    pub fn layout_overlay(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        windows: &mut Windows,
    ) {
        let open = windows.is_open(WindowId::Layout);
        if open && !self.layout_open {
            self.log.begin_layout();
        }
        // Closed with changes unsaved: the layout last kept comes back.
        if !open && self.layout_open {
            self.layout.revert();
            self.log.revert_places();
            self.rows_edit = None;
        }
        self.layout_open = open;
        if open {
            self.tip = None;
            self.layout.edit(p, ctx);
            self.layout_panel(p, ctx, windows);
        }
    }

    /// The tooltip the pointer asked for this frame, drawn over everything: its title and its
    /// lines.
    #[must_use]
    pub fn shown_tip(&self) -> Option<(&str, &[String])> {
        self.tip
            .as_ref()
            .map(|t| (t.title.as_str(), t.lines.as_slice()))
    }

    /// Whether the HUD Layout window has changes not yet saved.
    #[must_use]
    pub fn layout_unsaved(&self) -> bool {
        self.layout.unsaved()
            || self.log.places_unsaved()
            || self.rows_edit.is_some_and(|n| n != self.spell_rows)
    }

    /// What [`Self::layout_overlay`] takes the pointer over: the elements' outlines and the HUD
    /// Layout window, while it is open.
    #[must_use]
    pub fn layout_rects(&self, windows: &Windows, scale: f32, screen: (f32, f32)) -> Vec<Rect> {
        if !windows.is_open(WindowId::Layout) {
            return Vec::new();
        }
        let (w, h) = (LAYOUT_SIZE.0 * scale, LAYOUT_SIZE.1 * scale);
        let (x, y) = windows
            .state(WindowId::Layout)
            .pos
            .unwrap_or((screen.0 / 2.0 - w / 2.0, 260.0 * scale));
        let mut out: Vec<Rect> = self.layout.outlines.iter().map(|(_, r)| *r).collect();
        out.push(Rect::new(x, y, w, h));
        out
    }

    /// The HUD Layout window: the element in hand, its size, and Default, Discard and Save. What
    /// it changes shows at once and is kept by Save; Discard, or closing the window, puts back the
    /// layout last kept.
    fn layout_panel(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, windows: &mut Windows) {
        let k = p.scale;
        let (sw, _) = p.screen;
        let mut state = windows.state(WindowId::Layout);
        let win = kit::window(
            p,
            ctx,
            &mut state,
            "HUD Layout",
            LAYOUT_SIZE,
            (sw / 2.0 - LAYOUT_SIZE.0 / 2.0 * k, 260.0 * k),
        );
        let body = win.body;
        let text = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 12.0, 0xFFB0_B0B0).edge(0xFF00_0000);
        match self.layout.selected_placement() {
            Some((name, pl)) => {
                let title = crate::ui::layout::element_title(&name);
                p.text(&text, body.x + 8.0 * k, body.y + 4.0 * k, &title);
                let pct = pyreal_primitives::num::to_i32((pl.scale * 100.0).round());
                let line = format!("Size {pct}%   X {:+.0}  Y {:+.0}", pl.dx, pl.dy);
                p.text(&dim, body.x + 8.0 * k, body.y + 26.0 * k, &line);
            }
            None => {
                p.text(
                    &dim,
                    body.x + 8.0 * k,
                    body.y + 4.0 * k,
                    "Click an element to select it.",
                );
            }
        }
        let hint = "Drag to move; the wheel changes the size.";
        p.text(&dim, body.x + 8.0 * k, body.y + 50.0 * k, hint);
        // The rows the spell bar shows: the count, with a step down and a step up either side.
        let y = body.y + 80.0 * k;
        p.text(&text, body.x + 8.0 * k, y + 4.0 * k, "Spell Bar Rows");
        let rows = self.rows_shown();
        let bh = 26.0 * k;
        let pick = Rect::new(body.x + 150.0 * k, y, 136.0 * k, bh);
        // LINT-OK: a handful of rows.
        #[allow(clippy::cast_precision_loss)]
        let (lo, hi, at) = (SPELL_ROWS.0 as f64, SPELL_ROWS.1 as f64, rows as f64);
        let range = kit::number::Range::new(lo, hi, 1.0);
        if let Some(n) = kit::number_field(p, ctx, pick, at, range, "", true) {
            // LINT-OK: within the spell bar's rows.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = n as usize;
            self.rows_edit = Some(n);
        }
        if ctx.over(&Rect::new(body.x, y, body.w, bh)) {
            self.tip("Spell Bar Rows", vec![SPELL_ROWS_NOTE.into()]);
        }
        // Default, then Discard and Save together at the right.
        let gap = 8.0 * k;
        let apart = 40.0 * k;
        let bw = (body.w - 16.0 * k - gap - apart) / 3.0;
        let b = Rect::new(body.x + 8.0 * k, body.bottom() - 34.0 * k, bw, 30.0 * k);
        if kit::button(p, ctx, b, "Default", true) {
            self.layout.reset();
            self.log.reset_places();
            self.rows_edit = Some(SPELL_ROWS.0);
        }
        if kit::button_danger(p, ctx, b.offset(bw + apart, 0.0), "Discard", true) || win.closed {
            state.open = false;
        }
        // Save is lit while there is something to save.
        let unsaved = self.layout_unsaved();
        let save = b.offset(2.0 * bw + apart + gap, 0.0);
        if kit::button_lit(p, ctx, save, "Save", unsaved, unsaved) {
            self.keep_layout();
        }
        windows.set_state(WindowId::Layout, state);
    }

    /// The HUD Layout window's Save: the layout as it stands is kept.
    fn keep_layout(&mut self) {
        if let Err(e) = self.layout.save() {
            tracing::warn!("the HUD layout was not saved: {e}");
        }
        self.log.save_places();
        if let Some(n) = self.rows_edit.take().filter(|n| *n != self.spell_rows) {
            self.spell_rows = n;
            self.rows_saved = Some(n);
        }
    }

    /// What a row of the RynthSuite Settings window asked of the HUD's layout.
    pub(crate) fn rynth_ask(
        &mut self,
        ask: crate::ui::panels::rynth_settings::HudAsk,
        windows: &mut Windows,
    ) {
        use crate::ui::panels::rynth_settings::HudAsk;
        match ask {
            HudAsk::Keep => {
                if windows.is_open(WindowId::Layout) {
                    self.keep_layout();
                    windows.close(WindowId::Layout);
                }
            }
        }
    }

    /// What draws over the windows: the tooltip.
    pub fn frame_overlays(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        _state: &GameState,
        _out: &mut Outcome,
    ) {
        // Kept until the next frame starts, so what was shown can be asked for.
        if let Some(tip) = &self.tip {
            kit::tooltip_coloured(p, ctx, &tip.title, &tip.lines, &tip.colours);
        }
    }

    fn tip(&mut self, title: impl Into<String>, lines: Vec<String>) {
        self.tip = Some(Tip {
            title: title.into(),
            lines,
            colours: Vec::new(),
            item: None,
        });
    }

    /// The windows drew the details of item `shown` this frame: a shortcut's tooltip for it gives
    /// way to them.
    pub fn details_shown(&mut self, shown: Option<pyreal_primitives::ObjectId>) {
        if shown.is_some() && self.tip.as_ref().is_some_and(|t| t.item == shown) {
            self.tip = None;
        }
    }

    /// The colours of the tooltip's lines this frame, in order; a line without one reads 0.
    #[must_use]
    pub fn shown_tip_colours(&self) -> &[u32] {
        self.tip.as_ref().map_or(&[], |t| t.colours.as_slice())
    }

    /// The spell in slot `slot` of the tab the spell bar shows.
    fn spell_at(&self, slot: usize) -> Option<u32> {
        self.spell_slots.get(self.spell_tab, slot)
    }

    /// Carry out a spell dropped by a drag: put it in the slot `to` it was dropped on, or take it
    /// off the tab `from` it was picked up from when it landed nowhere. A spell it lands on
    /// changes places with it when both are on the tab; otherwise it is replaced, and goes back to
    /// the slot of another tab the dragged spell came from, or off the bar. The requests bring
    /// the game's lists to the slots' order.
    pub fn place_spell(
        &mut self,
        state: &GameState,
        spell: u32,
        from: Option<(usize, usize)>,
        to: Option<(usize, usize)>,
    ) -> Vec<UiRequest> {
        let mut out = Vec::new();
        let list = |tab: usize| state.spell_tabs.get(tab).cloned().unwrap_or_default();
        let other_tab = from.filter(|(tab, _)| to.map(|(t, _)| t) != Some(*tab));
        if let Some((tab, _)) = other_tab {
            self.spell_slots.remove(tab, spell);
            if list(tab).contains(&spell) {
                out.push(UiRequest::RemoveSpellFavorite {
                    spell_id: spell,
                    tab,
                });
            }
        }
        if let Some((tab, slot)) = to {
            let replaced = self.spell_slots.place(tab, spell, slot);
            out.extend(spell_slots::order_requests(
                &list(tab),
                &self.spell_slots.order(tab),
                tab,
            ));
            if let (Some(gone), Some((home, at))) = (replaced, other_tab) {
                if self.spell_slots.put(home, gone, at) {
                    let left: Vec<u32> = list(home).into_iter().filter(|s| *s != spell).collect();
                    out.extend(spell_slots::order_requests(
                        &left,
                        &self.spell_slots.order(home),
                        home,
                    ));
                }
            }
            if tab == self.spell_tab {
                self.spell_index = slot;
            }
        }
        out
    }

    /// The rows the spell bar shows: the player's choice, or the HUD Layout window's while it
    /// is unsaved.
    fn rows_shown(&self) -> usize {
        self.rows_edit
            .unwrap_or(self.spell_rows)
            .clamp(SPELL_ROWS.0, SPELL_ROWS.1)
    }

    /// The top of what stands over the shortcut bar, in the stance the character is in: the spell
    /// bar's plate and its tabs in magic, the power bar in melee or missile, else the shortcut bar
    /// itself.
    /// The stance button and the jump bar stand over it. Gamepad mode keeps its own place.
    fn stack_top(&self, state: &GameState, pad: bool, k: f32, sh: f32) -> f32 {
        use pyreal_client_contract::combat_mode::{MELEE, MISSILE};
        if pad {
            return sh - 162.0 * k;
        }
        if self.spell_bar_up(state) {
            let tabs = if state.spell_tabs.len() > 1 {
                TAB.0 + 2.0
            } else {
                0.0
            };
            return self.spell_top_y(k, sh) - (FRAME_RISE + PLATE_PAD + tabs) * k;
        }
        match state.combat_mode {
            MELEE | MISSILE => sh - 138.0 * k,
            _ => sh - 86.0 * k,
        }
    }

    /// The top of the spell bar's top row of slots.
    fn spell_top_y(&self, k: f32, sh: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let above = (self.rows_shown() - 1) as f32;
        sh - (134.0 + SPELL_LIFT) * k - above * ROW_STEP * k
    }

    /// Whether the spell bar is up: in the magic stance, and in any stance while a spell is
    /// dragged, so it can be dropped there.
    fn spell_bar_up(&self, state: &GameState) -> bool {
        state.combat_mode == pyreal_client_contract::combat_mode::MAGIC || self.spell_drag
    }

    // -----------------------------------------------------------------------------------------
    // The parameter bar
    // -----------------------------------------------------------------------------------------

    /// One gauge of the parameter bar: the bar, with what the status bar style reads (its label,
    /// its value in the bar-number font, its most) centred in it.
    #[allow(clippy::too_many_arguments)]
    fn gauge(
        &self,
        p: &mut Painter<'_>,
        _ctx: &Ctx<'_>,
        (x, y, w): (f32, f32, f32),
        label: &str,
        (value, most): (u32, u32),
        fill: f32,
        own: (f32, Argb),
    ) {
        let k = p.scale;
        let bar = Rect::new(x, y, w, VITAL_HEIGHT * k);
        // The own gauge: the drained chunk, pale, behind the value in the gauge's colour.
        kit::own_gauge_layers(p, bar, &[(own.0, 0xB0E8_DCC8), (fill, own.1)]);
        // The label and the number together, centred in the bar, the number on the label's
        // baseline and shrunk where the two would not fit inside its caps.
        let style = self.status_style;
        let label = match style {
            StatusStyle::CurrentMax => "",
            StatusStyle::NameCurrent | StatusStyle::NameCurrentMax => label,
        };
        let label_style = TextStyle::new(Family::Numerals, 12.0, 0xFFFF_FFFF).edge(0xFF33_2211);
        let number_style =
            |size: f32| TextStyle::new(Family::BarNumbers, size, 0xFFFF_FFFF).edge(0xFF33_2211);
        let n = match style {
            StatusStyle::NameCurrent => short_number(value),
            StatusStyle::CurrentMax | StatusStyle::NameCurrentMax => {
                format!("{}/{}", short_number(value), short_number(most))
            }
        };
        let gap = if label.is_empty() { 0.0 } else { 8.0 * k };
        let label_w = p.measure(&label_style, label);
        let mut number = number_style(14.0);
        let inset = 18.0 * k;
        let room = (bar.w - 2.0 * inset - label_w - gap).max(1.0);
        let wide = p.measure(&number, &n);
        if wide > room {
            number = number_style((14.0 * room / wide).floor().max(8.0));
        }
        let number_w = p.measure(&number, &n);
        let band =
            |p: &Painter<'_>, s: &TextStyle| p.letter_band(s).unwrap_or((0.0, p.line_height(s)));
        let (cap, base) = band(p, &label_style);
        let label_top = bar.y + bar.h / 2.0 - (cap + base) / 2.0;
        let left = bar.x + (bar.w - label_w - gap - number_w) / 2.0;
        p.text(&label_style, left, label_top, label);
        let number_top = label_top + base - band(p, &number).1;
        p.text(&number, left + label_w + gap, number_top, &n);
    }

    fn parameter_bar(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let (sw, _) = p.screen;
        let targets = [
            state.health.ratio(),
            state.mana.ratio(),
            state.stamina.ratio(),
        ];
        #[allow(clippy::cast_possible_truncation)]
        let step = (ctx.dt as f32 * 1.5).min(1.0);
        for (shown, target) in self.shown.iter_mut().zip(targets) {
            // A drop shows at once; the lighter chunk behind it catches up.
            *shown = if target < *shown {
                (*shown - step * 0.6).max(target)
            } else {
                target
            };
        }
        // Along the top of the screen over the hotbars' slots, clear of the server line and the
        // minimap at the top right.
        let (left, slots) = slot_span(sw, k);
        // Half as wide again as the hotbars' slots, about their middle.
        let total = (slots * 1.5).min(sw - 2.0 * 290.0 * k).max(300.0 * k);
        let x0 = left + slots / 2.0 - total / 2.0;
        let gap = 6.0 * k;
        let gw = (total - 2.0 * gap) / 3.0;
        let y = 12.0 * k;
        // Health green, mana pink, stamina gold, or retail's colours: the own gauge's neutral fill
        // in each colour.
        let [health, stamina, mana] = colours::VITALS;
        let vitals = [
            ("Health", state.health, health),
            ("Mana", state.mana, mana),
            ("Stamina", state.stamina, stamina),
        ];
        for (i, (label, v, colour)) in vitals.into_iter().enumerate() {
            let x = x0 + i as f32 * (gw + gap);
            self.gauge(
                p,
                ctx,
                (x, y, gw),
                label,
                (v.current, v.max),
                v.ratio(),
                (self.shown[i], colour),
            );
            let hit = Rect::new(x, y, gw, VITAL_HEIGHT * k);
            if i == 0 {
                self.low_health.draw_bar(p, hit);
            }
            if ctx.over(&hit) {
                let name = ["Health", "Mana", "Stamina"][i];
                self.tip(name, vec![format!("{} / {}", v.current, v.max)]);
            }
        }
    }

    /// The stance gauge: the combat mode as four crests, lit for the one in force, and the power
    /// bar's charge as a row of gold pips.
    fn stance_gauge(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &Windows,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let plain = p.art.has_piece("window.tl");
        if plain {
            self.stance_bar(p, ctx, state, windows, out);
            return;
        }
        // The small window beside the parameter bar, headed STANCE.
        let lift = sh
            - (134.0 + SPELL_LIFT) * k
            - self.stack_top(state, ctx.input.pad.mode.is_some(), k, sh);
        let (x, y) = if plain {
            (sw / 2.0 + 200.0 * k, sh - 178.0 * k - lift)
        } else {
            (sw / 2.0 + 260.0 * k, sh - 158.0 * k - lift)
        };
        let fighting = state.combat_mode == 2 || state.combat_mode == 4;
        let r = Rect::new(
            x,
            y - if fighting { 34.0 * k } else { 0.0 },
            200.0 * k,
            if fighting { 86.0 } else { 52.0 } * k,
        );
        let y = r.y;
        self.ammo_slot(p, ctx, state, windows, ammo::over(r, k));
        // With the own art the stance is a plain button floating on its own, the power bar
        // under it when there is one; otherwise a small window headed STANCE.
        if !plain {
            kit::panel(p, r, 0.75);
            let heading =
                TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(0xFF00_0000);
            p.text(&heading, x + 10.0 * k, y + 4.0 * k, "STANCE");
        }
        // One toggle between peace and the combat mode the wielded weapon calls for: the game
        // chooses which combat mode, from what is in hand.
        let peace = state.combat_mode == 1;
        let combat = match state.combat_mode {
            2 => "Melee",
            4 => "Missile",
            8 => "Magic",
            _ => "Combat",
        };
        let toggle = if plain {
            Rect::new(x + 30.0 * k, y + 6.0 * k, 140.0 * k, 30.0 * k)
        } else {
            Rect::new(x + 70.0 * k, y + 6.0 * k, 120.0 * k, 28.0 * k)
        };
        let label = if peace { "Peace" } else { combat };
        if stance_toggle(p, ctx, toggle, state.combat_mode, label) {
            out.actions.push(crate::ui::ACTION_TOGGLE_COMBAT);
        }
        if ctx.over(&toggle) {
            let line = if peace {
                "Click to fight with what is in hand."
            } else {
                "Click to return to peace."
            };
            self.tip("Stance", vec![line.into()]);
        }
        // The power charge, filling while an attack or a jump builds; in a fighting stance,
        // the power the attack aims at is a notch on it, set by a click or a drag.
        // As the experience bar is drawn, charging red; a jump's charge has a bar of its own.
        let bar = Rect::new(x + 10.0 * k, y + 40.0 * k, 180.0 * k, 8.0 * k);
        let attack_power = state.power.filter(|_| !state.power_jump);
        if fighting || attack_power.is_some() {
            let charge = attack_power.unwrap_or(0.0).clamp(0.0, 1.0);
            if !kit::own_gauge(p, bar, charge, 0xFFE0_4030) {
                p.fill(bar, 0x60FF_FFFF);
                p.fill(Rect::new(bar.x, bar.y, bar.w * charge, bar.h), 0xFFE0_4030);
            }
        }
        if fighting {
            let span = gauge_span(p, bar);
            self.power_aim(p, ctx, state, bar, span, 14.0 * k, out);
            // The attack height: high, medium, low.
            let heights = [(3, "Low"), (2, "Medium"), (1, "High")];
            for (i, (h, name)) in heights.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let b = Rect::new(
                    x + 10.0 * k + i as f32 * 62.0 * k,
                    y + 54.0 * k,
                    58.0 * k,
                    24.0 * k,
                );
                // The chosen height lit, as a button held down shows.
                let on = state.combat_bar.requested_attack_height == *h;
                if kit::button_lit(p, ctx, b, name, true, on) {
                    out.requests
                        .push(UiRequest::CombatSetAttackHeight { height: *h });
                }
                self.dirty_strip(p, state, *h, b, ctx.time);
                if ctx.over(&b) {
                    let missile = state.combat_mode == pyreal_client_contract::combat_mode::MISSILE;
                    #[allow(clippy::cast_possible_truncation)] // LINT-OK: 1 to 3.
                    let (title, lands) = height_tip(missile, *h as usize - 1);
                    let mut lines = vec![lands.to_owned()];
                    lines.extend(self.dirty_tip(state, *h, ctx.time));
                    lines.push("Click to attack at this height.".into());
                    self.tip(title, lines);
                }
            }
            if dual_wield_melee(state) {
                // Left of the window, level with the heights: two buttons 1.5 times as wide.
                let h = 24.0 * k;
                let x = r.x - 2.0 * 1.5 * h - 6.0 * k - 4.0 * k;
                self.hand_icons(p, ctx, (x, y + 54.0 * k), h, out);
            }
        }
    }

    /// The stance with the own art, over the hotbars along the spell bar's width: the button that
    /// toggles peace and combat centred above where the spell bar stands; in a melee or missile
    /// stance, the power bar where the spell bar would be, its ends named under it, the ammunition
    /// or the dual wield hands over its left end and the attack heights stacked high to low over
    /// its right end, as retail stacked them.
    fn stance_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &Windows,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        // The hotbars' twelve slots.
        let (left, width) = slot_span(sw, k);
        let top = self.stack_top(state, ctx.input.pad.mode.is_some(), k, sh);
        let fighting = state.combat_mode == 2 || state.combat_mode == 4;
        let peace = state.combat_mode == 1;
        let combat = match state.combat_mode {
            2 => "Melee",
            4 => "Missile",
            8 => "Magic",
            _ => "Combat",
        };
        let pad = ctx.input.pad.mode.is_some();
        // Just over what the stance puts over the shortcut bar, the jump bar over it; over the
        // power bar as far clear of its marks as it stands over the spell bar's tabs.
        let bar_up = fighting && !self.spell_drag && !pad;
        let rise = if bar_up { OVER_BAR - 6.0 } else { 0.0 };
        let toggle = Rect::new(
            sw / 2.0 - 75.0 * k,
            top - (36.0 + rise) * k,
            150.0 * k,
            30.0 * k,
        );
        let label = if peace { "Peace" } else { combat };
        if stance_toggle(p, ctx, toggle, state.combat_mode, label) {
            out.actions.push(crate::ui::ACTION_TOGGLE_COMBAT);
        }
        if ctx.over(&toggle) {
            let line = if peace {
                "Click to fight with what is in hand."
            } else {
                "Click to return to peace."
            };
            self.tip("Stance", vec![line.into()]);
        }
        // A spell being dragged has the power bar's place.
        if !bar_up {
            self.ammo_slot(p, ctx, state, windows, ammo::over(toggle, k));
        }
        if !fighting || self.spell_drag {
            return;
        }
        // The power charge along the spell bar's width, drawn as the experience bar is and
        // charging red; the aimed power is the slider's knob on it, set by a click or a drag.
        // As thick as the jump bar.
        // With the pad, the cross hotbars hold the attack heights, and the power bar sits
        // narrower between their halves, level with the middle of their bottom slots.
        let bar = if pad {
            Rect::new(sw / 2.0 - 90.0 * k, sh - 98.0 * k, 180.0 * k, 12.0 * k)
        } else {
            Rect::new(left, sh - 138.0 * k, width, 16.0 * k)
        };
        let charge = state
            .power
            .filter(|_| !state.power_jump)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        if !kit::own_gauge(p, bar, charge, 0xFFE0_4030) {
            p.fill(bar, 0x60FF_FFFF);
            p.fill(Rect::new(bar.x, bar.y, bar.w * charge, bar.h), 0xFFE0_4030);
        }
        let span = gauge_span(p, bar);
        self.power_aim(p, ctx, state, bar, span, 22.0 * k, out);
        if pad {
            return;
        }
        // Over the left end, clear of the marks: the ammunition, or the dual wield hands.
        let over = bar.y - OVER_BAR * k;
        let side = ammo::SIDE * k;
        self.ammo_slot(
            p,
            ctx,
            state,
            windows,
            Rect::new(bar.x, over - side, side, side),
        );
        if dual_wield_melee(state) {
            let h = 26.0 * k;
            self.hand_icons(p, ctx, (bar.x, over - h), h, out);
        }
        // The slider's ends named under the gauge, as retail named them.
        let style = TextStyle::new(Family::Body, 12.0, p.art.palette().label).edge(0xFF00_0000);
        let under = Rect::new(span.0, bar.bottom() + 2.0 * k, span.1 - span.0, 16.0 * k);
        p.text_in(&style, under, Align::Left, "Speed");
        let missile = state.combat_mode == pyreal_client_contract::combat_mode::MISSILE;
        let strong = if missile { "Accuracy" } else { "Power" };
        p.text_in(&style, under, Align::Right, strong);
        let column = (bar.right() - HEIGHT_COLUMN * k, HEIGHT_COLUMN * k);
        self.attack_heights(p, ctx, state, column, over, out);
    }

    /// The attack heights stacked high to low in the column `(x, w)`, the bottom one ending at
    /// `bottom`: each a button with the figure lit at its band, the chosen one lit and marked with an
    /// arrow at each side, as retail marked it.
    fn attack_heights(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (x, w): (f32, f32),
        bottom: f32,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let pal = *p.art.palette();
        let missile = state.combat_mode == pyreal_client_contract::combat_mode::MISSILE;
        let (arrow, bh, gap) = (7.0 * k, HEIGHT_BUTTON * k, HEIGHT_GAP * k);
        let mid = bottom - bh * 1.5 - gap;
        for (band, (height, name)) in [(1, "High"), (2, "Medium"), (3, "Low")]
            .into_iter()
            .enumerate()
        {
            #[allow(clippy::cast_precision_loss)]
            let row = band as f32 - 1.0;
            let b = Rect::new(
                x + arrow,
                mid - bh / 2.0 + row * (bh + gap),
                w - 2.0 * arrow,
                bh,
            );
            let on = state.combat_bar.requested_attack_height == height;
            if kit::button_lit(p, ctx, b, "", true, on) {
                out.requests
                    .push(UiRequest::CombatSetAttackHeight { height });
            }
            let figure = Rect::new(b.x + 8.0 * k, b.y + 2.0 * k, b.h - 4.0 * k, b.h - 4.0 * k);
            glyphs::draw_figure(p, figure, Some(band), (FIGURE_DIM, LIT_GOLD, GLYPH_EDGE));
            let colour = if on { pal.label_lit } else { pal.label };
            let style = TextStyle::new(Family::Body, 13.0, colour).edge(0xFF00_0000);
            let text = Rect::new(
                figure.right(),
                b.y,
                b.right() - figure.right() - 8.0 * k,
                b.h,
            );
            p.text_in(&style, text, Align::Centre, name);
            if on {
                let ay = b.y + (b.h - arrow) / 2.0;
                let left = Rect::new(x, ay, arrow, arrow);
                glyphs::draw(p, glyphs::RIGHT_ARROW, left, LIT_GOLD, GLYPH_EDGE);
                let right = Rect::new(b.right(), ay, arrow, arrow);
                glyphs::draw(p, glyphs::LEFT_ARROW, right, LIT_GOLD, GLYPH_EDGE);
            }
            self.dirty_strip(p, state, height, b, ctx.time);
            if ctx.over(&b) {
                let (title, lands) = height_tip(missile, band);
                let mut lines = vec![lands.to_owned()];
                lines.extend(self.dirty_tip(state, height, ctx.time));
                lines.push("Click to attack at this height.".into());
                self.tip(title, lines);
            }
        }
    }

    /// The time the player's Dirty Fighting effects of attack `height` have left on the
    /// selection, as a strip along the bottom of the height's button `b` that shortens as it runs
    /// out.
    fn dirty_strip(&self, p: &mut Painter<'_>, state: &GameState, height: u32, b: Rect, now: f64) {
        use crate::ui::procs::{DIRTY_COLOUR, DIRTY_SECONDS};
        if !self.combat_numbers.switches.shows_procs() {
            return;
        }
        let Some(t) = &state.target else {
            return;
        };
        let Some((_, left)) = self.procs.up(t.id, height, now) else {
            return;
        };
        let k = p.scale;
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a share.
        let share = (left / DIRTY_SECONDS).clamp(0.0, 1.0) as f32;
        let h = 3.0 * k;
        let strip = Rect::new(b.x + 4.0 * k, b.bottom() - h - 2.0 * k, b.w - 8.0 * k, h);
        p.fill(strip, 0xA000_0000);
        p.fill(
            Rect::new(strip.x, strip.y, strip.w * share, h),
            DIRTY_COLOUR,
        );
    }

    /// The attack heights' tip lines for Dirty Fighting: what it does at `height` when the player
    /// has trained it, and how long the player's effects of that height have left on the
    /// selection.
    fn dirty_tip(&self, state: &GameState, height: u32, now: f64) -> Vec<String> {
        use crate::ui::procs::{at_height, trained, Dirty};
        if !trained(state) {
            return Vec::new();
        }
        let does: Vec<&str> = at_height(height).into_iter().map(Dirty::does).collect();
        let mut lines = vec![format!(
            "Dirty Fighting at this height {}.",
            does.join(" and ")
        )];
        let up = state
            .target
            .as_ref()
            .and_then(|t| self.procs.up(t.id, height, now));
        if let Some((spells, left)) = up {
            let verb = if spells.len() == 1 { "is" } else { "are" };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: seconds.
            let secs = left.ceil().max(1.0) as u32;
            let unit = if secs == 1 { "second" } else { "seconds" };
            lines.push(format!(
                "{} {verb} on your target for {secs} more {unit}.",
                spells.join(" and ")
            ));
        }
        lines
    }

    /// The aimed power on the gauge `bar` whose fill runs over `span`: the marks it settles on,
    /// the knob `d` across at the aim (a white notch without the art), its tooltip, and a click or
    /// drag setting it, settling on a mark it comes near unless Shift is held.
    #[allow(clippy::too_many_arguments)]
    fn power_aim(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        bar: Rect,
        span: (f32, f32),
        d: f32,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let desired = state.combat_bar.desired_power.clamp(0.0, 1.0);
        power_marks(p, bar, span, desired);
        let nx = span.0 + (span.1 - span.0) * desired;
        if let Some(knob) = p.piece("control.knob") {
            p.sprite(
                &knob,
                Rect::new(nx - d / 2.0, bar.y + bar.h / 2.0 - d / 2.0, d, d),
                WHITE,
            );
        } else {
            p.fill(
                Rect::new(nx - 1.5 * k, bar.y - 4.0 * k, 3.0 * k, bar.h + 8.0 * k),
                0xFFFF_FFFF,
            );
        }
        let hit = Rect::new(bar.x, bar.y - 6.0 * k, bar.w, bar.h + 12.0 * k);
        if ctx.over(&hit) {
            let missile = state.combat_mode == pyreal_client_contract::combat_mode::MISSILE;
            let (title, what) = if missile {
                ("Accuracy", "accuracy")
            } else {
                ("Attack power", "power")
            };
            self.tip(
                title,
                vec![
                    format!(
                        "Aim at {}% {what}. Click or drag to set.",
                        (desired * 100.0).round()
                    ),
                    "It settles on the marks. Hold Shift to set it between them.".into(),
                ],
            );
            if ctx.input.down[0] && (ctx.input.pressed[0] || self.power_drag) {
                self.power_drag = true;
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
                let along = (ctx.input.mouse.0 - span.0) / (span.1 - span.0).max(1.0);
                let at = snap_power(along, ctx.input.shift);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let position = (at * 1000.0).round() as u32;
                out.requests
                    .push(UiRequest::CombatSetDesiredPower { position });
            }
        }
        if !ctx.input.down[0] {
            self.power_drag = false;
        }
    }

    /// The dual wield hands as two buttons from `at`, `h` tall: both hands, which take turns as
    /// the game's attacks do, and the main hand alone, the one chosen lit.
    fn hand_icons(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: (f32, f32),
        h: f32,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let w = h * 1.5;
        let choices = [
            (
                false,
                glyphs::CROSSED_SWORDS,
                "Both Hands",
                "Swings take turns between your two weapons.",
            ),
            (
                true,
                glyphs::SWORD,
                "Main Hand",
                "Every swing uses the weapon in your main hand.",
            ),
        ];
        for (n, (main_hand, glyph, title, says)) in choices.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let b = Rect::new(at.0 + n as f32 * (w + 6.0 * k), at.1, w, h);
            let lit = self.main_hand == main_hand;
            let clicked = kit::button_lit(p, ctx, b, "", true, lit);
            let colour = if lit { 0xFFF8_D060 } else { 0xFF98_9088 };
            let mark = Rect::new(b.x, b.y + 3.0 * k, b.w, b.h - 6.0 * k);
            glyphs::draw(p, glyph, mark, colour, 0xE020_1810);
            if ctx.over(&b) {
                let mut lines = vec![says.to_owned()];
                if !lit {
                    lines.push("Click to fight this way.".to_owned());
                }
                self.tip(title, lines);
            }
            if clicked && !lit {
                self.main_hand = main_hand;
                out.settings
                    .push(("dual-wield-main-hand".into(), main_hand.to_string()));
            }
        }
    }

    /// The spell bar's scroll arrows at its right end, the row shown first between them, once
    /// the tab fills more rows than are shown: there is always one row more than the spells
    /// fill, to drop a new spell onto. Each arrow moves every row one row along the tab.
    /// The spell bar's plate round its `rows` rows, the top one's slots starting at `(x0, top)`:
    /// a wand at its left, centred on the rows, and over its top edge a tab for each bar of
    /// favorites, sharing its width, the one shown lit, which a click turns to.
    fn spell_plate(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (x0, top): (f32, f32),
        rows: usize,
    ) {
        let k = p.scale;
        let (slot, gap) = (44.0 * k, 2.0 * k);
        #[allow(clippy::cast_precision_loss)]
        let bottom = top + (rows - 1) as f32 * ROW_STEP * k + slot + 2.0 * k;
        let first = kit::slot_bounds(p, Rect::new(x0, top, slot, slot + 2.0 * k));
        let last = kit::slot_bounds(
            p,
            Rect::new(
                x0 + 11.0 * (slot + gap),
                bottom - slot - 2.0 * k,
                slot,
                slot + 2.0 * k,
            ),
        );
        let pad = PLATE_PAD * k;
        let plate = Rect::new(
            first.x - pad,
            first.y - pad,
            last.right() - first.x + 2.0 * pad,
            last.bottom() - first.y + 2.0 * pad,
        );
        let (ground, edge, inner) = PLATE;
        p.fill(plate, ground);
        // The whole edge, the unshown tabs' too, dims at once and comes back every four seconds
        // or so.
        let (depth, pace) = PULSE;
        let lit = 1.0 - depth * crate::ui::wave(ctx.time, pace);
        p.outline(plate, 1.5 * k, with_alpha(edge, lit));
        p.outline(plate.inset(3.0 * k), k, with_alpha(inner, lit));
        let mid = (plate.y + plate.bottom()) / 2.0;
        glyphs::draw(
            p,
            glyphs::WAND_AND_STAR,
            Rect::new(plate.x - 24.0 * k, mid - 10.0 * k, 20.0 * k, 20.0 * k),
            0xFFB8_D8FF,
            0xE010_1830,
        );
        let tabs = state.spell_tabs.len().max(1);
        self.spell_tab = self.spell_tab.min(tabs - 1);
        if tabs < 2 {
            return;
        }
        let style = TextStyle::new(Family::Numerals, 11.0, 0xFFEE_E1C5).edge(0xFF00_0000);
        let (h, between, round) = (TAB.0 * k, TAB.1 * k, TAB.2 * k);
        // The first tab starts at the plate's left edge and the last ends at its right.
        #[allow(clippy::cast_precision_loss)]
        let pitch = (plate.w + between) / tabs as f32;
        // A drag held over a tab turns the bar to it, and a spell dropped on a tab takes its slot
        // there or the tab's first empty one.
        let dragging = ctx.drag.as_ref().is_some_and(|d| d.active);
        let carried = ctx.drag.as_ref().filter(|d| d.active).and_then(|d| d.spell);
        let mut held = None;
        for t in 0..tabs {
            #[allow(clippy::cast_precision_loss)]
            let from = t as f32 * pitch;
            // Whole pixels from the plate's corner, so the round corners meet the sides cleanly
            // and the end tabs stand flush with the plate's.
            let (left, right) = (from.round(), (from + pitch - between).round());
            let tab = Rect::new(plate.x + left, plate.y - h.round(), right - left, h.round());
            let on = t == self.spell_tab;
            let colours = if on {
                (0xF0C8_9A3C, 0xFFF8_E0A0)
            } else {
                (ground, with_alpha(edge, lit))
            };
            self.tab_shape.draw(p, tab, (round, k), colours);
            p.text_in(&style, tab, Align::Centre, &(t + 1).to_string());
            if let Some(spell) = carried {
                let index = self
                    .spell_slots
                    .slot_of(t, spell)
                    .unwrap_or_else(|| self.spell_slots.first_free(t));
                ctx.drops
                    .push((tab, Some(crate::ui::kit::Drop::SpellSlot { tab: t, index })));
            }
            if dragging && ctx.input.hover(&tab) {
                held = Some(t);
            }
            if ctx.over(&tab) {
                let (prev, next) = &state.spell_tab_keys;
                let mut lines = vec![format!("Click to show spell bar {}.", t + 1)];
                if !prev.is_empty() && !next.is_empty() {
                    lines.push(format!(
                        "{prev} and {next} turn to the bar before and after."
                    ));
                }
                if self.bars_locked {
                    lines.push(LOCKED_LINE.into());
                }
                self.tip(format!("Spell Bar {}", t + 1), lines);
                if ctx.input.clicked(&tab) && !on {
                    self.spell_tab = t;
                    self.spell_index = 0;
                }
            }
        }
        if let Some(t) = tab_hover_turn(&mut self.tab_held, held, ctx.time) {
            if t != self.spell_tab {
                self.spell_tab = t;
                self.spell_index = 0;
            }
        }
    }

    fn spell_pages(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        (y, tall): (f32, f32),
        rows: usize,
    ) {
        let len = self.spell_slots.extent(self.spell_tab);
        let last = spell_last_top(len, rows);
        if last == 0 {
            return;
        }
        let k = p.scale;
        let side = 14.0 * k;
        let up = Rect::new(x, y, side, side);
        let down = Rect::new(x, y + tall - side, side, side);
        if kit::step_button(p, ctx, up, true, "", self.spell_top > 0) {
            self.spell_top -= 1;
        }
        if kit::step_button(p, ctx, down, false, "", self.spell_top < last) {
            self.spell_top += 1;
        }
        let label = TextStyle::new(Family::Body, 10.0, 0xFFC8_C0B0).edge(0xFF00_0000);
        p.text_in(
            &label,
            Rect::new(
                x - 6.0 * k,
                up.bottom(),
                side + 12.0 * k,
                down.y - up.bottom(),
            ),
            Align::Centre,
            &format!("{}/{}", self.spell_top + 1, last + 1),
        );
    }

    /// Keep the selected spell in the rows shown: a new tab starts at its top, and a new
    /// selection outside the rows scrolls them to it. A scroll alone leaves the selection be.
    fn fit_spell_rows(&mut self, rows: usize) {
        let len = self.spell_slots.extent(self.spell_tab);
        let row = self.spell_index / SPELL_PAGE;
        match self.spell_fitted {
            Some((tab, _)) if tab != self.spell_tab => self.spell_top = 0,
            Some(fitted) if fitted == (self.spell_tab, self.spell_index) => {}
            _ if row < self.spell_top => self.spell_top = row,
            _ if row >= self.spell_top + rows => self.spell_top = row + 1 - rows,
            _ => {}
        }
        self.spell_fitted = Some((self.spell_tab, self.spell_index));
        self.spell_top = self.spell_top.min(spell_last_top(len, rows));
    }

    /// A jump's charge: its own bar above the hotbars (above the spell bar while it is up), a
    /// little wider than they are, twice as tall as the experience bar and coloured as it is.
    fn jump_bar(&mut self, p: &mut Painter<'_>, state: &GameState, pad: bool) {
        let power = state.power.filter(|_| state.power_jump);
        if power.is_none() && !self.layout.editing {
            return;
        }
        let k = p.scale;
        let (sw, sh) = p.screen;
        let top = self.stack_top(state, pad, k, sh);
        // Above the stance button, in every stance and with the keyboard or the pad alike, and
        // above the attack heights or the ammunition slot while they show.
        // A fifth wider than the hotbars' slots, centred on the middle as they are.
        let w = 12.0 * 46.0 * k * 1.2;
        let fighting = state.combat_mode == 2 || state.combat_mode == 4;
        let heights = fighting && !pad && !self.spell_drag && p.art.has_piece("window.tl");
        let lift = if heights {
            (OVER_BAR + 3.0 * HEIGHT_BUTTON + 2.0 * HEIGHT_GAP - 36.0) * k
        } else if self.ammo_up(state) {
            (ammo::SIDE + ammo::GAP) * k
        } else {
            0.0
        };
        let bar = Rect::new(sw / 2.0 - w / 2.0, top - 60.0 * k - lift, w, 16.0 * k);
        let Some(power) = power else {
            layout::stand_in(p, bar);
            return;
        };
        let fill = power.clamp(0.0, 1.0);
        if !kit::own_gauge(p, bar, fill, 0xFFE8_B84A) {
            p.fill(bar, 0x60FF_FFFF);
            p.fill(Rect::new(bar.x, bar.y, bar.w * fill, bar.h), 0xFFE8_B84A);
        }
    }

    // -----------------------------------------------------------------------------------------
    // The hotbars
    // -----------------------------------------------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn hotbars(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &Windows,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let slot = 44.0 * k;
        let gap = 2.0 * k;
        // The slots centred on the middle, the bar's number before them.
        let (x0, _) = slot_span(sw, k);
        let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="];
        // The spell bar is up while the character fights with magic, as the game's spell bar
        // is, and while a spell is dragged: the rows the player chose over the shortcut bar, the
        // tab read from the top.
        let magic = state.combat_mode == pyreal_client_contract::combat_mode::MAGIC;
        let up = self.spell_bar_up(state);
        let rows = if up { self.rows_shown() } else { 0 };
        if up {
            self.fit_spell_rows(rows);
        }
        let top = self.spell_top_y(k, sh);
        #[allow(clippy::cast_precision_loss)]
        let bars: Vec<(f32, u32, usize)> = std::iter::once((sh - 86.0 * k, 1, 0))
            .chain((0..rows).map(|row| (top + row as f32 * ROW_STEP * k, 2, row)))
            .collect();
        let small = TextStyle::new(Family::Numerals, 10.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let number = TextStyle::new(Family::Numerals, 14.0, 0xFFEE_E1C5).edge(0xFF00_0000);
        if rows > 0 {
            self.spell_plate(p, ctx, state, (x0, top), rows);
        }
        for (y, bar, row) in bars {
            // The row's wells and the frames' soft inner edges are see-through: the world behind
            // the frames is blurred, as behind a window.
            let frame = |i: f32| {
                kit::slot_bounds(p, Rect::new(x0 + i * (slot + gap), y, slot, slot + 2.0 * k))
            };
            let (first, last) = (frame(0.0), frame(11.0));
            p.backdrop(Rect::new(first.x, first.y, last.right() - first.x, first.h));
            // The shortcut bar's number, at its leading edge.
            if bar == 1 {
                p.text_in(
                    &number,
                    Rect::new(x0 - 24.0 * k, y, 20.0 * k, slot),
                    Align::Centre,
                    "1",
                );
            }
            // Each spell row shows the next twelve of the tab, from the row scrolled to; a tab
            // holds as many spells as the player puts in it.
            let page_base = (self.spell_top + row) * SPELL_PAGE;
            if bar == 2 && row == 0 {
                #[allow(clippy::cast_precision_loss)]
                let tall = (rows - 1) as f32 * ROW_STEP * k + slot;
                // Past the plate's right edge.
                let x = x0 + 12.0 * (slot + gap) + (PLATE_PAD + 6.0) * k;
                self.spell_pages(p, ctx, x, (y, tall), rows);
            }
            for (i, key) in keys.iter().enumerate() {
                let r = Rect::new(x0 + i as f32 * (slot + gap), y, slot, slot + 2.0 * k);
                // The spell's place in its tab, on this page.
                let j = if bar == 2 { page_base + i } else { i };
                // Bar 1 is the shortcut bar; bar 2 the first spell tab.
                // A command button stands in a shortcut bar slot the server leaves empty; one
                // being dragged off it has left it.
                let slot_no = u32::try_from(i).unwrap_or(0);
                let button = (bar == 1 && !state.shortcuts.iter().any(|s| s.index as usize == i))
                    .then(|| windows.bar_button(slot_no))
                    .flatten()
                    .filter(|_| {
                        !ctx.drag.as_ref().is_some_and(|d| {
                            d.active && d.button.as_ref().and_then(|b| b.from_slot) == Some(slot_no)
                        })
                    })
                    .cloned();
                // So does an equipment set.
                let set = (bar == 1 && !state.shortcuts.iter().any(|s| s.index as usize == i))
                    .then(|| windows.bar_set(slot_no))
                    .flatten()
                    .filter(|_| {
                        !ctx.drag.as_ref().is_some_and(|d| {
                            d.active && d.button.as_ref().and_then(|b| b.from_slot) == Some(slot_no)
                        })
                    })
                    .cloned();
                let (icon, name, action): (Option<Sprite>, Option<String>, Option<UiRequest>) =
                    if let Some(b) = &button {
                        (None, Some(b.shown().to_owned()), None)
                    } else if let Some(set) = &set {
                        let main = set.tile_items().0;
                        (
                            main.and_then(|id| {
                                crate::ui::panels::equipment_sets::carried(state, id)
                            })
                            .and_then(|i| p.art.ac_item(i)),
                            Some(set.shown_name().to_owned()),
                            Some(UiRequest::EquipSet(set.request())),
                        )
                    } else if bar == 1 {
                        match state.shortcuts.iter().find(|s| s.index as usize == i) {
                            Some(s) => (
                                s.look
                                    .as_ref()
                                    .and_then(|i| p.art.ac_item(i))
                                    .or_else(|| s.ac_icon.and_then(|d| p.art.ac_icon(d))),
                                Some(s.name.clone()),
                                if state.targeting {
                                    s.object.map(UiRequest::ExecuteTargetItem)
                                } else {
                                    s.spell
                                        .map(|spell_id| UiRequest::CastSpell { spell_id })
                                        .or_else(|| s.object.map(UiRequest::Use))
                                },
                            ),
                            None => (None, None, None),
                        }
                    } else {
                        // A spell being dragged off its slot has left it.
                        let lifted = ctx.drag.as_ref().is_some_and(|d| {
                            d.active && d.from_spell_slot == Some((self.spell_tab, j))
                        });
                        match self.spell_at(j).filter(|_| !lifted) {
                            Some(id) => {
                                let id = &id;
                                let spell = state.spells.iter().find(|s| s.id == *id);
                                (
                                    spell.and_then(|s| {
                                        p.art
                                            .ac_spell(s.ac_icon, s.icon_power, s.bitfield)
                                            .or_else(|| p.art.ac_icon(s.ac_icon))
                                    }),
                                    spell.map(|s| s.name.clone()),
                                    Some(UiRequest::CastSpell { spell_id: *id }),
                                )
                            }
                            None => (None, None, None),
                        }
                    };
                let cooldown = if bar == 1 {
                    state
                        .shortcuts
                        .iter()
                        .find(|s| s.index as usize == i)
                        .and_then(|s| s.cooldown)
                } else {
                    None
                };
                // What keeps the spell from being cast, which tints it.
                let unready = (bar == 2 && !self.keep_spells_lit && name.is_some())
                    .then(|| self.spell_at(j))
                    .flatten()
                    .and_then(|id| state.spell_unready.get(&id));
                let tint = unready.map_or(WHITE, unready_tint);
                let look = if bar == 2 {
                    SPELL_SLOT
                } else {
                    kit::PLAIN_SLOT
                };
                let pressed = kit::icon_slot_as(p, ctx, r, icon.as_ref(), tint, look);
                if let Some(set) = &set {
                    let corner = set
                        .tile_items()
                        .1
                        .and_then(|id| crate::ui::panels::equipment_sets::carried(state, id));
                    crate::ui::panels::equipment_sets::draw_set_marks(p, r, corner);
                }
                if let Some(b) = &button {
                    let tile = kit::icon_rect(r).inset(2.0 * k);
                    crate::ui::panels::command_buttons::draw_tile(
                        p,
                        tile,
                        b.tile_colour(),
                        b.letter(),
                    );
                }
                // A right-click on a spell identifies it, in a window of its own.
                if bar == 2 && ctx.input.right_clicked(&r) {
                    if let Some(id) = self.spell_at(j) {
                        self.asks.push(crate::ui::panels::info::Ask::Spell(id));
                    }
                }
                // The spell the cast key casts, ringed.
                if bar == 2 && j == self.spell_index && icon.is_some() {
                    p.outline(r, 2.0 * k, 0xFFF0_C860);
                }
                // The time left counted down every frame from what the game last said; a new
                // figure from the game that disagrees by more than a moment replaces it. It is
                // shown for as long as the game holds the cooldown.
                let cooldown = match cooldown {
                    Some((left, length)) if bar == 1 => {
                        let seen = self.cooldowns.entry(i).or_insert((left, ctx.time));
                        let now = run_down(seen, left, ctx.time);
                        Some((now.max(0.0), length))
                    }
                    other => {
                        if bar == 1 {
                            self.cooldowns.remove(&i);
                        }
                        other
                    }
                };
                if let Some((left, length)) = cooldown {
                    recast_sweep(p, r, left, length);
                }
                // A shortcut's item is marked as its tile in the packs is.
                let look = (bar == 1)
                    .then(|| state.shortcuts.iter().find(|s| s.index as usize == i))
                    .flatten()
                    .and_then(|s| s.look.as_ref());
                if let Some(it) = look {
                    windows.tile_marks(p, state, r, it, ctx.colours.edge());
                }
                if bar == 1 {
                    self.drop_slots.push((r, u32::try_from(i).unwrap_or(0)));
                } else {
                    ctx.drops.push((
                        r,
                        Some(crate::ui::kit::Drop::SpellSlot {
                            tab: self.spell_tab,
                            index: j,
                        }),
                    ));
                }
                // The key that uses the slot, in its corner: the shortcut bar's number row, held
                // with Ctrl in the magic stance, and each spell row's own.
                let shown = match bar {
                    1 if magic => {
                        slot_key(state, 0x1000_0042 + u32::try_from(i).unwrap_or(0), |k| {
                            k.held != 0
                        })
                        .unwrap_or(KeyName::held(NUMBER_CTRL, key))
                    }
                    1 => KeyName::held(0, key),
                    _ => spell_row_key(state, row, i, key),
                };
                draw_key(p, &small, r.x + 3.0 * k, r.y + 1.0 * k, &shown);
                if ctx.input.hover(&r) {
                    if let Some(n) = &name {
                        let mut lines = vec![if button.is_some() {
                            "Command Button".into()
                        } else if set.is_some() {
                            "Equipment Set".into()
                        } else if bar == 1 {
                            "Shortcut".into()
                        } else {
                            "Spell".into()
                        }];
                        if let Some(b) = &button {
                            let line = b.line.trim();
                            lines.push(if line.is_empty() {
                                "No chat command assigned.".into()
                            } else {
                                format!("Sends {line}")
                            });
                        }
                        if let Some(set) = &set {
                            lines.extend(crate::ui::panels::equipment_sets::tip_lines(set));
                        }
                        // An item shortcut shows the item's details once carried, as its tile does.
                        let item = (bar == 1 && button.is_none() && set.is_none())
                            .then(|| state.shortcuts.iter().find(|s| s.index as usize == i))
                            .flatten()
                            .filter(|s| s.spell.is_none())
                            .and_then(|s| s.object);
                        let carried = item
                            .and_then(|id| crate::ui::panels::equipment_sets::carried(state, id));
                        if item.is_some() && carried.is_none() {
                            lines.push("You are not carrying this item.".into());
                        }
                        // Where a recall leads, on the spell bar and on a spell's shortcut.
                        let spell = if bar == 2 {
                            self.spell_at(j)
                        } else {
                            (button.is_none() && set.is_none())
                                .then(|| state.shortcuts.iter().find(|s| s.index as usize == i))
                                .flatten()
                                .and_then(|s| s.spell)
                        };
                        let leads = spell.and_then(|id| windows.spell_lines.line(id));
                        lines.extend(leads.map(str::to_owned));
                        let mut colours = vec![0; lines.len()];
                        if let Some(why) = unready {
                            lines.push(why.sentence());
                            colours.push(unready_text(why));
                        }
                        // A spell of a school the character has not trained says so in red.
                        let untrained = (bar == 2)
                            .then(|| self.spell_at(j))
                            .flatten()
                            .and_then(|id| state.spells.iter().find(|s| s.id == id))
                            .and_then(|s| state.untrained_school_line(s.school));
                        if let Some(l) = untrained {
                            lines.push(l);
                            colours.push(UNTRAINED_TEXT);
                        }
                        self.tip(n.clone(), lines);
                        if colours.iter().any(|c| *c != 0) {
                            if let Some(tip) = self.tip.as_mut() {
                                tip.colours = colours;
                            }
                        }
                        if let Some(it) = carried {
                            if let Some(tip) = self.tip.as_mut() {
                                tip.item = Some(it.id);
                            }
                            self.shortcut_item = Some(it.clone());
                        }
                    }
                }
                // On locked bars a press without Shift uses what it lands on and picks nothing up.
                let held_fast = self.bars_locked && !ctx.input.shift;
                // A command button is picked up by the press, and sends its line on a release
                // that did not drag it; held fast, the press sends it.
                if let Some(set) = set.as_ref().filter(|_| pressed) {
                    // A set is picked up by the press, and put on by a release that did not
                    // drag it; held fast, the press puts it on.
                    if !held_fast {
                        *ctx.drag = Some(crate::ui::panels::equipment_sets::set_in_hand(
                            state,
                            set,
                            Some(slot_no),
                            ctx.input.mouse,
                        ));
                    } else if state.in_world && state.connected {
                        out.requests.push(UiRequest::EquipSet(set.request()));
                    }
                } else if let Some(b) = button.as_ref().filter(|_| pressed) {
                    let send = state.in_world && state.connected && !b.line.trim().is_empty();
                    if !held_fast {
                        *ctx.drag = Some(crate::ui::panels::command_buttons::button_in_hand(
                            b,
                            Some(slot_no),
                            send,
                            ctx.input.mouse,
                        ));
                    } else if send {
                        out.send_button(b.line.clone(), b.ask);
                    }
                } else if pressed {
                    // A shortcut is picked up by the press, and selected by a release that did
                    // not drag it; a double-click uses it. A spell is cast at once.
                    let shortcut = state
                        .shortcuts
                        .iter()
                        .find(|s| bar == 1 && s.index as usize == i && s.spell.is_none());
                    let spell = (bar == 2).then(|| self.spell_at(j)).flatten();
                    match (
                        shortcut.and_then(|s| s.object.map(|o| (o, s.ac_icon))),
                        spell,
                    ) {
                        (Some(_), _) if ctx.input.double => {
                            ctx.input.double = false;
                            *ctx.drag = None;
                            if let Some(use_it) = action {
                                out.requests.push(use_it);
                            }
                        }
                        // A shortcut held fast is selected by the press.
                        (Some((item, _)), _) if held_fast => {
                            out.requests.push(UiRequest::Select(item));
                        }
                        (Some((item, icon)), _) => {
                            *ctx.drag = Some(crate::ui::Drag {
                                item,
                                look: shortcut.and_then(|s| s.look.clone()),
                                spell_look: None,
                                from_shortcut: Some(u32::try_from(i).unwrap_or(0)),
                                icon,
                                origin: ctx.input.mouse,
                                active: false,
                                on_click: Some(UiRequest::Select(item)),
                                spell: None,
                                from_spell_slot: None,
                                component: false,
                                stance: None,
                                command: None,
                                button: None,
                            });
                        }
                        // A spell held fast is cast by the press.
                        (None, Some(_)) if held_fast => {
                            self.spell_index = j;
                            out.requests.extend(action);
                        }
                        // A spell is picked up by the press, and cast by a release that did not
                        // drag it; dragged, it moves to the slot it is dropped on, or leaves the
                        // bar dropped anywhere else.
                        (None, Some(spell_id)) => {
                            self.spell_index = j;
                            *ctx.drag = Some(crate::ui::Drag {
                                item: pyreal_primitives::ObjectId(0),
                                look: None,
                                spell_look: state
                                    .spells
                                    .iter()
                                    .find(|s| s.id == spell_id)
                                    .map(|s| (s.icon_power, s.bitfield)),
                                from_shortcut: None,
                                icon: state
                                    .spells
                                    .iter()
                                    .find(|s| s.id == spell_id)
                                    .map(|s| s.ac_icon),
                                origin: ctx.input.mouse,
                                active: false,
                                on_click: action,
                                spell: Some(spell_id),
                                from_spell_slot: Some((self.spell_tab, j)),
                                component: false,
                                stance: None,
                                command: None,
                                button: None,
                            });
                        }
                        (None, None) => out.requests.extend(action),
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // The EXP bar
    // -----------------------------------------------------------------------------------------

    fn exp_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        rate_line: Option<&str>,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        // Along the foot of the screen under the hotbars' slots, its figures above it.
        let (x, w) = slot_span(sw, k);
        let y = sh - 16.0 * k;
        let bar = Rect::new(x, y, w, 8.0 * k);
        let fill = match (state.xp_this, state.xp_next) {
            (Some(into), Some(span)) if span > 0 => {
                #[allow(clippy::cast_precision_loss)]
                let f = into as f32 / span as f32;
                f
            }
            _ => 0.0,
        };
        // The gauge: the track, the fill inside its rounded ends, and the frame.
        if !kit::own_gauge(p, bar, fill, 0xFFE8_B84A) {
            p.fill(
                Rect::new(x, y, w * fill.clamp(0.0, 1.0), bar.h),
                0xFFE8_B84A,
            );
        }
        let label = TextStyle::new(Family::Numerals, 12.0, 0xFFEE_E1C5).edge(0xFF00_0000);
        let lv = format!("Lv{}", state.level);
        p.text(&label, x, y - 18.0 * k, &lv);
        let body = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let xp = exp_line(state);
        let lw = p.measure(&label, &lv);
        p.text(&body, x + lw + 16.0 * k, y - 18.0 * k, &xp);
        if state.unassigned_xp > 0 {
            let un = format!("Unassigned {}", grouped(state.unassigned_xp));
            let uw = p.measure(&body, &un);
            p.text(&body.colour(0xFF9A_D0FF), x + w - uw, y - 18.0 * k, &un);
        }
        if ctx.over(&Rect::new(x, y - 20.0 * k, w, 30.0 * k)) {
            let mut lines = vec![
                format!("Total {}", grouped(state.total_xp)),
                format!("Unassigned {}", grouped(state.unassigned_xp)),
            ];
            if let (Some(into), Some(span), false) = (state.xp_this, state.xp_next, state.xp_capped)
            {
                lines.push(format!(
                    "Level {}. {} of {} XP toward level {}.",
                    state.level,
                    grouped(into),
                    grouped(span),
                    state.level + 1
                ));
            }
            lines.extend(rate_line.map(str::to_owned));
            self.tip("Experience", lines);
        }
    }

    // -----------------------------------------------------------------------------------------
    // The target bar
    // -----------------------------------------------------------------------------------------

    /// What the target bar shows: the pad's alternate selection while it is up, else the
    /// selection.
    #[must_use]
    pub fn target_shown<'s>(&self, state: &'s GameState) -> Option<&'s crate::ui::game::Target> {
        match self.alt {
            Some(_) => state.alt_target.as_ref().or(state.target.as_ref()),
            None => state.target.as_ref(),
        }
    }

    /// Where the target bar's `n` debuff icons are shown on a screen `screen` at scale `k`, after
    /// the HUD Layout's placement.
    #[must_use]
    pub fn target_debuff_rects(&self, n: usize, k: f32, screen: (f32, f32)) -> Vec<Rect> {
        debuff_cells(target_channel(k, screen), n, k)
            .into_iter()
            .map(|r| self.layout.map_rect("target", r, k))
            .collect()
    }

    fn target_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
    ) {
        let k = p.scale;
        let bar = target_channel(k, p.screen);
        let (x, y, w) = (bar.x, bar.y, bar.w);
        let Some(t) = self.target_shown(state) else {
            if self.layout.editing {
                layout::stand_in(p, Rect::new(x, y - 28.0 * k, w, 42.0 * k));
            }
            return;
        };
        let name_colour: Argb = match t.relation {
            Relation::Hostile => 0xFFF3_D36C,
            Relation::Engaged => 0xFFFF_7B52,
            Relation::Npc => 0xFFA8_E0A0,
            Relation::Player => 0xFFD8_E8FF,
            Relation::Object => 0xFFFF_FFFF,
        };
        let name = TextStyle::new(Family::Body, 18.0, name_colour).edge(0xFF00_0000);
        let named = if t.label.is_empty() {
            &t.name
        } else {
            &t.label
        };
        let mut label = named.clone();
        if let Some(l) = t.level {
            label = format!("Lv{l} {label}");
        }
        let assessed = state.assessed.get(&t.id).and_then(|a| a.max_health);
        let health = target_health(t).map(|(full, mut s)| {
            if let Some(max) = assessed {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // LINT-OK: health.
                let now = (full * max as f32).round() as u32;
                s = format!("{now} / {max}");
            }
            let style = TextStyle::new(Family::BarNumbers, 16.0, 0xFFFF_FFFF).edge(0xFF33_2211);
            let width = p.measure(&style, &s);
            (full, s, style, width)
        });
        // The name keeps clear of the health on its line, cut short where they would meet.
        let room = health
            .as_ref()
            .map_or(f32::INFINITY, |h| w - h.3 - 10.0 * k);
        // A corpse's loot icon stands after its name, so the name leaves room for it.
        let loot = t.loot.filter(|_| windows.corpse_loot);
        let room = if loot.is_some() {
            w - corpse_loot::WIDTH * k
        } else {
            room
        };
        let shown = p.fit(&name, &label, room);
        p.text(&name, x, y - 26.0 * k, &shown);
        let name_end = x + p.measure(&name, &shown);
        if let Some((full, s, style, width)) = health {
            let fill: Argb = match t.relation {
                Relation::Hostile | Relation::Engaged => 0xFFD6_4B3A,
                _ => 0xFF6E_CB5C,
            };
            kit::gauge(p, bar, full, fill);
            p.text(&style, bar.right() - width, y - 22.0 * k, &s);
        }
        // The player's own debuffs on it under the bar, as its nameplate shows them.
        let debuffs = self
            .plates
            .debuffs_on(t.id, state, self.awareness, ctx.time);
        for (d, r) in debuffs.iter().zip(debuff_cells(bar, debuffs.len(), k)) {
            debuff_icon(p, d, r, 1.0);
            if ctx.over(&r) {
                ctx.hot = true;
                self.tip(d.spell.clone(), vec![left_words(d.seconds)]);
            }
        }
        // An object's picture before the bar, as the game's item lists compose it, on its own
        // tile and with no slot frame; a creature or a person shows none.
        let icon = t
            .look
            .as_ref()
            .and_then(|i| p.art.ac_item(i))
            .or_else(|| t.icon.and_then(|d| p.art.ac_icon(d)))
            .filter(|_| t.relation == Relation::Object);
        if let Some(icon) = icon {
            let ir = Rect::new(x - 52.0 * k, y - 28.0 * k, 40.0 * k, 40.0 * k);
            p.sprite(&icon, ir, WHITE);
        }
        // A right-click on the selection's bar opens what can be done with it, as the pad's
        // options button does.
        // The bar holds the pointer, so the press is not the world's as well.
        let whole = Rect::new(x - 52.0 * k, y - 28.0 * k, w + 52.0 * k, 42.0 * k);
        if ctx.input.hover(&whole) {
            ctx.hot = true;
            // A monster's tooltip says what gets through to it, as the weakness table has it.
            let weak = self
                .target_weakness
                .as_ref()
                .filter(|(id, _)| *id == t.id && windows.monster_weaknesses)
                .map(|(_, w)| w.clone());
            // And its whole name, where the bar cuts it short.
            if weak.is_some() || shown != label {
                self.tip(named.clone(), weak.into_iter().collect());
            }
        }
        if let Some(loot) = loot {
            self.loot_icon(p, ctx, loot, (name_end, y));
        }
        if self.alt.is_none() && ctx.input.right_clicked(&whole) {
            windows.ask_world_menu(t.id);
        }
    }

    // -----------------------------------------------------------------------------------------
    // The status row
    // -----------------------------------------------------------------------------------------

    fn status_row(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let (sw, _) = p.screen;
        let size = 32.0 * k;
        let right = sw - 260.0 * k;
        let count_style = TextStyle::new(Family::Numerals, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        // Every icon of the row an even step apart: an icon, or the widest figure under one
        // ("300%"), whichever is wider, and a gap.
        let pitch = size.max(p.measure(&count_style, "300%")) + 8.0 * k;
        let first = p.list.mark();
        // One icon for the beneficial effects and one for the harmful ones, each showing the
        // effect that ends first and how many there are; a click lists them all.
        let mut x = right - size;
        for harmful in [false, true] {
            let mut effects: Vec<&crate::ui::game::Effect> = state
                .effects
                .iter()
                .filter(|e| e.harmful == harmful)
                .collect();
            if effects.is_empty() {
                if self.effects_open == Some(harmful) {
                    self.effects_open = None;
                }
                continue;
            }
            effects.sort_by(|a, b| {
                a.remaining
                    .unwrap_or(f64::MAX)
                    .total_cmp(&b.remaining.unwrap_or(f64::MAX))
            });
            let r = Rect::new(x, 44.0 * k, size, size);
            x -= pitch;
            // The interface's own icon for the group; else the first effect's, marked green
            // or red along its foot.
            let own = p.piece(if harmful {
                "status.harmful"
            } else {
                "status.beneficial"
            });
            if let Some(icon) = own {
                p.sprite(&icon, r, WHITE);
            } else {
                if let Some(icon) = p.art.ac_component(effects[0].ac_icon) {
                    p.sprite(&icon, r, WHITE);
                } else {
                    p.fill(r, 0x80404040);
                }
                let rim = if harmful { 0xFFE0_4040 } else { 0xFF60_C060 };
                p.fill(Rect::new(r.x, r.bottom() - 3.0 * k, r.w, 3.0 * k), rim);
            }
            p.text_in(
                &count_style,
                Rect::new(r.x, r.bottom(), r.w, 16.0 * k),
                Align::Centre,
                &effects.len().to_string(),
            );
            if ctx.over(&r) {
                let what = if harmful { "Harmful" } else { "Beneficial" };
                self.tip(
                    format!("{what} effects"),
                    vec![format!("{} in force. Click to list them.", effects.len())],
                );
                if ctx.input.clicked(&r) {
                    self.effects_open = if self.effects_open == Some(harmful) {
                        None
                    } else {
                        self.effects_scroll = 0.0;
                        self.effects_opened_at = ctx.time;
                        Some(harmful)
                    };
                }
            }
            if self.effects_open == Some(harmful) {
                // Under its icon, ending clear of the Quest Tracker's place.
                let end = r
                    .right()
                    .min(crate::ui::panels::tracker::panel_origin(k, p.screen).0 - 8.0 * k);
                self.effects_list(
                    p,
                    ctx,
                    &effects,
                    Rect::new(end - 300.0 * k, r.bottom() + 20.0 * k, 300.0 * k, 0.0),
                );
            }
        }
        self.lamps(p, ctx, state, x, size, pitch);
        // With nothing in force, the places of both icons.
        if self.layout.editing && p.list.mark() == first {
            let r = Rect::new(
                right - size - pitch,
                44.0 * k,
                size + pitch,
                size + 16.0 * k,
            );
            layout::stand_in(p, r);
        }
    }

    /// The list of one kind of effect: each one's icon, name and time left, under its icon.
    fn effects_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        effects: &[&crate::ui::game::Effect],
        at: Rect,
    ) {
        let k = p.scale;
        let row_h = 30.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * effects.len() as f32;
        // Inside the frame, clear of its corners; the window exactly as tall as the rows it
        // shows and its insets.
        let (il, it, ir, ib) = kit::card_rim(p);
        let (top, bottom) = ((it + 4.0 * k).max(8.0 * k), (ib + 4.0 * k).max(8.0 * k));
        let r = Rect::new(at.x, at.y, at.w, content.min(row_h * 12.0) + top + bottom);
        ctx.input.popup(r);
        kit::card(p, r);
        if ctx.over(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        // Escape closes the list, but a window opened since takes it first.
        if !self.window_over_effects && ctx.input.take_key(crate::ui::input::vk::ESCAPE) {
            self.effects_open = None;
        }
        let area = Rect::new(
            r.x + il.max(8.0 * k),
            r.y + top,
            r.w - il.max(8.0 * k) - ir.max(8.0 * k),
            r.h - top - bottom,
        );
        let bar = kit::scrollbar_width(p).map_or(0.0, |w| (w + 6.0) * k);
        let offset = kit::scroll(p, ctx, area, content, &mut self.effects_scroll);
        let name = TextStyle::new(Family::Body, 13.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let time = TextStyle::new(Family::Body, 12.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        p.list.push_clip(area);
        for (i, e) in effects.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = area.y + row_h * i as f32 - offset;
            if y + row_h < area.y || y > area.bottom() {
                continue;
            }
            let icon = Rect::new(area.x, y + 2.0 * k, 24.0 * k, 24.0 * k);
            if let Some(s) = p.art.ac_component(e.ac_icon) {
                p.sprite(&s, icon, WHITE);
            }
            let text_w = area.w - 100.0 * k;
            let shown = p.fit(&name, &e.name, text_w);
            p.text(&name, icon.right() + 8.0 * k, y + 6.0 * k, &shown);
            // A right-click examines the effect, in a window of its own.
            let row = Rect::new(area.x, y, area.w - bar, row_h);
            if y >= area.y - row_h / 2.0 && ctx.input.right_clicked(&row) {
                self.asks
                    .push(crate::ui::panels::info::Ask::Effect(e.spell));
            }
            // A name cut short is given whole under the pointer.
            if shown != e.name && row.intersect(&area).is_some_and(|seen| ctx.over(&seen)) {
                self.tip(e.name.clone(), Vec::new());
            }
            let left = e.remaining.map_or_else(|| LASTING.to_owned(), time_left);
            let w = p.measure(&time, &left);
            p.text(&time, area.right() - bar - w - 6.0 * k, y + 7.0 * k, &left);
        }
        p.list.pop_clip();
    }

    // -----------------------------------------------------------------------------------------
    // The minimap and the server-info line
    // -----------------------------------------------------------------------------------------

    fn minimap(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut crate::ui::panels::Windows,
        out: &mut Outcome,
    ) {
        let waypoints = &mut windows.waypoints;
        let k = p.scale;
        let (sw, _) = p.screen;
        let d = 196.0 * k;
        let x = sw - d - 26.0 * k;
        let y = 44.0 * k;
        let r = Rect::new(x, y, d, d);
        let centre = (x + d / 2.0, y + d / 2.0);
        // The radar stands north up, or turns with the character; turning, it follows over a
        // moment, not in a snap, so a quick turn to and fro shows as a sway: the shown heading
        // closes on the true one by the shorter way.
        let aim = if self.minimap_rotates {
            state.heading
        } else {
            0.0
        };
        let heading = {
            let (shown, at) = self.radar_heading.unwrap_or((aim, ctx.time));
            #[allow(clippy::cast_possible_truncation)]
            let dt = (ctx.time - at).clamp(0.0, 0.25) as f32;
            let gap = (aim - shown + 540.0).rem_euclid(360.0) - 180.0;
            let ease = 1.0 - pyreal_primitives::num::math::expf(-dt / RADAR_EASE_SECONDS);
            let next = (shown + gap * ease).rem_euclid(360.0);
            self.radar_heading = Some((next, ctx.time));
            next
        };
        // The blips come turned to the true heading; turned on by what the radar lags it.
        let lag = (state.heading - heading).to_radians();
        let (lag_sin, lag_cos) = (
            pyreal_primitives::num::math::sinf(lag),
            pyreal_primitives::num::math::cosf(lag),
        );
        // The dark disc of the map, under the blips.
        let own = p.art.has_piece("minimap.ring");
        if let Some(mask) = own.then(|| p.piece("minimap.mask")).flatten() {
            p.sprite(&mask, r, 0x9020_2A34);
        } else {
            p.fill(r.inset(20.0 * k), 0x7028_3848);
        }
        // The land under the markers, where the player chose it and the world allows it; the
        // radar zooms out further over it.
        let land = self.awareness.land(state);
        self.radar_most = if land { RADAR_LAND_MOST } else { 1.0 };
        let range = if state.radar_range > 0.0 {
            state.radar_range
        } else {
            RADAR_REACH
        } * self.zoom();
        let radius = d / 2.0 - 16.0 * k;
        let at = state
            .cell
            .zip(state.local)
            .map(|(cell, (x, y, z))| pyreal_primitives::Position {
                cell: pyreal_primitives::CellId(cell),
                frame: pyreal_primitives::Frame::new(
                    pyreal_primitives::Vec3::new(x, y, z),
                    pyreal_primitives::Quat::IDENTITY,
                ),
            });
        // Nothing while the world is hidden for a portal, and a fresh picture once it is back.
        let land_shown = land && !state.teleporting;
        if !land_shown {
            self.above_last = None;
            self.above_ask = None;
        }
        match (land_shown, state.here) {
            (true, Some(here)) => {
                let (r, reach) = (radius + 2.0 * k, range * (radius + 2.0 * k) / radius);
                // The world from above once it is drawn about here; nothing till then.
                if let Some(at) = at {
                    let ask = crate::ui::awareness::above_ask(self.above_last, at, reach, r);
                    self.above_last = Some(ask);
                    self.above_ask = Some(ask);
                }
                let above = state.above.as_ref().and_then(|a| {
                    let offset = crate::ui::awareness::above_offset(a, &at?, reach)?;
                    Some((a, offset))
                });
                if let Some((picture, offset)) = above {
                    let from = crate::ui::awareness::above_name(picture);
                    self.ground.draw(
                        p,
                        ((here.0 * 240.0, here.1 * 240.0), from),
                        centre,
                        (r, reach, heading),
                        || crate::ui::awareness::above_round(picture, offset, reach, r),
                    );
                } else {
                    self.ground.let_go(p.art);
                }
            }
            _ if self.awareness.dungeon_floor(state) && !state.teleporting => {
                use crate::ui::dungeon::Look;
                let floor = windows
                    .dungeon
                    .floors
                    .clone()
                    .filter(|f| state.cell.is_some_and(|c| u32::from(f.block) == c >> 16));
                match (floor, state.local) {
                    (Some(floors), Some((x, y, z))) => {
                        let look = Look {
                            level: windows.dungeon.level_of_player(state.cell, z),
                            all_levels: false,
                            all_lit: true,
                        };
                        let image = windows
                            .dungeon
                            .picture_sprite(p.art, look)
                            .and_then(|s| p.art.image(s.tex));
                        if let Some(image) = image {
                            let (r, reach) =
                                (radius + 2.0 * k, range * (radius + 2.0 * k) / radius);
                            self.ground.draw(
                                p,
                                ((f64::from(y), f64::from(x)), windows.dungeon.pictures()),
                                centre,
                                (r, reach, heading),
                                || crate::ui::dungeon::round(&floors, &image, (x, y), reach, r),
                            );
                        }
                    }
                    _ => self.ground.let_go(p.art),
                }
            }
            _ => self.ground.let_go(p.art),
        }
        crate::ui::awareness::draw_rings(p, centre, radius, range, self.awareness.rings(state));
        // The radar's blips, its reach to the rim, in the game's colours and shapes, or a shape
        // for each kind where the player chose that. The one under the pointer is named, and a
        // click selects it.
        let shapes = self.awareness.shapes(state);
        // With a dungeon's floor under the radar, blips on other levels are dimmed with a sign
        // of which way, as on the Map's Dungeon tab.
        let levels = windows
            .dungeon
            .floors
            .clone()
            .filter(|f| {
                self.awareness.dungeon_floor(state)
                    && !state.teleporting
                    && state.cell.is_some_and(|c| u32::from(f.block) == c >> 16)
            })
            .zip(state.local)
            .map(|(f, (x, y, z))| {
                let at = windows.dungeon.level_of_player(state.cell, z);
                (f, (x, y, z), isize::try_from(at).unwrap_or(0))
            });
        let off_of = |b: &crate::ui::game::Blip| {
            levels.as_ref().map_or(0, |(f, (x, y, z), at)| {
                let dz = state.heights.get(&b.id).copied().unwrap_or(0.0);
                let spot = crate::ui::dungeon::spot_of((*x, *y), state.heading, b.dx, b.dy);
                isize::try_from(f.level_at(spot, z + dz)).unwrap_or(0) - at
            })
        };
        let mut hovered: Option<(f32, &crate::ui::game::Blip, isize)> = None;
        for b in &state.blips {
            let (bx, by) = (b.dx / range * radius, -b.dy / range * radius);
            let (bx, by) = (bx * lag_cos - by * lag_sin, by * lag_cos + bx * lag_sin);
            if bx * bx + by * by > radius * radius {
                continue;
            }
            // Its kind, the selection's own as the pad's list knows it; a kind the player left out
            // is not drawn, though the selection always is.
            let kind = if b.kind == BlipKind::Selected {
                state
                    .targets
                    .iter()
                    .find(|t| t.id == b.id)
                    .map_or(BlipKind::Item, |t| t.kind)
            } else {
                b.kind
            };
            let fellow = state.fellowship.iter().any(|f| f.0 == b.name);
            let bits = state.blip_bits.get(&b.id).copied().unwrap_or(0);
            let mark = crate::ui::awareness::mark_of(kind, bits, fellow);
            if b.kind != BlipKind::Selected && !self.awareness.shows(mark) {
                continue;
            }
            let off = off_of(b);
            let Some(fade) =
                crate::ui::dungeon::marker_opacity(off, false, b.kind == BlipKind::Selected)
            else {
                continue;
            };
            let from = p.list.mark();
            let colour = if b.colour != 0 {
                b.colour
            } else {
                match b.kind {
                    BlipKind::Creature => 0xFFFF_7050,
                    BlipKind::Npc => 0xFF90_F070,
                    BlipKind::Player => 0xFF70_C0FF,
                    BlipKind::Fellow => 0xFF66_E5FF,
                    BlipKind::Portal => 0xFFD0_90FF,
                    BlipKind::Item => 0xFFE0_E0E0,
                    BlipKind::Selected => 0xFFFF_E050,
                }
            };
            let (px, py) = (centre.0 + bx, centre.1 + by);
            if shapes {
                use crate::ui::awareness as aw;
                aw::draw_mark(p, mark, (px, py), k, aw::mark_colour(mark, b.colour));
            } else {
                let cell = 2.0 * k;
                let shape = blip_pixels(b.shape);
                for (dx, dy) in &shape {
                    #[allow(clippy::cast_precision_loss)]
                    p.fill(
                        Rect::new(
                            px + *dx as f32 * cell - cell / 2.0,
                            py + *dy as f32 * cell - cell / 2.0,
                            cell,
                            cell,
                        ),
                        colour,
                    );
                }
            }
            if b.kind == BlipKind::Selected && shapes {
                crate::ui::awareness::ring(p, (px, py), 7.5 * k, 1.4 * k, 0xFFFF_E050, false);
            } else if b.kind == BlipKind::Selected {
                let s = 9.0 * k;
                p.outline(
                    Rect::new(px - s / 2.0, py - s / 2.0, s, s),
                    1.0 * k,
                    0xFFFF_E050,
                );
            }
            if off != 0 {
                crate::ui::awareness::level_sign(p, (px, py), k, (off > 0, off.unsigned_abs() > 1));
            }
            crate::ui::awareness::fade_from(p, from, fade);
            let (mx, my) = ctx.input.mouse;
            let dist = (mx - px).powi(2) + (my - py).powi(2);
            if dist <= (12.0 * k).powi(2) && hovered.is_none_or(|(d, ..)| dist < d) {
                hovered = Some((dist, b, off));
            }
        }
        // The corpses of the player's kills, which the game's radar leaves out, as a grey cross.
        if self.awareness.kill_corpses(state)
            && self.awareness.shows(crate::ui::awareness::Mark::Corpse)
        {
            use crate::ui::awareness as aw;
            for b in state
                .targets
                .iter()
                .filter(|t| self.kills.ours.contains(&t.id))
            {
                let (bx, by) = (b.dx / range * radius, -b.dy / range * radius);
                let (bx, by) = (bx * lag_cos - by * lag_sin, by * lag_cos + bx * lag_sin);
                if bx * bx + by * by > radius * radius {
                    continue;
                }
                let off = off_of(b);
                let Some(fade) = crate::ui::dungeon::marker_opacity(off, false, false) else {
                    continue;
                };
                let (px, py) = (centre.0 + bx, centre.1 + by);
                let colour = aw::mark_colour(aw::Mark::Corpse, 0);
                let from = p.list.mark();
                aw::draw_mark(p, aw::Mark::Corpse, (px, py), k, colour);
                if off != 0 {
                    aw::level_sign(p, (px, py), k, (off > 0, off.unsigned_abs() > 1));
                }
                aw::fade_from(p, from, fade);
                let (mx, my) = ctx.input.mouse;
                let dist = (mx - px).powi(2) + (my - py).powi(2);
                if dist <= (12.0 * k).powi(2) && hovered.is_none_or(|(d, ..)| dist < d) {
                    hovered = Some((dist, b, off));
                }
            }
        }
        // The plugins' blips, over the game's, turned as they are.
        if !self.plugin_radar.is_empty() {
            let glyphs = pyreal_plugin_ui::marks::radar_glyphs(
                &self.plugin_radar,
                centre,
                radius,
                range,
                lag,
            );
            pyreal_plugin_ui::layer::glyphs(p, &glyphs);
        }
        // Where the camera looks, a soft cone from the centre, under the player's arrow.
        if let Some(cone) = own.then(|| p.piece("minimap.cone")).flatten() {
            let c = radius * 1.1;
            p.sprite_turned(
                &cone,
                Rect::new(centre.0 - c, centre.1 - c, 2.0 * c, 2.0 * c),
                0x90F0_E0B0,
                (state.camera_heading - heading).to_radians(),
            );
        }
        // The player's arrow at the centre, pointing the way they face.
        if let Some(arrow) = own.then(|| p.piece("minimap.arrow")).flatten() {
            let h = 20.0 * k;
            let w = h * arrow.w / arrow.h.max(1.0);
            p.sprite_turned(
                &arrow,
                Rect::new(centre.0 - w / 2.0, centre.1 - h / 2.0, w, h),
                WHITE,
                (state.heading - heading).to_radians(),
            );
        }
        // The ornate bezel, then the compass letters around it.
        if let Some(ring) = own.then(|| p.piece("minimap.ring")).flatten() {
            // The ring turns with the letters: its marks stand at the compass points.
            p.sprite_turned(&ring, r, WHITE, (45.0 - heading).to_radians());
            // The own ring carries no letters: they are set in the heading face, on the
            // ring's band.
            let band = p
                .art
                .piece_value("minimap.letters_radius")
                .and_then(|v| v.first().copied())
                .unwrap_or(81.0);
            // Centred on the ring's outer edge, half out of it, larger than the band.
            let rr = (band / ring.w.max(1.0) * d).max(d / 2.0 + 1.0 * k);
            let style = TextStyle::new(Family::Heading, 24.0, 0xFFF5_EBD2).edge(0xFF14_120E);
            for (letter, deg) in [("N", 0.0), ("E", 90.0), ("S", 180.0), ("W", 270.0)] {
                let a = (deg - heading).to_radians();
                let (lx, ly) = (
                    centre.0 + pyreal_primitives::num::math::sinf(a) * rr,
                    centre.1 - pyreal_primitives::num::math::cosf(a) * rr,
                );
                let lr = Rect::new(lx - 14.0 * k, ly - 14.0 * k, 28.0 * k, 28.0 * k);
                // Heavier: drawn twice, a little apart.
                p.text_in(&style, lr, Align::Centre, letter);
                p.text_in(&style, lr.offset(0.8 * k, 0.0), Align::Centre, letter);
            }
        }
        self.minimap_corpse(p, ctx, state, waypoints, (r, heading, range));
        self.minimap_waypoint(p, ctx, state, waypoints, (r, heading, range));
        // Zoom in (+) and back out (-), from the radar's full reach to a quarter of it.
        let mut zoom_button = None;
        for i in [0, 1] {
            let br = Rect::new(
                x + d - 30.0 * k,
                y + d - 58.0 * k + i as f32 * 26.0 * k,
                24.0 * k,
                24.0 * k,
            );
            let name = if i == 0 {
                "minimap.zoom-plus"
            } else {
                "minimap.zoom-minus"
            };
            if let Some(b) = own.then(|| p.piece(name)).flatten() {
                p.sprite(&b, br.inset(2.0 * k), WHITE);
            }
            if ctx.over(&br) && ctx.input.clicked(&br) {
                zoom_button = Some(i);
            }
        }
        match zoom_button {
            Some(0) => self.radar_zoom = (self.zoom() * 0.5).max(0.25),
            Some(_) => self.radar_zoom = (self.zoom() * 2.0).min(self.radar_most.max(1.0)),
            None => {}
        }
        // Coordinates and the region under the map.
        let small = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        if let Some((n, e)) = state.coords {
            let s = format!(
                "{:.1}{} {:.1}{}",
                n.abs(),
                if n >= 0.0 { "N" } else { "S" },
                e.abs(),
                if e >= 0.0 { "E" } else { "W" }
            );
            p.text_in(
                &small,
                Rect::new(x, y + d + 10.0 * k, d, 16.0 * k),
                Align::Centre,
                &s,
            );
        }
        if ctx.over(&r) {
            if let Some((_, b, off)) = hovered {
                let lines = crate::ui::dungeon::level_phrase(off)
                    .map(|l| vec![format!("{l}.")])
                    .unwrap_or_default();
                self.tip(b.name.clone(), lines);
                if ctx.input.clicked(&r) {
                    out.requests.push(UiRequest::Select(b.id));
                }
            } else if ctx.input.clicked(&r) {
                // A click on no blip is the minimap's own: it does not reach the world.
            }
        }
    }

    /// Where navigation points ([`crate::ui::waypoint::target`]) on the minimap `r` turned to
    /// `heading` with `range` metres to its rim: an arrow on the rim the way to it with how far it
    /// is inside, and a mark where it stands while it is in reach.
    fn minimap_waypoint(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        waypoints: &mut crate::ui::waypoint::Waypoints,
        (r, heading, range): (Rect, f32, f32),
    ) {
        use crate::ui::waypoint as wp;
        let k = p.scale;
        let way = wp::target(self.nav_card.as_ref(), state, waypoints.active.as_ref());
        if let (Some((bearing, metres)), true) =
            (way, self.waypoint_style.on_radar() && !state.in_dungeon)
        {
            let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let a = bearing - heading.to_radians();
            let (sin, cos) = (
                pyreal_primitives::num::math::sinf(a),
                pyreal_primitives::num::math::cosf(a),
            );
            let radius = r.w / 2.0 - 16.0 * k;
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres within the world.
            let reach = metres as f32 / range;
            // The selection's chevron where the art has one, bobbing as it does over a
            // selection, in a breathing glow; else the plain arrow.
            let pulse = crate::ui::wave(ctx.time, 4.0);
            let bob = 2.0 * k * pulse;
            // Where the rim arrow's middle stands out from the centre, and half its length: the
            // chevron a little inside the rim, on the radar's dark face.
            let chevron = p.piece("target.marker");
            let (rim, half) = if chevron.is_some() {
                (radius - 3.0 * k, 12.0 * k)
            } else {
                (radius + 2.0 * k, 14.0 * k)
            };
            if let Some(chevron) = chevron {
                let glow = p.art.cached(wp::GLOW_KEY, || Some(wp::glow_image()));
                // Within reach the chevron points down at the place itself, its tip on it.
                if reach < 1.0 {
                    let mh = 12.0 * k;
                    let mw = mh * chevron.w / chevron.h.max(1.0);
                    let (x, y) = (
                        centre.0 + sin * reach * radius,
                        centre.1 - cos * reach * radius,
                    );
                    p.sprite(
                        &chevron,
                        Rect::new(x - mw / 2.0, y - mh - bob, mw, mh),
                        WHITE,
                    );
                }
                // On the rim, pointing out the way to it and bobbing outward.
                let mh = 2.0 * half;
                let mw = mh * chevron.w / chevron.h.max(1.0);
                let (x, y) = (centre.0 + sin * (rim + bob), centre.1 - cos * (rim + bob));
                if let Some(glow) = glow {
                    let g = mh * 1.9;
                    p.sprite(
                        &glow,
                        Rect::new(x - g / 2.0, y - g / 2.0, g, g),
                        with_alpha(WHITE, 0.35 + 0.35 * pulse),
                    );
                }
                // The chevron points down in its picture: turned half round, it points out.
                p.sprite_turned(
                    &chevron,
                    Rect::new(x - mw / 2.0, y - mh / 2.0, mw, mh),
                    WHITE,
                    a + std::f32::consts::PI,
                );
            } else if let Some(arrow) = p.art.cached(wp::ARROW_KEY, || Some(wp::arrow_image())) {
                // Within reach a small arrow stands on the place itself, its tip on it.
                if reach < 1.0 {
                    let s = 12.0 * k;
                    let (x, y) = (
                        centre.0 + sin * reach * radius,
                        centre.1 - cos * reach * radius,
                    );
                    p.sprite_turned(
                        &arrow,
                        Rect::new(x - s / 2.0, y - s * (1.0 - wp::ARROW_TIP), s, s),
                        WHITE,
                        std::f32::consts::PI,
                    );
                }
                // On the rim, pointing out the way to it.
                let s = 28.0 * k;
                let (x, y) = (centre.0 + sin * rim, centre.1 - cos * rim);
                p.sprite_turned(&arrow, Rect::new(x - s / 2.0, y - s / 2.0, s, s), WHITE, a);
            }
            // How far it is, in the arrow's gold just inside it.
            let text = wp::distance_text(metres);
            let style = TextStyle::new(Family::Body, 12.0, 0xFFFF_B828).edge(0xFF00_0000);
            // Its nearest edge kept clear of the rim arrow's inner end, whichever way it points.
            let (w, h) = (p.measure(&style, &text) + 4.0 * k, 16.0 * k);
            let reach_out = sin.abs() * w / 2.0 + cos.abs() * h / 2.0;
            let inner = rim - half - 4.0 * k - reach_out;
            let (x, y) = (centre.0 + sin * inner, centre.1 - cos * inner);
            let at = Rect::new(x - w / 2.0, y - h / 2.0, w, h);
            p.text_in(&style, at, Align::Centre, &text);
            self.waypoint_distance = Some((text, at));
        }
    }

    /// Whether land or a dungeon's floor is drawn under the radar.
    #[must_use]
    pub fn radar_ground_drawn(&self) -> bool {
        self.ground.is_drawn()
    }

    fn server_info(&mut self, p: &mut Painter<'_>, _ctx: &mut Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let (sw, _) = p.screen;
        let style = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let mut parts = Vec::new();
        if let Some(w) = &state.world {
            parts.push(w.clone());
        }
        // The player's own clock.
        if let Some(t) = &state.local_time {
            parts.push(t.clone());
        }
        // The link: the last round trip and the loss, and a lamp for how lately the server was
        // heard (green, then amber after two seconds, red after five or when it is not).
        if let Some(ms) = state.ping_ms {
            parts.push(format!("{ms:.0} ms"));
        }
        let text = parts.join("  |  ");
        let w = p.measure(&style, &text);
        self.server_left = sw - w - 30.0 * k;
        let ty = 5.0 * k;
        p.text(&style, sw - w - 30.0 * k, ty, &text);
        if state.in_world {
            let lamp = match state.link_quiet {
                Some(s) if s < 2.0 => 0xFF6E_CB5C,
                Some(s) if s < 5.0 => 0xFFE8_B84A,
                _ => 0xFFE0_4040,
            };
            // The lamp centred on the line's letters, in a dark ring.
            let d = 9.0 * k;
            let mid = p
                .letter_band(&style)
                .map_or(p.line_height(&style) / 2.0, |(top, base)| {
                    (top + base) / 2.0
                });
            let l = Rect::new(sw - 24.0 * k, ty + mid - d / 2.0, d, d);
            p.fill(l, 0xFF14_100C);
            p.fill(l.inset(1.5 * k), lamp);
            let hover = Rect::new(sw - w - 30.0 * k, 8.0 * k, w + 30.0 * k, 20.0 * k);
            if _ctx.input.hover(&hover) {
                let mut lines = Vec::new();
                if let Some(ms) = state.ping_ms {
                    lines.push(format!("Round trip: {ms:.0} ms"));
                }
                lines.push(format!("Packet loss: {:.1}%", state.packet_loss * 100.0));
                if let Some(s) = state.link_quiet {
                    lines.push(format!("Last heard: {s:.1} s ago"));
                }
                self.tip("Connection", lines);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // The party list
    // -----------------------------------------------------------------------------------------

    fn party_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let x = 22.0 * k;
        let mut y = 86.0 * k;
        // The list is the fellowship's: with none, there is no party to show.
        if state.fellowship.is_empty() {
            if self.layout.editing {
                layout::stand_in(p, Rect::new(x, y, 320.0 * k, 46.0 * k));
            }
            return;
        }
        type Vitals = (
            crate::ui::game::Vital,
            crate::ui::game::Vital,
            crate::ui::game::Vital,
        );
        // The player first, then the others in the fellowship's order; each with health, stamina
        // and mana, and whether they lead.
        let self_leads = state
            .fellowship
            .iter()
            .any(|(name, _, _, _, leader)| name == &state.name && *leader);
        let mut rows: Vec<(String, Vitals, bool)> = vec![(
            state.name.clone(),
            (state.health, state.stamina, state.mana),
            self_leads,
        )];
        for (name, hp, sp, mp, leader) in &state.fellowship {
            if name != &state.name {
                rows.push((name.clone(), (*hp, *sp, *mp), *leader));
            }
        }
        let name_style = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let num = TextStyle::new(Family::Numerals, 12.0, 0xFFEE_E1C5).edge(0xFF00_0000);
        let hp_style = TextStyle::new(Family::BarNumbers, 16.0, 0xFFFF_FFFF).edge(0xFF33_2211);
        let badge = TextStyle::new(Family::Numerals, 10.0, 0xFF20_1000);
        let [health, stamina, mana] = colours::VITALS;
        for (i, (name, (hp, sp, mp), leader)) in rows.iter().enumerate() {
            let row = Rect::new(x, y, 320.0 * k, 46.0 * k);
            if ctx.over(&row) {
                party_row(p, row);
            }
            p.text(&num, x, y + 6.0 * k, &(i + 1).to_string());
            let label = if i == 0 {
                format!("Lv{} {name}", state.level)
            } else {
                name.clone()
            };
            let lw = p.text(&name_style, x + 22.0 * k, y + 2.0 * k, &label);
            let mut after = x + 28.0 * k + lw;
            // The leader's mark beside the name.
            if *leader {
                let b = Rect::new(after, y + 4.0 * k, 16.0 * k, 16.0 * k);
                p.fill(b, 0xFFE8_C060);
                p.outline(b, 1.0 * k, 0xFF40_2808);
                p.text_in(&badge, b, Align::Centre, "L");
                if ctx.over(&b) {
                    self.tip("Fellowship leader", vec![]);
                }
                after = b.right() + 6.0 * k;
            }
            // An AI Player's modes: all five for the leader to choose from, else only its own.
            let ai = (i > 0)
                .then(|| party_member(state, i, name))
                .flatten()
                .and_then(|id| {
                    state
                        .ai_fellows
                        .iter()
                        .find(|a| a.id == id && a.in_fellowship)
                });
            let leads = self_leads
                || state
                    .fellowship_view
                    .as_ref()
                    .is_some_and(|f| Some(f.leader) == state.player_id);
            let on_icon = ai.is_some_and(|ai| {
                let r = Rect::new(after, y + 1.0 * k, 0.0, 21.0 * k);
                self.ai_mode_icons(p, ctx, r, ai, leads, out)
            });
            let hpb = Rect::new(x + 22.0 * k, y + 24.0 * k, 120.0 * k, 10.0 * k);
            kit::gauge(p, hpb, hp.ratio(), health);
            let spb = Rect::new(x + 150.0 * k, y + 24.0 * k, 80.0 * k, 10.0 * k);
            kit::gauge(p, spb, sp.ratio(), stamina);
            let mpb = Rect::new(x + 238.0 * k, y + 24.0 * k, 80.0 * k, 10.0 * k);
            kit::gauge(p, mpb, mp.ratio(), mana);
            let n = hp.current.to_string();
            let nw = p.measure(&hp_style, &n);
            p.text(&hp_style, hpb.right() - nw, y + 30.0 * k, &n);
            // A click on a member's row selects them, as the fellowship window's rows do.
            if !on_icon && ctx.over(&row) && ctx.input.clicked(&row) {
                if let Some(id) = party_member(state, i, name) {
                    out.requests.push(UiRequest::Select(id));
                }
            }
            if !on_icon && ctx.over(&row) {
                let level = party_level(state, i, name);
                let lines = (level > 0)
                    .then(|| format!("Level {level}"))
                    .into_iter()
                    .chain([
                        format!("Health {} / {}", hp.current, hp.max),
                        format!("Stamina {} / {}", sp.current, sp.max),
                        format!("Mana {} / {}", mp.current, mp.max),
                    ])
                    .collect();
                self.tip(name.clone(), lines);
            }
            y += 54.0 * k;
        }
    }

    /// An AI fellow's mode icons from `r`'s left, each `r.h` square: the five modes, its own lit,
    /// a click setting another (`@aifellow`) when the player leads; else its own alone. Whether
    /// the pointer is on one.
    fn ai_mode_icons(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        ai: &pyreal_client_contract::view::AiFellowView,
        leads: bool,
        out: &mut Outcome,
    ) -> bool {
        use pyreal_client_model::dereth_extensions::FellowMode;
        let k = p.scale;
        let current = FellowMode::from_word(&ai.mode);
        let shown: Vec<FellowMode> = if leads {
            FellowMode::ALL.to_vec()
        } else {
            current.into_iter().collect()
        };
        let mut over_any = false;
        for (n, mode) in shown.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let b = Rect::new(r.x + n as f32 * (r.h + 3.0 * k), r.y, r.h, r.h);
            let lit = current == Some(mode);
            let over = ctx.over(&b);
            over_any |= over;
            let (ground, glyph_colour) = if lit {
                (0xFFE8_C060, 0xFF20_1000)
            } else if over && leads {
                (0xC040_3420, 0xFFFF_F0D0)
            } else {
                (0xA010_0C08, 0xFFC8_BCA0)
            };
            p.fill(b, ground);
            p.outline(b, 1.0 * k, 0xFF40_2808);
            let inner = Rect::new(b.x + 2.0 * k, b.y + 2.0 * k, b.w - 4.0 * k, b.h - 4.0 * k);
            // Lit, the glyph's cut-outs show the gold under it.
            let dark = if lit { ground } else { 0xE020_1810 };
            glyphs::draw(p, mode_glyph(mode), inner, glyph_colour, dark);
            if over {
                let title = format!("{}: {}", ai.name, mode.name());
                let mut lines = vec![mode.says().to_owned()];
                if leads && !lit {
                    lines.push("Click to set this mode.".to_owned());
                }
                self.tip(title, lines);
                if leads && !lit && ctx.input.clicked(&b) {
                    out.requests.push(UiRequest::ChatLineOnBehalf {
                        text: mode.command(ai.id),
                        window: 0,
                    });
                }
            }
        }
        over_any
    }

    // -----------------------------------------------------------------------------------------
    // The log window
    // -----------------------------------------------------------------------------------------

    // -----------------------------------------------------------------------------------------
    // The main menu
    // -----------------------------------------------------------------------------------------

    fn main_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, _) = p.screen;
        // Character, Journal, Spellbook, Travel, Social, Allegiance, System: the menu's seven
        // medallions.
        let menus: [(&str, &[(&str, MenuAction)]); 7] = [
            (
                "Character",
                &[
                    ("Character", MenuAction::Open(WindowId::Character)),
                    ("Inventory", MenuAction::Open(WindowId::Inventory)),
                    ("RynthSuite", MenuAction::Open(WindowId::RynthAi)),
                    ("DreamWeave", MenuAction::Open(WindowId::DreamWeave)),
                ],
            ),
            (
                "Journal",
                &[("Journal", MenuAction::Open(WindowId::Journal))],
            ),
            (
                "Spellbook",
                &[("Spellbook", MenuAction::Open(WindowId::Actions))],
            ),
            (
                "Travel",
                &[
                    ("Map", MenuAction::Open(WindowId::Map)),
                    ("House", MenuAction::Open(WindowId::House)),
                ],
            ),
            ("Social", &[("Social", MenuAction::Open(WindowId::Social))]),
            (
                "Allegiance",
                &[("Allegiance", MenuAction::Open(WindowId::Allegiance))],
            ),
            (
                "System",
                &[
                    ("Admin", MenuAction::Open(WindowId::Admin)),
                    ("Settings", MenuAction::Open(WindowId::Options)),
                    ("HUD Layout", MenuAction::Open(WindowId::Layout)),
                    ("Report a Bug", MenuAction::Open(WindowId::BugReport)),
                    ("Log Out", MenuAction::LogOut),
                    ("Exit Game", MenuAction::Quit),
                ],
            ),
        ];
        // The entry whose key each button's tooltip names: Character, Journal, Map and Settings.
        let main = [0, 0, 0, 0, 0, 0, 1];
        let size = (MENU_BUTTON * k).round();
        let margin = (MENU_MARGIN * k).round();
        let listed = |a: MenuAction, w: &Windows| a.offered(w);
        // A button with nothing the world's era offers is left off the bar.
        let shown: Vec<usize> = menus
            .iter()
            .enumerate()
            .filter(|(_, (_, items))| items.iter().any(|(_, a)| listed(*a, windows)))
            .map(|(i, _)| i)
            .collect();
        let (bar, places) = menu_bar(p, shown.len());
        for (&i, r) in shown.iter().zip(places) {
            let (name, items) = &menus[i];
            let over = ctx.over(&r);
            // The own icons, one for each of the menu's groups.
            let icon = [
                "menu.character",
                "menu.journal",
                "menu.spellbook",
                "menu.map",
                "menu.social",
                "menu.allegiance",
                "menu.settings",
            ][i];
            menu_icon(p, r, icon, over || self.menu_open == Some(i));
            // What the world's era does not have is not on the menu, nor RynthSuite while it is off.
            let items: Vec<_> = items.iter().filter(|(_, a)| listed(*a, windows)).collect();
            if over {
                if self.menu_open.is_none() {
                    // The main entry's key, or none when the era lacks it.
                    let (_, a) = menus[i].1[main[i]];
                    let key = if a.offered(windows) {
                        a.key_action()
                    } else {
                        None
                    };
                    let title = with_shortcut(name, state.key_bindings.as_ref(), [key]);
                    self.tip(title, vec![]);
                }
                if ctx.input.clicked(&r) {
                    // A button of one choice opens it at once; another opens its menu.
                    if let [(_, MenuAction::Open(id))] = items.as_slice() {
                        windows.toggle(*id, ctx.time);
                        self.menu_open = None;
                    } else {
                        self.menu_open = if self.menu_open == Some(i) {
                            None
                        } else {
                            Some(i)
                        };
                    }
                }
            }
            if self.menu_open == Some(i) {
                // The sub-menu, rising above the medallion.
                let style = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(0xFF00_0000);
                let key_style =
                    TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(0xFF00_0000);
                let row_h = 26.0 * k;
                // Each entry's key, at its right, as the key bindings page names it.
                let keys: Vec<Option<String>> = items
                    .iter()
                    .map(|(_, a)| a.key(state.key_bindings.as_ref()))
                    .collect();
                self.menu_rows = items
                    .iter()
                    .zip(&keys)
                    .map(|((l, _), key)| ((*l).to_owned(), key.clone()))
                    .collect();
                let w = items
                    .iter()
                    .zip(&keys)
                    .map(|((l, _), key)| {
                        p.measure(&style, l)
                            + key
                                .as_ref()
                                .map_or(0.0, |key| p.measure(&key_style, key) + 24.0 * k)
                    })
                    .fold(0.0, f32::max)
                    + 40.0 * k
                    + MENU_ROW_ICON * k
                    + 8.0 * k;
                let pad = 12.0 * k;
                let h = row_h * items.len() as f32 + 2.0 * pad;
                let mx = (r.x - w / 2.0 + size / 2.0).min(sw - w - margin);
                let menu = Rect::new(mx, bar.y - h - 6.0 * k, w, h);
                ctx.input.popup(menu);
                kit::plain_ground(p, menu);
                for (j, (label, action)) in items.iter().enumerate() {
                    let row = Rect::new(
                        menu.x + 6.0 * k,
                        menu.y + pad + j as f32 * row_h,
                        w - 12.0 * k,
                        row_h,
                    );
                    if ctx.over(&row) {
                        crate::ui::pregame::list_highlight(p, row, true);
                        let title = match &keys[j] {
                            Some(key) => format!("{label} ({key})"),
                            None => (*label).to_owned(),
                        };
                        self.tip(title, vec![]);
                    }
                    let enabled = true;
                    let s = if enabled {
                        style
                    } else {
                        style.colour(0xFF80_8080)
                    };
                    // Each entry's icon left of its name, brighter while the pointer is on it.
                    let side = (MENU_ROW_ICON * k).round();
                    let at = Rect::new(
                        (row.x + 8.0 * k).round(),
                        (row.y + (row.h - side) / 2.0).round(),
                        side,
                        side,
                    );
                    if let Some(icon) = p.piece(action.icon()) {
                        let tint = if ctx.over(&row) { WHITE } else { 0xFFD0_D0D0 };
                        p.sprite(&icon, at, tint);
                    }
                    let name_at = row.offset(at.right() - row.x + 8.0 * k, 0.0);
                    p.text_in(&s, name_at, Align::Left, label);
                    if let Some(key) = &keys[j] {
                        let at = Rect::new(row.x, row.y, row.w - 12.0 * k, row.h);
                        p.text_in(&key_style, at, Align::Right, key);
                    }
                    if ctx.input.clicked(&row) {
                        match action {
                            MenuAction::Open(id) => windows.open(*id, ctx.time),
                            MenuAction::LogOut => self.ask_log_out(ctx),
                            MenuAction::Quit => out.quit = true,
                        }
                        self.menu_open = None;
                    }
                }
                if ctx.over(&menu) && ctx.input.pressed[0] {
                    ctx.input.captured = true;
                }
            }
        }
        if ctx.input.pressed[0] && self.menu_open.is_some() && !ctx.input.captured {
            self.menu_open = None;
        }
        if self.menu_open.is_none() {
            self.menu_rows.clear();
        }
    }

    /// While panels are out in windows of their own, an icon left of the server's line; a click
    /// lists them ([`Self::popped_out_list`]).
    fn popped_out(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        windows: &Windows,
        editing: bool,
    ) {
        let k = p.scale;
        let out = windows.popped_list();
        let size = (26.0 * k).round();
        // With no server line drawn, by the screen's corner.
        let right = if self.server_left > 0.0 {
            self.server_left
        } else {
            p.screen.0 - 18.0 * k
        };
        let icon = Rect::new(
            (right - 12.0 * k - size).round(),
            (3.0 * k).round(),
            size,
            size,
        );
        self.popped.icon = None;
        if out.is_empty() {
            self.popped.open = false;
            if editing {
                layout::stand_in(p, icon);
            }
            return;
        }
        self.popped.icon = Some(icon);
        let over = ctx.over(&icon);
        kit::plain_ground(p, icon);
        let lit = over || self.popped.open;
        if lit {
            p.fill(icon, 0x30C8_9646);
        }
        let colour = if lit { WHITE } else { 0xFFD0_D0D0 };
        kit::pop_out_pip(p, icon, 16.0 * k, colour);
        if out.len() > 1 {
            let count = TextStyle::new(Family::Body, 10.0, 0xFFFF_FFFF).edge(0xFF00_0000);
            let at = Rect::new(
                icon.x,
                icon.y + icon.h - 12.0 * k,
                icon.w - 2.0 * k,
                12.0 * k,
            );
            p.text_in(&count, at, Align::Right, &out.len().to_string());
        }
        if over && !self.popped.open {
            let names: Vec<&str> = out.iter().map(|(id, _)| id.title()).collect();
            self.tip(
                "Popped-Out Windows",
                vec![
                    names.join(", "),
                    "Click to list them and bring them back.".to_owned(),
                ],
            );
        }
        if ctx.input.clicked(&icon) {
            self.popped.open = !self.popped.open;
            self.popped.opened_at = ctx.time;
        }
    }

    /// The list of the panels out in windows of their own, under their icon wherever the layout
    /// put it and drawn over the rest of the HUD: each with Bring Back, and Bring All Back under
    /// them. A click elsewhere or Escape closes it.
    fn popped_out_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, windows: &mut Windows) {
        self.popped.rows.clear();
        self.popped.all = None;
        let (Some(icon), true) = (self.popped.icon, self.popped.open) else {
            self.popped.open = false;
            return;
        };
        let k = p.scale;
        let icon = self.layout.map_rect("popouts", icon, k);
        let out = windows.popped_list();
        let style = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = style.colour(ctx.colours.dim());
        let (row_h, pad, button_w) = (32.0 * k, 12.0 * k, 110.0 * k);
        let label = |id: WindowId, open: bool| {
            if open {
                id.title().to_owned()
            } else {
                format!("{} (closed)", id.title())
            }
        };
        let names_w = out
            .iter()
            .map(|(id, open)| p.measure(&style, &label(*id, *open)))
            .fold(p.measure(&style, "Popped-Out Windows"), f32::max);
        let w = (names_w + button_w + 3.0 * pad).max(button_w + 2.0 * pad);
        #[allow(clippy::cast_precision_loss)]
        let h = row_h * (out.len() as f32 + 2.0) + 2.0 * pad;
        let (sw, _) = p.screen;
        let menu = Rect::new(
            (icon.right() - w).clamp(0.0, (sw - w).max(0.0)).round(),
            icon.bottom() + 6.0 * k,
            w,
            h,
        );
        ctx.input.popup(menu);
        kit::plain_ground(p, menu);
        let over_icon = ctx.over(&icon);
        if ctx.over(&menu) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        } else if ctx.input.pressed[0] && !over_icon {
            self.popped.open = false;
        }
        // Escape closes the list, but a window opened since takes it first.
        let window_since = windows
            .latest_opened_at()
            .is_some_and(|t| t > self.popped.opened_at);
        if !window_since && ctx.input.take_key(crate::ui::input::vk::ESCAPE) {
            self.popped.open = false;
        }
        let inner = Rect::new(menu.x + pad, menu.y + pad, menu.w - 2.0 * pad, row_h);
        p.text_in(&dim, inner, Align::Left, "Popped-Out Windows");
        let mut dock = None;
        for (j, (id, open)) in out.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let row = inner.offset(0.0, (j as f32 + 1.0) * row_h);
            let s = if *open { style } else { dim };
            p.text_in(&s, row, Align::Left, &label(*id, *open));
            let button = Rect::new(
                row.right() - button_w,
                row.y + 2.0 * k,
                button_w,
                row_h - 4.0 * k,
            );
            self.popped.rows.push((*id, button));
            if kit::button(p, ctx, button, "Bring Back", true) {
                dock = Some(*id);
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let foot = inner.offset(0.0, (out.len() as f32 + 1.0) * row_h);
        let all = Rect::new(
            foot.x + (foot.w - button_w * 1.3) / 2.0,
            foot.y + 2.0 * k,
            button_w * 1.3,
            row_h - 4.0 * k,
        );
        self.popped.all = Some(all);
        if kit::button(p, ctx, all, "Bring All Back", true) {
            windows.dock_all();
            self.popped.open = false;
        } else if let Some(id) = dock {
            windows.dock(id);
        }
    }

    /// The popped-out windows' icon and list as last drawn.
    #[must_use]
    pub fn popped_out_shown(&self) -> &PoppedOut {
        &self.popped
    }

    /// The open sub-menu's rows as last drawn, top to bottom: each entry's name and the player's
    /// key for it.
    #[must_use]
    pub fn shown_menu(&self) -> &[(String, Option<String>)] {
        &self.menu_rows
    }

    /// The text over a route's points, centred on each.
    fn nav_labels(&mut self, p: &mut Painter<'_>) {
        let style = TextStyle::new(Family::Body, 13.0, 0xFFE8_F8F8).edge(0xFF00_0000);
        for (x, y, text) in &self.nav_labels {
            let w = p.measure(&style, text);
            let top = y - p.line_height(&style);
            p.text(&style, (x - w / 2.0).round(), top.round(), text);
        }
    }

    /// The names over the people and creatures near the player, coloured by what they are, and
    /// the target marker over the selection, tinted to match. Each stands in the world at the top
    /// of its body, so what stands in front of that hides it.
    fn nameplates(&mut self, p: &mut Painter<'_>, ctx: &Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let target_colour = state.target.as_ref().map(|t| match t.relation {
            Relation::Hostile => 0xFFF3_D36C,
            Relation::Engaged => 0xFFFF_7B52,
            Relation::Npc => 0xFFA8_E0A0,
            Relation::Player => 0xFFB0_D8FF,
            Relation::Object => 0xFFFF_FFFF,
        });
        for plate in &state.nameplates {
            // Names shrink and fade with distance, further outdoors than in; the selection's
            // stays whole.
            let fade = if plate.selected { 1.0 } else { plate.nearness };
            if fade <= 0.05 {
                continue;
            }
            let colour = match plate.kind {
                BlipKind::Creature => 0xFFF3_D36C,
                BlipKind::Npc => 0xFFA8_E0A0,
                BlipKind::Player | BlipKind::Fellow => 0xFFB0_D8FF,
                BlipKind::Selected => target_colour.unwrap_or(0xFFFF_FFFF),
                BlipKind::Portal | BlipKind::Item => 0xFFE0_E0E0,
            };
            let style = TextStyle::new(Family::Body, 14.0 * fade, with_alpha(colour, fade))
                .edge(with_alpha(0xFF00_0000, fade));
            let w = p.measure(&style, &plate.name);
            let bar = self.plates.bar(plate, state, self.awareness, ctx.time);
            // Under the name, the health bar where there is one.
            let bar_h = match &bar {
                Some(b) if b.share.is_some() => (13.0 * fade).max(6.0) * k + 2.0 * k,
                _ => 0.0,
            };
            // Standing on the top of the subject's body, a little clear of it.
            let (x, y) = (
                plate.x - w / 2.0,
                plate.y - p.line_height(&style) - NAME_CLEARANCE * k - bar_h,
            );
            let from = p.list.mark();
            let (tx, ty) = (x.round(), y.round());
            p.text(&style, tx, ty, &plate.name);
            let mut top = ty;
            if let Some(b) = &bar {
                top = self.plate_bar(p, b, (plate.x, tx, ty + p.line_height(&style)), fade);
            }
            if plate.selected {
                if let Some(marker) = p.piece("target.marker") {
                    let mh = 26.0 * k;
                    let mw = mh * marker.w / marker.h.max(1.0);
                    let bob = 2.0 * k * crate::ui::wave(ctx.time, 4.0);
                    // Over the middle of the name as it is drawn, and its debuffs.
                    let r = Rect::new(tx + (w - mw) / 2.0, top - mh - 6.0 * k - bob, mw, mh);
                    p.sprite(&marker, r, WHITE);
                }
            }
            // Drawn from where the body stood when the last frame was drawn: moved to where it
            // stands when this one is, and hidden wherever the world stands in front of it.
            p.list
                .anchor_in_world(plate.id, Anchor::Top, from, (plate.x, plate.y), (x, y));
        }
    }

    /// A creature's health bar under its name at `(middle, name_x, under_name)`, its level
    /// before the name and the player's own debuffs on it over the name; where the top of what
    /// was drawn is.
    fn plate_bar(
        &self,
        p: &mut Painter<'_>,
        b: &crate::ui::plates::Bar,
        (middle, name_x, under): (f32, f32, f32),
        fade: f32,
    ) -> f32 {
        let k = p.scale;
        let name_top = under - p.line_height(&TextStyle::new(Family::Body, 14.0 * fade, WHITE));
        let mut top = name_top;
        if let Some(level) = b.level {
            let badge = TextStyle::new(Family::Numerals, 10.0 * fade, with_alpha(WHITE, fade));
            let text = level.to_string();
            let bw = p.measure(&badge, &text) + 8.0 * k;
            let r = Rect::new(
                name_x - bw - 5.0 * k,
                name_top + 2.0 * k,
                bw,
                under - name_top - 3.0 * k,
            );
            p.fill(r, with_alpha(0xD020_1810, fade));
            p.outline(r, 1.0, with_alpha(0xFFA0_7C48, fade));
            p.text_in(&badge, r, Align::Centre, &text);
        }
        if let Some(share) = b.share {
            let h = (13.0 * fade).max(6.0) * k;
            let bar = Rect::new(
                (middle - 60.0 * k).round(),
                (under + 1.0 * k).round(),
                120.0 * k,
                h,
            );
            p.fill(bar.inset(-k), with_alpha(0xE010_0C08, fade));
            kit::gauge(p, bar, share, with_alpha(colours::HEALTH, fade));
            let text = match b.numbers {
                Some((now, max)) => format!("{now} / {max}"),
                None => format!(
                    "{}%",
                    pyreal_primitives::num::to_i32((share * 100.0).round())
                ),
            };
            if h >= 10.0 * k {
                let n = TextStyle::new(Family::BarNumbers, 11.0, with_alpha(WHITE, fade))
                    .edge(with_alpha(0xFF00_0000, fade));
                p.text_in(&n, bar.offset(0.0, 0.5 * k), Align::Centre, &text);
            }
        }
        if !b.debuffs.is_empty() {
            let s = 16.0 * k;
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few icons.
            let row = b.debuffs.len() as f32 * (s + 2.0 * k);
            let y = name_top - s - 3.0 * k;
            for (i, d) in b.debuffs.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few icons.
                let r = Rect::new(middle - row / 2.0 + i as f32 * (s + 2.0 * k), y, s, s);
                debuff_icon(p, d, r, fade);
            }
            top = y;
        }
        top
    }

    /// The player's own health, stamina and mana as three thin bars, under the middle of the
    /// screen where the HUD Layout has not moved them.
    fn own_bars(&self, p: &mut Painter<'_>, state: &GameState) {
        if !self.awareness.own_bars(state) {
            return;
        }
        let k = p.scale;
        let (sw, sh) = p.screen;
        let (w, h) = (150.0 * k, 7.0 * k);
        let at = Rect::new((sw / 2.0 - w / 2.0).round(), (sh * 0.68).round(), w, h);
        for (i, (v, colour)) in [
            (state.health, colours::HEALTH),
            (state.stamina, colours::STAMINA),
            (state.mana, colours::MANA),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: three rows.
            let r = at.offset(0.0, i as f32 * (h + 3.0 * k));
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a share of a vital.
            let share = if v.max > 0 {
                v.current as f32 / v.max as f32
            } else {
                0.0
            };
            p.fill(r.inset(-k), 0xC010_0C08);
            kit::gauge(p, r, share, colour);
        }
    }

    /// The feedback lines at the top of the screen, newest lowest, each fading out at the end.
    fn feedback_notices(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>) {
        let k = p.scale;
        let (sw, _) = p.screen;
        let mut y = 140.0 * k;
        for (text, at) in &self.notices {
            let age = ctx.time - at;
            let a = crate::ui::narrow(((NOTICE_SECONDS - age) / 0.5).clamp(0.0, 1.0));
            let style = TextStyle::new(Family::Body, 18.0, with_alpha(0xFFFF_6A5A, a))
                .edge(with_alpha(0xFF20_0000, a));
            p.text_in(&style, Rect::new(0.0, y, sw, 26.0 * k), Align::Centre, text);
            y += 28.0 * k;
        }
    }

    /// The level-up banner: a big gold word that fades.
    fn level_banner(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState) {
        let Some(at) = self.level_banner_at else {
            return;
        };
        let age = ctx.time - at;
        if age > 4.0 {
            self.level_banner_at = None;
            return;
        }
        let k = p.scale;
        let (sw, sh) = p.screen;
        #[allow(clippy::cast_possible_truncation)]
        let a = if age < 3.0 { 1.0 } else { (4.0 - age) as f32 };
        let style = TextStyle::new(Family::Banner, 46.0, with_alpha(0xFFFF_E080, a))
            .edge(with_alpha(0xFF60_3000, a));
        p.text_in(
            &style,
            Rect::new(0.0, sh * 0.3, sw, 60.0 * k),
            Align::Centre,
            "LEVEL UP",
        );
        let sub = TextStyle::new(Family::Body, 18.0, with_alpha(0xFFFF_FFFF, a))
            .edge(with_alpha(0xFF00_0000, a));
        p.text_in(
            &sub,
            Rect::new(0.0, sh * 0.3 + 64.0 * k, sw, 30.0 * k),
            Align::Centre,
            &format!("Level {}", state.level),
        );
    }
}

/// How many spells the spell bar shows at once: a page of its tab.
const SPELL_PAGE: usize = 12;

/// How long the radar takes to come most of the way round to a new heading, in seconds.
const RADAR_EASE_SECONDS: f32 = 0.08;

/// How far a name's line stands clear of the top of the body it names, in layout units.
pub const NAME_CLEARANCE: f32 = 4.0;

/// The stance button: its stance's glyph before its label, on green in peace and red in a
/// fighting stance. `true` when clicked.
fn stance_toggle(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    combat_mode: u32,
    label: &str,
) -> bool {
    use pyreal_client_contract::combat_mode::{MAGIC, MISSILE, NONCOMBAT};
    let k = p.scale;
    // Blurred only where the button draws, so its rounded ends stay clear.
    p.backdrop(r);
    let clicked = kit::button(p, ctx, r, "", true);
    // Green in peace, blue in magic, red in the other fighting stances.
    let status: Argb = match combat_mode {
        NONCOMBAT => 0x7028_A040,
        MAGIC => 0x8028_58C8,
        _ => 0x80C8_2818,
    };
    p.fill(
        Rect::new(r.x + 9.0 * k, r.y + 4.0 * k, r.w - 18.0 * k, r.h - 8.0 * k),
        status,
    );
    // Melee, and a fighting stance the game has not named yet, take the axe and shield.
    let (glyph, colour) = match combat_mode {
        NONCOMBAT => (glyphs::DOVE, 0xFFF4_F8F0),
        MISSILE => (glyphs::BOW_AND_ARROW, 0xFFF8_E8C8),
        MAGIC => (glyphs::WAND_AND_STAR, 0xFFE0_ECFF),
        _ => (glyphs::AXE_AND_SHIELD, 0xFFF8_E8C8),
    };
    let mark = Rect::new(
        r.x + 20.0 * k,
        r.y + 5.0 * k,
        r.h - 10.0 * k,
        r.h - 10.0 * k,
    );
    glyphs::draw(p, glyph, mark, colour, 0xE020_1810);
    let style = TextStyle::new(Family::Body, 14.0, p.art.palette().label).edge(0xFF00_0000);
    let text = Rect::new(
        mark.right() + 4.0 * k,
        r.y,
        r.right() - mark.right() - 16.0 * k,
        r.h,
    );
    p.text_in(&style, text, Align::Centre, label);
    clicked
}

/// Whether the player fights in melee with a weapon in each hand.
fn dual_wield_melee(state: &GameState) -> bool {
    state.combat_mode == pyreal_client_contract::combat_mode::MELEE && state.dual_wielding
}

/// The attack heights' column over the power gauge's right end, the chosen one's arrows inside
/// it, and each height's button and the gap between them, in layout units.
const HEIGHT_COLUMN: f32 = 104.0;
const HEIGHT_BUTTON: f32 = 24.0;
const HEIGHT_GAP: f32 = 2.0;
/// How far over the power gauge what stands over it sits, in layout units: its marks' reach and
/// the stance button's gap over the spell bar's tabs.
const OVER_BAR: f32 = 6.5 + 8.0;

/// The power gauge's steps: a press of the power keys moves the aim a sixth, and a drag settles
/// on a step it comes within [`POWER_SNAP`] of.
const POWER_MARKS: u8 = 6;
const POWER_SNAP: f32 = 0.03;

/// The gauge's marks in brass, the faint line each draws across the fill, the gold of the mark
/// the aim is on and of the chosen height, the figure's other bands, and the glyphs' dark edge.
const MARK: Argb = 0xFFB4_8A50;
const MARK_LINE: Argb = 0x48FF_ECC8;
const LIT_GOLD: Argb = 0xFFF8_D060;
const FIGURE_DIM: Argb = 0xFF5C_6266;
const GLYPH_EDGE: Argb = 0xE020_1810;

/// Where a drag to `along` the power gauge sets the aim: on the nearest step when it is within
/// [`POWER_SNAP`] of one, unless `free`.
fn snap_power(along: f32, free: bool) -> f32 {
    let at = along.clamp(0.0, 1.0);
    let n = f32::from(POWER_MARKS);
    let step = (at * n).round() / n;
    if free || (at - step).abs() > POWER_SNAP {
        at
    } else {
        step
    }
}

/// The span of `bar` its fill runs over: inside the own gauge's frame ends, else the whole bar.
fn gauge_span(p: &Painter<'_>, bar: Rect) -> (f32, f32) {
    let own = p.art.has_piece("gauge.fill");
    let Some(left) = p.art.piece("gauge.frame.left", 1.0).filter(|_| own) else {
        return (bar.x, bar.right());
    };
    let channel = p
        .art
        .piece_value("gauge.channel")
        .filter(|v| v.len() == 4)
        .unwrap_or_else(|| vec![14.0, 5.0, 14.0, 5.0]);
    let kk = bar.h / left.h.max(1.0);
    (bar.x + channel[0] * kk, bar.right() - channel[2] * kk)
}

/// The power gauge's marks over `bar` along `span`: a pip over its top edge at each step, the
/// middle one (where the aim starts) larger and the one the aim is on lit, and a faint line across
/// the fill at each step between the ends.
fn power_marks(p: &mut Painter<'_>, bar: Rect, span: (f32, f32), desired: f32) {
    let k = p.scale;
    let n = f32::from(POWER_MARKS);
    for i in 0..=POWER_MARKS {
        let t = f32::from(i) / n;
        let x = span.0 + (span.1 - span.0) * t;
        if i > 0 && i < POWER_MARKS {
            let line = Rect::new(x.round(), bar.y + bar.h * 0.3, 1.0, bar.h * 0.4);
            p.fill(line, MARK_LINE);
        }
        let s = if i == POWER_MARKS / 2 { 6.0 } else { 5.0 } * k;
        let colour = if (desired - t).abs() < 0.001 {
            LIT_GOLD
        } else {
            MARK
        };
        let pip = Rect::new(x - s / 2.0, bar.y - s - 0.5 * k, s, s);
        glyphs::draw(p, glyphs::DOWN_ARROW, pip, colour, GLYPH_EDGE);
    }
}

/// The tooltip of the attack height in `band` (0 high, 1 medium, 2 low): its key's name and
/// where the blow or the shot lands.
fn height_tip(missile: bool, band: usize) -> (&'static str, &'static str) {
    match (missile, band) {
        (false, 0) => (
            "Attack High",
            "Your blows land on the head, chest or upper arms.",
        ),
        (false, 1) => (
            "Attack Medium",
            "Your blows land on the chest, belly, arms, hands or upper legs.",
        ),
        (false, _) => ("Attack Low", "Your blows land on the lower legs or feet."),
        (true, 0) => (
            "Aim High",
            "Your shot aims at the top of the target and lands on the head, chest or upper arms.",
        ),
        (true, 1) => (
            "Aim Medium",
            "Your shot aims at the middle of the target and lands on the chest, belly, arms, \
             hands or upper legs.",
        ),
        (true, _) => (
            "Aim Low",
            "Your shot aims a third of the way up the target and lands on the lower legs or feet.",
        ),
    }
}

/// How long, in seconds, a drag rests on a spell bar's tab before the bar turns to it.
pub const TAB_HOVER: f64 = 0.5;

/// The tab tooltip's line while the bars are locked.
const LOCKED_LINE: &str = "Lock Bars is on. Hold Shift and drag a spell to move it.";

/// The tab a drag over tab `over` (none when it is over no tab) turns the spell bar to at time
/// `now`: the tab it has rested on for [`TAB_HOVER`]. `held` keeps the tab and when the drag came
/// onto it.
#[must_use]
pub fn tab_hover_turn(
    held: &mut Option<(usize, f64)>,
    over: Option<usize>,
    now: f64,
) -> Option<usize> {
    match (over, *held) {
        (None, _) => {
            *held = None;
            None
        }
        (Some(t), Some((h, since))) if h == t => (now - since >= TAB_HOVER).then_some(t),
        (Some(t), _) => {
            *held = Some((t, now));
            None
        }
    }
}

/// The row the spell bar's first row may be scrolled to at most, for a tab of `len` spells shown
/// `rows` at a time: the spells fill rows, and one row more stands empty to drop onto.
fn spell_last_top(len: usize, rows: usize) -> usize {
    (len / SPELL_PAGE + 1).saturating_sub(rows)
}

/// The spell bar row (from 0) and slot one of this client's spell slot actions casts: row 1 for
/// slots 13 to 24, up to row 4.
#[must_use]
pub fn spell_row_slot(action: u32) -> Option<(usize, usize)> {
    use pyreal_client_contract::actions::pyreal::{SPELL_SLOT_ACTIONS, USE_SPELL_SLOT_13};
    let first = USE_SPELL_SLOT_13.0;
    let n = usize::try_from(action.checked_sub(first)?).ok()?;
    (action < first + SPELL_SLOT_ACTIONS).then_some((1 + n / ROW_SLOTS, n % ROW_SLOTS))
}

/// The modifiers of a key's name, as bits. On a Mac the window hands both Command keys to the
/// client as Ctrl, and the key map names that Ctrl "Cmd", save with Tab, Q, H and Space, which the
/// system keeps for Command and the real Control key presses; `CMD` marks a Ctrl named so.
const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const CMD: u8 = 8;

/// Ctrl as a key held with the number row is named: Cmd on a Mac.
const NUMBER_CTRL: u8 = if cfg!(target_os = "macos") {
    CTRL | CMD
} else {
    CTRL
};

/// A key as a slot's corner shows it: the modifiers held with it and the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyName {
    held: u8,
    key: String,
}

impl KeyName {
    fn held(held: u8, key: &str) -> Self {
        Self {
            held,
            key: key.to_owned(),
        }
    }

    /// A key's name as the key map gives it (`CMD+SHIFT+1`, or `Cmd / Shift / 1`).
    fn parse(name: &str) -> Self {
        let sep = if name.contains(" / ") { '/' } else { '+' };
        let mut parts: Vec<&str> = name.split(sep).map(str::trim).collect();
        // A key named by the joiner itself (`CMD++`) leaves two empty parts at the end.
        if parts.len() > 2 && parts.ends_with(&["", ""]) {
            parts.truncate(parts.len() - 2);
            parts.push("+");
        }
        let (key, mods) = parts.split_last().unwrap_or((&"", &[]));
        let held = mods.iter().fold(0, |held, m| {
            held | match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => CTRL,
                "cmd" | "command" => CTRL | CMD,
                "alt" | "option" => ALT,
                "shift" => SHIFT,
                _ => 0,
            }
        });
        Self::held(held, key)
    }
}

/// The key bound to `action` that `wanted` picks, while the key map is known.
fn slot_key(state: &GameState, action: u32, wanted: impl Fn(&KeyName) -> bool) -> Option<KeyName> {
    state
        .key_bindings
        .as_ref()?
        .rows
        .iter()
        .find(|r| r.action == action)?
        .keys
        .iter()
        .map(|k| KeyName::parse(k))
        .find(|k| wanted(k))
}

/// The key of spell bar row `row` (from 0) slot `i`: the number row, then held with Alt, Shift,
/// Ctrl+Alt and Alt+Shift, or what the player bound in their place.
fn spell_row_key(state: &GameState, row: usize, i: usize, number: &str) -> KeyName {
    use pyreal_client_contract::actions::pyreal::USE_SPELL_SLOT_13;
    let held = [0, ALT, SHIFT, NUMBER_CTRL | ALT, ALT | SHIFT];
    let fallback = KeyName::held(held[row.min(held.len() - 1)], number);
    let n = u32::try_from(i).unwrap_or(0);
    let action = match row.checked_sub(1) {
        None => 0x1000_0065 + n,
        Some(r) => USE_SPELL_SLOT_13.0 + u32::try_from(r * ROW_SLOTS).unwrap_or(0) + n,
    };
    slot_key(state, action, |_| true).unwrap_or(fallback)
}

/// Draw `key` at `(x, y)`: on a Mac each modifier by its sign, in the Mac's order (Control,
/// Option, Shift, Command) and as the key map names it, before the key; elsewhere by its letter
/// (C, A, S).
fn draw_key(p: &mut Painter<'_>, style: &TextStyle, x: f32, y: f32, key: &KeyName) {
    let k = p.scale;
    if cfg!(target_os = "macos") {
        let side = 9.0 * k;
        let mut at = x;
        let control = key.held & CTRL != 0 && key.held & CMD == 0;
        for (on, sign) in [
            (control, glyphs::CONTROL_KEY),
            (key.held & ALT != 0, glyphs::OPTION_KEY),
            (key.held & SHIFT != 0, glyphs::SHIFT_KEY),
            (key.held & CMD != 0, glyphs::COMMAND_KEY),
        ] {
            if on {
                glyphs::draw_strokes(p, sign, Rect::new(at, y + 1.0 * k, side, side), WHITE);
                at += side + 2.0 * k;
            }
        }
        p.text(style, at, y, &key.key);
        return;
    }
    let letters: String = [(CTRL, 'C'), (ALT, 'A'), (SHIFT, 'S')]
        .iter()
        .filter(|(bit, _)| key.held & bit != 0)
        .map(|(_, c)| *c)
        .collect();
    p.text(style, x, y, &format!("{letters}{}", key.key));
}

/// A countdown the game reports now and then, run down every frame between its reports: `seen` is
/// the last figure taken and when it was taken; a report that disagrees with the run-down figure
/// by more than a moment replaces it.
pub(crate) fn run_down(seen: &mut (f64, f64), left: f64, now: f64) -> f64 {
    if (seen.0 - (now - seen.1) - left).abs() > 1.05 {
        *seen = (left, now);
    }
    seen.0 - (now - seen.1)
}

/// What a slot cooling down reads: the seconds left rounded up, or the minutes rounded up from a
/// minute on, and never less than 1, since a cooldown is shown only until the item can be used.
#[must_use]
pub fn cooldown_label(left: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let secs = (left.ceil() as u64).max(1);
    if secs >= 60 {
        format!("{}m", secs.div_ceil(60))
    } else {
        secs.to_string()
    }
}

/// The recast sweep over a slot: a dark wedge over the part of the cooldown still to run, and
/// the time left in the bar-number font.
pub(crate) fn recast_sweep(p: &mut Painter<'_>, r: Rect, left: f64, length: f64) {
    let k = r.w / 44.0;
    if p.art.has_piece("slot.empty") {
        let done = if length > 0.0 {
            (1.0 - left / length).clamp(0.0, 1.0)
        } else {
            1.0
        };
        #[allow(clippy::cast_possible_truncation)]
        sweep(p, crate::ui::kit::icon_rect(r), done as f32);
    } else {
        p.fill(r, 0x9000_0000);
    }
    let style = TextStyle::new(Family::Numerals, 18.0, 0xFFFF_FFFF).edge(0xFF00_0000);
    p.text_in(
        &style,
        Rect::new(r.x, r.y + 6.0 * k, r.w, r.h - 6.0 * k),
        Align::Centre,
        &cooldown_label(left),
    );
}

/// What a main-menu entry does.
#[derive(Debug, Clone, Copy)]
enum MenuAction {
    Open(WindowId),
    LogOut,
    Quit,
}

impl MenuAction {
    /// The game's action whose key does this, when it has one.
    fn key_action(self) -> Option<u32> {
        match self {
            Self::Open(id) => window_key_action(id),
            Self::LogOut => Some(ACTION_LOG_OUT),
            Self::Quit => Some(ACTION_QUIT),
        }
    }

    /// The player's key for this, as the key bindings page names it. Log Out's is Escape, which
    /// the interface keeps for itself.
    fn key(self, keys: Option<&crate::ui::game::KeyBindingsView>) -> Option<String> {
        let bound = self.key_action().and_then(|a| bound_key(keys, a));
        match self {
            Self::LogOut => bound.or_else(|| Some(ESCAPE_KEY_NAME.to_owned())),
            _ => bound,
        }
    }

    /// The icon left of the entry's name: the menu bar's own where one fits, else a gold icon.
    fn icon(self) -> &'static str {
        match self {
            Self::Open(WindowId::Character) => "menu.character",
            Self::Open(WindowId::Inventory) => "menu.inventory",
            Self::Open(WindowId::RynthAi) => "icon.rynth",
            Self::Open(WindowId::DreamWeave) => "icon.globe",
            Self::Open(WindowId::Map) => "menu.map",
            Self::Open(WindowId::House) => "icon.house",
            Self::Open(WindowId::Admin) => "icon.crown",
            Self::Open(WindowId::Layout) => "icon.layout",
            Self::Open(WindowId::BugReport) => "icon.beetle",
            // Settings.
            Self::Open(_) => "menu.settings",
            Self::LogOut => "menu.logout",
            Self::Quit => "icon.power",
        }
    }

    /// Whether the world's era has what this opens.
    fn offered(self, windows: &Windows) -> bool {
        match self {
            Self::Open(id) => windows.offers(id),
            Self::LogOut | Self::Quit => true,
        }
    }
}

/// The game's action that shows or hides `id`, for the key a menu tooltip names.
#[must_use]
pub fn window_key_action(id: WindowId) -> Option<u32> {
    Some(match id {
        WindowId::Character => 0x1000_0005,
        WindowId::Inventory => 0x1000_0019,
        WindowId::Actions => 0x1000_0011,
        WindowId::Social => 0x1000_000D,
        WindowId::Allegiance => 0x1000_000E,
        WindowId::Map => ACTION_MAP,
        WindowId::Options => 0x1000_001A,
        WindowId::Journal => 0x1000_0128,
        WindowId::House => 0x1000_0018,
        WindowId::Admin => pyreal_client_contract::actions::pyreal::TOGGLE_ADMIN_WINDOW.0,
        WindowId::BugReport => pyreal_client_contract::actions::pyreal::TOGGLE_BUG_REPORT.0,
        WindowId::RynthAi => pyreal_client_contract::actions::pyreal::TOGGLE_RYNTHSUITE.0,
        WindowId::DreamWeave => pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE.0,
        _ => return None,
    })
}

/// What clicking a link in a chat line does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// Begins a tell to this name.
    Name(String),
    /// Asks to open this web address in the browser.
    Web(String),
    /// Starts a journal page's timer for this many seconds: a quest timer the world gave.
    QuestTimer(u32),
    /// Sets the waypoint to this place, as it was written (`12.3N, 45.6E`).
    Place(String),
}

/// The link put after a line that gives a quest timer.
pub const TRACK_LINK: &str = "Track in Journal";

/// A link in a chat line: its first and last-plus-one character, and what clicking it does.
pub type Link = (usize, usize, LinkTarget);

/// A chat line's text with the game's text tags taken out, and its links in order: the names the
/// tags marked, each beginning a tell, the web addresses in it
/// ([`pyreal_client_contract::chat::links`]), each asking to be opened, and the places written in
/// it, each setting the waypoint. Each link is its first and last-plus-one character in that text,
/// and what clicking it does.
#[must_use]
pub fn chat_links(raw: &str) -> (String, Vec<Link>) {
    let (text, mut links) = if raw.contains('<') {
        let tagged = pyreal_text::tag::parse(raw);
        let chars: Vec<char> = tagged.text.chars().collect();
        let names: Vec<Link> = tagged
            .spans
            .iter()
            .filter(|s| s.end > s.start && s.end <= chars.len())
            .map(|s| {
                let shown: String = chars[s.start..s.end].iter().collect();
                let name = s.tag.payload().map_or_else(|| shown.clone(), str::to_owned);
                (s.start, s.end, LinkTarget::Name(name))
            })
            .collect();
        (tagged.text, names)
    } else {
        (raw.to_owned(), Vec::new())
    };
    if text.contains("://") {
        let chars: Vec<char> = text.chars().collect();
        for (s, e) in pyreal_client_contract::chat::links::find_chars(&text) {
            // A name keeps its own run.
            if links.iter().any(|(ns, ne, _)| *ns < e && s < *ne) {
                continue;
            }
            links.push((s, e, LinkTarget::Web(chars[s..e].iter().collect())));
        }
        links.sort_by_key(|(s, _, _)| *s);
    }
    // A place written in the line, as the game writes one, sets the waypoint there.
    if text.bytes().any(|b| b.is_ascii_digit()) {
        let chars: Vec<char> = text.chars().collect();
        for (span, _) in pyreal_client_model::cmd::waypoint::find_places(&text) {
            if links
                .iter()
                .any(|(s, e, _)| *s < span.end && span.start < *e)
            {
                continue;
            }
            let written = chars[span.clone()].iter().collect();
            links.push((span.start, span.end, LinkTarget::Place(written)));
        }
        links.sort_by_key(|(s, _, _)| *s);
    }
    // A quest timer the world gave can be followed in the journal.
    let mut text = text;
    if let Some(seconds) = pyreal_presentation::journal::heard_quest_seconds(&text) {
        let s = text.chars().count() + 1;
        text.push(' ');
        text.push_str(TRACK_LINK);
        links.push((
            s,
            s + TRACK_LINK.chars().count(),
            LinkTarget::QuestTimer(seconds),
        ));
    }
    (text, links)
}

/// The pixels of a radar blip of the game's shape `shape`, around its centre; a plain dot for a
/// shape the game does not number.
fn blip_pixels(shape: u8) -> Vec<(i32, i32)> {
    use pyreal_ui_logic::radar::BlipShape as S;
    let shape = match shape {
        1 => S::Circle,
        2 => S::AllegianceMember,
        3 => S::Threat,
        4 => S::Default,
        5 => S::FellowshipLeader,
        6 => S::Fellowship,
        7 => S::ThreatAllegiance,
        8 => S::Staff,
        _ => return vec![(0, 0), (1, 0), (0, 1), (1, 1)],
    };
    shape.pixels()
}

/// Queue a floating notice, unless the same words are showing already: a use repeated quickly
/// says its line once.
fn push_notice(notices: &mut Vec<(String, f64)>, text: &str, at: f64) {
    if !notices.iter().any(|(t, _)| t == text) {
        notices.push((text.to_owned(), at));
    }
}

/// A fellowship row's background of the interface's own art over `row`: the cap and band at the
/// row's height, fading out over the right third of the row.
fn party_row(p: &mut Painter<'_>, row: Rect) {
    let (Some(left), Some(_)) = (
        p.art.piece("party.left", 1.0),
        p.art.piece("party.mid", 1.0),
    ) else {
        return;
    };
    let k = row.h / left.h.max(1.0);
    let (Some(left), Some(mid)) = (p.art.piece("party.left", k), p.art.piece("party.mid", k))
    else {
        return;
    };
    let lw = (left.w * k).min(row.w);
    p.sprite(
        &left.sub(0.0, 0.0, lw / k, left.h),
        Rect::new(row.x, row.y, lw, row.h),
        WHITE,
    );
    // The band runs on; its last third fades out in steps.
    let rest = Rect::new(row.x + lw, row.y, row.w - lw, row.h);
    let fade_from = row.x + row.w * 0.65;
    const STEPS: u8 = 12;
    let solid = Rect::new(rest.x, rest.y, (fade_from - rest.x).max(0.0), rest.h);
    p.tiled(&mid, solid, k, WHITE);
    let span = row.right() - fade_from.max(rest.x);
    let step = span / f32::from(STEPS);
    for i in 0..STEPS {
        let t = (f32::from(i) + 0.5) / f32::from(STEPS);
        let a = 1.0 - t * t * (3.0 - 2.0 * t);
        let x = fade_from.max(rest.x) + step * f32::from(i);
        // Each step shows the band where it would be, so the texture runs on unbroken.
        let offset = (x - rest.x) % (mid.w * k);
        let part = mid.sub(offset / k, 0.0, (step / k).min(mid.w - offset / k), mid.h);
        p.sprite(
            &part,
            Rect::new(x, row.y, part.w * k, row.h),
            crate::draw::with_alpha(WHITE, a),
        );
    }
}

/// A cooldown drawn in code over `r`: the part still to recharge darkened, a wipe going round
/// clockwise from twelve o'clock as `done` goes from 0 to 1, laid down a row at a time.
fn sweep(p: &mut Painter<'_>, r: Rect, done: f32) {
    if done >= 1.0 {
        return;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let swept = done * std::f32::consts::TAU;
    let rows = r.h.ceil().max(1.0);
    let step = r.h / rows;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (n_rows, n_cols) = (rows as u32, r.w.ceil().max(1.0) as u32);
    let col_w = r.w / n_cols as f32;
    for j in 0..n_rows {
        let y = r.y + step * j as f32;
        let dy = y + step / 2.0 - cy;
        let mut run: Option<f32> = None;
        for i in 0..=n_cols {
            let x = r.x + col_w * i as f32;
            let dark = i < n_cols && {
                let dx = x + col_w / 2.0 - cx;
                // Clockwise from straight up, 0 to a full turn.
                let a =
                    pyreal_primitives::num::math::atan2f(dx, -dy).rem_euclid(std::f32::consts::TAU);
                a >= swept
            };
            match (dark, run) {
                (true, None) => run = Some(x),
                (false, Some(start)) => {
                    p.fill(Rect::new(start, y, x - start, step), 0xA000_0000);
                    run = None;
                }
                _ => {}
            }
        }
    }
    // The wipe's leading edge, a thin bright line from the centre to the rim.
    let (sx, sy) = (
        pyreal_primitives::num::math::sinf(swept),
        -pyreal_primitives::num::math::cosf(swept),
    );
    let reach = r.w.max(r.h) / 2.0;
    let dots = (reach / 1.5).ceil().max(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for t in 0..dots as u32 {
        let d = reach * t as f32 / dots;
        let (px, py) = (cx + sx * d, cy + sy * d);
        if r.contains(px, py) {
            p.fill(Rect::new(px - 0.75, py - 0.75, 1.5, 1.5), 0xC0FF_E8B0);
        }
    }
}

/// The glyph for an AI fellow's mode.
fn mode_glyph(mode: pyreal_client_model::dereth_extensions::FellowMode) -> glyphs::Glyph {
    use pyreal_client_model::dereth_extensions::FellowMode;
    match mode {
        FellowMode::Aggressive => glyphs::SWORD,
        FellowMode::Defensive => glyphs::SHIELD,
        FellowMode::Assist => glyphs::TARGET,
        FellowMode::Heal => glyphs::CROSS,
        FellowMode::Passive => glyphs::DOVE,
    }
}

/// The object of the party list's row `row` named `name`: the player's own first, then the
/// fellow of that name.
#[must_use]
pub fn party_member(
    state: &GameState,
    row: usize,
    name: &str,
) -> Option<pyreal_primitives::ObjectId> {
    if row == 0 {
        return state.player_id;
    }
    state
        .fellowship_view
        .as_ref()?
        .members
        .iter()
        .find(|m| m.name == name)
        .map(|m| m.id)
}

/// The level of the party list's `row` (0 the player), or 0 when it is not known.
fn party_level(state: &GameState, row: usize, name: &str) -> u32 {
    if row == 0 {
        return state.level;
    }
    state
        .fellowship_view
        .as_ref()
        .and_then(|f| f.members.iter().find(|m| m.name == name))
        .map_or(0, |m| m.level)
}

/// The fellowship's member `n` (0 the first, as the party list shows them), when they are within
/// reach to select: the player, or someone the radar shows.
#[must_use]
pub fn fellow_in_reach(state: &GameState, n: usize) -> Option<pyreal_primitives::ObjectId> {
    let id = state.fellowship_view.as_ref()?.members.get(n)?.id;
    (Some(id) == state.player_id || state.blips.iter().any(|b| b.id == id)).then_some(id)
}

/// Whether Escape lets go of the selection: in the world, with something selected, no window
/// open, no use waiting for its target and no power bar building.
#[must_use]
pub fn escape_deselects(state: &GameState, window_open: bool) -> bool {
    state.in_world
        && state.target.is_some()
        && !window_open
        && !state.targeting
        && state.power.is_none()
}

/// Whether Escape asks to log out: in the world, with nothing selected, no window open, no use
/// waiting for its target and no power bar building (Escape lets those go first).
#[must_use]
pub fn escape_logs_out(state: &GameState, window_open: bool) -> bool {
    state.in_world
        && state.target.is_none()
        && !window_open
        && !state.targeting
        && state.power.is_none()
}

/// The EXP bar's figures: this level's experience of its span; at the cap, where nothing more is
/// owed, the total and the game's "Infinity!".
fn exp_line(state: &GameState) -> String {
    match state.xp_next {
        _ if state.xp_capped => format!("EXP {}  ·  Infinity!", grouped(state.total_xp)),
        Some(span) if span > 0 => format!(
            "EXP {}/{}",
            grouped(state.xp_this.unwrap_or(0)),
            grouped(span)
        ),
        _ => format!("EXP {}", grouped(state.total_xp)),
    }
}

#[cfg(test)]
mod tests {
    /// A drag turns the spell bar to a tab only once it has rested there, and leaving starts over.
    #[test]
    fn a_drag_turns_the_spell_bar_to_a_tab_it_rests_on() {
        use super::{tab_hover_turn, TAB_HOVER};
        let mut held = None;
        assert_eq!(tab_hover_turn(&mut held, Some(2), 10.0), None);
        assert_eq!(
            tab_hover_turn(&mut held, Some(2), 10.0 + TAB_HOVER / 2.0),
            None
        );
        assert_eq!(
            tab_hover_turn(&mut held, Some(2), 10.0 + TAB_HOVER),
            Some(2)
        );
        // Another tab starts its own wait.
        assert_eq!(
            tab_hover_turn(&mut held, Some(3), 10.0 + TAB_HOVER * 1.5),
            None
        );
        assert_eq!(
            tab_hover_turn(&mut held, Some(3), 10.0 + TAB_HOVER * 2.0),
            None
        );
        // Off every tab, the wait starts over.
        assert_eq!(tab_hover_turn(&mut held, None, 20.0), None);
        assert_eq!(tab_hover_turn(&mut held, Some(3), 20.1), None);
        assert_eq!(
            tab_hover_turn(&mut held, Some(3), 20.1 + TAB_HOVER),
            Some(3)
        );
    }

    /// A drag settles on the power gauge's sixths within 3 percent of one, and nowhere with Shift.
    #[test]
    fn the_power_aim_settles_on_a_sixth_it_comes_near() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(close(super::snap_power(0.52, false), 0.5));
        assert!(close(super::snap_power(0.69, false), 4.0 / 6.0));
        assert!(close(super::snap_power(0.60, false), 0.60));
        assert!(close(super::snap_power(0.52, true), 0.52));
        assert!(close(super::snap_power(-0.2, false), 0.0));
        assert!(close(super::snap_power(0.985, false), 1.0));
    }

    /// The next character in after character select is not a level gained: no LEVEL UP.
    #[test]
    fn the_next_character_s_level_is_no_level_up() {
        use crate::ui::game::GameState;
        let mut ui = crate::ui::HorizonUi::new(
            std::sync::Arc::new(crate::art::Art::empty()),
            crate::options::HorizonOptions::default(),
        );
        let mut list = crate::draw::DrawList::default();
        let mut input = crate::ui::input::InputFrame::default();
        let mut frame = |ui: &mut crate::ui::HorizonUi, state: &GameState| {
            ui.frame(&mut list, (1920.0, 1080.0), 1.0 / 60.0, state, &mut input);
            input.next_frame();
        };
        let in_world = |name: &str, level| GameState {
            connected: true,
            in_world: true,
            name: name.into(),
            level,
            ..GameState::default()
        };
        let lobby = GameState {
            connected: true,
            ..GameState::default()
        };
        frame(&mut ui, &in_world("Low", 10));
        frame(&mut ui, &lobby);
        frame(&mut ui, &lobby);
        frame(&mut ui, &in_world("High", 80));
        assert!(ui.hud.level_banner_at.is_none());
        frame(&mut ui, &in_world("High", 81));
        assert!(
            ui.hud.level_banner_at.is_some(),
            "a level gained in the world"
        );
    }

    /// Shape 8 is the staff diamond, five pixels across, not the fallback square.
    #[test]
    fn radar_shape_eight_draws_the_staff_diamond() {
        let px = blip_pixels(8);
        assert_eq!(px, pyreal_ui_logic::radar::BlipShape::Staff.pixels());
        assert!(px.contains(&(-2, 0)) && px.contains(&(0, 2)));
    }

    /// At the cap the EXP bar says "Infinity!" where the experience still owed would stand.
    #[test]
    fn the_exp_bar_at_the_cap_says_infinity() {
        let mut state = super::GameState {
            total_xp: 191_226_310_247,
            xp_this: Some(0),
            xp_next: Some(0),
            ..super::GameState::default()
        };
        assert_eq!(super::exp_line(&state), "EXP 191,226,310,247");
        state.xp_capped = true;
        assert_eq!(super::exp_line(&state), "EXP 191,226,310,247  ·  Infinity!");
    }

    #[test]
    fn the_game_s_panel_keys_open_the_window_that_holds_that_panel() {
        use super::{window_for_action, WindowId};
        assert_eq!(window_for_action(0x1000_0018), Some(WindowId::House));
        assert_eq!(window_for_action(0x1000_000C), Some(WindowId::Vitae));
        assert_eq!(window_for_action(0x1000_001F), Some(WindowId::Options));
        assert_eq!(window_for_action(0x1000_012E), Some(WindowId::Journal));
        assert_eq!(
            window_for_action(0x1000_0003),
            None,
            "a panel it does not have"
        );
    }

    #[test]
    fn a_tell_tag_comes_out_of_the_text_and_leaves_the_name_as_a_link() {
        let raw =
            r#"<Tell:IIDString:1342177281:Borin Stonefist>Borin Stonefist<\Tell> says, "Hail!""#;
        let (text, links) = super::chat_links(raw);
        assert_eq!(text, "Borin Stonefist says, \"Hail!\"");
        assert_eq!(
            links,
            vec![(0, 15, LinkTarget::Name("Borin Stonefist".to_owned()))]
        );
    }

    #[test]
    fn a_dereth_network_address_in_a_line_is_a_name_link_whole() {
        let online = r"<Tell:IIDString:1610612741:Bob@coldeve>Bob@coldeve<\Tell> has come online.";
        let (text, links) = super::chat_links(online);
        assert_eq!(text, "Bob@coldeve has come online.");
        assert_eq!(
            links,
            vec![(0, 11, LinkTarget::Name("Bob@coldeve".to_owned()))]
        );
        let room = r#"[Roleplay] <Tell:IIDString:0:Ann@coldeve (Discord)>Ann@coldeve (Discord)<\Tell> says, "evening all""#;
        let (text, links) = super::chat_links(room);
        assert_eq!(
            text,
            "[Roleplay] Ann@coldeve (Discord) says, \"evening all\""
        );
        assert_eq!(
            links,
            vec![(11, 32, LinkTarget::Name("Ann@coldeve (Discord)".to_owned()))]
        );
    }

    #[test]
    fn a_web_address_in_a_line_is_a_link_beside_the_speaker_s_name() {
        let raw = r#"<Tell:IIDString:1342177281:Ana>Ana<\Tell> says, "see https://example.com/a."#;
        let (text, links) = super::chat_links(raw);
        assert_eq!(text, "Ana says, \"see https://example.com/a.");
        assert_eq!(
            links,
            vec![
                (0, 3, LinkTarget::Name("Ana".to_owned())),
                (15, 36, LinkTarget::Web("https://example.com/a".to_owned())),
            ]
        );
        let (_, plain) = super::chat_links("You say, \"file:///c:/x or javascript:go() or x.y\"");
        assert!(plain.is_empty(), "{plain:?}");
    }

    use super::*;

    #[test]
    fn a_key_s_name_is_read_as_its_modifiers_and_the_key() {
        assert_eq!(KeyName::parse("SHIFT+1"), KeyName::held(SHIFT, "1"));
        assert_eq!(
            KeyName::parse("CMD+ALT+="),
            KeyName::held(CTRL | CMD | ALT, "=")
        );
        assert_eq!(KeyName::parse("CTRL+TAB"), KeyName::held(CTRL, "TAB"));
        assert_eq!(
            KeyName::parse("Alt / Shift / 1"),
            KeyName::held(ALT | SHIFT, "1")
        );
        assert_eq!(KeyName::parse("CMD++"), KeyName::held(CTRL | CMD, "+"));
        assert_eq!(KeyName::parse("F5"), KeyName::held(0, "F5"));
    }

    #[test]
    fn the_spell_bar_s_row_keys_cast_rows_two_to_five() {
        use pyreal_client_contract::actions::pyreal::USE_SPELL_SLOT_13;
        assert_eq!(spell_row_slot(USE_SPELL_SLOT_13.0), Some((1, 0)));
        assert_eq!(spell_row_slot(USE_SPELL_SLOT_13.0 + 47), Some((4, 11)));
        assert_eq!(spell_row_slot(USE_SPELL_SLOT_13.0 + 48), None);
        assert_eq!(spell_last_top(30, 2), 1);
        assert_eq!(spell_last_top(5, 3), 0);
    }

    #[test]
    fn a_vital_s_number_from_a_thousand_is_cut_to_a_tenth_of_its_unit() {
        assert_eq!(short_number(999), "999");
        assert_eq!(short_number(1000), "1.0k");
        assert_eq!(short_number(1299), "1.2k");
        assert_eq!(short_number(123_456), "123.4k");
        assert_eq!(short_number(999_999), "999.9k");
        assert_eq!(short_number(2_399_999), "2.3M");
        assert_eq!(short_number(1_299_999_999), "1.2B");
    }

    #[test]
    fn numbers_are_grouped_in_threes() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn a_time_left_is_seconds_then_minutes_then_hours() {
        assert_eq!(time_left(27.2), "28");
        assert_eq!(time_left(59.0), "59");
        assert_eq!(time_left(61.0), "2m");
        assert_eq!(time_left(3600.0), "60m");
        assert_eq!(time_left(3601.0), "2h");
    }

    #[test]
    fn a_cooldown_reads_its_time_rounded_up_and_never_less_than_one() {
        assert_eq!(cooldown_label(12.0), "12");
        assert_eq!(cooldown_label(11.2), "12");
        assert_eq!(cooldown_label(0.4), "1");
        assert_eq!(
            cooldown_label(0.0),
            "1",
            "run out by this clock, not yet ended by the game"
        );
        assert_eq!(cooldown_label(59.5), "1m");
        assert_eq!(cooldown_label(61.0), "2m");
    }

    #[test]
    fn a_notice_already_showing_is_not_queued_again_but_a_different_one_is() {
        let mut notices = Vec::new();
        super::push_notice(&mut notices, "Using Corpse of a Drudge", 1.0);
        super::push_notice(&mut notices, "Using Corpse of a Drudge", 1.2);
        super::push_notice(&mut notices, "You cannot do that", 1.3);
        let shown: Vec<&str> = notices.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(shown, ["Using Corpse of a Drudge", "You cannot do that"]);
    }

    #[test]
    fn a_quest_timer_line_ends_in_a_link_that_tracks_it() {
        let (text, links) = super::chat_links("You may complete this quest again in 19h 40m.");
        assert_eq!(
            text,
            "You may complete this quest again in 19h 40m. Track in Journal"
        );
        assert_eq!(
            links,
            vec![(46, 62, super::LinkTarget::QuestTimer(19 * 3_600 + 40 * 60))]
        );
    }
}
