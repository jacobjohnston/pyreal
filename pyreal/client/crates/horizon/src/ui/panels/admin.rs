//! The Admin window: an administrator's chat commands on seven pages under a row of tabs (Spawn,
//! Travel, Me, Selection, Players, Server and Commands), each a few cards, with the server's
//! replies at the foot. Only a character with the administrator flag has it; for anyone else it
//! is closed every frame, before anything is drawn.
//!
//! A state turned on or off is a check box, a choice of a few is radios or a dropdown, a report is
//! a row of a list, a minor action is link text, and a button is a one-off action. Each sends the
//! line a person would type. A command that acts on the selection first has the server appraise
//! it afresh, since the server may otherwise act on an older target.
//!
//! Spawn searches the world's weenie list as the administrator types and makes the one picked by
//! its class id. Travel searches the era's places the same way and goes to the one picked.
//!
//! On a world speaking the November 1999 client's protocol each line goes in that server's own
//! form, and a control it has nothing for is left out.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_client_model::chat::text_type;
use pyreal_client_model::cmd::admin::{
    admin_needs_selection, admin_uses_selection, AdminCommand, AdminGroup, ADMIN_COMMANDS,
};
use pyreal_client_model::cmd::admin_1999::{admin_on_1999, lines_on_1999, On1999, AC1999_HELP};
use pyreal_client_model::cmd::waypoint::read_place;
use pyreal_client_model::cmd::weenies::{name_rank, Kind, Only, Weenie, WeenieList};
use pyreal_client_runtime::weenie_list::WeenieListState;
use pyreal_primitives::num::math;
use pyreal_primitives::ObjectId;

use super::map::{Place, PlaceKind};
use super::{WindowId, Windows};
use crate::art::AcArt as _;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::{ChatLine, GameState, Relation};
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The pages, in their tabs' order.
pub const PAGES: [&str; 7] = [
    "Spawn",
    "Travel",
    "Me",
    "Selection",
    "Players",
    "Server",
    "Commands",
];

/// Each page's mark on its tab.
const PAGE_MARKS: [&str; 7] = [
    "icon.wand",
    "icon.compass",
    "menu.character",
    "icon.target",
    "icon.players",
    "icon.globe",
    "icon.scroll",
];

/// The pages' places among the tabs.
pub mod page {
    pub const SPAWN: usize = 0;
    pub const TRAVEL: usize = 1;
    pub const ME: usize = 2;
    pub const SELECTION: usize = 3;
    pub const PLAYERS: usize = 4;
    pub const SERVER: usize = 5;
    pub const COMMANDS: usize = 6;
}

/// How many weenies or places a search shows at most.
const FOUND_MAX: usize = 300;
/// How many recent spawns are kept.
const RECENT_MAX: usize = 6;
/// A row of controls, and a control's height, in layout units.
const ROW: f32 = 30.0;
const CONTROL_H: f32 = 26.0;
/// A row of a pick list, and of a plain list.
const PICK_ROW: f32 = 34.0;
const LIST_ROW: f32 = 22.0;
/// The replies' well at the foot, the right column's width, and the room between cards.
const REPLIES_H: f32 = 76.0;
const RIGHT_W: f32 = 300.0;
const GAP: f32 = 10.0;
/// The room a radio's mark and gap take before its name.
const RADIO_ROOM: f32 = 30.0;
/// A link's colour under the pointer.
const LINK_LIT: u32 = 0xFFFF_F0B0;

/// The text box ids the window's fields take the keyboard under.
pub mod field {
    pub const NAME: u32 = 1000;
    pub const AMOUNT: u32 = 1001;
    pub const BOOT_REASON: u32 = 1002;
    pub const ACCOUNT: u32 = 1003;
    pub const DAYS: u32 = 1004;
    pub const HOURS: u32 = 1005;
    pub const MINUTES: u32 = 1006;
    pub const BAN_REASON: u32 = 1007;
    pub const NEW_NAME: u32 = 1008;
    pub const PROPERTY: u32 = 1020;
    pub const PROPERTY_VALUE: u32 = 1021;
    pub const ADJUST_NAME: u32 = 1022;
    pub const ADJUST_BY: u32 = 1023;
    pub const FACTION_RANK: u32 = 1030;
    pub const LEVEL: u32 = 1031;
    pub const PALETTE: u32 = 1042;
    pub const SHADE: u32 = 1043;
    pub const TIER: u32 = 1045;
    pub const LOOT_ITEMS: u32 = 1046;
    pub const MATERIAL: u32 = 1047;
    pub const STRUCTURE: u32 = 1048;
    pub const WORKMANSHIP: u32 = 1049;
    pub const MESSAGE: u32 = 1050;
    pub const SHUTDOWN_DELAY: u32 = 1051;
    pub const SHUTDOWN_MESSAGE: u32 = 1052;
    pub const ENVIRONMENT: u32 = 1053;
    pub const EVENT: u32 = 1054;
    pub const SERVER_PROPERTY: u32 = 1055;
    pub const SERVER_VALUE: u32 = 1056;
    pub const SEARCH: u32 = 1060;
    pub const ARGUMENTS: u32 = 1061;
    pub const FIND: u32 = 1062;
    pub const FIND_AMOUNT: u32 = 1063;
    pub const FIND_NAME: u32 = 1064;
    pub const PLACE: u32 = 1065;
    /// The ids above.
    pub const RANGE: std::ops::RangeInclusive<u32> = 1000..=1099;
}

/// The access levels, as the server names them.
const LEVELS: [&str; 6] = [
    "Player",
    "Advocate",
    "Sentinel",
    "Envoy",
    "Developer",
    "Admin",
];
/// The server property kinds: the name in the dropdown, and the word in the command.
const PROPERTY_KINDS: [(&str, &str); 4] = [
    ("Yes or No", "bool"),
    ("Whole", "long"),
    ("Decimal", "double"),
    ("Text", "string"),
];
/// What Adjust changes: the name in the dropdown, and the command.
const ADJUST_KINDS: [(&str, &str); 3] = [
    ("Vital", "modifyvital"),
    ("Skill", "modifyskill"),
    ("Attribute", "modifyattr"),
];
/// The test kits: the name in the dropdown, and the command.
const KITS: [(&str, &str); 6] = [
    ("Weapons", "weapons"),
    ("Sample Items", "inv"),
    ("Stackables", "splits"),
    ("Components", "comps"),
    ("Food", "food"),
    ("Currency", "currency"),
];
/// What Give gives: the name in the dropdown, and the command.
const GIVE: [(&str, &str); 2] = [("Experience", "grantxp"), ("Luminance", "grantluminance")];
/// The factions: the name in the dropdown, and the word in the command.
const FACTIONS: [(&str, &str); 4] = [
    ("None", "none"),
    ("Celestial Hand", "ch"),
    ("Eldrytch Web", "ew"),
    ("Radiant Blood", "rb"),
];
/// The recall slots.
const SLOTS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// Spawn's kinds, in [`Only::ALL`]'s order.
const ONLY_NAMES: [&str; 4] = ["All Kinds", "Creatures", "Items", "Other"];
/// Cloak's radios: the name, and the word in the command.
const CLOAK: [(&str, &str); 4] = [
    ("Off", "off"),
    ("Hidden", "on"),
    ("As a Player", "player"),
    ("As a Creature", "creature"),
];
/// PK State's radios: the name, and the word in the command.
const PK: [(&str, &str); 4] = [
    ("None", "npk"),
    ("PK", "pk"),
    ("PK Lite", "pkl"),
    ("Free", "free"),
];
/// The Me page's check boxes: the name, the line that turns it on, and the line that turns it
/// off (the same for a server-side toggle).
const POWERS: [(&str, &str, &str); 7] = [
    ("God Mode", "@god", "@ungod"),
    ("Never Die", "@neversaydie on", "@neversaydie off"),
    ("Monsters Attack Me", "@attackable on", "@attackable off"),
    ("Admin Vision", "@adminvision on", "@adminvision off"),
    ("Run Boost", "@run on", "@run off"),
    ("Pass Portal Limits", "@portal_bypass", "@portal_bypass"),
    ("Pass Housing Bounds", "@mrt", "@mrt"),
];
/// The Selection page's reports: the name, the command, and what it shows.
const INSPECT: [(&str, &str, &str); 9] = [
    (
        "Info",
        "getinfo",
        "Its ids, class and what kind of thing it is",
    ),
    (
        "Properties",
        "propertydump",
        "Every property the server holds for it",
    ),
    ("Stats", "showstats", "Its attributes, vitals and skills"),
    (
        "Location",
        "targetloc",
        "Where it stands, as an exact location",
    ),
    ("Distance", "dist", "How far it is from you"),
    ("Enchantments", "getenchantments", "The spells on it"),
    ("Resistances", "resist-info", "What it resists and how well"),
    (
        "Generator",
        "generatordump",
        "What a generator makes, and when",
    ),
    ("Vendor", "vendordump", "What a vendor buys and sells"),
];
/// The Server page's reports: the name, the command, and what it shows.
const REPORTS: [(&str, &str, &str); 5] = [
    ("Server", "serverstatus", "Uptime, players and load"),
    (
        "Performance",
        "serverperformance",
        "Where the server spends its time",
    ),
    (
        "Landblocks",
        "landblockperformance",
        "The busiest landblocks",
    ),
    ("Network", "netstats", "Packets and traffic"),
    ("Game Time", "time", "The world's date and time"),
];

/// How long after a press a dangerous control waits for the second.
const ARMED_SECONDS: f64 = 4.0;
/// What a dangerous control reads while it waits for the second press.
const AGAIN: &str = "Press Again";
/// How long after a command with no reply the window says so.
const NO_REPLY_SECONDS: f64 = 5.0;
/// How long a line of chat after a command or its last reply is taken as its reply.
const REPLY_SECONDS: f64 = 3.0;
/// How many reply lines are kept.
const MAX_REPLIES: usize = 200;
/// A dangerous control's rule.
const DANGER_RULE: u32 = 0xFFC8_4A3C;

/// Travel's kinds of place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaceFilter {
    #[default]
    All,
    Towns,
    Dungeons,
    Portals,
    Other,
}

impl PlaceFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Towns,
        Self::Dungeons,
        Self::Portals,
        Self::Other,
    ];

    /// The name in the dropdown.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "All Places",
            Self::Towns => "Towns",
            Self::Dungeons => "Dungeons",
            Self::Portals => "Portals",
            Self::Other => "Other",
        }
    }

    /// Whether a place of `kind` is of this kind.
    #[must_use]
    pub const fn keeps(self, kind: PlaceKind) -> bool {
        let town = matches!(kind, PlaceKind::Town | PlaceKind::Landmark);
        let dungeon = matches!(kind, PlaceKind::Dungeon);
        let portal = matches!(
            kind,
            PlaceKind::Portal | PlaceKind::Drop | PlaceKind::MeetingHall | PlaceKind::Apartments
        );
        match self {
            Self::All => true,
            Self::Towns => town,
            Self::Dungeons => dungeon,
            Self::Portals => portal,
            Self::Other => !town && !dungeon && !portal,
        }
    }
}

/// One thing Spawn found: a weenie by its class id, or what was typed, made by its id or class
/// name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Weenie(u32),
    Typed,
}

/// One row Travel found: the coordinates or exact location typed, a place by where it stands in
/// the era's places, or the name typed asked of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Coordinates,
    Location,
    Place(usize),
    PointOfInterest,
    Dungeon,
}

/// The window's dropdowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Only,
    Places,
    Kit,
    Slot,
    Faction,
    Give,
    Access,
    Adjust,
    Property,
    Group,
}

/// What was last sent, and what has come back.
#[derive(Debug, Default)]
struct Sent {
    line: String,
    at: f64,
    last_reply: f64,
    replies: Vec<String>,
}

/// The window's own state.
#[derive(Debug, Default)]
pub struct AdminWindow {
    /// Whether this character may have the window.
    pub allowed: bool,
    /// The page shown ([`page`]).
    pub tab: usize,
    /// Each control that can send this frame: what it sends, and where it is.
    pub offered: Vec<(String, Rect)>,
    /// Where each heading and control of the pages went this frame.
    pub laid_out: Vec<Rect>,
    /// The cards drawn this frame.
    pub cards: Vec<Rect>,
    /// The rows of the lists drawn this frame: what each names, and where it is.
    pub rows: Vec<(String, Rect)>,
    /// The dropdown boxes drawn this frame: the choice each shows, and where it is.
    pub dropdowns: Vec<(String, Rect)>,
    /// The text boxes drawn this frame: each one's [`field`] id, and where it is.
    pub boxes: Vec<(u32, Rect)>,
    /// Where the replies' well was drawn this frame.
    pub replies_at: Rect,
    fields: BTreeMap<u32, String>,
    sent: Option<Sent>,
    /// The line whose dangerous control was pressed once, until when.
    armed: Option<(String, f64)>,
    /// What the window itself says in the replies, in place of a command.
    notice: Option<&'static str>,
    /// The open dropdown: which, its box, and its first row shown.
    menu: Option<(Menu, Rect, usize)>,
    online: Vec<String>,
    online_asked: bool,
    online_coming: Option<Vec<String>>,
    /// `@loc` was asked for, to fill Travel's search.
    location_wanted: bool,
    /// The map's Teleport button was pressed: the next press on the map, or on the world, goes
    /// there.
    pub map_armed: bool,
    /// Where the map's Teleport button was drawn this frame, for an administrator.
    pub map_button: Option<Rect>,
    /// The place on the map a press of the armed Teleport button could not go to, and why.
    map_refused: Option<(String, &'static str)>,
    /// Spawn: which weenies it keeps, what the search found and for which query, kind and list,
    /// the one picked and the one last scrolled to, and the recent spawns.
    pub only: Only,
    found: Vec<Found>,
    found_for: Option<(String, Only, usize)>,
    pub picked: Option<Found>,
    picked_shown: Option<Found>,
    pub found_scroll: f32,
    recent_spawns: Vec<(Option<u32>, String)>,
    /// The test kit chosen.
    pub kit: usize,
    /// Travel: the kind of place kept, what the search found and for which query, kind and list,
    /// the row picked and the one last scrolled to; and the recall slot chosen.
    pub place_filter: PlaceFilter,
    spots: Vec<Spot>,
    spots_for: Option<(String, PlaceFilter, usize, bool, bool)>,
    pub spot: Option<Spot>,
    spot_shown: Option<Spot>,
    pub spots_scroll: f32,
    pub slot: usize,
    /// Me: the powers, cloak and PK state as last sent. The client cannot see which is in force,
    /// so a check box shows what it last sent and a click sends the other.
    powers: [bool; POWERS.len()],
    cloak: usize,
    pk: usize,
    pub faction: usize,
    /// Players: the inner tab shown, what Give gives, the access level chosen.
    pub players_tab: usize,
    pub give: usize,
    pub access: usize,
    online_scroll: f32,
    /// Selection: what Adjust changes.
    pub adjust_kind: usize,
    inspect_scroll: f32,
    /// Server: the property kind, whether weather and light are set everywhere, and the logins
    /// as last sent.
    pub property_kind: usize,
    pub everywhere: bool,
    logins: Option<bool>,
    reports_scroll: f32,
    /// Commands: the group kept, the command chosen.
    pub group: Option<AdminGroup>,
    chosen: Option<&'static AdminCommand>,
    list_scroll: f32,
    results_scroll: f32,
    /// The world speaks the November 1999 client's protocol.
    pub wire_1999: bool,
}

impl AdminWindow {
    /// What field `id` holds.
    #[must_use]
    pub fn field(&self, id: u32) -> &str {
        self.fields.get(&id).map_or("", String::as_str)
    }

    pub fn set_field(&mut self, id: u32, text: &str) {
        self.fields.insert(id, text.to_owned());
    }

    /// Spawn keeps only `only`.
    pub fn set_only(&mut self, only: Only) {
        self.only = only;
    }

    /// The players `@listplayers` last named.
    #[must_use]
    pub fn online(&self) -> &[String] {
        &self.online
    }

    /// What Travel found, in its list's order.
    #[must_use]
    pub fn spots(&self) -> &[Spot] {
        &self.spots
    }

    /// What the last command's replies have been.
    #[must_use]
    pub fn replies(&self) -> &[String] {
        self.sent.as_ref().map_or(&[], |s| s.replies.as_slice())
    }

    /// Send `lines`, the appraisal first when they act on `target`.
    pub(super) fn send(
        &mut self,
        lines: &[String],
        target: Option<ObjectId>,
        now: f64,
        out: &mut Outcome,
    ) {
        let lines: Vec<String> = if self.wire_1999 {
            lines.iter().flat_map(|l| lines_on_1999(l)).collect()
        } else {
            lines.to_vec()
        };
        let lines = lines.as_slice();
        if let Some(id) = target {
            out.requests.push(UiRequest::CancelAppraisal);
            out.requests.push(UiRequest::Appraise(id));
        }
        for text in lines {
            out.requests.push(UiRequest::ChatLineOnBehalf {
                text: text.clone(),
                window: 0,
            });
        }
        self.notice = None;
        self.results_scroll = 0.0;
        self.sent = Some(Sent {
            line: lines.join("  then  "),
            at: now,
            last_reply: now,
            replies: Vec::new(),
        });
    }

    /// Take this frame's chat: the replies to what was sent, and the two replies the window uses.
    fn hear(&mut self, lines: &[ChatLine], now: f64) {
        for l in lines {
            let reply = matches!(
                u32::from(l.chat_type),
                text_type::DEFAULT
                    | text_type::SYSTEM
                    | text_type::MAGIC
                    | text_type::HELP
                    | text_type::WORLD_BROADCAST
                    | text_type::LOCAL_ERROR
            );
            for line in l.text.lines() {
                let line = without_stamp(line);
                self.hear_online(line);
                if self.location_wanted {
                    if let Some(at) = line.find("Your location is: ") {
                        let location = line[at + "Your location is: ".len()..].trim();
                        self.set_field(field::PLACE, location);
                        self.location_wanted = false;
                    }
                }
                if !reply {
                    continue;
                }
                if let Some(s) = &mut self.sent {
                    if now - s.last_reply <= REPLY_SECONDS && s.replies.len() < MAX_REPLIES {
                        s.replies.push(line.to_owned());
                        s.last_reply = now;
                    }
                }
            }
        }
    }

    /// One line of `@listplayers`: `name : account id`, each player, then the total.
    fn hear_online(&mut self, line: &str) {
        let Some(coming) = &mut self.online_coming else {
            return;
        };
        if line.contains("Total connected Players:") {
            self.online = self.online_coming.take().unwrap_or_default();
        } else if let Some((name, id)) = line.rsplit_once(" : ") {
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                coming.push(name.trim().to_owned());
            }
        }
    }

    fn remember_spawn(&mut self, wcid: Option<u32>, name: &str) {
        self.recent_spawns
            .retain(|(id, n)| (*id, n.as_str()) != (wcid, name));
        self.recent_spawns.insert(0, (wcid, name.to_owned()));
        self.recent_spawns.truncate(RECENT_MAX);
    }

    /// The test kits this world's server has.
    fn kits(&self) -> Vec<(&'static str, &'static str)> {
        KITS.into_iter()
            .filter(|(_, verb)| !gone(self.wire_1999, &format!("@{verb}")))
            .collect()
    }

    /// A dropdown's choices, and the one chosen.
    fn menu_names(&self, menu: Menu) -> (Vec<&'static str>, usize) {
        let firsts = |list: &[(&'static str, &'static str)]| -> Vec<&'static str> {
            list.iter().map(|(name, _)| *name).collect()
        };
        match menu {
            Menu::Only => (
                ONLY_NAMES.to_vec(),
                Only::ALL.iter().position(|o| *o == self.only).unwrap_or(0),
            ),
            Menu::Places => (
                PlaceFilter::ALL.map(PlaceFilter::name).to_vec(),
                PlaceFilter::ALL
                    .iter()
                    .position(|o| *o == self.place_filter)
                    .unwrap_or(0),
            ),
            Menu::Kit => (firsts(&self.kits()), self.kit),
            Menu::Slot => (SLOTS.to_vec(), self.slot),
            Menu::Faction => (firsts(&FACTIONS), self.faction),
            Menu::Give => (firsts(&GIVE), self.give),
            Menu::Access => (LEVELS.to_vec(), self.access),
            Menu::Adjust => (firsts(&ADJUST_KINDS), self.adjust_kind),
            Menu::Property => (firsts(&PROPERTY_KINDS), self.property_kind),
            Menu::Group => (
                std::iter::once("All Groups")
                    .chain(AdminGroup::ALL.map(AdminGroup::name))
                    .collect(),
                self.group
                    .and_then(|g| AdminGroup::ALL.iter().position(|o| *o == g))
                    .map_or(0, |n| n + 1),
            ),
        }
    }

    /// Choice `n` of `menu` made.
    fn choose(&mut self, menu: Menu, n: usize) {
        match menu {
            Menu::Only => {
                self.only = Only::ALL.get(n).copied().unwrap_or_default();
                self.found_scroll = 0.0;
            }
            Menu::Places => {
                self.place_filter = PlaceFilter::ALL.get(n).copied().unwrap_or_default();
                self.spots_scroll = 0.0;
            }
            Menu::Kit => self.kit = n,
            Menu::Slot => self.slot = n,
            Menu::Faction => self.faction = n,
            Menu::Give => self.give = n,
            Menu::Access => self.access = n,
            Menu::Adjust => self.adjust_kind = n,
            Menu::Property => self.property_kind = n,
            Menu::Group => {
                self.group = n
                    .checked_sub(1)
                    .and_then(|g| AdminGroup::ALL.get(g).copied());
                self.list_scroll = 0.0;
            }
        }
    }
}

/// Whether a world's server has nothing for `line`, so its control is left out: only a world
/// speaking the 1999 protocol lacks any.
fn gone(wire_1999: bool, line: &str) -> bool {
    wire_1999 && admin_on_1999(line) == On1999::Missing
}

/// The key page's rows, without the Admin window's key for anyone but an administrator.
pub fn offer_admin_key(keys: &mut crate::ui::game::KeyBindingsView, is_admin: bool) {
    if !is_admin {
        let admin = pyreal_client_contract::actions::pyreal::TOGGLE_ADMIN_WINDOW.0;
        keys.rows.retain(|r| r.action != admin);
    }
}

/// A chat line without the timestamp a player's options may put in front of it.
fn without_stamp(line: &str) -> &str {
    match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
        Some((_, rest)) => rest,
        None => line,
    }
}

/// A place in the world as `@tele` reads it, to about a quarter of a metre: `37.312s,67.041w`.
fn exact_place(ns: f64, ew: f64) -> String {
    format!(
        "{:.3}{},{:.3}{}",
        ns.abs(),
        if ns >= 0.0 { 'n' } else { 's' },
        ew.abs(),
        if ew >= 0.0 { 'e' } else { 'w' }
    )
}

/// A place in the world as a person reads it: `37.3S, 67.0W`.
fn shown_place(ns: f64, ew: f64) -> String {
    format!(
        "{:.1}{}, {:.1}{}",
        ns.abs(),
        if ns >= 0.0 { 'N' } else { 'S' },
        ew.abs(),
        if ew >= 0.0 { 'E' } else { 'W' }
    )
}

/// Map coordinates `text` holds and nothing else: `37.3S, 67W`, `37.3s 67w`.
fn typed_coordinates(text: &str) -> Option<(f64, f64)> {
    let (place, rest) = read_place(text.trim())?;
    rest.trim().is_empty().then_some(place)
}

/// Whether `text` is an exact location, as `@loc` words one: `0x7F0401AD [12.3 -28.4 0.0]`.
fn typed_location(text: &str) -> bool {
    let text = text.trim();
    text.len() > 2 && text.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("0x"))
}

/// Where `(ns, ew)` is from the nearest town of `places`, in words: `South of Zaikhal`.
pub(super) fn near_town(places: &[Place], ns: f64, ew: f64) -> Option<String> {
    let distance = |p: &Place| math::hypot(p.ns - ns, p.ew - ew);
    let town = places
        .iter()
        .filter(|p| p.kind == PlaceKind::Town)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    let (north, east) = (ns - town.ns, ew - town.ew);
    if math::hypot(north, east) < 1.0 {
        return Some(format!("In {}", town.name));
    }
    const WAYS: [&str; 8] = [
        "East",
        "Northeast",
        "North",
        "Northwest",
        "West",
        "Southwest",
        "South",
        "Southeast",
    ];
    let turn = math::atan2(north, east).rem_euclid(std::f64::consts::TAU);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let way = ((turn / std::f64::consts::FRAC_PI_4).round() as usize) % 8;
    Some(format!("{} of {}", WAYS[way], town.name))
}

/// A value that must reach the server as one word: in double quotes when it has spaces. The
/// server's line has no way to hold a double quote, so none is kept.
fn one_word(value: &str) -> String {
    let value: Vec<&str> = value.split(' ').filter(|w| !w.is_empty()).collect();
    let value = value.join(" ").replace('"', "");
    if value.contains(' ') {
        format!("\"{value}\"")
    } else {
        value
    }
}

/// Optional words in order, as far as they go; `None` for a later one given without an earlier.
fn in_order(words: &[&str]) -> Option<String> {
    let given = words
        .iter()
        .rposition(|w| !w.is_empty())
        .map_or(0, |n| n + 1);
    if words[..given].iter().any(|w| w.is_empty()) {
        return None;
    }
    Some(words[..given].join(" "))
}

/// Whether `text` is a number no less than zero.
fn is_count(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `@<verb> <what>` making `amount` with the look given: the amount left off at one with no look,
/// and `None` for a shade without a palette.
fn make_line(verb: &str, what: &str, amount: u32, palette: &str, shade: &str) -> Option<String> {
    if amount == 1 && palette.is_empty() && shade.is_empty() {
        return Some(format!("@{verb} {what}"));
    }
    let amount = amount.to_string();
    let details = in_order(&[&amount, palette, shade])?;
    Some(format!("@{verb} {what} {details}"))
}

/// A control's command, and whether its boxes are filled in enough to send it.
#[derive(Debug, Clone, Default)]
struct Cmd {
    line: String,
    ready: bool,
}

impl From<Option<String>> for Cmd {
    fn from(line: Option<String>) -> Self {
        Self {
            ready: line.is_some(),
            line: line.unwrap_or_default(),
        }
    }
}

/// The line a form builds, ready when all it needs is given.
fn given(enough: bool, line: impl FnOnce() -> String) -> Cmd {
    Cmd {
        line: line(),
        ready: enough,
    }
}

/// A small picture: one of the interface's own pieces, a place's mark, or an icon of the game's.
#[derive(Debug, Clone, Copy)]
enum Mark {
    Piece(&'static str),
    Place(PlaceKind),
    Icon(Option<u32>),
}

/// The window's drawing: everything a page's rows need, and where the next one goes.
struct Form<'f, 'p, 'c> {
    p: &'f mut Painter<'p>,
    ctx: &'f mut Ctx<'c>,
    a: &'f mut AdminWindow,
    typing: &'f mut u32,
    out: &'f mut Outcome,
    target: Option<ObjectId>,
    left: f32,
    right: f32,
    x: f32,
    y: f32,
}

impl Form<'_, '_, '_> {
    fn dim(&self) -> TextStyle {
        TextStyle::new(Family::Body, 12.0, self.ctx.colours.dim()).edge(self.ctx.colours.edge())
    }

    fn text_style(&self) -> TextStyle {
        TextStyle::new(Family::Body, 13.0, self.ctx.colours.text()).edge(self.ctx.colours.edge())
    }

    fn gold(&self) -> TextStyle {
        TextStyle::new(Family::Body, 13.0, self.ctx.colours.heading()).edge(self.ctx.colours.edge())
    }

    /// Lay out from here on between `left` and `right`, from `y` down.
    fn area(&mut self, left: f32, right: f32, y: f32) {
        (self.left, self.right, self.x, self.y) = (left, right, left, y);
    }

    /// The next row, unless this one is still empty.
    fn row(&mut self) {
        if self.x > self.left {
            self.x = self.left;
            self.y += ROW * self.p.scale;
        }
    }

    /// A rectangle `w` wide (layout units) on this row, or the next if it does not fit.
    fn slot(&mut self, w: f32) -> Rect {
        let k = self.p.scale;
        let w = w * k;
        if self.x > self.left && self.x + w > self.right + 0.5 {
            self.row();
        }
        let r = Rect::new(self.x, self.y, w, CONTROL_H * k);
        self.x += w + 5.0 * k;
        self.a.laid_out.push(r);
        r
    }

    /// How many rows buttons for `groups` take across `room` (layout units), each group starting
    /// a row of its own.
    fn rows_for(&self, groups: &[&[&str]], room: f32) -> f32 {
        let mut rows = 0.0;
        for group in groups {
            let mut x = room;
            for label in *group {
                let w = self.width(label);
                if x > 0.0 && x + w > room {
                    rows += 1.0;
                    x = 0.0;
                }
                x += w + 5.0;
            }
        }
        rows
    }

    /// What is left of this row after `keep` (layout units), in layout units.
    fn rest(&self, keep: f32) -> f32 {
        ((self.right - self.x) / self.p.scale - keep).max(40.0)
    }

    /// A card over `r` headed by `mark` and `title`; what follows is laid out inside it. Its
    /// inside.
    fn card(&mut self, r: Rect, mark: Mark, title: &str) -> Rect {
        let k = self.p.scale;
        kit::card(self.p, r);
        self.a.cards.push(r);
        let inner = Rect::new(
            r.x + 14.0 * k,
            r.y + 10.0 * k,
            r.w - 28.0 * k,
            r.h - 20.0 * k,
        );
        let head = self.title(inner, mark, title);
        self.a.laid_out.push(head);
        self.area(inner.x, inner.right(), inner.y + 26.0 * k);
        inner
    }

    /// A heading in the card font: `mark` and `title` from the top left of `r`; where it went.
    fn title(&mut self, r: Rect, mark: Mark, title: &str) -> Rect {
        let k = self.p.scale;
        let style = TextStyle::new(Family::Heading, 17.0, self.ctx.colours.heading())
            .edge(self.ctx.colours.edge());
        let side = 18.0 * k;
        let text = self.p.fit(&style, title, (r.w - side - 6.0 * k).max(0.0));
        let w = self.p.measure(&style, &text);
        draw_mark(self.p, mark, Rect::new(r.x, r.y + 2.0 * k, side, side));
        let at = Rect::new(r.x + side + 6.0 * k, r.y, w + 1.0, 22.0 * k);
        self.p.text_in(&style, at, Align::Left, &text);
        Rect::new(r.x, r.y, at.right() - r.x, at.h)
    }

    fn caption(&mut self, text: &str, w: f32) {
        let r = self.slot(w);
        let style = self.dim();
        let text = self.p.fit(&style, text, r.w);
        self.p.text_in(&style, r, Align::Left, &text);
    }

    /// A box `w` wide, and what it holds with the spaces round it gone. Empty, it shows `hint`.
    fn field(&mut self, id: u32, hint: &str, w: f32) -> String {
        let r = self.slot(w);
        self.a.boxes.push((id, r));
        let text = self.a.fields.entry(id).or_default();
        kit::text_box_holding(self.p, self.ctx, r, text, self.typing, id, Align::Left, 200);
        let text = text.trim().to_owned();
        if text.is_empty() && *self.typing != id {
            let k = self.p.scale;
            let style = self.dim();
            let hint = self.p.fit(&style, hint, r.w - 12.0 * k);
            self.p
                .text_in(&style, r.offset(8.0 * k, 0.0), Align::Left, &hint);
        }
        text
    }

    /// A search box `w` wide with the kit's Clear button (Escape clears it too), what it holds,
    /// and whether Enter was pressed in it.
    fn filter(&mut self, id: u32, hint: &str, w: f32) -> (String, bool) {
        let r = self.slot(w);
        self.a.boxes.push((id, r));
        let text = self.a.fields.entry(id).or_default();
        let entered = kit::filter_box(self.p, self.ctx, r, text, self.typing, id, hint);
        (text.trim().to_owned(), entered)
    }

    /// [`Self::field`], holding `first` until the player changes it.
    fn field_from(&mut self, id: u32, first: &str, hint: &str, w: f32) -> String {
        self.a.fields.entry(id).or_insert_with(|| first.to_owned());
        self.field(id, hint, w)
    }

    /// The text box holding the keyboard.
    fn typing_field(&self) -> u32 {
        *self.typing
    }

    /// A control's width for `label`, in layout units.
    fn width(&self, label: &str) -> f32 {
        (kit::button_label_width(self.p, label) / self.p.scale + 18.0).max(42.0)
    }

    /// Whether the dangerous control sending `key` was pressed once and waits for the second.
    fn armed(&mut self, key: Option<&str>) -> bool {
        let now = self.ctx.time;
        if self.a.armed.as_ref().is_some_and(|(_, until)| now > *until) {
            self.a.armed = None;
        }
        key.is_some_and(|key| self.a.armed.as_ref().is_some_and(|(k, _)| k == key))
    }

    /// A press on a control sending `lines`: sent, unless it is dangerous and this is the first
    /// press. Whether it was sent.
    fn fire(
        &mut self,
        pressed: bool,
        lines: Option<Vec<String>>,
        danger: bool,
        armed: bool,
        target: Option<ObjectId>,
    ) -> bool {
        let (true, Some(lines)) = (pressed, lines) else {
            return false;
        };
        let now = self.ctx.time;
        if danger && !armed {
            self.a.armed = Some((lines.join("\n"), now + ARMED_SECONDS));
            return false;
        }
        self.a.armed = None;
        self.a.send(&lines, target, now, self.out);
        true
    }

    /// A button sending `lines`, when it has them, green when `go`. A dangerous one takes a
    /// second press.
    fn button(
        &mut self,
        label: &str,
        lines: Option<Vec<String>>,
        danger: bool,
        target: Option<ObjectId>,
        go: bool,
    ) -> bool {
        let key = lines.as_ref().map(|l| l.join("\n"));
        let armed = self.armed(key.as_deref());
        let w = if danger {
            self.width(label).max(self.width(AGAIN))
        } else {
            self.width(label)
        };
        let r = self.slot(w);
        if let Some(key) = key {
            self.a.offered.push((key, r));
        }
        let enabled = lines.is_some();
        let pressed = if armed {
            kit::button_lit(self.p, self.ctx, r, AGAIN, enabled, true)
        } else if go {
            kit::button_go(self.p, self.ctx, r, label, enabled)
        } else {
            kit::button(self.p, self.ctx, r, label, enabled)
        };
        if danger && enabled {
            self.p.outline(r, self.p.scale, DANGER_RULE);
        }
        self.fire(pressed, lines, danger, armed, target)
    }

    /// Whether this world's server has nothing for `line`, so its control is left out.
    fn gone(&self, line: &str) -> bool {
        gone(self.a.wire_1999, line)
    }

    /// A button sending `cmd`, left out where the server has nothing for it.
    fn command(&mut self, label: &str, cmd: Cmd, danger: bool, target: Option<ObjectId>) -> bool {
        if self.gone(&cmd.line) {
            return false;
        }
        self.button(
            label,
            cmd.ready.then(|| vec![cmd.line]),
            danger,
            target,
            false,
        )
    }

    /// A button sending `line`.
    fn act(&mut self, label: &str, line: impl Into<Cmd>) -> bool {
        self.command(label, line.into(), false, None)
    }

    /// A button sending `line`, after a second press.
    fn risky(&mut self, label: &str, line: impl Into<Cmd>) -> bool {
        self.command(label, line.into(), true, None)
    }

    /// A button sending `line`, about the selection, there being one.
    fn on_target(&mut self, label: &str, line: impl Into<Cmd>, danger: bool) {
        let target = self.target;
        let mut cmd = line.into();
        cmd.ready &= target.is_some();
        self.command(label, cmd, danger, target);
    }

    /// Link text: where it went, and whether it was clicked. Dim and still when not `enabled`.
    fn link_at(&mut self, label: &str, enabled: bool) -> (Rect, bool) {
        let k = self.p.scale;
        let style = TextStyle::new(Family::Body, 12.0, self.ctx.colours.heading())
            .edge(self.ctx.colours.edge());
        let text_w = self.p.measure(&style, label);
        let r = self.slot(text_w / k + 4.0);
        let over = enabled && self.ctx.over(&r);
        let colour = if !enabled {
            self.ctx.colours.dim()
        } else if over {
            LINK_LIT
        } else {
            self.ctx.colours.heading()
        };
        let style = style.colour(colour);
        let h = self.p.line_height(&style);
        let y = (r.y + (r.h - h) / 2.0).round();
        self.p.text(&style, r.x, y, label);
        self.p
            .fill(Rect::new(r.x, y + h - 1.0 * k, text_w, k.max(1.0)), colour);
        (r, over && self.ctx.input.clicked(&r))
    }

    /// Link text for the window itself: `true` when clicked.
    fn link(&mut self, label: &str, enabled: bool) -> bool {
        self.link_at(label, enabled).1
    }

    /// Link text sending `line`, left out where the server has nothing for it.
    fn link_to(&mut self, label: &str, line: &str) -> bool {
        if self.gone(line) {
            return false;
        }
        let (r, clicked) = self.link_at(label, true);
        self.a.offered.push((line.to_owned(), r));
        self.fire(clicked, Some(vec![line.to_owned()]), false, false, None)
    }

    /// A check box named `label`, ticked while `on`: a click sends `line`. Greyed where the server
    /// has nothing for `line`. Whether it was sent.
    fn check(&mut self, label: &str, on: bool, line: &str) -> bool {
        let k = self.p.scale;
        let style = self.text_style();
        let w = self.p.measure(&style, label) / k + 32.0;
        let r = self.slot(w);
        if self.gone(line) {
            let dim = self.dim();
            kit::check_row_greyed(self.p, r, on, &dim, label);
            return false;
        }
        self.a.offered.push((line.to_owned(), r));
        let clicked = kit::check_row(self.p, self.ctx, r, on, &style, label).is_some();
        self.fire(clicked, Some(vec![line.to_owned()]), false, false, None)
    }

    /// A radio named `label`, set while `on`. A click sends `line` when given, a dangerous one
    /// after a second click, and is left out where the server has nothing for it. Whether it was
    /// clicked, and sent where it sends.
    fn radio(&mut self, label: &str, on: bool, line: Option<&str>, danger: bool) -> bool {
        if line.is_some_and(|l| self.gone(l)) {
            return false;
        }
        let k = self.p.scale;
        let armed = self.armed(line);
        let style = self.text_style();
        let longest = if danger && line.is_some() {
            self.p
                .measure(&style, label)
                .max(self.p.measure(&style, AGAIN))
        } else {
            self.p.measure(&style, label)
        };
        let r = self.slot(longest / k + RADIO_ROOM);
        if let Some(line) = line {
            self.a.offered.push((line.to_owned(), r));
        }
        let mut clicked = kit::radio(self.p, self.ctx, r, on);
        let label_r = Rect::new(r.x + 24.0 * k, r.y, r.w - 24.0 * k, r.h);
        let shown = if armed { AGAIN } else { label };
        let style = if armed { self.gold() } else { style };
        self.p.text_in(&style, label_r, Align::Left, shown);
        clicked |= self.ctx.over(&label_r) && self.ctx.input.clicked(&label_r);
        match line {
            Some(line) => self.fire(clicked, Some(vec![line.to_owned()]), danger, armed, None),
            None => clicked,
        }
    }

    /// A radio's width for `label`, in layout units.
    fn radio_w(&self, label: &str) -> f32 {
        let style = self.text_style();
        self.p.measure(&style, label) / self.p.scale + RADIO_ROOM
    }

    /// A dropdown box `w` wide showing `menu`'s choice: a click opens its list or shuts it.
    fn dropdown(&mut self, menu: Menu, w: f32) -> Rect {
        let (names, at) = self.a.menu_names(menu);
        let r = self.slot(w);
        let open = self.a.menu.is_some_and(|(m, ..)| m == menu);
        let shown = names.get(at).copied().unwrap_or("");
        self.a.dropdowns.push((shown.to_owned(), r));
        if kit::dropdown_box(self.p, self.ctx, r, shown, open, !names.is_empty()) {
            self.a.menu = if open { None } else { Some((menu, r, 0)) };
        }
        r
    }

    /// A well over `r` of report rows, each its name in gold and what it shows beside it: a click
    /// sends its line, about `target` when given. Rows dim when not `enabled`; a row whose line
    /// the server lacks is left out. `scroll` is how far the well is scrolled.
    fn reports(
        &mut self,
        r: Rect,
        rows: &[(String, String, String)],
        target: Option<ObjectId>,
        enabled: bool,
        scroll: &mut f32,
    ) {
        let k = self.p.scale;
        kit::well(self.p, r);
        self.a.laid_out.push(r);
        let rows: Vec<&(String, String, String)> =
            rows.iter().filter(|(.., line)| !self.gone(line)).collect();
        let inner = r.inset(4.0 * k);
        let row_h = LIST_ROW * k;
        #[allow(clippy::cast_precision_loss)]
        let content = rows.len() as f32 * row_h;
        let offset = kit::scroll(self.p, self.ctx, inner, content, scroll);
        let bar = scroll_room(self.p, inner, content);
        let name_style = if enabled { self.gold() } else { self.dim() };
        let dim = self.dim();
        let name_w = 120.0 * k;
        self.p.list.push_clip(inner);
        let mut pressed = None;
        for (n, (name, about, line)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let row = Rect::new(
                inner.x,
                inner.y + n as f32 * row_h - offset,
                inner.w - bar,
                row_h,
            );
            if row.bottom() < inner.y || row.y > inner.bottom() {
                continue;
            }
            if n % 2 == 1 {
                self.p.fill(row, 0x10FF_FFFF);
            }
            let over = enabled && self.ctx.over(&row) && self.ctx.over(&inner);
            if over {
                self.p.fill(row, 0x20FF_FFFF);
            }
            let name_r = Rect::new(row.x + 6.0 * k, row.y, name_w - 6.0 * k, row.h);
            let shown = self.p.fit(&name_style, name, name_r.w);
            self.p.text_in(&name_style, name_r, Align::Left, &shown);
            let about_r = Rect::new(row.x + name_w, row.y, row.w - name_w - 6.0 * k, row.h);
            let shown = self.p.fit(&dim, about, about_r.w);
            self.p.text_in(&dim, about_r, Align::Left, &shown);
            self.a.rows.push((name.clone(), row));
            if enabled {
                self.a.offered.push((line.clone(), row));
                if over && self.ctx.input.clicked(&row) {
                    pressed = Some(line.clone());
                }
            }
        }
        self.p.list.pop_clip();
        if let Some(line) = pressed {
            self.fire(true, Some(vec![line]), false, false, target);
        }
    }
}

/// One row of a pick list: its picture, its name and the line under it, the column before the
/// last, and the last.
struct PickRow {
    mark: Mark,
    name: String,
    about: String,
    column: String,
    last: String,
}

/// A pick list in the well `list`, `count` rows long, each drawn from `row`: `picked` lit, and
/// brought into sight when `moved`; `scroll` is how far it is scrolled. The row clicked, and
/// whether it was clicked twice.
fn pick_list(
    f: &mut Form<'_, '_, '_>,
    list: Rect,
    count: usize,
    picked: Option<usize>,
    moved: bool,
    scroll: &mut f32,
    row: &dyn Fn(usize) -> PickRow,
) -> Option<(usize, bool)> {
    let k = f.p.scale;
    kit::well(f.p, list);
    f.a.laid_out.push(list);
    let inner = list.inset(4.0 * k);
    let style = f.text_style();
    let dim = f.dim();
    let column_style =
        TextStyle::new(Family::Body, 12.0, f.ctx.colours.heading()).edge(f.ctx.colours.edge());
    let row_h = PICK_ROW * k;
    #[allow(clippy::cast_precision_loss)]
    let content = count as f32 * row_h;
    // The picked row brought into sight when the pick changes, and left for the wheel after.
    if let Some(at) = picked.filter(|_| moved) {
        #[allow(clippy::cast_precision_loss)]
        let y = at as f32 * row_h;
        if y < *scroll {
            *scroll = y;
        } else if y + row_h > *scroll + inner.h {
            *scroll = y + row_h - inner.h;
        }
    }
    let offset = kit::scroll(f.p, f.ctx, inner, content, scroll);
    let bar = scroll_room(f.p, inner, content);
    f.p.list.push_clip(inner);
    let mut hit = None;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = (offset / row_h).floor().max(0.0) as usize;
    for n in first..count {
        #[allow(clippy::cast_precision_loss)]
        let r = Rect::new(
            inner.x,
            inner.y + n as f32 * row_h - offset,
            inner.w - bar,
            row_h,
        );
        if r.y > inner.bottom() {
            break;
        }
        let this = row(n);
        let on = picked == Some(n);
        if n % 2 == 1 {
            f.p.fill(r, 0x10FF_FFFF);
        }
        let over = f.ctx.over(&r) && f.ctx.over(&inner);
        if on {
            kit::list_highlight(f.p, r, true);
        } else if over {
            f.p.fill(r, 0x20FF_FFFF);
        }
        let icon = Rect::new(r.x + 4.0 * k, r.y + 3.0 * k, 28.0 * k, 28.0 * k);
        draw_mark(f.p, this.mark, icon);
        let last_w = 64.0 * k;
        let last_r = Rect::new(r.right() - last_w - 6.0 * k, r.y, last_w, r.h);
        f.p.text_in(&dim, last_r, Align::Right, &this.last);
        let column_r = Rect::new(last_r.x - 104.0 * k, r.y, 100.0 * k, r.h);
        let column = f.p.fit(&column_style, &this.column, column_r.w);
        f.p.text_in(&column_style, column_r, Align::Right, &column);
        let text_x = icon.right() + 8.0 * k;
        let text_w = column_r.x - text_x - 6.0 * k;
        let name = f.p.fit(&style, &this.name, text_w);
        f.p.text_in(
            &style,
            Rect::new(text_x, r.y + 1.0 * k, text_w, 17.0 * k),
            Align::Left,
            &name,
        );
        let about = f.p.fit(&dim, &this.about, text_w);
        f.p.text_in(
            &dim,
            Rect::new(text_x, r.y + 17.0 * k, text_w, 15.0 * k),
            Align::Left,
            &about,
        );
        f.a.rows.push((this.name, r));
        if over && f.ctx.input.double_clicked(&r) {
            hit = Some((n, true));
        } else if over && f.ctx.input.clicked(&r) {
            hit = Some((n, false));
        }
    }
    f.p.list.pop_clip();
    hit
}

/// The pick moved by Up and Down while the search box `id` has the keyboard, through `count`
/// rows.
fn arrow_keys(f: &mut Form<'_, '_, '_>, id: u32, at: Option<usize>, count: usize) -> Option<usize> {
    if f.typing_field() != id || count == 0 {
        return at;
    }
    let mut at = at;
    if f.ctx.input.take_key(vk::DOWN) {
        at = Some(at.map_or(0, |a| (a + 1).min(count - 1)));
    }
    if f.ctx.input.take_key(vk::UP) {
        at = Some(at.map_or(0, |a| a.saturating_sub(1)));
    }
    at
}

/// A small picture in `r`.
fn draw_mark(p: &mut Painter<'_>, mark: Mark, r: Rect) {
    match mark {
        Mark::Piece(name) => {
            if let Some(s) = p.piece(name) {
                let side = r.w.min(r.h).min(22.0 * p.scale);
                let at = Rect::new(
                    r.x + (r.w - side) / 2.0,
                    r.y + (r.h - side) / 2.0,
                    side,
                    side,
                );
                p.sprite(&s, at, WHITE);
            }
        }
        Mark::Place(kind) => place_mark(p, kind, r),
        Mark::Icon(icon) => {
            if let Some(s) = icon.and_then(|d| p.art.ac_icon(d)) {
                p.sprite(&s, r, WHITE);
            }
        }
    }
}

/// A place's mark in `r`: a square in the colour the map marks its kind with.
fn place_mark(p: &mut Painter<'_>, kind: PlaceKind, r: Rect) {
    let k = p.scale;
    let side = (14.0 * k).min(r.w);
    let mark = Rect::new(
        r.x + (r.w - side) / 2.0,
        r.y + (r.h - side) / 2.0,
        side,
        side,
    );
    p.fill(mark, kind.colour());
    p.outline(mark, k, 0xFF00_0000);
}

/// The room a scrolling list's bar takes along its right edge, with a gap, when it has one.
fn scroll_room(p: &Painter<'_>, area: Rect, content: f32) -> f32 {
    let k = p.scale;
    if content <= area.h {
        return 0.0;
    }
    kit::scrollbar_width(p).map_or(10.0, |w| w + 4.0) * k
}

/// A card's height for `rows` rows of controls under its title, in layout units.
fn card_h(rows: f32) -> f32 {
    42.0 + ROW * rows
}

/// `r` split into a left part and a right part `right` wide, `gap` apart.
fn split(r: Rect, right: f32, gap: f32) -> (Rect, Rect) {
    let left = Rect::new(r.x, r.y, r.w - right - gap, r.h);
    (left, Rect::new(left.right() + gap, r.y, right, r.h))
}

/// `r`'s top `h`, and what is left under it after `gap`.
fn top_of(r: Rect, h: f32, gap: f32) -> (Rect, Rect) {
    let h = h.min(r.h);
    (
        Rect::new(r.x, r.y, r.w, h),
        Rect::new(r.x, r.y + h + gap, r.w, (r.h - h - gap).max(0.0)),
    )
}

/// What the map's Teleport button's tooltip says, before it is pressed and while it waits.
const TELEPORT_HOW: &str = "Press it, then click the map where you want to go.";
const TELEPORT_STOP: &str = "Press it to stop choosing a place.";

impl Windows {
    /// Every frame, open or not: the flag decides whether there is a window at all, and the
    /// replies are heard while it is closed too.
    pub(super) fn follow_admin(&mut self, ctx: &mut Ctx<'_>, state: &GameState) {
        if !state.is_admin {
            if self.admin.allowed || self.is_open(WindowId::Admin) {
                self.close(WindowId::Admin);
                self.admin = AdminWindow::default();
            }
            if field::RANGE.contains(&self.typing_field) {
                self.typing_field = 0;
            }
            return;
        }
        self.admin.allowed = true;
        self.admin.wire_1999 = state.wire_1999;
        // Escape lets an armed teleport go before it closes a window.
        if self.admin.map_armed && (!state.in_world || ctx.input.take_key(vk::ESCAPE)) {
            self.admin.map_armed = false;
        }
        if !self.is_open(WindowId::Admin) && field::RANGE.contains(&self.typing_field) {
            self.typing_field = 0;
        }
        self.admin.hear(&state.new_chat, ctx.time);
    }

    /// The map's Teleport button, a portal, for an administrator: once pressed, the next press on the
    /// picture sends them there. `at` is the button's place over the map, and the map's picture.
    pub(super) fn map_teleport(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        at: (Rect, Rect),
        out: &mut Outcome,
    ) {
        const CANCEL: &str = "Cancel Teleport";
        let (button, area) = at;
        self.admin.map_button = None;
        if !state.is_admin {
            return;
        }
        let armed = self.admin.map_armed;
        self.admin.map_button = Some(button);
        self.map_view.bar.push(("Teleport", button));
        // A swirling portal on the button, named by its tooltip.
        let clicked = kit::button_lit(p, ctx, button, "", true, armed);
        let side = (button.h * 0.62).round();
        let glyph = Rect::new(
            (button.x + (button.w - side) / 2.0).round(),
            (button.y + (button.h - side) / 2.0).round(),
            side,
            side,
        );
        crate::ui::hud::glyphs::draw_strokes(
            p,
            crate::ui::hud::glyphs::PORTAL,
            glyph,
            ctx.colours.text(),
        );
        // The world's own aim names the place over it.
        if ctx.over(&button) && state.world_aim.is_none() {
            self.tip = Some(if armed {
                (CANCEL.to_owned(), vec![TELEPORT_STOP.to_owned()])
            } else {
                ("Teleport".to_owned(), vec![TELEPORT_HOW.to_owned()])
            });
        }
        if clicked {
            self.admin.map_armed = !armed;
            return;
        }
        let mouse = ctx.input.mouse;
        let on_control = self
            .map_view
            .overlays
            .iter()
            .any(|r| r.contains(mouse.0, mouse.1));
        if !armed || !ctx.input.hover(&area) || on_control {
            return;
        }
        let (x, y) = self.map_view.on_picture(area, ctx.input.mouse);
        let Some((ns, ew)) = super::map::map_place(x, y) else {
            return;
        };
        let place = shown_place(ns, ew);
        let mut about = vec![place.clone()];
        if let Some((_, why)) = self
            .admin
            .map_refused
            .as_ref()
            .filter(|(at, _)| *at == place)
        {
            about.push((*why).to_owned());
        }
        self.tip = Some(("Teleport Here".to_owned(), about));
        if ctx.over(&area) && ctx.input.clicked(&area) {
            // The ground's height is read on the press alone, not while the pointer moves.
            match super::map_teleport::outdoor_line(p.art, (ns, ew)) {
                Ok(line) => {
                    self.admin.map_armed = false;
                    self.admin.map_refused = None;
                    self.admin.send(&[line], None, ctx.time, out);
                }
                Err(why) => self.admin.map_refused = Some((place, why)),
            }
        }
    }

    /// The armed teleport over the world, for an administrator: the place under the pointer named
    /// beside it, a click going there and a right-click letting it go.
    pub(super) fn world_teleport(&mut self, ctx: &Ctx<'_>, state: &GameState, out: &mut Outcome) {
        let Some(aim) = state
            .world_aim
            .filter(|_| self.admin.map_armed && state.is_admin)
        else {
            return;
        };
        if aim.cancelled {
            self.admin.map_armed = false;
            return;
        }
        const STOP: &str = "Right-click or press Escape to stop.";
        let Some((ns, ew)) = aim.place else {
            self.tip = Some((
                "Teleport".to_owned(),
                vec![
                    "Point at the ground to choose where to go.".to_owned(),
                    STOP.to_owned(),
                ],
            ));
            return;
        };
        self.tip = Some((
            "Teleport Here".to_owned(),
            vec![shown_place(ns, ew), STOP.to_owned()],
        ));
        if aim.clicked {
            self.admin.map_armed = false;
            let line = format!("@tele {}", exact_place(ns, ew));
            self.admin.send(&[line], None, ctx.time, out);
        }
    }

    /// Whether the window shows Spawn, which wants the world's weenie list.
    #[must_use]
    pub fn admin_wants_weenies(&self) -> bool {
        self.admin.allowed && self.is_open(WindowId::Admin) && self.admin.tab == page::SPAWN
    }

    /// The window: the row of tabs, the page shown and the replies under it.
    pub(super) fn admin_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let a = &mut self.admin;
        a.offered.clear();
        a.laid_out.clear();
        a.cards.clear();
        a.rows.clear();
        a.dropdowns.clear();
        a.boxes.clear();
        // An open dropdown's list stands over the page: a press off it shuts it, and nothing
        // under it takes the pointer.
        let occluders = ctx.input.occluders.len();
        if let Some((menu, anchor, _)) = a.menu {
            let count = a.menu_names(menu).0.len();
            if kit::dropdown_dismissed(p, ctx, anchor, count) {
                a.menu = None;
            } else {
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, anchor, count));
            }
        }
        let tabs = Rect::new(body.x, body.y, body.w, 26.0 * k);
        let below = Rect::new(body.x, tabs.bottom(), body.w, body.bottom() - tabs.bottom());
        let shown = a.tab;
        let mut mark = |p: &mut Painter<'_>, i: usize, r: Rect, colour: u32| {
            if let Some(s) = p.piece(PAGE_MARKS[i]) {
                p.sprite(&s, r, colour);
            }
        };
        kit::tabs_on_marked(
            p,
            ctx,
            tabs,
            kit::window_page(p, below),
            &PAGES,
            &mut a.tab,
            &mut mark,
        );
        if a.tab != shown {
            a.menu = None;
        }
        let replies = Rect::new(
            body.x + 2.0 * k,
            body.bottom() - REPLIES_H * k,
            body.w - 4.0 * k,
            REPLIES_H * k,
        );
        a.replies_at = replies;
        let inner = Rect::new(
            body.x + 2.0 * k,
            tabs.bottom() + GAP * k,
            body.w - 4.0 * k,
            replies.y - GAP * k - tabs.bottom() - GAP * k,
        );
        let places = if a.tab == page::TRAVEL {
            self.world_places(p.art, state)
        } else {
            Arc::default()
        };
        let mut f = Form {
            p,
            ctx,
            a: &mut self.admin,
            typing: &mut self.typing_field,
            out,
            target: state.target.as_ref().map(|t| t.id),
            left: inner.x,
            right: inner.right(),
            x: inner.x,
            y: inner.y,
        };
        match f.a.tab {
            page::SPAWN => spawn(&mut f, state, inner),
            page::TRAVEL => travel(&mut f, &places, inner),
            page::ME => myself(&mut f, inner),
            page::SELECTION => selection(&mut f, state, inner),
            page::PLAYERS => players(&mut f, state, inner),
            page::SERVER => server(&mut f, inner),
            _ => all_commands(&mut f, inner),
        }
        replies_well(&mut f, replies);
        open_menu(&mut f, occluders);
    }
}

/// The open dropdown's list, over everything else.
fn open_menu(f: &mut Form<'_, '_, '_>, occluders: usize) {
    f.ctx.input.occluders.truncate(occluders);
    let Some((menu, anchor, mut top)) = f.a.menu else {
        return;
    };
    let (names, at) = f.a.menu_names(menu);
    let chosen = kit::dropdown_list(f.p, f.ctx, anchor, &names, at, &mut top);
    f.a.menu = Some((menu, anchor, top));
    if let Some(n) = chosen {
        f.a.choose(menu, n);
        f.a.menu = None;
    }
}

/// Spawn: the search for something to make, the one picked, and loot and the test kits.
fn spawn(f: &mut Form<'_, '_, '_>, state: &GameState, inner: Rect) {
    let k = f.p.scale;
    let (left, right) = split(inner, RIGHT_W * k, GAP * k);
    let c = f.card(left, Mark::Piece("icon.wand"), "Find Something to Make");
    let w = f.rest(135.0);
    let (query, entered) = f.filter(field::FIND, "A name, an id or a class name", w);
    f.dropdown(Menu::Only, 130.0);
    f.row();
    let list = Rect::new(c.x, f.y, c.w, c.bottom() - f.y - 30.0 * k);
    let weenies = match state.weenies.clone() {
        Some(WeenieListState::Ready(l)) => Ok(l),
        Some(WeenieListState::Failed(why)) => Err(Some(why)),
        _ => Err(None),
    };
    search_weenies(f.a, weenies.as_ref().ok(), &query);
    let count = f.a.found.len();
    let at =
        f.a.picked
            .and_then(|p| f.a.found.iter().position(|w| *w == p));
    let at = arrow_keys(f, field::FIND, at, count);
    f.a.picked = at.and_then(|n| f.a.found.get(n).copied());
    let moved = f.a.picked != f.a.picked_shown;
    f.a.picked_shown = f.a.picked;
    let found = f.a.found.clone();
    let list_of = weenies.as_ref().ok().cloned();
    let typed = query.clone();
    let row = move |n: usize| match found[n] {
        Found::Weenie(wcid) => {
            let w = list_of.as_ref().and_then(|l| l.get(wcid));
            PickRow {
                mark: Mark::Icon(w.and_then(|w| w.icon)),
                name: w.map_or_else(String::new, |w| w.name.clone()),
                about: w.map_or_else(String::new, Weenie::about),
                column: w
                    .and_then(|w| w.level.filter(|_| w.kind == Kind::Creature))
                    .map_or_else(String::new, |l| format!("Level {l}")),
                last: format!("#{wcid}"),
            }
        }
        Found::Typed => PickRow {
            mark: Mark::Piece("icon.wand"),
            name: typed.clone(),
            about: "Make it by its id or class name".to_owned(),
            column: String::new(),
            last: String::new(),
        },
    };
    let mut scroll = f.a.found_scroll;
    let hit = pick_list(f, list, count, at, moved, &mut scroll, &row);
    f.a.found_scroll = scroll;
    if let Some((n, _)) = hit {
        f.a.picked = f.a.found.get(n).copied();
    }
    let status = weenie_status(
        weenies
            .as_ref()
            .map(|l| l.weenies.len())
            .map_err(Option::as_deref),
        query.is_empty(),
    );
    if let Some(text) = status {
        list_status(f, list, count, &text, matches!(weenies, Err(None)));
    }
    let now = entered || hit.is_some_and(|(_, twice)| twice);

    f.area(c.x, c.right(), list.bottom() + 4.0 * k);
    if !f.a.recent_spawns.is_empty() {
        f.caption("Recent", 54.0);
        for (wcid, name) in f.a.recent_spawns.clone() {
            let style = f.dim();
            if f.x + (f.p.measure(&style, &name) + 9.0 * k) > f.right {
                break;
            }
            if f.link(&name, true) {
                f.a.only = Only::All;
                f.a.set_field(field::FIND, &name);
                f.a.picked = Some(wcid.map_or(Found::Typed, Found::Weenie));
            }
        }
    }

    let (pick, loot) = top_of(right, right.h - card_h(4.0) * k - GAP * k, GAP * k);
    match f.a.picked {
        Some(Found::Weenie(wcid)) => {
            if let Some(w) = weenies.as_ref().ok().and_then(|l| l.get(wcid)).cloned() {
                spawn_detail(f, Some(&w), &w.name, pick, now);
            }
        }
        Some(Found::Typed) => spawn_detail(f, None, &query, pick, now),
        None => {
            let c = f.card(pick, Mark::Piece("icon.target"), "Nothing Picked");
            let dim = f.dim();
            let r = Rect::new(c.x, f.y, c.w, 18.0 * k);
            f.p.text_in(&dim, r, Align::Left, "Search, then pick something to make.");
        }
    }
    loot_and_kits(f, loot);
}

/// What Spawn's list says, about the world's list or with nothing typed: `weenies` is the list's
/// length, or why there is none (`None` while it is fetched).
fn weenie_status(weenies: Result<usize, Option<&str>>, no_query: bool) -> Option<String> {
    match (weenies, no_query) {
        (Err(None), _) => Some("Fetching this world's list".to_owned()),
        (Err(Some(why)), _) => Some(format!("{why} Type an id or a class name to make it.")),
        (Ok(n), true) => Some(format!(
            "{} objects available to spawn on this server. Search by name.",
            thousands(n)
        )),
        (Ok(_), false) => None,
    }
}

/// `text` in the well `list`: in its middle when it has no rows, else under them; with the busy
/// mark when `busy`.
fn list_status(f: &mut Form<'_, '_, '_>, list: Rect, rows: usize, text: &str, busy: bool) {
    let k = f.p.scale;
    let dim = f.dim();
    #[allow(clippy::cast_precision_loss)]
    let under = list.y + 4.0 * k + rows as f32 * PICK_ROW * k;
    let r = if rows == 0 {
        list.inset(8.0 * k)
    } else if under + 24.0 * k < list.bottom() {
        Rect::new(
            list.x + 8.0 * k,
            under + 4.0 * k,
            list.w - 16.0 * k,
            20.0 * k,
        )
    } else {
        return;
    };
    let lines = f.p.wrap(&dim, text, r.w);
    #[allow(clippy::cast_precision_loss)]
    let h = lines.len() as f32 * 16.0 * k;
    let top = if rows == 0 {
        r.y + (r.h - h) / 2.0
    } else {
        r.y
    };
    for (n, line) in lines.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let at = Rect::new(r.x, top + n as f32 * 16.0 * k, r.w, 16.0 * k);
        if busy && n == 0 {
            let align = if rows == 0 {
                Align::Centre
            } else {
                Align::Left
            };
            kit::busy_text_in(f.p, &dim, at, align, f.ctx.time, line);
        } else if rows == 0 {
            f.p.text_in(&dim, at, Align::Centre, line);
        } else {
            f.p.text_in(&dim, at, Align::Left, line);
        }
    }
}

/// The search for `query` in `weenies`, run again only when it, the kind or the list changes;
/// what was typed when it finds nothing.
fn search_weenies(a: &mut AdminWindow, weenies: Option<&Arc<WeenieList>>, query: &str) {
    let key = (
        query.to_owned(),
        a.only,
        weenies.map_or(0, |w| Arc::as_ptr(w) as usize),
    );
    if a.found_for.as_ref() == Some(&key) {
        return;
    }
    a.found = if query.is_empty() {
        Vec::new()
    } else {
        weenies.map_or_else(Vec::new, |w| {
            w.search_ranked(query, a.only, FOUND_MAX)
                .into_iter()
                .map(|(_, w)| Found::Weenie(w.wcid))
                .collect()
        })
    };
    if a.found.is_empty() && !query.is_empty() {
        a.found.push(Found::Typed);
    }
    // A new query or kind starts at the top; a list arriving for the same one keeps the place.
    if a.found_for
        .as_ref()
        .is_none_or(|(q, only, _)| (q, *only) != (&key.0, key.1))
    {
        a.found_scroll = 0.0;
        a.picked_shown = None;
    }
    a.found_for = Some(key);
    if a.picked.is_none_or(|p| !a.found.contains(&p)) {
        a.picked = a.found.first().copied();
    }
}

/// The picked weenie, or what was typed (`w` is `None`): its picture, name and ids, how many,
/// under what name and in what look, and the buttons that make it. `now` makes it at once, as
/// its first button would.
fn spawn_detail(f: &mut Form<'_, '_, '_>, w: Option<&Weenie>, name: &str, r: Rect, now: bool) {
    let k = f.p.scale;
    let c = f.card(r, Mark::Piece("icon.target"), name);
    let icon = Rect::new(c.x, f.y, 48.0 * k, 48.0 * k);
    f.a.laid_out.push(icon);
    f.p.fill(icon, 0x6010_0C08);
    if let Some(s) = w.and_then(|w| w.icon).and_then(|d| f.p.art.ac_icon(d)) {
        f.p.sprite(&s, icon, WHITE);
    }
    let text_x = icon.right() + 8.0 * k;
    let text = Rect::new(text_x, icon.y, c.right() - text_x, 48.0 * k);
    f.a.laid_out.push(text);
    let dim = f.dim();
    let lines = match w {
        Some(w) => [
            match w.level.filter(|_| w.kind == Kind::Creature) {
                Some(l) => format!("{}, level {l}", w.about()),
                None => w.about(),
            },
            format!("#{}  {}", w.wcid, w.class_name),
        ],
        None => [
            "Made by its id or class name".to_owned(),
            "The server says whether it knows it".to_owned(),
        ],
    };
    for (n, line) in lines.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let at = Rect::new(
            text.x,
            text.y + 6.0 * k + n as f32 * 17.0 * k,
            text.w,
            17.0 * k,
        );
        let line = f.p.fit(&dim, line, at.w);
        f.p.text_in(&dim, at, Align::Left, &line);
    }
    f.area(c.x, c.right(), icon.bottom() + 8.0 * k);
    f.caption("Amount", 58.0);
    let amount = f.field_from(field::FIND_AMOUNT, "1", "1", 60.0);
    let count = amount
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=10_000).contains(n));
    if count.is_none() {
        f.caption("From 1 to 10,000", 120.0);
    }
    f.row();
    let what = match w {
        Some(w) => w.wcid.to_string(),
        None => name.trim().to_owned(),
    };
    let can_name = !f.gone("@createnamed x 1 y");
    let named = if can_name {
        f.caption("Name", 58.0);
        let w_name = f.rest(0.0);
        let named = f.field(field::FIND_NAME, "Its own", w_name);
        f.row();
        named
    } else {
        String::new()
    };
    f.caption("Look", 58.0);
    let palette = f.field(field::PALETTE, "Palette", 74.0);
    let shade = f.field(field::SHADE, "Shade", 74.0);
    f.row();
    let item = w.is_none_or(|w| w.kind == Kind::Item);
    let is_named = !named.is_empty();
    let pack = count
        .filter(|_| item && !is_named)
        .and_then(|n| make_line("ci", &what, n, &palette, &shade));
    let here = count.and_then(|n| {
        if is_named {
            Some(format!("@createnamed {what} {n} {}", named.trim()))
        } else {
            make_line("create", &what, n, &palette, &shade)
        }
    });
    let mut sent = false;
    if item {
        sent |= f.act("Put In Pack", pack.clone());
    }
    let here_label = if w.is_some_and(|w| w.kind == Kind::Item) {
        "Drop Here"
    } else {
        "Spawn Here"
    };
    sent |= f.act(here_label, here.clone());
    if now && !sent {
        if let Some(line) = if item && !is_named { pack } else { here } {
            if !f.gone(&line) {
                let at = f.ctx.time;
                f.a.send(&[line], None, at, f.out);
                sent = true;
            }
        }
    }
    if sent {
        f.a.remember_spawn(w.map(|w| w.wcid), name.trim());
    }
}

/// Rolling loot into the pack, making a bag of salvage, and the test kits.
fn loot_and_kits(f: &mut Form<'_, '_, '_>, r: Rect) {
    f.card(r, Mark::Piece("icon.chest"), "Loot and Kits");
    if !f.gone("@ciloot 1") {
        f.caption("Loot", 58.0);
        let tier = f.field(field::TIER, "Tier", 50.0);
        let items = f.field(field::LOOT_ITEMS, "Items", 60.0);
        f.act(
            "Roll",
            given(is_count(&tier), || {
                format!("@ciloot {tier} {items}").trim_end().to_owned()
            }),
        );
        f.row();
    }
    if !f.gone("@cm x") {
        f.caption("Salvage", 58.0);
        let material = f.field(field::MATERIAL, "Material", 80.0);
        let structure = f.field(field::STRUCTURE, "Size", 50.0);
        let work = f.field(field::WORKMANSHIP, "Work", 56.0);
        f.row();
        f.caption("", 58.0);
        let bag = in_order(&[&structure, &work]);
        f.act(
            "Make Bag",
            bag.filter(|_| !material.is_empty())
                .map(|b| format!("@cm {material} {b}").trim_end().to_owned()),
        );
        f.row();
    }
    let kits = f.a.kits();
    if kits.is_empty() {
        return;
    }
    f.a.kit = f.a.kit.min(kits.len() - 1);
    f.caption("Test Kit", 58.0);
    f.dropdown(Menu::Kit, 116.0);
    let verb = kits[f.a.kit].1;
    f.act("Give Me", Some(format!("@{verb}")));
}

/// Travel: the search for a place, the one picked, and the recall slots.
fn travel(f: &mut Form<'_, '_, '_>, places: &Arc<Vec<Place>>, inner: Rect) {
    let k = f.p.scale;
    let (left, right) = split(inner, RIGHT_W * k, GAP * k);
    let c = f.card(left, Mark::Piece("icon.pin"), "Find a Place");
    let w = f.rest(135.0);
    let (query, entered) = f.filter(field::PLACE, "A place's name, coordinates or a location", w);
    f.dropdown(Menu::Places, 130.0);
    f.row();
    let list = Rect::new(c.x, f.y, c.w, c.bottom() - f.y - 30.0 * k);
    let poi = !f.gone("@telepoi x");
    let dungeon = !f.gone("@teledungeon x");
    search_places(f.a, places, &query, poi, dungeon);
    let count = f.a.spots.len();
    let at =
        f.a.spot
            .and_then(|s| f.a.spots.iter().position(|o| *o == s));
    let at = arrow_keys(f, field::PLACE, at, count);
    f.a.spot = at.and_then(|n| f.a.spots.get(n).copied());
    let moved = f.a.spot != f.a.spot_shown;
    f.a.spot_shown = f.a.spot;
    let spots = f.a.spots.clone();
    let all = Arc::clone(places);
    let typed = query.clone();
    let row = move |n: usize| spot_row(spots[n], &all, &typed);
    let mut scroll = f.a.spots_scroll;
    let hit = pick_list(f, list, count, at, moved, &mut scroll, &row);
    f.a.spots_scroll = scroll;
    if let Some((n, _)) = hit {
        f.a.spot = f.a.spots.get(n).copied();
    }
    if query.is_empty() && f.a.place_filter == PlaceFilter::All {
        let text = format!(
            "{} places. Type part of a name, coordinates or a location, or choose a kind.",
            thousands(places.len())
        );
        list_status(f, list, count, &text, false);
    } else if count == 0 {
        list_status(f, list, 0, "Nothing by that name", false);
    }
    let now = entered || hit.is_some_and(|(_, twice)| twice);

    f.area(c.x, c.right(), list.bottom() + 4.0 * k);
    if f.link_to("Use where I am now", "@loc") {
        f.a.location_wanted = true;
    }
    f.link_to("List the server's points of interest", "@telepoi list");

    let recall = !f.gone("@home");
    let (pick, rest) = if recall {
        top_of(right, right.h - card_h(2.0) * k - GAP * k, GAP * k)
    } else {
        (right, Rect::new(right.x, right.bottom(), right.w, 0.0))
    };
    spot_detail(f, places, &query, pick, now);
    if recall {
        f.card(rest, Mark::Piece("icon.portal"), "Recall");
        f.caption("Sanctuary", 70.0);
        f.act("Go", Some("@home".to_owned()));
        f.act("Set Here", Some("@save".to_owned()));
        f.row();
        f.caption("Slot", 70.0);
        f.dropdown(Menu::Slot, 56.0);
        let slot = f.a.slot.min(SLOTS.len() - 1) + 1;
        f.act("Go", Some(format!("@home {slot}")));
        f.act("Set Here", Some(format!("@save {slot}")));
    }
}

/// The search for `query` in `places`, run again only when it, the kind or the list changes:
/// coordinates or a location typed first, then the places of the kind kept by name as Spawn
/// ranks them, then the name asked of the server where it can be (`poi`, `dungeon`). With nothing
/// typed, a kind lists all its places by name.
fn search_places(
    a: &mut AdminWindow,
    places: &Arc<Vec<Place>>,
    query: &str,
    poi: bool,
    dungeon: bool,
) {
    let key = (
        query.to_owned(),
        a.place_filter,
        Arc::as_ptr(places) as usize,
        poi,
        dungeon,
    );
    if a.spots_for.as_ref() == Some(&key) {
        return;
    }
    let kind = a.place_filter;
    let mut spots = Vec::new();
    if typed_coordinates(query).is_some() {
        spots.push(Spot::Coordinates);
    } else if typed_location(query) {
        spots.push(Spot::Location);
    } else if !query.is_empty() {
        let lower = query.trim().to_lowercase();
        let mut named: Vec<(u8, usize, usize)> = places
            .iter()
            .enumerate()
            .filter(|(_, p)| kind.keeps(p.kind))
            .filter_map(|(n, p)| {
                let word = place_kind_word(p.kind).to_lowercase();
                let rank = name_rank(&p.name.to_lowercase(), &word, &lower)?;
                Some((rank, p.name.len(), n))
            })
            .collect();
        named.sort_by_key(|&(rank, len, n)| (rank, len, n));
        named.truncate(FOUND_MAX);
        spots.extend(named.into_iter().map(|(.., n)| Spot::Place(n)));
        if poi {
            spots.push(Spot::PointOfInterest);
        }
        if dungeon {
            spots.push(Spot::Dungeon);
        }
    } else if kind != PlaceFilter::All {
        let mut all: Vec<usize> = (0..places.len())
            .filter(|&n| kind.keeps(places[n].kind))
            .collect();
        all.sort_by(|&x, &y| places[x].name.cmp(&places[y].name));
        spots.extend(all.into_iter().map(Spot::Place));
    }
    a.spots = spots;
    if a.spots_for
        .as_ref()
        .is_none_or(|(q, kind, ..)| (q, *kind) != (&key.0, key.1))
    {
        a.spots_scroll = 0.0;
        a.spot_shown = None;
    }
    a.spots_for = Some(key);
    if a.spot.is_none_or(|s| !a.spots.contains(&s)) {
        a.spot = a.spots.first().copied();
    }
}

/// What `spot` sends, `query` being what was typed.
fn spot_line(spot: Spot, places: &[Place], query: &str) -> Option<String> {
    let query = query.trim();
    match spot {
        Spot::Coordinates => Some(format!("@tele {query}")),
        Spot::Location => Some(format!("@teleloc {query}")),
        Spot::Place(n) => places.get(n).map(place_line),
        Spot::PointOfInterest => Some(format!("@telepoi {query}")),
        Spot::Dungeon => Some(format!("@teledungeon {query}")),
    }
}

/// What going to `place` sends: into a dungeon, meeting hall or apartments where its portal
/// sends, else where it stands, in its cell, at its height and facing; a place whose list has no
/// such position goes by its map coordinates.
fn place_line(place: &Place) -> String {
    let inside = matches!(
        place.kind,
        PlaceKind::Dungeon | PlaceKind::MeetingHall | PlaceKind::Apartments
    );
    let at = place.to.filter(|_| inside).or(place.at);
    at.map_or_else(
        || format!("@tele {}", exact_place(place.ns, place.ew)),
        |at| super::map_teleport::teleloc_at(&at),
    )
}

/// `spot`'s row in Travel's list.
fn spot_row(spot: Spot, places: &[Place], query: &str) -> PickRow {
    let query = query.trim();
    let server = |name: &str, about: &str| PickRow {
        mark: Mark::Piece("icon.globe"),
        name: format!("{name} \"{query}\""),
        about: about.to_owned(),
        column: "Server".to_owned(),
        last: String::new(),
    };
    match spot {
        Spot::Coordinates => PickRow {
            mark: Mark::Piece("icon.compass"),
            name: typed_coordinates(query).map_or_else(String::new, |(ns, ew)| shown_place(ns, ew)),
            about: "The coordinates as typed".to_owned(),
            column: "Coordinates".to_owned(),
            last: String::new(),
        },
        Spot::Location => PickRow {
            mark: Mark::Piece("icon.pin"),
            name: query.to_owned(),
            about: "The exact location as typed".to_owned(),
            column: "Location".to_owned(),
            last: String::new(),
        },
        Spot::Place(n) => places.get(n).map_or_else(
            || server("", ""),
            |p| PickRow {
                mark: Mark::Place(p.kind),
                name: p.name.clone(),
                about: shown_place(p.ns, p.ew),
                column: place_kind_word(p.kind).to_owned(),
                last: String::new(),
            },
        ),
        Spot::PointOfInterest => server(
            "Point of interest",
            "Asks the server for a point of interest by this name",
        ),
        Spot::Dungeon => server("Dungeon", "Asks the server for a dungeon by this name"),
    }
}

/// The picked row of Travel's list in the card over `r`: its mark, what it is, where it stands,
/// what more is known of it, and the button that goes there. `now` goes at once.
fn spot_detail(f: &mut Form<'_, '_, '_>, places: &[Place], query: &str, r: Rect, now: bool) {
    let k = f.p.scale;
    let Some(spot) = f.a.spot else {
        let c = f.card(r, Mark::Piece("icon.pin"), "Nothing Picked");
        let dim = f.dim();
        let at = Rect::new(c.x, f.y, c.w, 18.0 * k);
        f.p.text_in(&dim, at, Align::Left, "Search, then pick where to go.");
        return;
    };
    let row = spot_row(spot, places, query);
    let c = f.card(r, row.mark, &row.name);
    let mut lines: Vec<String> = Vec::new();
    match spot {
        Spot::Place(n) => {
            if let Some(p) = places.get(n) {
                lines.push(place_kind_word(p.kind).to_owned());
                lines.push(shown_place(p.ns, p.ew));
                if let Some(d) = &p.detail {
                    lines.push(String::new());
                    lines.extend(d.lines().map(str::to_owned));
                }
            }
        }
        Spot::Coordinates => {
            lines.push("Coordinates".to_owned());
            if let Some((ns, ew)) = typed_coordinates(query) {
                lines.extend(near_town(places, ns, ew));
            }
        }
        Spot::Location => {
            lines.push("Exact location".to_owned());
            lines.push("Goes to the very spot, inside or out.".to_owned());
        }
        Spot::PointOfInterest | Spot::Dungeon => {
            lines.push(row.about.clone());
            lines.push("The server finds the nearest match, if it has one.".to_owned());
        }
    }
    let dim = f.dim();
    let mut y = f.y;
    let room = c.bottom() - ROW * k;
    let wrapped: Vec<String> = lines
        .iter()
        .flat_map(|line| {
            if line.is_empty() {
                vec![String::new()]
            } else {
                f.p.wrap(&dim, line, c.w)
            }
        })
        .collect();
    for line in wrapped {
        if y + 16.0 * k > room {
            break;
        }
        if !line.is_empty() {
            let at = Rect::new(c.x, y, c.w, 16.0 * k);
            f.a.laid_out.push(at);
            f.p.text_in(&dim, at, Align::Left, &line);
        }
        y += 16.0 * k;
    }
    f.area(c.x, c.right(), y + 8.0 * k);
    let line = spot_line(spot, places, query).filter(|l| !f.gone(l));
    let sent = f.button("Go There", line.clone().map(|l| vec![l]), false, None, true);
    if now && !sent {
        if let Some(line) = line {
            let at = f.ctx.time;
            f.a.send(&[line], None, at, f.out);
        }
    }
}

/// What a place is, in a word.
fn place_kind_word(kind: PlaceKind) -> &'static str {
    match kind {
        PlaceKind::Town => "Town",
        PlaceKind::Landmark => "Landmark",
        PlaceKind::Cottage => "Cottage",
        PlaceKind::Villa => "Villa",
        PlaceKind::Mansion => "Mansion",
        PlaceKind::Lifestone => "Lifestone",
        PlaceKind::Dungeon => "Dungeon",
        PlaceKind::Portal => "Portal",
        PlaceKind::Drop => "Portal drop",
        PlaceKind::MeetingHall => "Meeting hall",
        PlaceKind::Apartments => "Apartments",
        PlaceKind::Vendor => "Vendor",
        PlaceKind::Npc => "Person",
        PlaceKind::Collector => "Collector",
        PlaceKind::Bindstone => "Bindstone",
        PlaceKind::Spawn => "Spawn area",
        PlaceKind::Camp => "Camp",
    }
}

/// `n` with commas between its thousands.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Me: the administrator's own powers and standing, quick help, and their level.
fn myself(f: &mut Form<'_, '_, '_>, inner: Rect) {
    let k = f.p.scale;
    let (left, right) = split(inner, RIGHT_W * k, GAP * k);
    let (powers, rest) = top_of(left, card_h(5.0) * k, GAP * k);
    let c = f.card(powers, Mark::Piece("icon.crown"), "Powers");
    let cloak: Vec<usize> = (0..CLOAK.len())
        .filter(|&n| !f.gone(&format!("@cloak {}", CLOAK[n].1)))
        .collect();
    if !cloak.is_empty() {
        f.caption("Cloak", 64.0);
        for n in cloak {
            let (label, word) = CLOAK[n];
            let line = format!("@cloak {word}");
            if f.radio(label, f.a.cloak == n, Some(&line), false) {
                f.a.cloak = n;
            }
        }
        f.row();
    }
    let indent = c.x + 69.0 * k;
    let middle = indent + (c.right() - indent) / 2.0;
    let top = f.y;
    for (n, (label, on, off)) in POWERS.iter().enumerate() {
        if n == 0 {
            f.area(indent, middle, top);
        } else if n == 3 {
            f.area(middle, c.right(), top);
        }
        let ticked = f.a.powers[n];
        let line = if ticked { off } else { on };
        if f.check(label, ticked, line) {
            f.a.powers[n] = !ticked;
        }
        f.row();
    }

    let (standing, _) = top_of(rest, card_h(2.0) * k, GAP * k);
    f.card(standing, Mark::Piece("icon.swords"), "Standing");
    let pk: Vec<usize> = (0..PK.len())
        .filter(|&n| !f.gone(&format!("@pk {}", PK[n].1)))
        .collect();
    if !pk.is_empty() {
        f.caption("PK State", 64.0);
        for n in pk {
            let (label, word) = PK[n];
            let line = format!("@pk {word}");
            if f.radio(label, f.a.pk == n, Some(&line), false) {
                f.a.pk = n;
            }
        }
        f.row();
    }
    if !f.gone("@faction none") {
        f.caption("Faction", 64.0);
        f.dropdown(Menu::Faction, 150.0);
        f.caption("Rank", 36.0);
        let rank = f.field(field::FACTION_RANK, "Rank", 50.0);
        let word = FACTIONS[f.a.faction.min(FACTIONS.len() - 1)].1;
        let line = if rank.is_empty() || word == "none" {
            format!("@faction {word}")
        } else {
            format!("@faction {word} {rank}")
        };
        f.act("Set", Some(line));
    }

    const HELP: [&[&str]; 2] = [
        &["Buff Me", "Heal Me", "Dispel"],
        &["Learn All Spells", "Earn All Titles"],
    ];
    let rows = f.rows_for(&HELP, right.w / k - 28.0);
    let (help, rest) = top_of(right, card_h(rows) * k, GAP * k);
    f.card(help, Mark::Piece("menu.character"), "Quick Help");
    f.act("Buff Me", Some("@buff".to_owned()));
    // With something selected, the server heals that instead.
    let alone = f.target.is_none();
    f.act("Heal Me", given(alone, || "@heal".to_owned()));
    f.act("Dispel", Some("@dispel".to_owned()));
    f.row();
    f.act("Learn All Spells", Some("@addallspells".to_owned()));
    f.act("Earn All Titles", Some("@addalltitles".to_owned()));
    if !f.gone("@delevel 1") {
        let (level, _) = top_of(rest, card_h(1.0) * k, GAP * k);
        f.card(level, Mark::Piece("icon.hourglass"), "Level");
        f.caption("Drop to", 58.0);
        let level = f.field(field::LEVEL, "Level", 60.0);
        f.risky(
            "Delevel",
            given(is_count(&level), || format!("@delevel {level}")),
        );
    }
}

/// Selection: what is selected, its reports, and what can be done to it.
fn selection(f: &mut Form<'_, '_, '_>, state: &GameState, inner: Rect) {
    let k = f.p.scale;
    let head = Rect::new(inner.x + 4.0 * k, inner.y, inner.w - 8.0 * k, 24.0 * k);
    draw_mark(
        f.p,
        Mark::Piece("icon.target"),
        Rect::new(head.x, head.y + 2.0 * k, 20.0 * k, 20.0 * k),
    );
    let name_style =
        TextStyle::new(Family::Body, 14.0, f.ctx.colours.text()).edge(f.ctx.colours.edge());
    let dim = f.dim();
    let at = Rect::new(head.x + 28.0 * k, head.y, head.w - 28.0 * k, head.h);
    match &state.target {
        Some(t) => {
            let name = f.p.fit(&name_style, &t.name, at.w * 0.6);
            let w = f.p.text_in(&name_style, at, Align::Left, &name);
            let what = match t.relation {
                Relation::Player => "Player",
                Relation::Npc => "Person",
                Relation::Hostile | Relation::Engaged => "Creature",
                _ => "Object",
            };
            let mut detail = vec![what.to_owned()];
            detail.extend(t.level.map(|l| format!("Level {l}")));
            detail.push(format!("{:#010X}", t.id.0));
            let detail = detail.join("  \u{b7}  ");
            let rest = Rect::new(at.x + w + 16.0 * k, at.y, at.w - w - 16.0 * k, at.h);
            let detail = f.p.fit(&dim, &detail, rest.w);
            f.p.text_in(&dim, rest, Align::Left, &detail);
        }
        None => {
            f.p.text_in(&dim, at, Align::Left, "Nothing is selected");
        }
    }
    let body = Rect::new(
        inner.x,
        head.bottom() + 8.0 * k,
        inner.w,
        inner.bottom() - head.bottom() - 8.0 * k,
    );
    let half = (body.w - GAP * k) / 2.0;
    let (left, right) = split(body, half, GAP * k);
    let c = f.card(left, Mark::Piece("icon.lens"), "Inspect");
    let list = Rect::new(c.x, f.y, c.w, c.bottom() - f.y);
    let rows: Vec<(String, String, String)> = INSPECT
        .iter()
        .map(|(name, verb, about)| ((*name).to_owned(), (*about).to_owned(), format!("@{verb}")))
        .collect();
    let target = f.target;
    let mut scroll = f.a.inspect_scroll;
    f.reports(list, &rows, target, target.is_some(), &mut scroll);
    f.a.inspect_scroll = scroll;

    let (act, rest) = top_of(right, card_h(3.0) * k, GAP * k);
    f.card(act, Mark::Piece("icon.swords"), "Act On It");
    for (label, verb) in [
        ("Heal", "heal"),
        ("Regenerate", "regen"),
        ("Turn To Me", "turnto"),
        ("Move To Me", "movetome"),
        ("Crack", "crack"),
    ] {
        f.on_target(label, Some(format!("@{verb}")), false);
    }
    f.row();
    f.on_target("Smite", Some("@smite".to_owned()), true);
    f.on_target("Delete", Some("@delete".to_owned()), true);
    if f.gone("@getproperty x") {
        return;
    }
    let (property, rest) = top_of(rest, card_h(2.0) * k, GAP * k);
    f.card(property, Mark::Piece("icon.scroll"), "Property");
    let keep = f.width(AGAIN) + 5.0;
    let w = f.rest(keep);
    let name = f.field(field::PROPERTY, "PropertyInt.Name", w);
    f.on_target(
        "Read",
        given(!name.is_empty(), || format!("@getproperty {name}")),
        false,
    );
    f.row();
    let w = f.rest(keep);
    let value = f.field(field::PROPERTY_VALUE, "Value", w);
    f.on_target(
        "Write",
        given(!name.is_empty() && !value.is_empty(), || {
            format!("@setproperty {name} {}", one_word(&value))
        }),
        true,
    );
    let (adjust, _) = top_of(rest, card_h(1.0) * k, GAP * k);
    f.card(adjust, Mark::Piece("icon.luminance"), "Adjust");
    f.dropdown(Menu::Adjust, 96.0);
    let keep = f.width(AGAIN) + 5.0 + 75.0;
    let w = f.rest(keep);
    let name = f.field(field::ADJUST_NAME, "Exact name", w);
    let by = f.field(field::ADJUST_BY, "Change", 70.0);
    let verb = ADJUST_KINDS[f.a.adjust_kind.min(ADJUST_KINDS.len() - 1)].1;
    let whole = by.parse::<i64>().is_ok() && !name.contains(' ') && !name.is_empty();
    f.on_target(
        "Apply",
        given(whole, || format!("@{verb} {name} {by}")),
        true,
    );
}

/// Players: who is on, and what to do for or about the one named.
fn players(f: &mut Form<'_, '_, '_>, state: &GameState, inner: Rect) {
    let k = f.p.scale;
    let listed = !f.gone("@listplayers");
    if !f.a.online_asked && listed {
        f.a.online_asked = true;
        f.a.online_coming = Some(Vec::new());
        let now = f.ctx.time;
        f.a.send(&["@listplayers".to_owned()], None, now, f.out);
    }
    let (left, right) = split(inner, inner.w - RIGHT_W * k - GAP * k, GAP * k);
    let c = f.card(left, Mark::Piece("icon.players"), "Online");
    // How many are on, or the busy mark while the list is asked for, at the card's top right.
    let count_r = Rect::new(c.right() - 110.0 * k, c.y, 110.0 * k, 22.0 * k);
    let dim = f.dim();
    if f.a.online_coming.is_some() {
        kit::busy_text_in(f.p, &dim, count_r, Align::Right, f.ctx.time, "Asking");
    } else if listed {
        let n = f.a.online.len();
        let text = if n == 1 {
            "1 player".to_owned()
        } else {
            format!("{n} players")
        };
        f.p.text_in(&dim, count_r, Align::Right, &text);
    }
    let w = f.rest(0.0);
    let (typed, _) = f.filter(field::NAME, "Search, or type a name", w);
    f.row();
    let list = Rect::new(c.x, f.y, c.w, c.bottom() - f.y - 30.0 * k);
    // A name on the list, picked or typed in full, keeps the whole list shown with it lit.
    let wanted = typed.to_ascii_lowercase();
    let named = f.a.online.iter().any(|n| n.eq_ignore_ascii_case(&typed));
    let rows: Vec<String> =
        f.a.online
            .iter()
            .filter(|n| named || n.to_ascii_lowercase().contains(&wanted))
            .cloned()
            .collect();
    kit::well(f.p, list);
    f.a.laid_out.push(list);
    let area = list.inset(4.0 * k);
    let row_h = 24.0 * k;
    #[allow(clippy::cast_precision_loss)]
    let content = rows.len() as f32 * row_h;
    let mut scroll = f.a.online_scroll;
    let offset = kit::scroll(f.p, f.ctx, area, content, &mut scroll);
    f.a.online_scroll = scroll;
    let bar = scroll_room(f.p, area, content);
    let style = f.text_style();
    if rows.is_empty() {
        let text = if listed {
            "No one to show"
        } else {
            "This world's server keeps its list to itself. Type a name."
        };
        let lines = f.p.wrap(&dim, text, area.w - 16.0 * k);
        for (n, line) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let at = Rect::new(
                area.x,
                area.y + 8.0 * k + n as f32 * 16.0 * k,
                area.w,
                16.0 * k,
            );
            f.p.text_in(&dim, at, Align::Centre, line);
        }
    }
    f.p.list.push_clip(area);
    let mut pick = None;
    for (n, who) in rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let row = Rect::new(
            area.x,
            area.y + n as f32 * row_h - offset,
            area.w - bar,
            row_h,
        );
        if row.bottom() < area.y || row.y > area.bottom() {
            continue;
        }
        if n % 2 == 1 {
            f.p.fill(row, 0x10FF_FFFF);
        }
        let on = who.eq_ignore_ascii_case(&typed);
        let over = f.ctx.over(&row) && f.ctx.over(&area);
        if on {
            kit::list_highlight(f.p, row, true);
        } else if over {
            f.p.fill(row, 0x20FF_FFFF);
        }
        draw_mark(
            f.p,
            Mark::Piece("icon.players"),
            Rect::new(row.x + 6.0 * k, row.y + 3.0 * k, 18.0 * k, 18.0 * k),
        );
        let name_r = Rect::new(row.x + 32.0 * k, row.y, row.w - 36.0 * k, row.h);
        let shown = f.p.fit(&style, who, name_r.w);
        f.p.text_in(&style, name_r, Align::Left, &shown);
        f.a.rows.push((who.clone(), row));
        if over && f.ctx.input.clicked(&row) {
            pick = Some(who.clone());
        }
    }
    f.p.list.pop_clip();
    if let Some(who) = pick {
        f.a.set_field(field::NAME, &who);
    }
    f.area(c.x, c.right(), list.bottom() + 4.0 * k);
    if listed && f.link_to("Refresh", "@listplayers") {
        f.a.online_coming = Some(Vec::new());
    }
    let selected = state
        .target
        .as_ref()
        .filter(|t| t.relation == Relation::Player)
        .map(|t| t.name.clone());
    if f.link("Use my selection", selected.is_some()) {
        if let Some(who) = selected {
            f.a.set_field(field::NAME, &who);
        }
    }

    let everyone = !f.gone("@teleallto");
    let (card, rest) = if everyone {
        top_of(right, right.h - card_h(1.0) * k - GAP * k, GAP * k)
    } else {
        (right, Rect::new(right.x, right.bottom(), right.w, 0.0))
    };
    player_card(f, card);
    if everyone {
        f.card(rest, Mark::Piece("icon.horn"), "Everyone");
        f.risky("Bring All Players Here", Some("@teleallto".to_owned()));
    }
}

/// The card for the player named in Players' box: Help, and on a world with them, Moderate.
fn player_card(f: &mut Form<'_, '_, '_>, r: Rect) {
    let k = f.p.scale;
    let name = f.a.field(field::NAME).trim().to_owned();
    let named = !name.is_empty();
    let title = if named {
        name.as_str()
    } else {
        "Name a Player"
    };
    let c = f.card(r, Mark::Piece("menu.character"), title);
    // A 1999 world's server has none of the moderation commands.
    let moderate = !f.gone("@gag x");
    if moderate {
        let tabs = Rect::new(c.x, f.y, c.w, 24.0 * k);
        let below = Rect::new(c.x, tabs.bottom(), c.w, c.bottom() - tabs.bottom());
        kit::inner_tabs_on(
            f.p,
            f.ctx,
            tabs,
            below,
            &["Help", "Moderate"],
            &mut f.a.players_tab,
        );
        f.a.laid_out.push(tabs);
        f.area(c.x, c.right(), tabs.bottom() + 10.0 * k);
    } else {
        f.a.players_tab = 0;
    }
    let with = |verb: &str| given(named, || format!("@{verb} {name}"));
    if f.a.players_tab == 0 {
        f.caption("Go", 86.0);
        f.act("Go To", with("teleto"));
        f.act("Bring Here", with("teletome"));
        f.act("Send Back", with("telereturn"));
        f.row();
        f.caption("Help", 86.0);
        // With a level, or a name ending in a digit would lose the digit to it.
        f.act("Buff", given(named, || format!("@buff {name} 8")));
        f.act("Buff Fellowship", with("fellowbuff"));
        f.act("Who Is This", with("finger"));
        f.row();
        if !f.gone("@grantxp x 1") {
            f.caption("Give", 86.0);
            let amount = f.field(field::AMOUNT, "Amount", 100.0);
            f.dropdown(Menu::Give, 120.0);
            let verb = GIVE[f.a.give.min(GIVE.len() - 1)].1;
            let some = named && is_count(&amount);
            f.act("Give", given(some, || format!("@{verb} {name} {amount}")));
            f.row();
        }
        if !f.gone("@set-characteraccess x 1") {
            f.caption("Access", 86.0);
            f.dropdown(Menu::Access, 110.0);
            let level = LEVELS[f.a.access.min(LEVELS.len() - 1)];
            f.risky(
                "Set Access",
                given(named, || {
                    format!("@set-characteraccess {} {level}", one_word(&name))
                }),
            );
            f.link_to("List the staff", "@watchmen");
        }
        return;
    }
    f.caption("Chat", 86.0);
    f.act("Gag", with("gag"));
    f.act("Ungag", with("ungag"));
    f.row();
    f.caption("Remove", 86.0);
    let keep = 2.0 * (f.width(AGAIN) + 5.0);
    let w = f.rest(keep);
    let reason = f.field(field::BOOT_REASON, "Reason, if any", w);
    f.risky("Log Off", with("forcelogout"));
    f.risky(
        "Boot",
        given(named, || {
            // The comma against the name is how the server finds where the name ends.
            if reason.is_empty() {
                format!("@boot char {name}")
            } else {
                format!("@boot char {name}, {reason}")
            }
        }),
    );
    f.row();
    f.caption("Rename", 86.0);
    let keep = f.width(AGAIN) + 5.0;
    let w = f.rest(keep);
    let new_name = f.field(field::NEW_NAME, "New name", w);
    f.risky(
        "Rename",
        given(named && !new_name.is_empty(), || {
            format!("@rename {name}, {new_name}")
        }),
    );
    f.row();
    // A rule between the character's moderation and the account's.
    let rule = Rect::new(c.x, f.y + 2.0 * k, c.w, 1.0_f32.max(k));
    f.p.fill(rule, 0x60C8_A862);
    f.y += 10.0 * k;
    f.caption("Ban Account", 86.0);
    let account = f.field(field::ACCOUNT, "Account", 140.0);
    f.caption("for", 22.0);
    let days = f.field(field::DAYS, "Days", 58.0);
    let hours = f.field(field::HOURS, "Hours", 58.0);
    let minutes = f.field(field::MINUTES, "Mins", 58.0);
    f.row();
    f.caption("", 86.0);
    let w = f.rest(keep);
    let ban_reason = f.field(field::BAN_REASON, "Reason for banning", w);
    let span: Vec<f64> = [&days, &hours, &minutes]
        .iter()
        .map(|t| if t.is_empty() { Ok(0.0) } else { t.parse() })
        .collect::<Result<_, _>>()
        .unwrap_or_default();
    let long_enough = span.iter().all(|t| *t >= 0.0) && span.iter().sum::<f64>() > 0.0;
    f.risky(
        "Ban",
        given(!account.is_empty() && long_enough, || {
            let or_none = |t: &str| {
                if t.is_empty() {
                    "0".to_owned()
                } else {
                    t.to_owned()
                }
            };
            format!(
                "@ban {} {} {} {} {ban_reason}",
                one_word(&account),
                or_none(&days),
                or_none(&hours),
                or_none(&minutes),
            )
            .trim_end()
            .to_owned()
        }),
    );
    f.row();
    f.caption("", 86.0);
    f.act(
        "Unban",
        given(!account.is_empty(), || {
            format!("@unban {}", one_word(&account))
        }),
    );
    f.link_to("Show the ban list", "@banlist");
}

/// Server: telling everyone, the server's running, its properties, its reports, the weather and
/// light, and events.
fn server(f: &mut Form<'_, '_, '_>, inner: Rect) {
    let k = f.p.scale;
    let (message, rest) = top_of(inner, card_h(1.0) * k, GAP * k);
    f.card(message, Mark::Piece("icon.horn"), "Message Everyone");
    let keep = f.width("Send") + 5.0;
    let w = f.rest(keep);
    let text = f.field(field::MESSAGE, "What everyone playing reads", w);
    if f.act(
        "Send",
        given(!text.is_empty(), || format!("@gamecast {text}")),
    ) {
        f.a.set_field(field::MESSAGE, "");
    }
    let half = (rest.w - GAP * k) / 2.0;
    let (left, right) = split(rest, half, GAP * k);
    let mut left = left;
    if !f.gone("@save-world") {
        let (running, under) = top_of(left, card_h(4.0) * k, GAP * k);
        left = under;
        f.card(running, Mark::Piece("menu.settings"), "Running");
        f.caption("Logins", 74.0);
        for (label, open) in [("Open", true), ("Closed", false)] {
            let line = if open { "@world open" } else { "@world close" };
            if f.radio(label, f.a.logins == Some(open), Some(line), true) {
                f.a.logins = Some(open);
            }
        }
        f.row();
        f.caption("World", 74.0);
        f.act("Save Now", Some("@save-world".to_owned()));
        f.risky("Close And Boot", Some("@world close boot".to_owned()));
        f.row();
        f.caption("Shut Down", 74.0);
        f.caption("in", 18.0);
        let delay = f.field_from(field::SHUTDOWN_DELAY, "300", "Seconds", 50.0);
        f.caption("seconds", 62.0);
        let w = f.rest(0.0);
        let why = f.field(field::SHUTDOWN_MESSAGE, "Message", w);
        f.row();
        f.caption("", 74.0);
        // The delay is sent each time: the server keeps whatever it was last told.
        let valid = is_count(&delay) && delay.len() <= 5;
        f.button(
            "Shut Down",
            valid.then(|| {
                vec![
                    format!("@set-shutdown-interval {delay}"),
                    format!("@shutdown {why}").trim_end().to_owned(),
                ]
            }),
            true,
            None,
            false,
        );
        f.act("Cancel Shutdown", Some("@cancel-shutdown".to_owned()));
    }
    if !f.gone("@showprops") {
        let (props, _) = top_of(left, card_h(2.0) * k, GAP * k);
        let c = f.card(props, Mark::Piece("icon.scroll"), "Server Properties");
        // List all at the card's top right, beside its title.
        let style = f.dim();
        let w = f.p.measure(&style, "List all") / k + 4.0;
        let (x, y) = (f.x, f.y);
        f.area(c.right() - w * k, c.right() + 1.0, c.y - 2.0 * k);
        f.link_to("List all", "@showprops");
        f.area(c.x, c.right(), y);
        f.x = x;
        f.dropdown(Menu::Property, 110.0);
        let kind = PROPERTY_KINDS[f.a.property_kind.min(PROPERTY_KINDS.len() - 1)].1;
        let keep = f.width(AGAIN) + 5.0;
        let w = f.rest(keep);
        let property = f.field(field::SERVER_PROPERTY, "Property", w);
        f.act(
            "Read",
            given(!property.is_empty(), || format!("@fetch{kind} {property}")),
        );
        f.row();
        f.caption("", 110.0);
        let w = f.rest(keep);
        let value = f.field(field::SERVER_VALUE, "Value", w);
        f.risky(
            "Write",
            given(!property.is_empty() && !value.is_empty(), || {
                format!("@modify{kind} {property} {}", one_word(&value))
            }),
        );
    }

    let mut right = right;
    let reports: Vec<(String, String, String)> = REPORTS
        .iter()
        .map(|(name, verb, about)| ((*name).to_owned(), (*about).to_owned(), format!("@{verb}")))
        .filter(|(.., line)| !f.gone(line))
        .collect();
    if !reports.is_empty() {
        #[allow(clippy::cast_precision_loss)]
        let well = reports.len() as f32 * LIST_ROW + 8.0;
        let (card, under) = top_of(right, (46.0 + well) * k, GAP * k);
        right = under;
        let c = f.card(card, Mark::Piece("icon.hourglass"), "Reports");
        let list = Rect::new(c.x, f.y, c.w, well * k);
        let mut scroll = f.a.reports_scroll;
        f.reports(list, &reports, None, true, &mut scroll);
        f.a.reports_scroll = scroll;
    }
    if !f.gone("@setlbenviron list") {
        let (card, under) = top_of(right, card_h(2.0) * k, GAP * k);
        right = under;
        f.card(card, Mark::Piece("icon.cloud"), "Weather and Light");
        let keep = f.radio_w("Here") + f.radio_w("Everywhere") + 10.0;
        let w = f.rest(keep);
        let effect = f.field(field::ENVIRONMENT, "Effect", w);
        if f.radio("Here", !f.a.everywhere, None, false) {
            f.a.everywhere = false;
        }
        if f.radio("Everywhere", f.a.everywhere, None, false) {
            f.a.everywhere = true;
        }
        f.row();
        let everywhere = f.a.everywhere;
        let verb = if everywhere {
            "setglobalenviron"
        } else {
            "setlbenviron"
        };
        f.command(
            "Apply",
            given(!effect.is_empty(), || format!("@{verb} {effect}")),
            everywhere,
            None,
        );
        f.command("Reset", Some(format!("@{verb}")).into(), everywhere, None);
        f.link_to("List the effects", "@setlbenviron list");
    }
    let (card, _) = top_of(right, card_h(2.0) * k, GAP * k);
    f.card(card, Mark::Piece("icon.flag"), "Events and Land");
    if !f.gone("@event status x") || !f.gone("@event start x") {
        let keep = f.width("Status") + f.width("Start") + f.width("Stop") + 15.0;
        let w = f.rest(keep);
        let event = f.field(field::EVENT, "Event name", w);
        for (label, word) in [("Status", "status"), ("Start", "start"), ("Stop", "stop")] {
            f.act(
                label,
                given(!event.is_empty(), || {
                    format!("@event {word} {}", one_word(&event))
                }),
            );
        }
        f.row();
    }
    f.risky(
        "Reload This Landblock",
        Some("@reload-landblock".to_owned()),
    );
}

/// Every command: found by search or group, and run with whatever it is given.
fn all_commands(f: &mut Form<'_, '_, '_>, inner: Rect) {
    let k = f.p.scale;
    let c = f.card(inner, Mark::Piece("icon.scroll"), "Every Command");
    if f.a.wire_1999 {
        // The server has its own commands and lists them itself, a group at a time.
        let dim = f.dim();
        let at = Rect::new(c.x, f.y, c.w, 20.0 * k);
        f.p.text_in(
            &dim,
            at,
            Align::Left,
            "This world's server lists its own commands, a group at a time.",
        );
        let list = Rect::new(
            c.x,
            at.bottom() + 6.0 * k,
            c.w,
            c.bottom() - at.bottom() - 6.0 * k,
        );
        let rows: Vec<(String, String, String)> = AC1999_HELP
            .iter()
            .map(|(label, line)| ((*label).to_owned(), (*line).to_owned(), (*line).to_owned()))
            .collect();
        let mut scroll = f.a.list_scroll;
        f.reports(list, &rows, None, true, &mut scroll);
        f.a.list_scroll = scroll;
        return;
    }
    let w = f.rest(155.0);
    let (search, _) = f.filter(field::SEARCH, "Search the commands", w);
    f.dropdown(Menu::Group, 150.0);
    f.row();
    let wanted = search.to_ascii_lowercase();
    let group = f.a.group;
    let rows: Vec<&'static AdminCommand> = ADMIN_COMMANDS
        .iter()
        .filter(|c| group.is_none_or(|g| c.group == g))
        .filter(|c| {
            c.verb.to_ascii_lowercase().contains(&wanted)
                || c.about.to_ascii_lowercase().contains(&wanted)
        })
        .collect();
    let list = Rect::new(c.x, f.y, c.w, c.bottom() - f.y - 2.0 * ROW * k);
    kit::well(f.p, list);
    f.a.laid_out.push(list);
    let area = list.inset(4.0 * k);
    let row_h = LIST_ROW * k;
    #[allow(clippy::cast_precision_loss)]
    let content = rows.len() as f32 * row_h;
    let mut scroll = f.a.list_scroll;
    let offset = kit::scroll(f.p, f.ctx, area, content, &mut scroll);
    f.a.list_scroll = scroll;
    let bar = scroll_room(f.p, area, content);
    let gold = f.gold();
    let dim = f.dim();
    if rows.is_empty() {
        f.p.text_in(&dim, area, Align::Centre, "No command matches");
    }
    f.p.list.push_clip(area);
    for (n, cmd) in rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let row = Rect::new(
            area.x,
            area.y + n as f32 * row_h - offset,
            area.w - bar,
            row_h,
        );
        if row.bottom() < area.y || row.y > area.bottom() {
            continue;
        }
        if n % 2 == 1 {
            f.p.fill(row, 0x10FF_FFFF);
        }
        let on = f.a.chosen.is_some_and(|o| o.verb == cmd.verb);
        let over = f.ctx.over(&row) && f.ctx.over(&area);
        if on {
            kit::list_highlight(f.p, row, true);
        } else if over {
            f.p.fill(row, 0x20FF_FFFF);
        }
        let verb = format!("@{}", cmd.verb);
        let verb_r = Rect::new(row.x + 6.0 * k, row.y, 150.0 * k, row.h);
        let shown = f.p.fit(&gold, &verb, verb_r.w);
        f.p.text_in(&gold, verb_r, Align::Left, &shown);
        let about_r = Rect::new(
            verb_r.right() + 8.0 * k,
            row.y,
            row.right() - verb_r.right() - 14.0 * k,
            row.h,
        );
        let about = f.p.fit(&dim, cmd.about, about_r.w);
        f.p.text_in(&dim, about_r, Align::Left, &about);
        f.a.rows.push((verb, row));
        if over && f.ctx.input.clicked(&row) {
            f.a.chosen = Some(*cmd);
            f.a.set_field(field::ARGUMENTS, "");
        }
    }
    f.p.list.pop_clip();
    f.area(c.x, c.right(), list.bottom() + 6.0 * k);
    let usage_r = Rect::new(c.x, f.y, c.w, 20.0 * k);
    f.a.laid_out.push(usage_r);
    f.y += 24.0 * k;
    let Some(cmd) = f.a.chosen else {
        f.p.text_in(&dim, usage_r, Align::Left, "Choose a command to run it");
        return;
    };
    let usage = format!("@{} {}", cmd.verb, cmd.usage);
    let usage = f.p.fit(&gold, usage.trim_end(), usage_r.w);
    f.p.text_in(&gold, usage_r, Align::Left, &usage);
    let keep = f.width(AGAIN).max(110.0) + 5.0;
    let w = f.rest(keep);
    let hint = if cmd.usage.is_empty() {
        "Takes nothing"
    } else {
        "Arguments"
    };
    let args = f.field(field::ARGUMENTS, hint, w);
    let line = format!("@{} {args}", cmd.verb).trim_end().to_owned();
    let target = if admin_uses_selection(cmd.verb) {
        f.target
    } else {
        None
    };
    let without = target.is_none() && args.is_empty() && admin_needs_selection(cmd.verb);
    let w = keep - 5.0;
    if without {
        // The server would act on whatever it last took for the target.
        let r = f.slot(w);
        if kit::button_go(f.p, f.ctx, r, "Run", true) {
            f.a.sent = None;
            f.a.notice = Some("Select something first. This command acts on the selection.");
        }
        return;
    }
    // Green, unless it waits for a second press.
    let lines = Some(vec![line]);
    let key = lines.as_ref().map(|l| l.join("\n"));
    let armed = f.armed(key.as_deref());
    let r = f.slot(w);
    if let Some(key) = key {
        f.a.offered.push((key, r));
    }
    let pressed = if armed {
        kit::button_lit(f.p, f.ctx, r, AGAIN, true, true)
    } else {
        kit::button_go(f.p, f.ctx, r, "Run", true)
    };
    if cmd.danger {
        f.p.outline(r, k, DANGER_RULE);
    }
    f.fire(pressed, lines, cmd.danger, armed, target);
}

/// Under every page: what was last sent, and what came back.
fn replies_well(f: &mut Form<'_, '_, '_>, r: Rect) {
    let k = f.p.scale;
    let style = f.text_style();
    let dim = f.dim();
    kit::well(f.p, r);
    let inner = Rect::new(r.x + 10.0 * k, r.y + 6.0 * k, r.w - 20.0 * k, 18.0 * k);
    let now = f.ctx.time;
    if let Some(text) = f.a.notice {
        f.p.text_in(&style, inner, Align::Left, text);
        return;
    }
    let Some(sent) = &f.a.sent else {
        f.p.text_in(
            &dim,
            inner,
            Align::Left,
            "Replies from the server show here",
        );
        return;
    };
    let line = f.p.fit(&style, &sent.line, inner.w);
    f.p.text_in(&style, inner, Align::Left, &line);
    let area = Rect::new(
        r.x + 4.0 * k,
        inner.bottom() + 2.0 * k,
        r.w - 8.0 * k,
        r.bottom() - inner.bottom() - 6.0 * k,
    );
    if sent.replies.is_empty() {
        let at = inner.offset(0.0, 18.0 * k);
        if now - sent.at > NO_REPLY_SECONDS {
            f.p.text_in(&dim, at, Align::Left, "No reply from the server");
        } else {
            kit::busy_text_in(f.p, &dim, at, Align::Left, now, "Waiting for the server");
        }
        return;
    }
    let replies = sent.replies.clone();
    #[allow(clippy::cast_precision_loss)]
    let content = replies.len() as f32 * 16.0 * k;
    let offset = kit::scroll(f.p, f.ctx, area, content, &mut f.a.results_scroll);
    let bar = scroll_room(f.p, area, content);
    f.p.list.push_clip(area);
    for (n, reply) in replies.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let row = Rect::new(
            inner.x,
            area.y + n as f32 * 16.0 * k - offset,
            inner.w - bar,
            16.0 * k,
        );
        if row.bottom() < area.y || row.y > area.bottom() {
            continue;
        }
        let text = f.p.fit(&dim, reply, row.w);
        f.p.text_in(&dim, row, Align::Left, &text);
    }
    f.p.list.pop_clip();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_says_why_there_are_no_things_to_make_and_counts_them_with_nothing_typed() {
        let why = "This server does not provide a list of objects available to spawn.";
        let said = weenie_status(Err(Some(why)), false).expect("a reason");
        assert!(said.starts_with(why), "{said}");
        assert_eq!(weenie_status(Ok(9), false), None);
        assert_eq!(
            weenie_status(Ok(12_345), true).as_deref(),
            Some("12,345 objects available to spawn on this server. Search by name.")
        );
    }

    #[test]
    fn a_value_of_several_words_is_quoted_so_it_reaches_the_server_as_one() {
        assert_eq!(one_word("Foo"), "Foo");
        assert_eq!(one_word("Foo  Bar"), "\"Foo Bar\"");
        assert_eq!(one_word("say \"hi\" now"), "\"say hi now\"");
    }

    #[test]
    fn optional_words_need_every_one_before_them() {
        assert_eq!(in_order(&["", "", ""]).as_deref(), Some(""));
        assert_eq!(in_order(&["3", "", ""]).as_deref(), Some("3"));
        assert_eq!(in_order(&["3", "4", ""]).as_deref(), Some("3 4"));
        assert_eq!(in_order(&["", "4", ""]), None);
    }

    #[test]
    fn a_make_line_leaves_off_an_amount_of_one_and_needs_a_palette_before_a_shade() {
        assert_eq!(
            make_line("create", "7", 1, "", "").as_deref(),
            Some("@create 7")
        );
        assert_eq!(
            make_line("ci", "351", 3, "", "").as_deref(),
            Some("@ci 351 3")
        );
        assert_eq!(
            make_line("create", "7", 1, "12", "0.5").as_deref(),
            Some("@create 7 1 12 0.5")
        );
        assert_eq!(make_line("create", "7", 1, "", "0.5"), None);
    }

    /// Travel goes where a portal really sends, as the built-in End of Retail list has it: up on
    /// a platform or a tower, facing as the portal turns its traveller, and into a dungeon.
    #[test]
    fn going_to_a_portal_s_place_sends_teleloc_with_its_cell_height_and_facing() {
        let pieces = crate::pieces::Pieces::built_in();
        let file = super::super::map::places_file(pyreal_primitives::EraId::Eor);
        let places = super::super::map::read_places(pieces.get(file).expect("built in"));
        let go = |kind: PlaceKind, name: &str| {
            let place = places
                .iter()
                .find(|p| p.kind == kind && p.name == name)
                .unwrap_or_else(|| panic!("{name}"));
            place_line(place)
        };
        assert_eq!(
            go(PlaceKind::Drop, "Access to Crystal Mines"),
            "@teleloc 0x75D70015 [59.981 108.173 430.180] -0.707107 0.000000 0.000000 -0.707107",
            "on the mines' platform, 200 metres over the ground"
        );
        assert_eq!(
            go(PlaceKind::Drop, "Precarious Sojourn Portal"),
            "@teleloc 0x344F0007 [11.968 149.905 92.000] 0.969991 0.000000 0.000000 -0.243141"
        );
        assert_eq!(
            go(PlaceKind::Drop, "Beacon Tower"),
            "@teleloc 0x2AE2001C [84.146 84.015 23.080] 0.714421 0.000000 0.000000 -0.699716"
        );
        assert_eq!(
            go(PlaceKind::Dungeon, "Holtburg Dungeon"),
            "@teleloc 0x01F60289 [96.700 -10.000 0.000] -0.719279 0.000000 0.000000 -0.694721",
            "inside, where its entrance sends"
        );
        assert_eq!(
            go(PlaceKind::Town, "Holtburg"),
            "@tele 42.280n,33.310e",
            "a town's list has no height, so it goes by the map"
        );
    }

    #[test]
    fn a_place_on_the_map_is_worded_as_the_teleport_command_reads_it() {
        assert_eq!(exact_place(37.34, -67.0), "37.340n,67.000w");
        assert_eq!(exact_place(-0.5, 12.25), "0.500s,12.250e");
    }

    #[test]
    fn typed_coordinates_and_locations_are_told_from_names() {
        assert!(typed_coordinates("37.3s 67w").is_some());
        assert!(typed_coordinates("37.3S, 67.0W").is_some());
        assert!(typed_coordinates("holtburg").is_none());
        assert!(typed_coordinates("37.3s 67w holtburg").is_none());
        assert!(typed_location("0x7F0401AD [12.3 -28.4 0.0]"));
        assert!(!typed_location("0x"));
        assert!(!typed_location("holtburg"));
    }

    #[test]
    fn a_spot_is_worded_from_the_nearest_town() {
        let town = |name: &str, ns: f64, ew: f64| Place {
            kind: PlaceKind::Town,
            name: name.to_owned(),
            ns,
            ew,
            detail: None,
            on_era_map: true,
            at: None,
            to: None,
        };
        let places = [town("Zaikhal", 13.5, 0.4), town("Holtburg", 42.3, 33.3)];
        assert_eq!(
            near_town(&places, 5.0, 0.4).as_deref(),
            Some("South of Zaikhal")
        );
        assert_eq!(
            near_town(&places, 50.0, 41.0).as_deref(),
            Some("Northeast of Holtburg")
        );
        assert_eq!(
            near_town(&places, 42.5, 33.3).as_deref(),
            Some("In Holtburg")
        );
    }

    #[test]
    fn a_timestamp_is_taken_off_a_line_but_a_location_keeps_its_brackets() {
        assert_eq!(without_stamp("[12:30] Bob : 5"), "Bob : 5");
        assert_eq!(without_stamp("0x1 [1 2 3] 1 0 0 0"), "0x1 [1 2 3] 1 0 0 0");
    }
}
