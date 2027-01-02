//! The Horizon interface's own settings: the interface scale, the camera's movement scheme and
//! pointer directions, whether bodies are drawn between their animations' keyframes and between
//! their physics ticks, and the log's tabs and windows ([`crate::chat_tabs`]). They are kept in a
//! small file of their own (`horizon.txt`) beside the preferences, and System Configuration
//! changes them live.
//!
//! [`HorizonOptions`] also carries what a test or a scripted run starts the interface with: the first
//! screen, windows to open, an automatic log-in and steps to take once in the world.

/// The settings file's name, beside the preferences.
pub const FILE_NAME: &str = "horizon.txt";

/// One scripted step, taken once in the world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptStep {
    /// A line typed into the log window and sent.
    Say(String),
    /// An action fired, as a key bound to it would.
    Action(u32),
    /// The nearest object on the radar with this name selected, as a click on it would.
    Select(String),
}

/// The first screen to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartScreen {
    /// Character select.
    #[default]
    Lobby,
    Game,
}

/// The interface's settings, and how a run starts it.
#[derive(Debug, Clone, PartialEq)]
pub struct HorizonOptions {
    /// The interface scale the player chose, 0.5 to 3; `None` until they choose one, which draws
    /// the interface at the largest scale the window offers up to 200% ([`crate::scale`]). A
    /// choice the window does not offer is kept, and drawn at once the window offers it.
    pub scale: Option<f32>,
    /// The mouse pointer's size the player chose, one of [`CURSOR_SIZES`]: a multiple of the size
    /// the interface scale or the display's own scaling gives it, whichever is larger.
    pub cursor_size: f32,
    pub screen: StartScreen,
    pub open: Vec<String>,
    pub auto_login: bool,
    /// Skip capture delays when the host covers the entry screens.
    pub immediate_entry: bool,
    /// The character to log in automatically.
    pub start_character: Option<String>,
    /// Log in only the character named, never the first in its place: a Play Several client's.
    pub only_named: bool,
    /// The character to make and log in automatically, when the account has none of that name.
    pub create_character: Option<String>,
    /// The scripted steps to take once in the world, in order.
    pub script: Vec<ScriptStep>,
    /// The camera's movement scheme, pointer directions, speeds and limits.
    pub orbit: pyreal_client_runtime::orbit::OrbitSettings,
    /// The pad: whether gamepad mode is on, its sticks' dead zone and how fast it turns the camera.
    pub pad: crate::pad::PadSettings,
    /// The minimap turns with the character, rather than standing north up.
    pub minimap_rotates: bool,
    /// Resting the pointer on an item asks the game to assess it.
    pub assess_on_hover: bool,
    /// Items that reach the packs, and an opened corpse's contents, are assessed one by one.
    pub assess_looted: bool,
    /// A record of the character and what it carries is written at each log in and log out.
    pub character_backup: bool,
    /// A lost connection is signed in to again, back to the character.
    pub reconnect: bool,
    /// Preview builds are offered as updates, as well as full releases.
    pub preview_updates: bool,
    /// A spell bar slot dims when its spell lacks a component or its target is out of range.
    pub spell_dimming: bool,
    /// The ammunition slot shows over the stance button in the missile stance.
    pub combat_ammo: bool,
    /// Nothing is dragged onto, off or along the spell bars and the shortcut bar.
    pub bars_locked: bool,
    /// Dual wield attacks swing only the main hand.
    pub dual_wield_main_hand: bool,
    /// The Experience Tracker shows on the HUD, and the rows hidden from it, by key, comma
    /// separated.
    pub experience_tracker: bool,
    pub experience_tracker_hidden: String,
    /// A notice comes for every quest timer that is ready, not only pinned ones.
    pub quest_notices_all: bool,
    /// Item details show what is worn in the same place without Shift held.
    pub compare_worn: bool,
    /// A skill's tooltip shows how attributes make its base.
    pub skill_formulas: bool,
    /// Item details color a modifier, a spell or an effect by how rare its roll is.
    pub rarity_colours: bool,
    /// The Character window's Sets tab and the sets on the shortcut bar are shown.
    pub equipment_sets: bool,
    /// The windows, pages and chat readings only one server has, such as DreamWeave's, are shown.
    pub server_interfaces: bool,
    /// The Show switch of each other custom server's window.
    pub server_windows: crate::ui::panels::servers::Switches,
    /// The chat tells of a notable place joining the map.
    pub announce_places: bool,
    /// The Vendor window shows the vendor's terms beside its tabs.
    pub vendor_terms: bool,
    /// The selected monster's bar and the Journal's Spawns tab say what gets through to it.
    pub monster_weaknesses: bool,
    /// A selected corpse's name has an icon that says whether it was opened and what is left.
    pub corpse_loot: bool,
    /// A learned spell opens the Spellbook with it chosen.
    pub learned_spell_opens: bool,
    /// A vendor's Shop window opens the Inventory window too.
    pub shop_opens_inventory: bool,
    /// Item Counts shows on the HUD.
    pub item_counts: bool,
    /// New loot goes into the packs its rules name.
    pub sort_loot: bool,
    /// How long before its end an effect shows on the HUD with a notice; or never.
    pub effects_ending: crate::ui::hud::effects_ending::EndingSoon,
    /// Which damage and healing numbers rise over bodies in the world.
    pub combat_numbers: crate::ui::combat_numbers::Switches,
    /// How low health falls before the screen's edges redden and the health bar glows.
    pub low_health: crate::ui::low_health::LowHealthAt,
    /// The Journal opens at its Deaths tab on a death.
    pub death_recap_opens: bool,
    /// RynthSuite's automation and its windows are on; a new player starts with it on.
    pub rynthsuite: bool,
    /// The inventory's broom sorts by RynthSort's rules in place of tidying the open pack.
    pub rynthsort_bags: bool,
    /// How many rows the spell bar shows ([`crate::ui::hud::SPELL_ROWS`]).
    pub spell_rows: usize,
    /// How many rows the shortcut bar shows ([`crate::ui::hud::ACTION_ROWS`]).
    pub action_rows: usize,
    /// What the vitals' bars read.
    pub status_style: crate::ui::hud::StatusStyle,
    /// How large the party list draws its members.
    pub party_size: crate::ui::hud::party::PartySize,
    /// Which selections are marked in the world.
    pub selection_highlight: crate::ring::SelectionHighlight,
    /// Where the way to a waypoint is shown.
    pub waypoint_style: crate::ui::waypoint::WaypointStyle,
    /// The light that stands at the waypoint outdoors.
    pub waypoint_beacon: crate::ui::waypoint::BeaconStyle,
    /// Whether distances are told in metres or in feet.
    pub distance_units: crate::ui::waypoint::Units,
    /// Whether a route's points are marked on the ground, and how far from the character.
    pub nav_marks: crate::nav_marks::Settings,
    /// RynthSuite's Theme and the player's own colours.
    pub rynth_colours: crate::rynth_colours::Settings,
    /// RynthSuite's views of the land a character can't cross.
    pub land_view: crate::land_view::Settings,
    /// RynthVision's ring, light, markers and gains.
    pub vision: crate::rynth_vision::Settings,
    /// The radar's rings, markers and land.
    pub awareness: crate::ui::awareness::Settings,
    /// How the chat input line works: Modern or the original game's Classic.
    pub chat_style: crate::ui::chat::ChatStyle,
    /// The interface's colours.
    pub colour_scheme: crate::ui::scheme::ColourScheme,
    /// Whether windows can be popped out of the game's window, where the host offers it.
    pub allow_popouts: bool,
    /// Each character's windows open where it left them, and the ones it left open open again.
    pub remember_windows: bool,
    /// The Journal's Spawns tab notes where each monster is seen (RynthSuite's Track Monster
    /// Locations).
    pub track_monster_places: bool,
    /// The keys the interface plays with; `None` until a new player has been asked.
    pub key_layout: Option<KeyLayout>,
    /// The camera keys turn and tilt the camera the opposite ways.
    pub inverted_camera_keys: bool,
    /// Read from a Classic player's file of before version 3 with [`Self::inverted_camera_keys`]
    /// on, which then gave the original game's directions; off gives them now. Not written.
    pub earlier_classic_inversion: bool,
    /// The log's tabs, the windows that hold them and the windows' places and opacities.
    pub chat: crate::chat_tabs::ChatTabs,
    /// How the log reads: its text size, timestamps, highlights and file.
    pub chat_look: crate::chat_settings::ChatSettings,
    /// The chat rules, in the order they run.
    pub chat_rules: crate::chat_rules::ChatRules,
    /// The channels the player left with `/leave`, whose lines are hidden; the client still
    /// hears them.
    pub chat_left: std::collections::BTreeSet<crate::ui::channels::Channel>,
}

impl Default for HorizonOptions {
    /// With the keyboard and mouse the movement keys move along the character's facing; in
    /// gamepad mode the left stick moves where the camera looks (the pad's own setting).
    fn default() -> Self {
        Self {
            scale: None,
            cursor_size: 1.0,
            screen: StartScreen::default(),
            open: Vec::new(),
            auto_login: false,
            immediate_entry: false,
            start_character: None,
            only_named: false,
            create_character: None,
            script: Vec::new(),
            orbit: pyreal_client_runtime::orbit::OrbitSettings {
                movement: pyreal_client_runtime::orbit::MovementMode::Character,
                ..pyreal_client_runtime::orbit::OrbitSettings::default()
            },
            pad: crate::pad::PadSettings::default(),
            minimap_rotates: false,
            assess_on_hover: true,
            assess_looted: true,
            character_backup: true,
            reconnect: true,
            preview_updates: false,
            spell_dimming: true,
            combat_ammo: true,
            bars_locked: false,
            dual_wield_main_hand: false,
            experience_tracker: false,
            experience_tracker_hidden: String::new(),
            quest_notices_all: false,
            compare_worn: false,
            skill_formulas: false,
            rarity_colours: true,
            equipment_sets: true,
            server_interfaces: true,
            server_windows: crate::ui::panels::servers::Switches::default(),
            announce_places: true,
            vendor_terms: true,
            monster_weaknesses: true,
            corpse_loot: true,
            learned_spell_opens: true,
            shop_opens_inventory: true,
            item_counts: false,
            sort_loot: false,
            effects_ending: crate::ui::hud::effects_ending::EndingSoon::OneMinute,
            combat_numbers: crate::ui::combat_numbers::Switches::default(),
            low_health: crate::ui::low_health::LowHealthAt::default(),
            death_recap_opens: false,
            rynthsuite: true,
            rynthsort_bags: false,
            spell_rows: 1,
            action_rows: 1,
            status_style: crate::ui::hud::StatusStyle::default(),
            party_size: crate::ui::hud::party::PartySize::default(),
            selection_highlight: crate::ring::SelectionHighlight::default(),
            waypoint_style: crate::ui::waypoint::WaypointStyle::default(),
            waypoint_beacon: crate::ui::waypoint::BeaconStyle::default(),
            distance_units: crate::ui::waypoint::Units::default(),
            nav_marks: crate::nav_marks::Settings::default(),
            rynth_colours: crate::rynth_colours::Settings::default(),
            land_view: crate::land_view::Settings::default(),
            vision: crate::rynth_vision::Settings::default(),
            awareness: crate::ui::awareness::Settings::default(),
            chat_style: crate::ui::chat::ChatStyle::default(),
            colour_scheme: crate::ui::scheme::ColourScheme::default(),
            allow_popouts: popouts_default(cfg!(windows)),
            remember_windows: true,
            track_monster_places: true,
            key_layout: Some(KeyLayout::Modern),
            inverted_camera_keys: false,
            earlier_classic_inversion: false,
            chat: crate::chat_tabs::ChatTabs::default(),
            chat_look: crate::chat_settings::ChatSettings::default(),
            chat_rules: crate::chat_rules::ChatRules::default(),
            chat_left: std::collections::BTreeSet::new(),
        }
    }
}

impl HorizonOptions {
    /// Whether a new player is still to be asked for a key layout: not in a scripted or
    /// captured run, which plays with Modern.
    #[must_use]
    pub fn asks_key_layout(&self) -> bool {
        self.key_layout.is_none() && self.script.is_empty() && !self.immediate_entry
    }

    /// The layout the keys follow: the one chosen, the default while a new player is still to be
    /// asked, and Modern in a scripted or captured run.
    #[must_use]
    pub fn key_layout_in_effect(&self) -> KeyLayout {
        match self.key_layout {
            Some(layout) => layout,
            None if self.asks_key_layout() => KeyLayout::default(),
            None => KeyLayout::Modern,
        }
    }

    /// The camera's settings in effect: the pad's movement scheme in gamepad mode, the
    /// keyboard's otherwise.
    #[must_use]
    pub fn orbit_in_effect(&self) -> pyreal_client_runtime::orbit::OrbitSettings {
        let mut o = self.orbit;
        if self.pad.enabled {
            o.movement = self.pad.movement;
        }
        o
    }
}

/// The keys the interface plays with: Pyreal's own, or the original game's. A new player starts
/// with Classic; a player whose settings were kept before the layouts came has Modern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyLayout {
    Modern,
    #[default]
    Classic,
}

impl KeyLayout {
    /// Every layout, in the order Settings lists them.
    pub const ALL: [Self; 2] = [Self::Modern, Self::Classic];

    /// The settings file's word for a layout not yet chosen.
    pub const ASK: &'static str = "ask";

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::Classic => "Classic",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Modern => "modern",
            Self::Classic => "classic",
        }
    }

    /// The movement a new player who answers with it is given.
    #[must_use]
    pub const fn movement(self) -> pyreal_client_runtime::orbit::MovementMode {
        use pyreal_client_runtime::orbit::MovementMode;
        match self {
            Self::Modern => MovementMode::Character,
            Self::Classic => MovementMode::Classic,
        }
    }

    /// The layout a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }
}

/// A place as the settings file writes it, `x,y`.
#[must_use]
pub fn parse_point(value: &str) -> Option<(f32, f32)> {
    let (x, y) = value.split_once(',')?;
    let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

impl HorizonOptions {
    /// The settings a settings file holds; a line it cannot read is left out, and its setting
    /// keeps its default.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut o = Self::default();
        // A file from before tabs had an order of their own names only the game's five.
        let mut ordered = false;
        let mut version = 0;
        // A file from before the layouts were offered is an existing player's: Modern.
        let mut layout_named = false;
        let mut distance_named = false;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            // A chat rule's text keeps its spaces.
            if key.trim().starts_with("chat-rule-") {
                o.chat_rules
                    .set(key.trim(), value.trim_end_matches(['\r', '\n']));
                continue;
            }
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                VERSION_KEY => version = value.parse().unwrap_or(0),
                "scale" => o.scale = parse_scale(value),
                CURSOR_SIZE_KEY => o.cursor_size = parse_cursor_size(value),
                "movement" => {
                    if let Some(m) = parse_movement(value) {
                        o.orbit.movement = m;
                    }
                }
                CAMERA_DISTANCE_KEY => {
                    distance_named = true;
                    parse_number(value, &mut o.orbit.distance);
                }
                "reverse-x" => o.orbit.reverse_x = parse_switch(value),
                "reverse-y" => o.orbit.reverse_y = parse_switch(value),
                "sidestep" => o.orbit.sidestep = parse_switch(value),
                "first-person" => o.orbit.first_person = parse_switch(value),
                "gamepad" => o.pad.enabled = parse_switch(value),
                "gamepad-movement" => {
                    if let Some(m) = parse_movement(value) {
                        o.pad.movement = m;
                    }
                }
                "gamepad-dead-zone" => {
                    if let Some(v) = parse_in(value, crate::pad::DEAD_ZONE_RANGE) {
                        o.pad.dead_zone = v;
                    }
                }
                "gamepad-camera-speed" => {
                    if let Some(v) = parse_in(value, crate::pad::CAMERA_SPEED_RANGE) {
                        o.pad.camera_speed = v;
                    }
                }
                "mouse-turn" => parse_number(value, &mut o.orbit.mouse_turn),
                "key-turn" => parse_number(value, &mut o.orbit.key_turn),
                "tilt-min" => parse_number(value, &mut o.orbit.pitch_min),
                "tilt-max" => parse_number(value, &mut o.orbit.pitch_max),
                "camera-height" => parse_number(value, &mut o.orbit.height),
                "camera-recentre" => parse_number(value, &mut o.orbit.recentre),
                "minimap-rotates" => o.minimap_rotates = parse_switch(value),
                "assess-on-hover" => o.assess_on_hover = parse_switch(value),
                "assess-looted" => o.assess_looted = parse_switch(value),
                CHARACTER_BACKUP_KEY => o.character_backup = parse_switch(value),
                RECONNECT_KEY => o.reconnect = parse_switch(value),
                PREVIEW_UPDATES_KEY => o.preview_updates = parse_switch(value),
                "spell-dimming" => o.spell_dimming = parse_switch(value),
                "combat-ammo" => o.combat_ammo = parse_switch(value),
                BARS_LOCKED_KEY | SPELL_BARS_LOCKED_KEY => o.bars_locked = parse_switch(value),
                "dual-wield-main-hand" => o.dual_wield_main_hand = parse_switch(value),
                crate::ui::panels::xp_tracker::ON_KEY => o.experience_tracker = parse_switch(value),
                crate::ui::panels::xp_tracker::HIDDEN_KEY => {
                    o.experience_tracker_hidden = value.trim().to_owned();
                }
                crate::ui::panels::tracker::NOTICES_ALL_KEY => {
                    o.quest_notices_all = parse_switch(value);
                }
                "compare-worn" => o.compare_worn = parse_switch(value),
                SKILL_FORMULAS_KEY => o.skill_formulas = parse_switch(value),
                RARITY_COLOURS_KEY => o.rarity_colours = parse_switch(value),
                EQUIPMENT_SETS_KEY => o.equipment_sets = parse_switch(value),
                SERVER_INTERFACES_KEY => o.server_interfaces = parse_switch(value),
                ANNOUNCE_PLACES_KEY => o.announce_places = parse_switch(value),
                VENDOR_TERMS_KEY => o.vendor_terms = parse_switch(value),
                MONSTER_WEAKNESSES_KEY => o.monster_weaknesses = parse_switch(value),
                CORPSE_LOOT_KEY => o.corpse_loot = parse_switch(value),
                LEARNED_SPELL_OPENS_KEY => o.learned_spell_opens = parse_switch(value),
                SHOP_OPENS_INVENTORY_KEY => o.shop_opens_inventory = parse_switch(value),
                "item-counts" => o.item_counts = parse_switch(value),
                "sort-loot" => o.sort_loot = parse_switch(value),
                "effects-ending" => {
                    if let Some(s) = crate::ui::hud::effects_ending::EndingSoon::from_word(value) {
                        o.effects_ending = s;
                    }
                }
                key if o.combat_numbers.set(key, value) => {}
                key if o.awareness.set(key, value) => {}
                key if o.server_windows.set(key, value) => {}
                key if o.nav_marks.set(key, value) => {}
                key if o.rynth_colours.set(key, value) => {}
                key if o.land_view.set(key, value) => {}
                key if o.vision.set(key, value) => {}
                "low-health" => {
                    if let Some(at) = crate::ui::low_health::LowHealthAt::from_word(value) {
                        o.low_health = at;
                    }
                }
                crate::ui::death_recap::OPENS_KEY => o.death_recap_opens = parse_switch(value),
                // The Automations switch's key, before it became Enable RynthSuite.
                RYNTHSUITE_KEY | "automation-menu" => o.rynthsuite = parse_switch(value),
                RYNTHSORT_BAGS_KEY => o.rynthsort_bags = parse_switch(value),
                "spell-rows" => {
                    if let Some(n) = parse_rows(value) {
                        o.spell_rows = n;
                    }
                }
                "action-rows" => {
                    if let Some(n) = parse_action_rows(value) {
                        o.action_rows = n;
                    }
                }
                "status-bar-style" => {
                    if let Some(s) = crate::ui::hud::StatusStyle::from_word(value) {
                        o.status_style = s;
                    }
                }
                crate::ring::HIGHLIGHT_KEY => {
                    if let Some(s) = crate::ring::SelectionHighlight::from_word(value) {
                        o.selection_highlight = s;
                    }
                }
                "party-list-size" => {
                    if let Some(s) = crate::ui::hud::party::PartySize::from_word(value) {
                        o.party_size = s;
                    }
                }
                "waypoints" => {
                    if let Some(s) = crate::ui::waypoint::WaypointStyle::from_word(value) {
                        o.waypoint_style = s;
                    }
                }
                WAYPOINT_BEACON_KEY => {
                    if let Some(s) = crate::ui::waypoint::BeaconStyle::from_word(value) {
                        o.waypoint_beacon = s;
                    }
                }
                crate::ui::waypoint::UNITS_KEY => {
                    if let Some(u) = crate::ui::waypoint::Units::from_word(value) {
                        o.distance_units = u;
                    }
                }
                "chat-input" => {
                    if let Some(s) = crate::ui::chat::ChatStyle::from_word(value) {
                        o.chat_style = s;
                    }
                }
                "colour-scheme" => {
                    if let Some(s) = crate::ui::scheme::ColourScheme::from_word(value) {
                        o.colour_scheme = s;
                    }
                }
                POPOUTS_KEY => o.allow_popouts = parse_switch(value),
                REMEMBER_WINDOWS_KEY => o.remember_windows = parse_switch(value),
                TRACK_MONSTERS_KEY => o.track_monster_places = parse_switch(value),
                "key-layout" => {
                    layout_named = true;
                    o.key_layout = if value == KeyLayout::ASK {
                        None
                    } else {
                        KeyLayout::from_word(value).or(Some(KeyLayout::Modern))
                    };
                }
                INVERTED_CAMERA_KEYS => o.inverted_camera_keys = parse_switch(value),
                "chat-left" => o.chat_left = crate::ui::channels::parse(value),
                // Bodies are always drawn smoothly: an older file's switches are read as nothing.
                "smooth-animation" | "smooth-movement" => {}
                // The Spawns tab is always kept.
                "monsters-journal" => {}
                // The chat no longer flashes the taskbar or bounces the Dock icon.
                "chat-alert-window" => {}
                other => {
                    ordered |= other == "chat-tab-order";
                    if !o.chat_look.set(other, value) && !o.chat_rules.set(other, value) {
                        o.chat.set(other, value);
                    }
                }
            }
        }
        if version < 2 {
            o.take_new_defaults();
        }
        if !layout_named {
            o.key_layout = Some(KeyLayout::Modern);
        }
        // Until version 3 Classic's camera keys had the original game's directions only inverted.
        o.earlier_classic_inversion =
            version < 3 && o.key_layout == Some(KeyLayout::Classic) && o.inverted_camera_keys;
        if !distance_named {
            o.orbit = with_own_camera(o.orbit);
        }
        o.orbit = o.orbit.held_to_ranges();
        if !ordered {
            o.chat.tabs.retain(|t| (1..=5).contains(&t.id));
            o.chat.tabs.sort_by_key(|t| t.id);
        }
        o.chat.fix();
        o
    }

    /// The settings file's text.
    #[must_use]
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut text = format!(
            "scale={}
cursor-size={}
movement={}
{CAMERA_DISTANCE_KEY}={}
reverse-x={}
reverse-y={}
sidestep={}
first-person={}
gamepad={}
gamepad-movement={}
gamepad-dead-zone={}
gamepad-camera-speed={}
mouse-turn={}
key-turn={}
tilt-min={}
tilt-max={}
camera-height={}
camera-recentre={}
minimap-rotates={}
assess-on-hover={}
assess-looted={}
{CHARACTER_BACKUP_KEY}={}
{RECONNECT_KEY}={}
{PREVIEW_UPDATES_KEY}={}
spell-dimming={}
combat-ammo={}
{BARS_LOCKED_KEY}={}
dual-wield-main-hand={}
experience-tracker={}
experience-tracker-hidden={}
quest-notices-all={}
compare-worn={}
{SKILL_FORMULAS_KEY}={}
{RARITY_COLOURS_KEY}={}
{EQUIPMENT_SETS_KEY}={}
{SERVER_INTERFACES_KEY}={}
{ANNOUNCE_PLACES_KEY}={}
{VENDOR_TERMS_KEY}={}
{MONSTER_WEAKNESSES_KEY}={}
{CORPSE_LOOT_KEY}={}
{LEARNED_SPELL_OPENS_KEY}={}
{SHOP_OPENS_INVENTORY_KEY}={}
item-counts={}
sort-loot={}
effects-ending={}
low-health={}
death-recap-opens={}
rynthsuite={}
{RYNTHSORT_BAGS_KEY}={}
spell-rows={}
action-rows={}
status-bar-style={}
party-list-size={}
{}={}
waypoints={}
{WAYPOINT_BEACON_KEY}={}
chat-input={}
colour-scheme={}
{POPOUTS_KEY}={}
{REMEMBER_WINDOWS_KEY}={}
key-layout={}
{INVERTED_CAMERA_KEYS}={}
",
            scale_word(self.scale),
            scale_word(Some(self.cursor_size)),
            movement_word(self.orbit.movement),
            self.orbit.distance,
            self.orbit.reverse_x,
            self.orbit.reverse_y,
            self.orbit.sidestep,
            self.orbit.first_person,
            self.pad.enabled,
            movement_word(self.pad.movement),
            self.pad.dead_zone,
            self.pad.camera_speed,
            self.orbit.mouse_turn,
            self.orbit.key_turn,
            self.orbit.pitch_min,
            self.orbit.pitch_max,
            self.orbit.height,
            self.orbit.recentre,
            self.minimap_rotates,
            self.assess_on_hover,
            self.assess_looted,
            self.character_backup,
            self.reconnect,
            self.preview_updates,
            self.spell_dimming,
            self.combat_ammo,
            self.bars_locked,
            self.dual_wield_main_hand,
            self.experience_tracker,
            self.experience_tracker_hidden,
            self.quest_notices_all,
            self.compare_worn,
            self.skill_formulas,
            self.rarity_colours,
            self.equipment_sets,
            self.server_interfaces,
            self.announce_places,
            self.vendor_terms,
            self.monster_weaknesses,
            self.corpse_loot,
            self.learned_spell_opens,
            self.shop_opens_inventory,
            self.item_counts,
            self.sort_loot,
            self.effects_ending.word(),
            self.low_health.word(),
            self.death_recap_opens,
            self.rynthsuite,
            self.rynthsort_bags,
            self.spell_rows,
            self.action_rows,
            self.status_style.word(),
            self.party_size.word(),
            crate::ring::HIGHLIGHT_KEY,
            self.selection_highlight.word(),
            self.waypoint_style.word(),
            self.waypoint_beacon.word(),
            self.chat_style.word(),
            self.colour_scheme.word(),
            self.allow_popouts,
            self.remember_windows,
            self.key_layout.map_or(KeyLayout::ASK, KeyLayout::word),
            self.inverted_camera_keys,
        );
        text.push_str(&format!(
            "{}={}\n",
            crate::ui::waypoint::UNITS_KEY,
            self.distance_units.word()
        ));
        text.push_str(&self.combat_numbers.to_text());
        text.push_str(&self.awareness.to_text());
        text.push_str(&self.server_windows.to_text());
        text.push_str(&self.nav_marks.to_text());
        text.push_str(&self.rynth_colours.to_text());
        text.push_str(&self.land_view.to_text());
        text.push_str(&self.vision.to_text());
        let _ = writeln!(text, "{VERSION_KEY}={VERSION}");
        for (key, value) in self.chat_look.entries() {
            let _ = writeln!(text, "{key}={value}");
        }
        for (key, value) in self.chat_rules.entries() {
            let _ = writeln!(text, "{key}={value}");
        }
        let _ = writeln!(text, "{TRACK_MONSTERS_KEY}={}", self.track_monster_places);
        let _ = writeln!(
            text,
            "chat-left={}",
            crate::ui::channels::word(&self.chat_left)
        );
        for (key, value) in self.chat.entries() {
            if !value.is_empty() {
                let _ = writeln!(text, "{key}={value}");
            }
        }
        text
    }

    /// The settings in the file at `path`; the defaults when there is none, with the key layout
    /// still to ask a new player.
    #[must_use]
    pub fn load(path: &std::path::Path) -> Self {
        pyreal_client_runtime::platform::files::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_else(|_| Self {
                key_layout: None,
                ..Self::default()
            })
    }

    /// The Interface tab's own settings at their defaults, as the settings file writes them: what
    /// its Defaults button sets.
    #[must_use]
    pub fn interface_defaults() -> Vec<(String, String)> {
        Self::default().interface_settings()
    }

    /// The Interface tab's own settings as the settings file writes them, in its order: what a bug
    /// report names.
    #[must_use]
    pub fn interface_settings(&self) -> Vec<(String, String)> {
        self.to_text()
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(key, _)| {
                INTERFACE_KEYS.contains(key)
                    || crate::ui::combat_numbers::KEYS.contains(key)
                    || crate::ui::awareness::KEYS.contains(key)
                    || crate::ui::panels::servers::is_switch(key)
            })
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    /// The Movement Options at `movement`'s defaults, as the settings file writes them: what their
    /// Defaults button sets.
    #[must_use]
    pub fn movement_defaults(
        movement: pyreal_client_runtime::orbit::MovementMode,
    ) -> Vec<(String, String)> {
        Self::camera_defaults(movement, &MOVEMENT_KEYS)
    }

    /// The settings with these `keys` at `movement`'s defaults, as the settings file writes them.
    #[must_use]
    pub fn camera_defaults(
        movement: pyreal_client_runtime::orbit::MovementMode,
        keys: &[&str],
    ) -> Vec<(String, String)> {
        Self {
            orbit: pyreal_client_runtime::orbit::OrbitSettings::defaults(movement),
            ..Self::default()
        }
        .to_text()
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| keys.contains(key))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
    }

    /// Write the camera's distance alone into the settings file at `path`, the rest of it as it
    /// stands there: a zoom is no reason to write over what another client has saved since.
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn save_distance(&self, path: &std::path::Path) -> std::io::Result<()> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return self.save(path);
        };
        let line = format!("{CAMERA_DISTANCE_KEY}={}", self.orbit.distance);
        let named = |l: &str| {
            l.split_once('=')
                .is_some_and(|(k, _)| k == CAMERA_DISTANCE_KEY)
        };
        let mut lines: Vec<&str> = text.lines().collect();
        match lines.iter().position(|l| named(l)) {
            Some(at) => lines[at] = &line,
            // A file from before the distance was kept.
            None => return self.save(path),
        }
        std::fs::write(path, lines.join("\n") + "\n")
    }

    /// An older file wrote every setting: those still at a default that changed in version 2
    /// take the new one, and the ones a player chose are kept.
    fn take_new_defaults(&mut self) {
        use crate::ui::awareness::{MiniMap, RadarMarkers};
        use crate::ui::waypoint::WaypointStyle;
        let new = Self::default();
        if self.experience_tracker {
            self.experience_tracker = new.experience_tracker;
        }
        if self.item_counts {
            self.item_counts = new.item_counts;
        }
        if self.sort_loot {
            self.sort_loot = new.sort_loot;
        }
        if self.waypoint_style == WaypointStyle::Radar {
            self.waypoint_style = new.waypoint_style;
        }
        if self.awareness.radar_markers == RadarMarkers::Game {
            self.awareness.radar_markers = new.awareness.radar_markers;
        }
        if self.awareness.mini_map == MiniMap::Off {
            self.awareness.mini_map = new.awareness.mini_map;
        }
    }

    /// Write the settings to `path`.
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_text())
    }
}

/// The camera's distance's key.
pub const CAMERA_DISTANCE_KEY: &str = "camera-distance";

/// The settings file's keys the Camera tab shows under Movement Options.
pub const MOVEMENT_KEYS: [&str; 12] = [
    CAMERA_DISTANCE_KEY,
    "reverse-x",
    "reverse-y",
    "sidestep",
    "first-person",
    "mouse-turn",
    "key-turn",
    "tilt-min",
    "tilt-max",
    "camera-height",
    "camera-recentre",
    "minimap-rotates",
];

/// `orbit` from a file written before the camera's distance was kept: at its movement's own
/// distance, and at its tilt limits where they are still the ones every movement had.
fn with_own_camera(
    orbit: pyreal_client_runtime::orbit::OrbitSettings,
) -> pyreal_client_runtime::orbit::OrbitSettings {
    use pyreal_client_runtime::orbit::{OrbitSettings, PITCH_MAX, PITCH_MIN};
    let own = OrbitSettings::defaults(orbit.movement);
    let kept = |now: f32, was: f32, own: f32| if (now - was).abs() < 1e-6 { own } else { now };
    OrbitSettings {
        distance: own.distance,
        pitch_min: kept(orbit.pitch_min, PITCH_MIN, own.pitch_min),
        pitch_max: kept(orbit.pitch_max, PITCH_MAX, own.pitch_max),
        ..orbit
    }
}

/// The settings file's word for Inverted Camera Keys.
pub const INVERTED_CAMERA_KEYS: &str = "inverted-camera-keys";

/// The settings file's version, which says which defaults it was written with.
pub const VERSION_KEY: &str = "settings-version";
pub const VERSION: u32 = 3;

/// The Cursor Size's key.
pub const CURSOR_SIZE_KEY: &str = "cursor-size";

/// The pointer sizes the Cursor Size offers, as multiples of the size the interface and the
/// display give it.
pub const CURSOR_SIZES: [f32; 7] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];

/// The Allow Window Pop-Outs switch's key.
pub const POPOUTS_KEY: &str = "window-pop-outs";

/// Whether Allow Window Pop-Outs starts on: on Windows, off elsewhere.
#[must_use]
pub const fn popouts_default(windows: bool) -> bool {
    windows
}

/// The Remember Open Windows and Positions switch's key.
pub const REMEMBER_WINDOWS_KEY: &str = "remember-windows";

/// The Show Skill Formulas switch's key.
pub const SKILL_FORMULAS_KEY: &str = "skill-formulas";

/// The Color Items by Rarity switch's key.
pub const RARITY_COLOURS_KEY: &str = "rarity-colours";

/// The Equipment Sets switch's key.
pub const EQUIPMENT_SETS_KEY: &str = "equipment-sets";

/// The Show DreamWeave Interface switch's key, from when it was Server-Specific Interfaces.
pub const SERVER_INTERFACES_KEY: &str = "server-interfaces";

/// The keys of the options the Interface tab shows on DreamWeave alone. Each other custom server
/// has its Show switch ([`crate::ui::panels::servers::Switches`]).
pub const SERVER_KEYS: [&str; 6] = [
    SERVER_INTERFACES_KEY,
    crate::ui::awareness::QUEST_MARKERS_KEY,
    crate::ui::awareness::ALL_DEBUFFS_KEY,
    crate::ui::awareness::ACTIVITY_CARD_KEY,
    crate::ui::awareness::EVENT_NOTICES_KEY,
    crate::ui::awareness::EVENT_SOUND_KEY,
];

/// The Waypoint Beacon choice's key.
pub const WAYPOINT_BEACON_KEY: &str = "waypoint-beacon";

/// The Announce Discovered Places switch's key.
pub const ANNOUNCE_PLACES_KEY: &str = "announce-places";

/// The Show Vendor Terms switch's key.
pub const VENDOR_TERMS_KEY: &str = "vendor-terms";

/// The Show Monster Weaknesses switch's key.
pub const MONSTER_WEAKNESSES_KEY: &str = "monster-weaknesses";

/// The Show Corpse Loot switch's key.
pub const CORPSE_LOOT_KEY: &str = "corpse-loot";

/// The Open Spellbook for New Spells switch's key.
pub const LEARNED_SPELL_OPENS_KEY: &str = "learned-spell-opens";

/// The Open Inventory With Shop switch's key.
pub const SHOP_OPENS_INVENTORY_KEY: &str = "shop-opens-inventory";

/// The Character Backup switch's key.
pub const CHARACTER_BACKUP_KEY: &str = "character-backup";

/// The Reconnect After a Lost Connection switch's key.
pub const RECONNECT_KEY: &str = "reconnect";

/// The Get Preview Updates switch's key.
pub const PREVIEW_UPDATES_KEY: &str = "preview-updates";

/// The Lock Bars switch's key.
pub const BARS_LOCKED_KEY: &str = "bars-locked";

/// The key Lock Bars was kept under while it locked the spell bars alone, still read.
pub const SPELL_BARS_LOCKED_KEY: &str = "spell-bars-locked";

/// The Track Monster Locations switch's key.
pub const TRACK_MONSTERS_KEY: &str = "track-monster-places";

/// The Enable RynthSuite switch's key.
pub const RYNTHSUITE_KEY: &str = "rynthsuite";

/// The Use RynthSort for Tidy Pack switch's key.
pub const RYNTHSORT_BAGS_KEY: &str = "rynthsort-bags";

/// The settings file's keys the Interface tab shows, but the combat numbers'
/// ([`crate::ui::combat_numbers::KEYS`]) and the radar's ([`crate::ui::awareness::KEYS`]).
pub const INTERFACE_KEYS: [&str; 39] = [
    "scale",
    CURSOR_SIZE_KEY,
    "colour-scheme",
    POPOUTS_KEY,
    REMEMBER_WINDOWS_KEY,
    "assess-on-hover",
    "assess-looted",
    CHARACTER_BACKUP_KEY,
    RECONNECT_KEY,
    PREVIEW_UPDATES_KEY,
    crate::ui::panels::xp_tracker::ON_KEY,
    crate::ui::panels::xp_tracker::HIDDEN_KEY,
    "compare-worn",
    SKILL_FORMULAS_KEY,
    RARITY_COLOURS_KEY,
    EQUIPMENT_SETS_KEY,
    SERVER_INTERFACES_KEY,
    ANNOUNCE_PLACES_KEY,
    VENDOR_TERMS_KEY,
    MONSTER_WEAKNESSES_KEY,
    CORPSE_LOOT_KEY,
    LEARNED_SPELL_OPENS_KEY,
    SHOP_OPENS_INVENTORY_KEY,
    "item-counts",
    "sort-loot",
    "effects-ending",
    "low-health",
    "spell-dimming",
    "combat-ammo",
    BARS_LOCKED_KEY,
    crate::ui::death_recap::OPENS_KEY,
    RYNTHSUITE_KEY,
    RYNTHSORT_BAGS_KEY,
    "status-bar-style",
    "party-list-size",
    crate::ring::HIGHLIGHT_KEY,
    "waypoints",
    WAYPOINT_BEACON_KEY,
    crate::ui::waypoint::UNITS_KEY,
];

/// A spell bar row count from the settings, held to the rows the spell bar offers.
#[must_use]
pub fn parse_rows(value: &str) -> Option<usize> {
    let (lo, hi) = crate::ui::hud::SPELL_ROWS;
    value.trim().parse::<usize>().ok().map(|n| n.clamp(lo, hi))
}

/// A shortcut bar row count from the settings, held to the rows the bar offers.
#[must_use]
pub fn parse_action_rows(value: &str) -> Option<usize> {
    let (lo, hi) = crate::ui::hud::ACTION_ROWS;
    value.trim().parse::<usize>().ok().map(|n| n.clamp(lo, hi))
}

/// The interface scale as the settings file writes it: `auto` while the player has chosen none,
/// else the choice in percent (`150%`).
#[must_use]
pub fn scale_word(scale: Option<f32>) -> String {
    scale.map_or_else(|| "auto".to_owned(), |s| format!("{}%", s * 100.0))
}

/// The pointer size a settings file's word names, held between 75% and 300%: 100% for a word it
/// cannot read.
#[must_use]
pub fn parse_cursor_size(value: &str) -> f32 {
    let value = value.trim();
    value
        .strip_suffix('%')
        .map_or_else(
            || value.parse::<f32>().ok(),
            |p| p.trim().parse::<f32>().ok().map(|p| p / 100.0),
        )
        .filter(|n| n.is_finite())
        .map_or(1.0, |n| n.clamp(0.75, 3.0))
}

/// The interface scale a settings file's word names, held between 0.5 and 3: `None` for `auto`,
/// a word it cannot read, or the bare `1` a file from before the automatic scale wrote for a scale
/// never chosen; a percentage, or any other bare number (such a file's choice), is the player's.
#[must_use]
pub fn parse_scale(value: &str) -> Option<f32> {
    let value = value.trim();
    let held = |s: f32| s.is_finite().then(|| s.clamp(0.5, 3.0));
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .trim()
            .parse::<f32>()
            .ok()
            .and_then(|p| held(p / 100.0));
    }
    value
        .parse::<f32>()
        .ok()
        .filter(|s| (s - 1.0).abs() > f32::EPSILON)
        .and_then(held)
}

/// A number from the settings file into `into`; one that does not read leaves it as it was.
fn parse_number(value: &str, into: &mut f32) {
    if let Ok(v) = value.parse::<f32>() {
        *into = v;
    }
}

/// A movement scheme's word in the settings file.
#[must_use]
pub fn movement_word(m: pyreal_client_runtime::orbit::MovementMode) -> &'static str {
    match m {
        pyreal_client_runtime::orbit::MovementMode::Camera => "camera",
        pyreal_client_runtime::orbit::MovementMode::Character => "character",
        pyreal_client_runtime::orbit::MovementMode::Classic => "classic",
    }
}

/// The movement scheme a settings file's word names.
#[must_use]
pub fn parse_movement(s: &str) -> Option<pyreal_client_runtime::orbit::MovementMode> {
    use pyreal_client_runtime::orbit::MovementMode;
    match s.trim().to_ascii_lowercase().as_str() {
        "camera" => Some(MovementMode::Camera),
        "character" => Some(MovementMode::Character),
        "classic" => Some(MovementMode::Classic),
        _ => None,
    }
}

/// A switch's word in the settings file: on for `true`, `yes`, `on` or `1`.
pub(crate) fn parse_switch(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1"
    )
}

/// A number a settings file holds, brought into `range`; `None` when it is not a number.
#[must_use]
pub fn parse_in(s: &str, range: (f32, f32)) -> Option<f32> {
    s.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(range.0, range.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_pop_outs_start_on_only_on_windows() {
        assert!(popouts_default(true));
        assert!(!popouts_default(false));
        assert_eq!(HorizonOptions::default().allow_popouts, cfg!(windows));
        assert_eq!(HorizonOptions::parse("").allow_popouts, cfg!(windows));
    }

    #[test]
    fn a_saved_window_pop_outs_choice_wins_over_the_platform_default() {
        let on = HorizonOptions::parse(&format!("{POPOUTS_KEY}=true\n"));
        let off = HorizonOptions::parse(&format!("{POPOUTS_KEY}=false\n"));
        assert!(on.allow_popouts && !off.allow_popouts);
        let o = HorizonOptions {
            allow_popouts: !cfg!(windows),
            ..HorizonOptions::default()
        };
        assert_eq!(
            HorizonOptions::parse(&o.to_text()).allow_popouts,
            !cfg!(windows)
        );
    }

    #[test]
    fn rynthsuite_is_on_by_default_and_the_old_automations_key_still_turns_it_on() {
        assert!(HorizonOptions::default().rynthsuite);
        assert!(HorizonOptions::parse("death-recap-opens=true\n").rynthsuite);
        assert!(HorizonOptions::parse("rynthsuite=true\n").rynthsuite);
        let old = HorizonOptions::parse("automation-menu=true\nchat-automation-window=3\n");
        assert!(old.rynthsuite);
        let text = old.to_text();
        assert!(text.contains("rynthsuite=true"));
        assert!(!text.contains("automation-menu") && !text.contains("chat-automation-window"));
        assert!(HorizonOptions::parse(&text).rynthsuite);
        assert!(HorizonOptions::interface_defaults()
            .contains(&("rynthsuite".to_owned(), "true".to_owned())));
    }

    #[test]
    fn action_bar_rows_are_kept_from_one_to_three_beside_the_spell_bar_s() {
        assert_eq!(HorizonOptions::default().action_rows, 1);
        let o = HorizonOptions {
            action_rows: 3,
            spell_rows: 5,
            ..HorizonOptions::default()
        };
        let back = HorizonOptions::parse(&o.to_text());
        assert_eq!((back.action_rows, back.spell_rows), (3, 5));
        // A count out of range is held to the nearest, as the spell bar's is.
        for (word, actions, spells) in [("0", 1, 1), ("4", 3, 4), ("9", 3, 5), ("two", 1, 1)] {
            let o = HorizonOptions::parse(&format!("action-rows={word}\nspell-rows={word}\n"));
            assert_eq!((o.action_rows, o.spell_rows), (actions, spells), "{word}");
        }
    }

    #[test]
    fn a_saved_rynthsuite_off_wins_over_the_default() {
        assert!(!HorizonOptions::parse("rynthsuite=false\n").rynthsuite);
        let off = HorizonOptions {
            rynthsuite: false,
            ..HorizonOptions::default()
        };
        assert!(!HorizonOptions::parse(&off.to_text()).rynthsuite);
        // The old key's "off" is a saved choice too.
        assert!(!HorizonOptions::parse("automation-menu=false\n").rynthsuite);
    }

    #[test]
    fn the_three_feature_switches_start_on_and_an_older_file_keeps_them_on() {
        let on = |o: &HorizonOptions| (o.rarity_colours, o.equipment_sets, o.server_interfaces);
        assert_eq!(on(&HorizonOptions::default()), (true, true, true));
        // A file from before the switches has none of their keys.
        let old = HorizonOptions::parse("rynthsuite=true\ncompare-worn=true\nsettings-version=2\n");
        assert_eq!(on(&old), (true, true, true));
        for key in [
            RARITY_COLOURS_KEY,
            EQUIPMENT_SETS_KEY,
            SERVER_INTERFACES_KEY,
        ] {
            assert!(INTERFACE_KEYS.contains(&key));
            assert!(old.to_text().contains(&format!("{key}=true\n")));
            assert!(
                HorizonOptions::interface_defaults().contains(&(key.to_owned(), "true".to_owned()))
            );
        }
    }

    #[test]
    fn reconnect_starts_on_and_saved_off_stays_off() {
        assert!(HorizonOptions::default().reconnect);
        assert!(HorizonOptions::parse("rynthsuite=true\nsettings-version=2\n").reconnect);
        assert!(INTERFACE_KEYS.contains(&RECONNECT_KEY));
        let off = HorizonOptions::parse("reconnect=false\n");
        assert!(!off.reconnect);
        assert!(!HorizonOptions::parse(&off.to_text()).reconnect);
    }

    #[test]
    fn preview_updates_start_off_and_saved_on_stay_on() {
        assert!(!HorizonOptions::default().preview_updates);
        assert!(INTERFACE_KEYS.contains(&PREVIEW_UPDATES_KEY));
        let on = HorizonOptions::parse("preview-updates=true\n");
        assert!(on.preview_updates);
        assert!(HorizonOptions::parse(&on.to_text()).preview_updates);
    }

    #[test]
    fn show_corpse_loot_starts_on_and_saved_off_stays_off() {
        assert!(HorizonOptions::default().corpse_loot);
        assert!(HorizonOptions::parse("rynthsuite=true\nsettings-version=2\n").corpse_loot);
        assert!(INTERFACE_KEYS.contains(&CORPSE_LOOT_KEY));
        let off = HorizonOptions::parse("corpse-loot=false\n");
        assert!(!off.corpse_loot);
        assert!(!HorizonOptions::parse(&off.to_text()).corpse_loot);
    }

    #[test]
    fn open_spellbook_for_new_spells_starts_on_and_saved_off_stays_off() {
        assert!(HorizonOptions::default().learned_spell_opens);
        assert!(HorizonOptions::parse("rynthsuite=true\nsettings-version=2\n").learned_spell_opens);
        assert!(INTERFACE_KEYS.contains(&LEARNED_SPELL_OPENS_KEY));
        let off = HorizonOptions::parse("learned-spell-opens=false\n");
        assert!(!off.learned_spell_opens);
        assert!(!HorizonOptions::parse(&off.to_text()).learned_spell_opens);
    }

    #[test]
    fn the_waypoint_beacon_starts_as_the_spiral_and_a_saved_style_is_read() {
        use crate::ui::waypoint::BeaconStyle;
        let read = |text: &str| HorizonOptions::parse(text).waypoint_beacon;
        assert_eq!(
            HorizonOptions::default().waypoint_beacon,
            BeaconStyle::Spiral
        );
        assert_eq!(read("waypoints=radar\n"), BeaconStyle::Spiral);
        assert_eq!(read("waypoint-beacon=ladder\n"), BeaconStyle::Spiral);
        for style in BeaconStyle::ALL {
            let o = HorizonOptions::parse(&format!("waypoint-beacon={}\n", style.word()));
            assert_eq!(o.waypoint_beacon, style);
            assert_eq!(read(&o.to_text()), style);
            // A bug report's settings name it.
            let named = (WAYPOINT_BEACON_KEY.to_owned(), style.word().to_owned());
            assert!(o.interface_settings().contains(&named));
        }
        // Defaults brings the spiral back.
        let spiral = (WAYPOINT_BEACON_KEY.to_owned(), "spiral".to_owned());
        assert!(HorizonOptions::interface_defaults().contains(&spiral));
    }

    #[test]
    fn the_places_terms_and_weakness_switches_start_on_and_each_saved_off_stays_off() {
        let on = |o: &HorizonOptions| (o.announce_places, o.vendor_terms, o.monster_weaknesses);
        assert_eq!(on(&HorizonOptions::default()), (true, true, true));
        let old = HorizonOptions::parse("rynthsuite=true\nsettings-version=2\n");
        assert_eq!(on(&old), (true, true, true));
        for key in [
            ANNOUNCE_PLACES_KEY,
            VENDOR_TERMS_KEY,
            MONSTER_WEAKNESSES_KEY,
        ] {
            assert!(INTERFACE_KEYS.contains(&key));
            assert!(
                HorizonOptions::interface_defaults().contains(&(key.to_owned(), "true".to_owned()))
            );
        }
        let places = HorizonOptions::parse("announce-places=false\n");
        let terms = HorizonOptions::parse("vendor-terms=false\n");
        let weak = HorizonOptions::parse("monster-weaknesses=false\n");
        assert_eq!(on(&places), (false, true, true));
        assert_eq!(on(&terms), (true, false, true));
        assert_eq!(on(&weak), (true, true, false));
        for o in [places, terms, weak] {
            assert_eq!(on(&HorizonOptions::parse(&o.to_text())), on(&o));
        }
    }

    #[test]
    fn each_feature_switch_saved_off_stays_off() {
        let on = |o: &HorizonOptions| (o.rarity_colours, o.equipment_sets, o.server_interfaces);
        let rarity = HorizonOptions::parse("rarity-colours=false\n");
        let sets = HorizonOptions::parse("equipment-sets=false\n");
        let server = HorizonOptions::parse("server-interfaces=false\n");
        assert_eq!(on(&rarity), (false, true, true));
        assert_eq!(on(&sets), (true, false, true));
        assert_eq!(on(&server), (true, true, false));
        for o in [rarity, sets, server] {
            assert_eq!(on(&HorizonOptions::parse(&o.to_text())), on(&o));
        }
    }

    /// A file from before the options had a section of their own: its choices stay, and the debuffs
    /// of other players show as they did.
    #[test]
    fn dreamweave_s_options_keep_the_choices_of_an_older_file() {
        let on = |o: &HorizonOptions| {
            let a = o.awareness;
            (o.server_interfaces, a.quest_markers, a.all_debuffs)
        };
        let old = |server: bool, quests: bool| {
            HorizonOptions::parse(&format!(
                "server-interfaces={server}\nhealth-bars=all\nbar-debuffs=true\n\
                 quest-markers={quests}\nown-bars=true\nsettings-version=2\n"
            ))
        };
        for (server, quests) in [(true, true), (true, false), (false, true), (false, false)] {
            let read = old(server, quests);
            assert_eq!(on(&read), (server, quests, true));
            assert!(read.awareness.own_bars && read.awareness.bar_debuffs);
            assert_eq!(on(&HorizonOptions::parse(&read.to_text())), on(&read));
        }
        // 0.5.7 had the first switch alone.
        let released = HorizonOptions::parse("server-interfaces=false\nsettings-version=2\n");
        assert_eq!(on(&released), (false, true, true));
        let off = HorizonOptions::parse("all-debuffs=false\n");
        assert_eq!(
            on(&HorizonOptions::parse(&off.to_text())),
            (true, true, false)
        );
    }

    #[test]
    fn lock_spell_bars_kept_under_its_old_key_stays_on_as_lock_bars() {
        assert!(!HorizonOptions::default().bars_locked);
        let old = HorizonOptions::parse("spell-bars-locked=true\n");
        assert!(old.bars_locked);
        let text = old.to_text();
        assert!(text.contains("bars-locked=true\n"));
        assert!(!text.contains("spell-bars-locked"));
        assert!(HorizonOptions::parse(&text).bars_locked);
    }

    #[test]
    fn an_older_file_s_smooth_switches_are_read_as_nothing() {
        let o = HorizonOptions::parse("smooth-animation=false\nsmooth-movement=false\n");
        assert_eq!(o, HorizonOptions::parse(""));
        assert!(!HorizonOptions::default().to_text().contains("smooth"));
    }

    #[test]
    fn an_older_file_s_old_defaults_take_the_new_ones_and_its_choices_stay() {
        use crate::ui::awareness::{MiniMap, RadarMarkers};
        use crate::ui::waypoint::WaypointStyle;
        let new = HorizonOptions::default();
        assert!(!new.experience_tracker && !new.item_counts && !new.sort_loot);
        assert_eq!(new.waypoint_style, WaypointStyle::Both);
        assert_eq!(new.awareness.radar_markers, RadarMarkers::Shapes);
        assert_eq!(new.awareness.mini_map, MiniMap::Dungeons);
        let old = "experience-tracker=true\nitem-counts=true\nsort-loot=true\nwaypoints=radar\n\
                   radar-markers=game\nmini-map=off\nmonsters-journal=false\n";
        assert_eq!(HorizonOptions::parse(old), HorizonOptions::parse(""));
        let chosen = HorizonOptions::parse("waypoints=character\nmini-map=outdoors\n");
        assert_eq!(chosen.waypoint_style, WaypointStyle::OnCharacter);
        assert_eq!(chosen.awareness.mini_map, MiniMap::Outdoors);
        let kept = HorizonOptions {
            experience_tracker: true,
            item_counts: true,
            waypoint_style: WaypointStyle::Radar,
            ..HorizonOptions::default()
        };
        let read = HorizonOptions::parse(&kept.to_text());
        assert!(read.experience_tracker && read.item_counts && !read.sort_loot);
        assert_eq!(read.waypoint_style, WaypointStyle::Radar);
    }

    #[test]
    fn the_keyboard_defaults_to_character_based_movement_the_pad_to_camera_based_and_both_read_back(
    ) {
        use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
        assert_eq!(
            HorizonOptions::default().orbit.movement,
            MovementMode::Character,
            "the keyboard's movement along the character's facing"
        );
        assert_eq!(
            HorizonOptions::default().pad.movement,
            MovementMode::Camera,
            "the pad's where the camera looks"
        );
        let mut both = HorizonOptions::default();
        assert_eq!(both.orbit_in_effect().movement, MovementMode::Character);
        both.pad.enabled = true;
        assert_eq!(
            both.orbit_in_effect().movement,
            MovementMode::Camera,
            "gamepad mode on: the pad's"
        );
        let o = HorizonOptions {
            orbit: OrbitSettings {
                movement: MovementMode::Classic,
                distance: 4.25,
                reverse_x: true,
                reverse_y: false,
                sidestep: true,
                mouse_turn: 0.008,
                key_turn: 2.5,
                pitch_min: -1.0,
                pitch_max: 0.5,
                height: 0.75,
                recentre: 0.5,
                first_person: false,
            },
            ..HorizonOptions::default()
        };
        assert_eq!(HorizonOptions::parse(&o.to_text()).orbit, o.orbit);
        assert_eq!(
            HorizonOptions::parse("movement=sideways\nreverse-y=yes").orbit,
            OrbitSettings {
                movement: MovementMode::Character,
                reverse_y: true,
                ..OrbitSettings::default()
            },
            "an unknown scheme keeps the default"
        );
        // Out of range, the camera's numbers are held to their ranges; unreadable, they keep
        // their defaults.
        let held = HorizonOptions::parse(
            "mouse-turn=5
tilt-max=-2
camera-height=lots",
        )
        .orbit;
        assert!(
            (held.mouse_turn - pyreal_client_runtime::orbit::limits::MOUSE_TURN.1).abs() < 1e-6
        );
        assert!(held.pitch_max.abs() < 1e-6);
        assert!(held.height.abs() < 1e-6);
    }

    #[test]
    fn a_file_from_before_the_distance_was_kept_has_its_movement_s_own_and_its_chosen_tilts() {
        use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings, PITCH_MAX, PITCH_MIN};
        let old = |movement: &str, low: f32| {
            let text = format!("movement={movement}\ntilt-min={low}\ntilt-max={PITCH_MAX}");
            HorizonOptions::parse(&text).orbit
        };
        let classic = OrbitSettings::defaults(MovementMode::Classic);
        assert_eq!(old("classic", PITCH_MIN), classic);
        let chosen = OrbitSettings {
            pitch_min: -0.5,
            ..classic
        };
        assert_eq!(old("classic", -0.5), chosen, "one the player set is kept");
        let character = OrbitSettings::defaults(MovementMode::Character);
        assert_eq!(old("character", PITCH_MIN), character);
    }

    #[test]
    fn a_zoom_is_saved_without_writing_over_what_another_client_has_saved_since() {
        let dir = std::env::temp_dir().join(format!("pyreal-zoom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let mut here = HorizonOptions::default();
        here.save_distance(&path).unwrap();
        assert_eq!(
            HorizonOptions::load(&path),
            here,
            "with no file, all of them"
        );
        let there = HorizonOptions {
            compare_worn: true,
            ..HorizonOptions::default()
        };
        there.save(&path).unwrap();
        here.orbit.distance = 6.25;
        here.save_distance(&path).unwrap();
        let read = HorizonOptions::load(&path);
        assert!(read.compare_worn && (read.orbit.distance - 6.25).abs() < 1e-6);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_camera_comes_round_behind_quickly_until_set_and_its_time_reads_back_within_its_range() {
        use pyreal_client_runtime::orbit::{limits, RECENTRE};
        assert!((HorizonOptions::default().orbit.recentre - RECENTRE).abs() < 1e-6);
        assert!((HorizonOptions::parse("").orbit.recentre - RECENTRE).abs() < 1e-6);
        for recentre in [0.0, 0.35, limits::RECENTRE.1] {
            let mut o = HorizonOptions::default();
            o.orbit.recentre = recentre;
            let back = HorizonOptions::parse(&o.to_text()).orbit.recentre;
            assert!((back - recentre).abs() < 1e-6, "{recentre}: {back}");
        }
        let read = |line: &str| HorizonOptions::parse(line).orbit.recentre;
        assert!((read("camera-recentre=9") - limits::RECENTRE.1).abs() < 1e-6);
        assert!(read("camera-recentre=-1").abs() < 1e-6);
        assert!((read("camera-recentre=soon") - RECENTRE).abs() < 1e-6);
    }

    #[test]
    fn a_new_player_is_asked_for_a_key_layout_and_an_existing_one_keeps_their_keys_and_movement() {
        use pyreal_client_runtime::orbit::MovementMode;
        let missing =
            std::env::temp_dir().join(format!("pyreal-no-horizon-{}.txt", std::process::id()));
        let new = HorizonOptions::load(&missing);
        assert_eq!(new.key_layout, None);
        assert_eq!(new.key_layout_in_effect(), KeyLayout::Classic);
        let captured = HorizonOptions {
            immediate_entry: true,
            ..new
        };
        assert_eq!(captured.key_layout_in_effect(), KeyLayout::Modern);
        assert_eq!(
            HorizonOptions::parse("scale=1.5").key_layout,
            Some(KeyLayout::Modern)
        );
        for layout in [None, Some(KeyLayout::Modern), Some(KeyLayout::Classic)] {
            let o = HorizonOptions {
                key_layout: layout,
                ..HorizonOptions::default()
            };
            assert_eq!(HorizonOptions::parse(&o.to_text()).key_layout, layout);
        }
        assert_eq!(
            HorizonOptions::parse("key-layout=sideways").key_layout,
            Some(KeyLayout::Modern)
        );
        // Whoever has a settings file is not asked, and moves as they did.
        for (kept, movement) in [
            ("scale=1.5", MovementMode::Character),
            ("movement=camera\nkey-layout=classic", MovementMode::Camera),
            (
                "movement=character\nkey-layout=classic",
                MovementMode::Character,
            ),
        ] {
            let o = HorizonOptions::parse(kept);
            assert!(!o.asks_key_layout(), "{kept}");
            assert_eq!(o.orbit.movement, movement, "{kept}");
        }
    }

    #[test]
    fn the_camera_keys_are_not_inverted_until_the_player_turns_it_on_and_it_is_kept() {
        assert!(!HorizonOptions::default().inverted_camera_keys);
        assert!(!HorizonOptions::parse("scale=1.5").inverted_camera_keys);
        for on in [false, true] {
            let o = HorizonOptions {
                inverted_camera_keys: on,
                ..HorizonOptions::default()
            };
            assert_eq!(HorizonOptions::parse(&o.to_text()).inverted_camera_keys, on);
        }
    }

    #[test]
    fn only_an_older_classic_file_with_inverted_camera_keys_is_marked_for_its_directions() {
        let earlier = |text: &str| HorizonOptions::parse(text).earlier_classic_inversion;
        let on = "inverted-camera-keys=true\n";
        assert!(earlier(&format!(
            "key-layout=classic\n{on}settings-version=2"
        )));
        assert!(!earlier(&format!(
            "key-layout=modern\n{on}settings-version=2"
        )));
        assert!(!earlier("key-layout=classic\nsettings-version=2"));
        assert!(!earlier(&format!(
            "key-layout=classic\n{on}settings-version=3"
        )));
    }

    #[test]
    fn the_settings_file_reads_back_what_it_was_written_with() {
        let o = HorizonOptions {
            scale: Some(1.5),
            ..HorizonOptions::default()
        };
        assert_eq!(HorizonOptions::parse(&o.to_text()).scale, Some(1.5));
    }

    #[test]
    fn a_scale_never_chosen_is_written_as_automatic_and_a_chosen_one_reads_back_even_at_100() {
        let fresh = HorizonOptions::default();
        assert_eq!(fresh.scale, None);
        assert!(
            fresh.to_text().lines().any(|l| l == "scale=auto"),
            "{}",
            fresh.to_text()
        );
        assert_eq!(HorizonOptions::parse(&fresh.to_text()).scale, None);
        for chosen in [1.0, 1.5, 2.0, 3.0] {
            let o = HorizonOptions {
                scale: Some(chosen),
                ..HorizonOptions::default()
            };
            assert_eq!(HorizonOptions::parse(&o.to_text()).scale, Some(chosen));
        }
        assert_eq!(parse_scale("200%"), Some(2.0));
        assert_eq!(parse_scale("1.5"), Some(1.5), "an older file's choice");
        assert_eq!(
            parse_scale("1"),
            None,
            "an older file wrote 1 for a scale never chosen"
        );
        assert_eq!(parse_scale("auto"), None);
        assert_eq!(parse_scale("900%"), Some(3.0));
    }

    #[test]
    fn the_cursor_size_is_100_until_one_is_chosen_and_each_reads_back() {
        let fresh = HorizonOptions::default();
        assert!((fresh.cursor_size - 1.0).abs() < f32::EPSILON);
        assert!(fresh.to_text().lines().any(|l| l == "cursor-size=100%"));
        for chosen in CURSOR_SIZES {
            let o = HorizonOptions {
                cursor_size: chosen,
                ..HorizonOptions::default()
            };
            let back = HorizonOptions::parse(&o.to_text()).cursor_size;
            assert!((back - chosen).abs() < 1e-6, "{chosen}");
        }
        assert!((parse_cursor_size("150%") - 1.5).abs() < f32::EPSILON);
        assert!(
            (parse_cursor_size("2.00") - 2.0).abs() < f32::EPSILON,
            "as the page sends it"
        );
        assert!((parse_cursor_size("900%") - 3.0).abs() < f32::EPSILON);
        assert!((parse_cursor_size("50%") - 0.75).abs() < f32::EPSILON);
        for unread in ["huge", "auto"] {
            assert!(
                (parse_cursor_size(unread) - 1.0).abs() < f32::EPSILON,
                "{unread}"
            );
        }
    }

    #[test]
    fn the_colour_scheme_is_horizon_until_one_is_chosen_and_each_reads_back() {
        use crate::ui::scheme::ColourScheme;
        let mut o = HorizonOptions::default();
        assert_eq!(o.colour_scheme, ColourScheme::Horizon);
        for scheme in ColourScheme::ALL {
            o.colour_scheme = scheme;
            let text = o.to_text();
            assert!(text.contains(&format!("colour-scheme={}\n", scheme.word())));
            assert_eq!(HorizonOptions::parse(&text).colour_scheme, scheme);
        }
        assert_eq!(
            HorizonOptions::parse("colour-scheme=plaid").colour_scheme,
            ColourScheme::Horizon,
            "an unknown word keeps the default"
        );
    }

    #[test]
    fn the_chat_input_is_modern_until_classic_is_chosen_and_reads_back() {
        use crate::ui::chat::ChatStyle;
        let mut o = HorizonOptions::default();
        assert_eq!(o.chat_style, ChatStyle::Modern);
        o.chat_style = ChatStyle::Classic;
        assert_eq!(
            HorizonOptions::parse(&o.to_text()).chat_style,
            ChatStyle::Classic
        );
        assert_eq!(
            HorizonOptions::parse("chat-input=sideways").chat_style,
            ChatStyle::Modern
        );
    }

    #[test]
    fn the_log_s_tabs_and_windows_read_back_from_the_file() {
        let mut o = HorizonOptions::default();
        let loot = o.chat.add(Some(2), 0);
        o.chat.rename(loot, "Loot");
        o.chat.set_channels(loot, 0x40);
        o.chat.move_to(loot, None);
        o.chat.place_mut(0).opacity = [1.0, 0.25];
        assert_eq!(HorizonOptions::parse(&o.to_text()), o);
    }

    #[test]
    fn the_channels_left_read_back_from_the_file() {
        use crate::ui::channels::Channel;
        let o = HorizonOptions {
            chat_left: [Channel::General, Channel::Society].into(),
            ..HorizonOptions::default()
        };
        assert_eq!(HorizonOptions::parse(&o.to_text()), o);
    }

    #[test]
    fn the_chat_rules_read_back_from_the_file() {
        use crate::chat_rules::{Find, Rule, Then};
        let mut o = HorizonOptions::default();
        o.chat_rules.add(Rule {
            find: Find::Pattern,
            text: r" ^You obtain \d+ granite ".into(),
            within: Some("Gameplay".into()),
            then: Then::MoveTo,
            tab: Some(2),
            ..Rule::new(0)
        });
        assert_eq!(HorizonOptions::parse(&o.to_text()), o);
    }

    #[test]
    fn how_the_log_reads_reads_back_from_the_file() {
        let mut o = HorizonOptions::default();
        o.chat_look.text_size = 18.0;
        o.chat_look.also_highlight = "Kael, buffs".into();
        o.chat_look.timestamps = crate::chat_settings::Timestamps::Seconds;
        assert_eq!(HorizonOptions::parse(&o.to_text()), o);
    }

    #[test]
    fn an_older_file_keeps_the_game_s_five_tabs_and_leaves_out_tabs_past_them() {
        let o = HorizonOptions::parse(
            "chat-tab-3=Monarchy
chat-tab-6=Sir Fenn
chat-tab-6-at=5,5
chat-tab-7-opacity-active=0.5
chat-tells-tab=false
chat-tab-2-unread=false
chat-tab-1-at=5,5",
        );
        let names: Vec<String> = o
            .chat
            .tabs
            .iter()
            .map(crate::chat_tabs::Tab::title)
            .collect();
        assert_eq!(
            names,
            ["Main", "Combat", "Monarchy", "Fellowship", "Global"]
        );
        assert!(!o.chat.tabs[1].unread);
        assert_eq!(
            o.chat.place(0).at,
            Some((5.0, 5.0)),
            "the docked window's place"
        );
        assert!(!o.to_text().contains("chat-tab-6"));
    }

    #[test]
    fn a_setting_the_file_cannot_read_keeps_its_default() {
        let o = HorizonOptions::parse(
            "theme=light
scale=huge
resolution=standard
noise
",
        );
        assert_eq!(
            o,
            HorizonOptions::default(),
            "an older file's theme and resolution lines are ignored too"
        );
        assert_eq!(HorizonOptions::parse("scale=9").scale, Some(3.0));
    }

    #[test]
    fn the_pad_settings_default_to_off_and_read_back_what_was_written_within_their_ranges() {
        let d = HorizonOptions::default().pad;
        assert!(
            !d.enabled,
            "gamepad mode waits for a pad's button, or the setting"
        );
        let o = HorizonOptions {
            pad: crate::pad::PadSettings {
                enabled: true,
                movement: pyreal_client_runtime::orbit::MovementMode::Character,
                dead_zone: 0.3,
                camera_speed: 1.75,
            },
            ..HorizonOptions::default()
        };
        assert_eq!(HorizonOptions::parse(&o.to_text()).pad, o.pad);
        let odd = HorizonOptions::parse("gamepad-dead-zone=0.9\ngamepad-camera-speed=fast");
        assert!((odd.pad.dead_zone - crate::pad::DEAD_ZONE_RANGE.1).abs() < 1e-6);
        assert!((odd.pad.camera_speed - d.camera_speed).abs() < 1e-6);
    }

    #[test]
    fn the_distance_units_are_read_and_written() {
        use crate::ui::waypoint::Units;
        assert_eq!(HorizonOptions::default().distance_units, Units::Metric);
        let o = HorizonOptions::parse("distance-units=imperial\n");
        assert_eq!(o.distance_units, Units::Imperial);
        assert_eq!(
            HorizonOptions::parse(&o.to_text()).distance_units,
            Units::Imperial
        );
        assert!(o.to_text().contains("distance-units=imperial"));
    }
}
