//! What the interface reads of the game each frame, taken by the shell from the runtime.
//!
//! A plain snapshot, so the screens can be drawn (and tested) without a runtime behind them.

use pyreal_primitives::ObjectId;

/// One character on the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterEntry {
    pub id: ObjectId,
    pub name: String,
    /// Seconds until a pending deletion completes; `0` when the character is not being deleted.
    pub delete_seconds: u32,
}

/// A vital: current and maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vital {
    pub current: u32,
    pub max: u32,
}

impl Vital {
    /// How full, 0 to 1.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        if self.max == 0 {
            0.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            let r = self.current as f32 / self.max as f32;
            r.clamp(0.0, 1.0)
        }
    }
}

/// How the selected object relates to the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Relation {
    /// A creature that can be attacked.
    Hostile,
    /// A creature that can be attacked and is fighting the player.
    Engaged,
    /// A non-player character.
    Npc,
    /// Another player.
    Player,
    /// Anything else: an item, a door, a portal.
    #[default]
    Object,
}

/// The selected object, for the target bar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Target {
    pub id: ObjectId,
    pub name: String,
    /// The name as the bar shows it: a stack counted and in the plural.
    pub label: String,
    pub relation: Relation,
    /// Health as a ratio, when the client knows it.
    pub health: Option<f32>,
    pub level: Option<u32>,
    /// The icon the object shows in lists.
    pub icon: Option<u32>,
    /// The object as an item tile shows it, for its picture.
    pub look: Option<Item>,
    /// For a corpse, whether it has been opened and what was left in it.
    pub loot: Option<pyreal_client_contract::view::CorpseLoot>,
}

/// The debuffs a world sent, by the body they are on: each spell and its seconds left, `None` for
/// one with no end.
pub type SentDebuffs = std::collections::HashMap<ObjectId, Vec<(u32, Option<f64>)>>;

/// A spell cast at something: a count of such casts, what it was cast at, that thing's name, and
/// the spell's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CastAt {
    pub count: u64,
    pub on: ObjectId,
    pub name: String,
    pub spell: String,
}

/// An active enchantment, for the status row.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// The spell the enchantment is, for its examination.
    pub spell: u32,
    /// The layered enchantment id: each caster's copy of a spell has a layer of its own.
    pub layered: u32,
    pub name: String,
    /// The spell's icon in the game data (AC's `0x06` picture).
    pub ac_icon: u32,
    pub harmful: bool,
    /// Seconds left; `None` for one that does not run out.
    pub remaining: Option<f64>,
    /// A stronger or later one of its category is in force over it.
    pub superseded: bool,
}

/// Where getting into the world stands before character select can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectPhase {
    /// Reaching the server.
    #[default]
    Connecting,
    /// The server is checking or updating the data files.
    Updating,
    /// The client is making the world's art packs ready.
    Loading,
    /// Character select can be used: log in, create, delete.
    Ready,
}

/// One radar blip, in metres from the player, north up.
#[derive(Debug, Clone, PartialEq)]
pub struct Blip {
    pub id: ObjectId,
    pub dx: f32,
    pub dy: f32,
    pub kind: BlipKind,
    /// The game's own colour for it, `0xAARRGGBB`, and its shape (the game's blip shape
    /// number); 0 for either leaves the kind to decide.
    pub colour: u32,
    pub shape: u8,
    /// Its name, for the radar's tooltip.
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlipKind {
    Creature,
    Npc,
    Player,
    Fellow,
    Portal,
    Item,
    Selected,
}

/// A name over something in the world: where its top is on screen, what it is, and whether it is
/// the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct Nameplate {
    /// What it names.
    pub id: ObjectId,
    pub name: String,
    /// The point over its body, over its origin, in screen pixels: the name stands on it.
    pub x: f32,
    pub y: f32,
    pub kind: BlipKind,
    pub selected: bool,
    /// The object's box on screen, in pixels.
    pub bounds: crate::draw::Rect,
    /// How far the object is from the player, in metres, when both have a place in the world.
    pub distance: Option<f32>,
    /// How near it is for the name's size and fade: 1 where names are whole, falling to 0 where
    /// they are gone, further outdoors than in.
    pub nearness: f32,
}

/// A box the game has put up: a question for Yes or No, or a message to acknowledge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub id: u64,
    pub text: String,
    /// Yes and No, rather than one OK.
    pub question: bool,
    /// It takes every press until it is answered.
    pub modal: bool,
    /// How many questions wait behind it.
    pub waiting: usize,
    /// An Advocate's offer, under this title, answered Accept or Decline.
    pub offer: Option<String>,
}

/// Which of the examine window's panes an appraisal fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExaminePane {
    #[default]
    Item,
    Creature,
    Character,
}

/// What the examine window shows: the game's appraisal of one object, in the game's own words.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Examined {
    pub id: ObjectId,
    pub pane: ExaminePane,
    pub title: String,
    pub icon: Option<u32>,
    /// The object as an item tile shows it, for its picture.
    pub look: Option<Item>,
    /// The item's description, block by block: the text, whether it follows on the next line
    /// (rather than after a blank one), and its colour (0 plain, 1 raised by magic, 2 lowered,
    /// 3 unknown).
    pub runs: Vec<(String, bool, u8)>,
    /// Lines of `runs` drawn in coloured pieces (the spell list's graded spells), each the pieces
    /// that make up the line.
    pub pieces: Vec<Vec<(String, u8)>>,
    /// The inscription and its signature line, as the game shows them.
    pub inscription: Option<(String, String)>,
    /// Whether the player may write on the item: it is inscribable, and theirs and unsigned or
    /// signed by them, as the game's examine panel decides.
    pub inscription_editable: bool,
    /// What is written on the item now, and who signed it: what an edit is compared with.
    pub inscription_value: String,
    pub scribe: String,
    pub level: String,
    /// The creature's attributes and vitals: label, value, colour.
    pub rows: Vec<(String, String, u8)>,
    /// The extra rows under them (a player's allegiance, armour, ratings; a creature's
    /// ratings): label, value, colour.
    pub misc: Vec<(String, String, u8)>,
    /// `misc` with the ratings the game's own panel leaves out, where it has any: DreamWeave's
    /// examine window shows these.
    pub misc_all: Option<Vec<(String, String, u8)>>,
    /// What kind of creature a creature is, as the game names it (`Fire Elemental`), shown
    /// beside its level under its name.
    pub kind: Option<String>,
    /// A player's heritage, profession, PK status and allegiance.
    pub heritage: Option<String>,
    pub profession: Option<String>,
    pub pk: Option<String>,
    pub allegiance: Option<String>,
    /// Another player's name, for the Tell button; `None` for anything else and for oneself.
    pub tell: Option<String>,
    /// The first lines under the rule, and their colours: a spell scroll's known spell and its
    /// untrained school.
    pub notes: Vec<(String, u8)>,
    /// Where a treasure map leads, north and east, as Conquest's own properties say.
    pub leads_to: Option<(f64, f64)>,
    /// What is examined, for the administrator's commands on it.
    pub examinee: pyreal_client_model::cmd::admin::Examinee,
}

/// A chat line, as the log window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLine {
    pub chat_type: u8,
    pub text: String,
    /// The chat window it is addressed to; `0` is a broadcast every window's filter decides.
    pub window: u32,
}

impl ChatLine {
    /// A line as the game delivers it, its timestamp prefix in front.
    #[must_use]
    pub fn from_message(m: pyreal_client_contract::chat::interface::ChatMessage) -> Self {
        use pyreal_client_model::chat::text_type::{MAGIC, SPELLCASTING};
        // Spell words take the Spell Words channel, and the game's other `Spellcasting` lines (a
        // cloak's) take Magic, which draws in the same colour.
        let ty = if m.spell_words {
            SPELLCASTING
        } else if u32::from(m.ty) == SPELLCASTING {
            MAGIC
        } else {
            u32::from(m.ty)
        };
        let chat_type = u8::try_from(ty).unwrap_or(m.ty);
        Self {
            chat_type,
            // The game ends many lines (combat's among them) with a line break, which the log
            // starts each line on anyway. The game's own timestamp is left off: the log writes
            // its own, as its settings say.
            text: m.body.trim_end_matches(['\n', '\r']).to_owned(),
            window: m.window,
        }
    }
}

/// One of the game's chat windows, as the log window's tabs show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatWindow {
    /// The game's window id.
    pub id: u32,
    /// Which kinds of message it shows of the broadcast ones.
    pub filter: u64,
    /// Its title, when the game has set one.
    pub title: Option<String>,
}

/// A slot of the shortcut bar: an item or a spell.
#[derive(Debug, Clone, PartialEq)]
pub struct Shortcut {
    pub index: u32,
    pub name: String,
    pub object: Option<ObjectId>,
    pub spell: Option<u32>,
    pub ac_icon: Option<u32>,
    /// The item's cooldown: seconds left and its whole length, while it is cooling down.
    pub cooldown: Option<(f64, f64)>,
    /// The item as an item tile shows it, for its picture.
    pub look: Option<Item>,
}

/// An item, for the inventory and character windows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    pub id: ObjectId,
    pub name: String,
    pub ac_icon: Option<u32>,
    /// The pictures under and over the icon that the game composes an item's tile from.
    pub underlay: Option<u32>,
    pub overlay: Option<u32>,
    pub stack: Option<u32>,
    /// Where it is worn, as a bit mask; `0` when carried.
    pub worn: u32,
    /// Where it can be worn or wielded, as its description says; `0` for a thing that cannot be.
    pub equip_locations: u32,
    /// How it is used, as its description says: a mask, `0x8` for what is used from the pack.
    pub useability: u32,
    /// The ammunition it shoots or is, as its description says; `0` for a thrown weapon and the
    /// rest.
    pub ammo_type: u16,
    /// It cannot be given away or dropped, as its appraisal says (when it has been appraised).
    pub attuned: bool,
    /// Its weenie class.
    pub wcid: u32,
    pub container: bool,
    /// What the game's item lists draw it from: its type and effects (the tile and the glow its
    /// icon is composed with), a container's capacity and how full it is.
    pub decoration: Option<pyreal_client_contract::view::SlotDecoration>,
    /// Its cooldown: seconds left and its whole length, while it is cooling down.
    pub cooldown: Option<(f64, f64)>,
    /// What its description and appraisal say about selling it, for Add Junk.
    pub safety: pyreal_client_contract::view::SellSafety,
}

/// What the spells in force and vitae make of a skill, an attribute or a vital's maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// The value with no enchantment on it.
    pub base: i32,
    /// What the spells in force add to it; negative when they lower it.
    pub magic: i32,
    /// What vitae takes from it: zero, or negative under a vitae penalty.
    pub vitae: i32,
}

impl Modifiers {
    /// From the value with no enchantment, the value with every enchantment (vitae's among
    /// them), and vitae's part of the difference.
    #[must_use]
    pub const fn of(base: i32, enchanted: i32, vitae: i32) -> Self {
        Self {
            base,
            magic: enchanted.saturating_sub(vitae).saturating_sub(base),
            vitae,
        }
    }

    /// The colour the value is drawn in: 1 raised by magic, 2 lowered by it, 0 neither. Vitae
    /// alone colours nothing.
    #[must_use]
    pub const fn colour(&self) -> u8 {
        if self.magic > 0 {
            1
        } else if self.magic < 0 {
            2
        } else {
            0
        }
    }

    /// The value's breakdown as its tooltip shows it: the base, then what magic adds or takes
    /// in brackets ("200 (+35)", "200 (-20)"), then vitae's penalty, if any, on a line of its
    /// own.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![match self.magic {
            0 => self.base.to_string(),
            m if m > 0 => format!("{} (+{m})", self.base),
            m => format!("{} ({m})", self.base),
        }];
        if self.vitae < 0 {
            lines.push(format!("Vitae: {}", self.vitae));
        }
        lines
    }
}

/// A skill, for the character window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Skill {
    pub name: String,
    /// What it does, in the game's own words; empty when the game's data says nothing.
    pub description: String,
    /// Its value with the spells in force and vitae: the one the window shows.
    pub value: u32,
    /// What its value is made of.
    pub modifiers: Modifiers,
    /// 1 untrained, 2 trained, 3 specialised.
    pub training: u32,
    /// An untrained skill that can't be used until it is trained.
    pub unusable: bool,
    /// The skill's id, as the game's training messages name it.
    pub id: u32,
    pub icon: Option<u32>,
    /// What raising it costs: experience to raise a trained skill by one and by ten, or the
    /// skill credits to train an untrained one (in `cost`).
    pub cost: u32,
    pub cost_10: u32,
    /// How many levels the raise by ten buys: ten, or what is left below the cap.
    pub count_10: u32,
    /// How its base comes from attributes, in words; `None` when no attribute adds to it.
    pub formula: Option<String>,
    /// What that formula gives with the unenchanted attributes now.
    pub from_attributes: u32,
}

/// An attribute or vital the player can raise with experience, for the character window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatRow {
    pub name: String,
    /// The id the game's training messages name it by: an attribute's own, a vital's maximum.
    pub wire: u32,
    /// A vital rather than an attribute.
    pub vital: bool,
    /// What the row shows: the value, or a vital's current and maximum.
    pub shown: String,
    /// What its value (a vital's maximum) is made of.
    pub modifiers: Modifiers,
    /// Experience to raise it by one and by ten.
    pub cost: u32,
    pub cost_10: u32,
    /// How many levels the raise by ten buys: ten, or what is left below the cap.
    pub count_10: u32,
}

/// A spell of the spellbook, for the actions window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spell {
    /// The player's charge on it as a whole percent, on a world with charges.
    pub charge: Option<u32>,
    pub id: u32,
    pub name: String,
    pub school: u32,
    pub level: u32,
    pub ac_icon: u32,
    /// What the icon is composed with: the first component's power and the spell's bitfield.
    pub icon_power: u32,
    pub bitfield: u32,
    /// What the spell is about, which its tab's filters go by.
    pub topic: Option<pyreal_client_contract::spellbook::SpellTopic>,
}

/// An administrator's teleport aimed over the world: the place under the pointer and what the
/// buttons did there this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WorldAim {
    /// The game's coordinates `(ns, ew)` of the surface drawn under the pointer; `None` over the
    /// sky.
    pub place: Option<(f64, f64)>,
    /// The left button clicked there.
    pub clicked: bool,
    /// The right button clicked there.
    pub cancelled: bool,
}

/// The tooltip line for a pyreal total that counts the bank ([`GameState::pyreals_note`]).
pub const PYREALS_WITH_BANK: &str =
    "On DreamWeave this total counts the pyreals in your bank as well as the ones you carry.";

/// The next level that grants skill credits, as the Skills tab's tooltips tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NextSkillCredit {
    /// No experience table yet.
    #[default]
    Unknown,
    /// The level and the credits it grants.
    At { level: u32, credits: u32 },
    /// No later level grants any.
    None,
}

impl NextSkillCredit {
    /// The tooltip's sentence, when there is one.
    #[must_use]
    pub fn sentence(self) -> Option<String> {
        match self {
            Self::Unknown => None,
            Self::At { level, credits } => Some(format!(
                "You gain {credits} skill credit{} at level {level}.",
                if credits == 1 { "" } else { "s" }
            )),
            Self::None => Some("No later level grants skill credits.".to_owned()),
        }
    }
}

/// Everything the interface reads of the game this frame.
#[derive(Debug, Clone, Default)]
pub struct GameState {
    /// The plugin host's question to the player (a file a plugin asks for), shown as a dialog of
    /// the interface until a press on one of its buttons, or Escape, answers it.
    pub host_question: Option<pyreal_client_runtime::dialogs::HostQuestion>,
    /// Whether the window is full screen, where the host can make it so: what the switch on the
    /// screens before the world shows.
    pub full_screen: Option<bool>,
    /// The window's size, its screen's usable area and whether it is full screen, for the
    /// Resolution row, where the host says.
    pub window_sizes: Option<pyreal_client_contract::resolution::WindowSizes>,
    /// Where the experimental rendering effects stand on the device the client draws with, for
    /// the options page.
    pub hifi: pyreal_client_contract::options::fidelity::Availability,
    /// The world's policy: which of the client's own features it turns off
    /// ([`GameState::allows_feature`]).
    pub world_policy: std::sync::Arc<pyreal_plugin_api::WorldPolicy>,
    /// Where that policy came from and when it was read, for the Automation window.
    pub policy_origin: std::sync::Arc<pyreal_plugin_api::PolicyOrigin>,
    /// The graphics card drawing to the window, for the quality preset suggested for it.
    pub graphics_adapter: Option<pyreal_client_contract::options::auto_quality::Adapter>,
    // ---- the connection ----
    /// The running client's version, as its host names it (`0.3.0`): what the pre-game screens
    /// show.
    pub client_version: String,
    /// A server link exists.
    pub connected: bool,
    /// Where getting into the world stands before character select can be used: still
    /// connecting, the server updating the data files, or ready.
    pub connect_phase: ConnectPhase,
    /// While the data files are being updated: the bytes received so far and the bytes expected,
    /// once the server has said how many.
    pub patch_progress: Option<(u64, u64)>,
    /// The session's state, in words.
    pub session: String,
    /// The account.
    pub account: String,
    /// The server's world name, once it has said.
    pub world: Option<String>,
    /// The known community server the session is on, by its id (`dreamweave`): matched by host,
    /// then by world name ([`pyreal_client_runtime::known_servers`]).
    pub server_id: Option<String>,
    /// DreamWeave's own messages the client kept, newest last, each numbered: its quest tracker.
    pub dreamweave_feed: Vec<pyreal_client_model::server_feed::FeedMessage>,
    /// What the world says to the players choosing a character, when it says anything.
    pub world_message: Option<String>,
    /// What a plugin that logged the character out says about it, shown above the world's message.
    pub plugin_notice: Option<pyreal_client_contract::pregame::PluginNotice>,
    /// The characters whose look is remembered from their last time in the world, so character
    /// select can show them.
    pub known_looks: Vec<ObjectId>,
    /// Each listed character's heritage group, where its looks are remembered.
    pub heritages: std::collections::BTreeMap<ObjectId, u32>,
    /// The selection is a thing to pick up off the ground: an item of no one's.
    /// The selection is used where it stands (a door, a lever), from a distance.
    pub target_usable_here: bool,
    pub target_pickable: bool,
    /// The selection is a container in the world (a corpse, a chest, a pack on the ground).
    pub target_container: bool,
    /// The selection cannot be moved from where it stands (a corpse, a chest).
    pub target_stuck: bool,
    /// Each listed character's level as it was when last seen in the world, for character
    /// select; a character never seen, or seen before levels were kept, has none.
    pub levels: std::collections::BTreeMap<ObjectId, u32>,
    /// What the world says of the characters at character select (DreamWeave).
    pub character_details:
        std::collections::BTreeMap<ObjectId, pyreal_client_contract::pregame::ServedDetails>,
    /// The player's own clock, "8:43 PM".
    pub local_time: Option<String>,
    /// Whether the account may make the heritages and start town the third expansion added.
    pub account_has_tod: bool,
    /// How many items the main pack holds, as the game has the player's capacity.
    pub pack_capacity: Option<u32>,
    /// How many side packs the character has places for, when the game says: seven, and an eighth
    /// with the Shadow of the Seventh Mule.
    pub side_pack_places: Option<usize>,
    /// The account's first free character slot, when it has one.
    pub free_slot: Option<i32>,
    /// The game's last verification answer to a character sent, and how many it has had.
    pub chargen_response: Option<u32>,
    pub chargen_response_notices: u32,
    /// The two seeds the client's start-up gave the creation dice, once it has them.
    pub chargen_seeds: Option<(i32, u32)>,
    /// The last answer's refusal, in the game's words; `None` for an acceptance.
    pub chargen_refusal: Option<String>,
    /// The host the client connected to.
    pub host: String,
    /// The world's address, `host:port`, as the client connects to it: what the characters'
    /// looks, HUD layouts and cross hotbars are kept by, since two worlds, even on one host, may
    /// each have a character of one name.
    pub address: String,
    /// The player looks where the camera does (camera-based movement), rather than along the
    /// character's facing.
    pub look_by_camera: bool,
    /// Where each thing the pad can select stands on screen, for those in view.
    pub on_screen: std::collections::BTreeMap<pyreal_primitives::ObjectId, (f32, f32)>,
    /// The things the last world draw could see (a click could pick them): `None` before a draw.
    pub in_sight: Option<std::collections::BTreeSet<pyreal_primitives::ObjectId>>,
    /// The text properties of the player module the server keeps for the character: `None`
    /// before it has arrived.
    pub player_module_strings: Option<Vec<(u32, String)>>,
    /// The account's characters, once the server has listed them.
    pub characters: Vec<CharacterEntry>,
    /// How many characters the account may have.
    pub character_slots: u32,
    /// Why the connection failed, in words.
    pub failure: Option<String>,
    /// A log-on is in progress.
    pub entering: bool,
    /// The world is hidden for a log-in or a portal, and the tunnel's swirl is showing.
    pub teleporting: bool,
    /// The session has ended; [`Self::failure`] says why.
    pub disconnected: bool,
    /// The server's last line about the session's end, when one came shortly before it.
    pub failure_line: Option<String>,
    /// How many times the server logged the character off unasked, and its last line about it.
    pub server_log_offs: u32,
    pub server_log_off_line: Option<String>,

    /// Explore mode, while it is up: no server and no body, a free camera.
    pub explore: Option<pyreal_client_runtime::explore::ExploreView>,

    // ---- the player ----
    pub in_world: bool,
    pub name: String,
    pub level: u32,
    pub health: Vital,
    pub stamina: Vital,
    pub mana: Vital,
    pub total_xp: u64,
    pub unassigned_xp: u64,
    /// The luminance the character has and the most it can hold; `(0, 0)` without luminance.
    pub luminance: (i64, i64),
    /// The luminance earned this login as the server counts it; `None` where it sends no count.
    pub luminance_earned: Option<i64>,
    /// The properties of the character's own that the server's window reads, by number.
    pub own_properties: OwnProperties,
    /// Experience needed for the next level, from the level table.
    pub xp_next: Option<u64>,
    /// Experience at which this level began.
    pub xp_this: Option<u64>,
    /// Nothing more is owed for a level: the last level, or the cap.
    pub xp_capped: bool,
    /// The total experience that reaches each level, by level, from the game's table.
    pub level_totals: std::sync::Arc<[u64]>,
    pub pyreals: u64,
    pub burden: Option<f32>,
    pub vitae: Option<f32>,
    /// The vitae window's numbers: the multiplier, the experience earned back towards the next
    /// point, and the experience a point takes.
    pub vitae_display: Option<pyreal_client_contract::VitaeDisplay>,
    /// The vitae and burden windows' explanations, in the game's own words, while each is open.
    pub vitae_words: Option<String>,
    pub burden_words: Option<String>,
    /// `1` peace, `2` melee, `4` missile, `8` magic.
    pub combat_mode: u32,
    /// The player fights in the dual wield stance.
    pub dual_wielding: bool,
    /// The power bar's charge, 0 to 1, while an attack or a jump is being built.
    pub power: Option<f32>,
    /// It is a jump's charge rather than an attack's.
    pub power_jump: bool,
    /// The combat window's settings: the attack height asked for and the power it aims at.
    pub combat_bar: pyreal_client_contract::view::CombatBar,
    pub gender: String,
    pub heritage: String,
    pub title: String,
    pub attributes: Vec<(String, u32)>,
    pub skills: Vec<Skill>,
    /// The game's spells, for RynthOracle.
    pub spell_table: Option<std::sync::Arc<pyreal_assets::tables::SpellTable>>,
    /// The character's counts RynthOracle's augmentations go by, by property.
    pub oracle_ints: std::collections::BTreeMap<u32, i32>,
    /// The attributes and vitals with their raise costs, in the character window's order.
    pub stats: Vec<StatRow>,
    /// The skill credits the player has to train skills with.
    pub skill_credits: i64,
    /// The next level that grants skill credits, from the world's experience table.
    pub next_skill_credit: NextSkillCredit,
    pub effects: Vec<Effect>,
    pub target: Option<Target>,
    pub blips: Vec<Blip>,
    /// The Mules and summoned creatures the world keeps off the game's radar, which the dungeon
    /// map shows. For the radar's drawing alone: they are no targets for Tab and get no names.
    pub radar_pets: Vec<Blip>,
    /// The Mules and summoned creatures among [`Self::targets`], and whether each is the player's
    /// own, which the radar and the dungeon maps ring.
    pub pets_near: std::collections::HashMap<ObjectId, bool>,
    /// The player's own DreamWeave mule where it stands near, as a fighter or as the storage it
    /// opens in town, whether or not the interface shows it.
    pub mule_near: Option<ObjectId>,
    /// Each blip's description bits, which tell a vendor, a door, a corpse or a life stone apart
    /// for the radar's shapes.
    pub blip_bits: std::collections::HashMap<ObjectId, u32>,
    /// The object under the pointer in the world, as last found, which a drop there lands on.
    pub pointed: Option<ObjectId>,
    /// Each object's height over the player's, in metres, for the dungeon map's levels.
    pub heights: std::collections::HashMap<ObjectId, f32>,
    /// What the game's assess told of the creatures with a name over them.
    pub assessed: std::collections::HashMap<ObjectId, crate::ui::plates::Assessed>,
    /// The health share of each body with a name over it, live, from a world that sends every
    /// creature's health (the health bars extension, or DreamWeave for monsters and pets); empty
    /// from any other.
    pub healths: std::collections::HashMap<ObjectId, f32>,
    /// The health share last told of each creature with a name over it, by any world.
    pub told_healths: std::collections::HashMap<ObjectId, f32>,
    /// The world sends every creature's health and players' too (the health bars extension).
    pub health_feed: bool,
    /// Everyone's debuffs on the bodies with a name over them and the selection, each spell and
    /// its seconds left (`None` with no end), from a world that sends them (DreamWeave); `None`
    /// from any other.
    pub debuff_feed: Option<SentDebuffs>,
    /// Whether the character is in one of DreamWeave's Threads, once the server has said; `None`
    /// from a teleport's start to its answer, and on any other world.
    pub in_thread: Option<bool>,
    /// The quest givers among the bodies with a name over them and the selection, from a world
    /// that marks them (DreamWeave).
    pub quest_givers: std::collections::HashMap<
        ObjectId,
        pyreal_client_model::server_feed::quest_givers::QuestGiver,
    >,
    /// The weenie class of each of [`Self::quest_givers`].
    pub quest_giver_wcids: std::collections::HashMap<ObjectId, u32>,
    /// The last spell cast at something, so the health bars put a debuff on the one creature it
    /// went on.
    pub cast_at: Option<CastAt>,
    /// Everything about the player the pad can select, radar or not: doors, corpses, chests,
    /// people, creatures, things on the ground.
    pub targets: Vec<Blip>,
    /// The names over the people and creatures near enough to read.
    pub nameplates: Vec<Nameplate>,
    /// The player, whose main pack is the player itself.
    pub player_id: Option<ObjectId>,
    /// The player as the main pack's tile shows them: the game's backpack picture.
    pub main_pack: Option<Item>,
    /// The chest or corpse open on the ground: its id, its name and its contents.
    pub loot: Option<(ObjectId, String, Vec<Item>)>,
    /// The open chest or corpse was opened on the player's behalf (Auto-Loot or a plugin), not by
    /// the player.
    pub loot_on_behalf: bool,
    /// The open chest or corpse as its tile in the loot window's pack column shows it.
    pub loot_look: Option<Item>,
    /// The packs in the open chest or corpse, each with what it holds.
    pub loot_packs: Vec<(Item, Vec<Item>)>,
    /// How many items the open chest or corpse holds, its slot count: `None` when it has no
    /// limit or does not say.
    pub loot_capacity: Option<i32>,
    /// The open chest is one the player stores things in: a house's, or a pack on the ground.
    pub loot_stores: bool,
    /// The items in the packs that join a stack of the same thing in it.
    pub deposits: Vec<ObjectId>,
    /// A Loot All run is moving the loot's items to the pack.
    pub looting_all: bool,
    /// How far the item run (a group moved, given or dropped, or loot sorted) has got.
    pub item_run: Option<pyreal_client_contract::view::ItemRunProgress>,
    /// The scrolls in the packs whose spell the character does not know, one per spell.
    pub unknown_scrolls: Vec<ObjectId>,
    /// Those of them the game's rule lets the character learn now, and how many it leaves out.
    pub learnable_scrolls: pyreal_client_contract::view::LearnableScrolls,
    /// How many the character carries of each item on Item Counts, by name.
    pub item_counts: Vec<(String, u32)>,
    /// The vendor the player is dealing with, while its window is open.
    pub shop: Option<pyreal_client_contract::view::ShopView>,
    /// That vendor was opened on the player's behalf (RynthSuite or a plugin), not by the player.
    pub shop_on_behalf: bool,
    /// The rows of a player's own storage bought from since the character came in, each with the
    /// item it brought.
    pub bought: Vec<(ObjectId, ObjectId)>,
    /// The game asked for the vendor's buying tab (filling spell components).
    pub shop_buying: bool,
    /// The objects the vendor and trade windows list, as item tiles show them, for their
    /// pictures.
    pub looks: Vec<Item>,
    /// The secure trade under way.
    pub trade: Option<pyreal_client_contract::view::TradeView>,
    /// `@clear` was typed: the log empties.
    pub chat_cleared: bool,
    /// The spellbook's chosen spell and the game's examination of it.
    pub spell_detail: Option<(u32, pyreal_client_contract::view::SpellExamineView)>,
    /// The spell the spell information window shows and the game's examination of it.
    pub spell_identify: Option<(u32, pyreal_client_contract::view::SpellExamineView)>,
    /// The fellowship, whole, the allegiance and the friends, for the social windows.
    pub fellowship_view: Option<pyreal_client_contract::view::FellowshipView>,
    /// The AI Players in the player's company and their modes, from a world that tells them.
    pub ai_fellows: Vec<pyreal_client_contract::view::AiFellowView>,
    pub roster: pyreal_client_contract::view::AllegianceRoster,
    pub friend_list: Vec<pyreal_client_contract::view::FriendEntry>,
    /// The player's own options (the character options), as the game holds them.
    pub options: Vec<(pyreal_client_contract::view::PlayerOption, bool)>,
    /// Whether the world has sent the character's options yet: until it has, [`Self::options`]
    /// reads every option off.
    pub options_known: bool,
    /// The book open, as the game holds it.
    pub book: Option<pyreal_client_contract::view::BookView>,
    /// The salvage window: the tool, and the items gathered to break down.
    pub salvage: Option<(ObjectId, Vec<Item>)>,
    /// The spell components, by category, with how many are carried and wanted.
    pub components: Vec<pyreal_client_contract::view::ComponentCategory>,
    /// The components of the world's era, carried or not, as the Components tab lists them.
    pub components_in_world: Vec<pyreal_client_contract::view::ComponentCategory>,
    /// Components carried none of that stay listed, for a warning or a wanted count, each with
    /// its category.
    pub components_kept: Vec<(u32, pyreal_client_contract::view::ComponentRow)>,
    /// The Mana Stones the Components tab lists under the components.
    pub mana_stones: Vec<pyreal_client_contract::view::ManaStoneRow>,
    /// The wanted Mana Stone counts above none, by class.
    pub mana_stones_wanted: Vec<(u32, i32)>,
    /// The wanted component counts above none, by class.
    pub desired_components: Vec<(u32, i32)>,
    /// The player descriptions arrived since entering the world, once one has.
    pub player_desc_serial: Option<u64>,
    /// The components carried at or below their warning.
    pub low_components: Vec<crate::ui::panels::component_watch::LowComponent>,
    /// The contracts held, whole, for the Journal.
    pub contracts: Vec<pyreal_client_contract::view::ContractEntry>,
    /// The character's titles and the one shown.
    pub titles: pyreal_client_contract::view::CharacterTitles,
    /// The world's services: housing, chess, the barber, research, and the era's systems.
    pub world_services: crate::ui::panels::world::WorldServices,
    /// The sigil slots the character has unlocked on a world that has them, one bit each.
    pub sigil_slots: u8,
    /// The character's life facts: age, deaths, burden, augmentations, innate attributes.
    pub character_info: Option<pyreal_client_contract::view::CharacterInfo>,
    /// The link: the last round trip in milliseconds, the packet loss as a ratio, and the
    /// seconds since the server was last heard (none when it is not).
    pub ping_ms: Option<f64>,
    pub packet_loss: f32,
    pub link_quiet: Option<f64>,
    /// The object being examined, once the game's appraisal of it has come.
    pub examined: Option<Examined>,
    /// The appraisals of the objects the interface watched last frame, for item details on hover.
    pub appraised: Vec<crate::ui::appraisals::Appraised>,
    /// The carried and worn items that changed since they were assessed.
    pub changed_items: Vec<ObjectId>,
    /// An examine was asked for since the last frame: the window opens.
    pub examine_opened: bool,
    /// The game asked for the examine window to close (the examine key again).
    pub examine_closed: bool,
    /// A use or an examine is waiting for its target: a click on an item or a shortcut gives it.
    pub targeting: bool,
    /// The item whose use waits for what it is used on, while it does.
    pub armed: Option<ObjectId>,
    /// How many combines (a use of one item on another) the client has sent.
    pub combines: u32,
    /// How far the radar reaches, in metres: further outdoors than in.
    pub radar_range: f32,
    /// The boxes the game has put up, messages first and then the question on screen.
    pub prompts: Vec<Prompt>,
    /// Where on screen the pad's alternate selection stands, raised to its middle.
    pub alt_at: Option<(f32, f32)>,
    /// Sense's nearest finds as the world places them, for their marks over it.
    pub sense_marked: Vec<crate::ui::sense::Marked>,
    /// The pad's alternate selection as the target bar shows it while it is up, in place of the
    /// selection.
    pub alt_target: Option<Target>,
    /// Whether the character is an administrator, who alone has the Admin window.
    pub is_admin: bool,
    /// The world's weenie list, while the Admin window's Find and Spawn wants it.
    pub weenies: Option<pyreal_client_runtime::weenie_list::WeenieListState>,
    /// The Admin window's teleport aimed over the world, while the pointer is on it.
    pub world_aim: Option<WorldAim>,
    /// The player's heading, degrees clockwise from north.
    pub heading: f32,
    /// The way the camera looks, degrees clockwise from north, as `heading` is given.
    pub camera_heading: f32,
    /// The player's map coordinates, north and east positive.
    pub coords: Option<(f32, f32)>,
    /// How long Low-Power Mode has shown, in seconds, while it shows: the card is drawn alone.
    pub low_power_for: Option<f64>,
    /// The Client Monitor's figures: the client's own CPU, memory, frames and power.
    pub monitor: Option<pyreal_client_runtime::monitor::Figures>,
    /// Where the viewer stands in the game's coordinates, `(ns, ew)`, to the metre: the player's
    /// body, indoors too, or explore mode's camera.
    pub here: Option<(f64, f64)>,
    /// Whether the player stands in a dungeon, where the waypoint's arrows are not shown.
    pub in_dungeon: bool,
    /// The character's death count, once the game has sent it: the corpse marker follows it.
    pub deaths: Option<i32>,
    /// The landcell the viewer stands in.
    pub cell: Option<u32>,
    /// The trip the interface asked for, as the travel last told it.
    pub travel: crate::ui::travel::TravelState,
    /// Where the viewer stands in that cell's landblock, in metres east, north and up.
    pub local: Option<(f32, f32, f32)>,
    /// The objects in the world named as the player's corpse.
    pub own_corpses: Vec<crate::ui::corpse::Lying>,
    /// The last outside death the game keeps for the character.
    pub last_outside_death: Option<crate::ui::corpse::Place>,
    /// Whether the character is a PK Lite.
    pub pk_lite: bool,
    pub shortcuts: Vec<Shortcut>,
    pub spells: Vec<Spell>,
    /// The spell bar's tabs, each a list of spell ids.
    pub spell_tabs: Vec<Vec<u32>>,
    /// Why each spell on the tabs cannot be cast now, for the bar to dim it.
    pub spell_unready:
        std::collections::BTreeMap<u32, pyreal_client_contract::spellbook::SpellUnready>,
    /// Where the recall, summoning and tie spells lead, as far as the client knows.
    pub spell_places: std::sync::Arc<pyreal_client_runtime::travel::SpellPlaces>,
    /// The keys that turn the spell bar to the previous and the next tab, as the key map names
    /// them, for the bar to show; empty while unknown or unbound.
    pub spell_tab_keys: (String, String),
    /// Friends, and whether each is online.
    pub friends: Vec<(String, bool)>,
    /// Pack contents: the main pack's items, then each side pack with its items.
    pub pack: Vec<Item>,
    pub side_packs: Vec<(Item, Vec<Item>)>,
    pub equipped: Vec<Item>,
    pub allegiance: Vec<(String, String)>,
    pub fellowship: Vec<(String, Vital, Vital, Vital, bool)>,
    /// The in-game date and time of day, as the game words them.
    pub game_time: Option<(String, String)>,
    /// Day or night in the world now, and how long until it changes.
    pub day_clock: Option<pyreal_client_contract::view::DayClock>,
    /// Chat lines received this frame.
    pub new_chat: Vec<ChatLine>,
    /// This frame's melee and missile combat lines, as the game composes them from its combat
    /// notifications, whether or not combat text is squelched in chat.
    pub combat_lines: Vec<ChatLine>,
    /// This frame's hits the player and their pet dealt and took, from a world with the damage
    /// dealt extension.
    pub damage_hits: Vec<pyreal_client_model::combat::DamageHit>,
    /// The world sends those hits, so combat numbers come from them rather than from chat.
    pub damage_feed: bool,
    /// The player's own pets among this frame's hits.
    pub own_pets: std::collections::BTreeSet<ObjectId>,
    /// This frame's Dirty Fighting looks the world played: on which body, and the script type.
    pub proc_scripts: Vec<(ObjectId, u32)>,
    /// The player's own deaths the game reported by object id this frame: the killer's name,
    /// `Some(None)` for no killer (a fall, `@die`), `None` for a killer the client does not know.
    pub own_deaths: Vec<Option<Option<String>>>,
    /// What the world's era has, for the option rows that need it; `None` has everything.
    pub era: Option<pyreal_primitives::EraFeatures>,
    /// The era the world plays.
    pub era_id: pyreal_primitives::EraId,
    /// The skills character creation offers in this world; `None` for every one in the files.
    pub creation_skills: Option<&'static [u32]>,
    /// The world speaks the November 1999 client's protocol: leave out what its server does not
    /// take.
    pub wire_1999: bool,
    /// The world's places for the map, as its server publishes them; `None` for the ones built
    /// in for its era.
    pub map_places: Option<std::sync::Arc<str>>,
    /// Each chat window's filter, as the game holds it: `(window, filter)`.
    pub chat_filters: Vec<(u32, u64)>,
    /// The chat windows' two opacities, inactive then active, as the game holds them.
    pub chat_opacity: [Option<f32>; 2],
    /// The key bindings, as the client's input manager holds them.
    pub key_bindings: Option<KeyBindingsView>,
    /// The abuse log's answer to the last report, in the game's words.
    pub abuse_answer: Option<String>,
    /// The talk-focus destinations: the current one, which can be picked, and the tell target.
    pub chat_focus: pyreal_client_contract::chat::mainchat::ChatFocusView,
    /// The game's chat windows: the main one, then the four floating ones.
    pub chat_windows: Vec<ChatWindow>,
    /// The open book as the game's book session has it: the page, its text, whether it is
    /// writable.
    pub book_session: pyreal_client_contract::book::BookSessionView,
    /// The player the selection lets the character swear to, as the game's rules have it.
    pub swear_target: Option<pyreal_primitives::ObjectId>,
    /// The world charges more experience for an oath than the character has to spare.
    pub short_of_oath_experience: bool,
    /// The player's notebook, as the game's shared notebook holds it. Every world has one.
    pub journal: pyreal_client_contract::journal::JournalView,
    /// The game's clock, which the journal's timers count against, and the wall clock in Unix
    /// seconds, for a page's dates.
    pub clock: f64,
    pub wall: u64,
    /// How far local time stands from UTC at [`Self::wall`], in seconds.
    pub utc_offset: i32,
    /// The characters and accounts the player has squelched, as the game holds them.
    pub squelches: Vec<pyreal_client_contract::view::SquelchEntry>,
    /// Each talk-focus destination's label in the game's words, by focus.
    pub chat_focus_labels: Vec<String>,
    /// The main chat entry's text as the game keeps it between openings.
    pub chat_draft: String,
    /// Who the game's replies answer, and the recent tell partners, newest first.
    pub reply_targets: pyreal_client_contract::chat::window::ReplyTargets,
    /// What the game did to the chat entry this frame (a reply, a recalled line, a tell begun).
    pub chat_entry: Vec<pyreal_client_contract::chat::entry::EntryUpdate>,
}

/// One bindable action as the key bindings page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    /// The input map the action is bound in.
    pub map: u32,
    pub action: u32,
    /// The page's tab ([`KEY_GROUPS`]).
    pub group: usize,
    pub caption: String,
    /// The controls bound to it, as the game names them.
    pub keys: Vec<String>,
    /// Whether its keys differ from the shipped ones.
    pub changed: bool,
}

/// Properties of the character's own by number, for a custom server that pushes its own: only the
/// ones that server's module watches ([`crate::ui::panels::servers::Watches`]), and of those only
/// the ones it sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnProperties {
    pub ints: std::collections::BTreeMap<u32, i32>,
    pub int64s: std::collections::BTreeMap<u32, i64>,
    pub strings: std::collections::BTreeMap<u32, String>,
}

/// The group of the item menu's rows as keys.
pub const ITEM_ACTIONS: &str = "Item Actions";

/// The key bindings page's tabs, in the order the rows' groups come.
pub const KEY_GROUPS: [&str; 11] = [
    "Movement",
    "Camera",
    "Combat",
    "Selection",
    ITEM_ACTIONS,
    "Windows",
    "Chat",
    "Shortcuts",
    "Character",
    "Emotes",
    "Other",
];

/// A key being captured for a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCapture {
    pub map: u32,
    pub action: u32,
    pub caption: String,
    /// The question asked before the captured key replaces what it does elsewhere.
    pub question: Option<String>,
}

/// The key bindings, for the key bindings page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyBindingsView {
    pub rows: Vec<KeyRow>,
    /// The key being captured, while one is.
    pub capture: Option<KeyCapture>,
    /// Why the last key could not be bound, until the next capture.
    pub refused: Option<String>,
}

/// What the key bindings page asks of the input manager, which the client's shell keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRequest {
    /// Wait for the next control and bind it to `action` in `map`: in place of key `slot` when
    /// the row has one there, beside its keys otherwise.
    Capture {
        map: u32,
        action: u32,
        slot: Option<usize>,
    },
    /// The answer to the capture's question: Yes binds the key anyway.
    Answer(bool),
    /// Stop waiting for a key.
    Cancel,
    /// Key `slot` no longer does `action`.
    Clear { map: u32, action: u32, slot: usize },
    /// Every row back to its shipped keys.
    RestoreDefaults,
    /// The mouse-turning settings' keys: the wheel zooms the camera.
    MouseTurningKeys,
}

/// Why `policy` turns the feature `key` off, with its own note after; `None` while it allows it.
#[must_use]
pub fn feature_refusal(policy: &pyreal_plugin_api::WorldPolicy, key: &str) -> Option<String> {
    if policy.allows_feature(key) {
        return None;
    }
    let mut why = "Disabled by the server.".to_owned();
    if let Some(note) = policy.notes.as_deref().map(str::trim) {
        if !note.is_empty() {
            why.push(' ');
            why.push_str(note);
        }
    }
    Some(why)
}

impl GameState {
    /// The world's date and time of day, a line each; none before the world has given them. The
    /// game writes a name too long for its own line as a space, and that one is left out.
    #[must_use]
    pub fn world_time(&self) -> Vec<String> {
        let Some((date, time)) = &self.game_time else {
            return Vec::new();
        };
        [("Date", date), ("Time", time)]
            .into_iter()
            .filter(|(_, said)| !said.trim().is_empty())
            .map(|(what, said)| format!("{what}: {said}"))
            .collect()
    }

    /// The cell the viewer stands in (its low 16 bits) and where, in its landblock's metres.
    #[must_use]
    pub fn standing(&self) -> Option<(u16, (f32, f32))> {
        let (x, y, _) = self.local?;
        Some((u16::try_from(self.cell? & 0xFFFF).ok()?, (x, y)))
    }

    /// Whether the world lets the client offer its own feature `key`, a key of
    /// [`pyreal_plugin_api::CLIENT_FEATURES`]. A feature the world turns off draws nothing and
    /// does nothing, and its row in Settings is greyed with [`GameState::feature_refusal`].
    #[must_use]
    pub fn allows_feature(&self, key: &str) -> bool {
        self.world_policy.allows_feature(key)
    }

    /// What Pyreal knows of the server's own rules; the original game's on any other.
    #[must_use]
    pub fn server_facts(&self) -> &'static pyreal_client_runtime::known_servers::ServerFacts {
        pyreal_client_runtime::known_servers::facts(self.server_id.as_deref())
    }

    /// What a tooltip over the pyreal total adds: on DreamWeave the server counts the pyreals
    /// in the bank into it.
    #[must_use]
    pub fn pyreals_note(&self) -> Option<&'static str> {
        crate::ui::panels::dreamweave::on_dreamweave(self).then_some(PYREALS_WITH_BANK)
    }

    /// Why the feature `key` is off, for the line under its greyed row in Settings: `None` while
    /// the world allows it.
    #[must_use]
    pub fn feature_refusal(&self, key: &str) -> Option<String> {
        feature_refusal(&self.world_policy, key)
    }

    /// A sample player for looking at the HUD with no server: what `--horizon-screen game` draws when
    /// the client is not connected. Every value is invented and plausible.
    #[must_use]
    pub fn preview() -> Self {
        let chat = [
            (5, "Welcome to Dereth!"),
            (2, "Aurelia Vale says, \"Anyone heading to the Direlands?\""),
            (
                19,
                "[Fellowship] Borin Stonefist says, \"Ready when you are.\"",
            ),
            (3, "Tirra tells you, \"Meet me at the Holtburg lifestone.\""),
            (
                6,
                "You hit the Drudge Prowler for 34 points of slashing damage!",
            ),
            (21, "The Drudge Prowler bashes you for 12 points of damage!"),
            (13, "You've earned 1,250 experience."),
            (
                18,
                "[Allegiance] Selene the Fair says, \"Tithes are up, thank you all.\"",
            ),
        ];
        Self {
            connected: false,
            world: Some("Dereth".into()),
            in_world: true,
            name: "Aurelia Vale".into(),
            level: 42,
            health: Vital {
                current: 214,
                max: 260,
            },
            stamina: Vital {
                current: 301,
                max: 380,
            },
            mana: Vital {
                current: 188,
                max: 240,
            },
            total_xp: 3_412_880,
            xp_this: Some(612_880),
            xp_next: Some(1_240_000),
            unassigned_xp: 85_000,
            pyreals: 128_450,
            burden: Some(0.64),
            combat_mode: 2,
            power: Some(0.6),
            heritage: "Aluvian Female".into(),
            title: "Adventurer".into(),
            attributes: vec![
                ("Strength".into(), 190),
                ("Endurance".into(), 150),
                ("Coordination".into(), 110),
                ("Quickness".into(), 100),
                ("Focus".into(), 60),
                ("Self".into(), 40),
            ],
            skills: vec![
                Skill {
                    name: "Heavy Weapons".into(),
                    value: 285,
                    training: 3,
                    ..Skill::default()
                },
                Skill {
                    name: "Melee Defense".into(),
                    value: 260,
                    training: 3,
                    ..Skill::default()
                },
                Skill {
                    name: "Healing".into(),
                    value: 180,
                    training: 2,
                    ..Skill::default()
                },
                Skill {
                    name: "Run".into(),
                    value: 210,
                    training: 2,
                    ..Skill::default()
                },
            ],
            effects: vec![
                Effect {
                    spell: 0,
                    layered: 0,
                    name: "Strength Self VI".into(),
                    ac_icon: 0,
                    harmful: false,
                    remaining: Some(1742.0),
                    superseded: false,
                },
                Effect {
                    spell: 0,
                    layered: 0,
                    name: "Heavy Weapon Mastery V".into(),
                    ac_icon: 0,
                    harmful: false,
                    remaining: Some(412.0),
                    superseded: false,
                },
                Effect {
                    spell: 0,
                    layered: 0,
                    name: "Regeneration Self IV".into(),
                    ac_icon: 0,
                    harmful: false,
                    remaining: Some(8.0),
                    superseded: false,
                },
                Effect {
                    spell: 0,
                    layered: 0,
                    name: "Vulnerability Other III".into(),
                    ac_icon: 0,
                    harmful: true,
                    remaining: Some(24.0),
                    superseded: false,
                },
            ],
            target: Some(Target {
                id: pyreal_primitives::ObjectId(0x8000_1234),
                name: "Drudge Prowler".into(),
                label: String::new(),
                relation: Relation::Engaged,
                health: Some(0.43),
                level: Some(38),
                icon: None,
                look: None,
                loot: None,
            }),
            blips: vec![
                Blip {
                    id: ObjectId(0),
                    dx: 20.0,
                    dy: 12.0,
                    colour: 0,
                    shape: 0,
                    name: String::new(),
                    kind: BlipKind::Creature,
                },
                Blip {
                    id: ObjectId(0),
                    dx: -35.0,
                    dy: 40.0,
                    colour: 0,
                    shape: 0,
                    name: String::new(),
                    kind: BlipKind::Npc,
                },
                Blip {
                    id: ObjectId(0),
                    dx: 8.0,
                    dy: -30.0,
                    colour: 0,
                    shape: 0,
                    name: String::new(),
                    kind: BlipKind::Fellow,
                },
                Blip {
                    id: ObjectId(0),
                    dx: 14.0,
                    dy: 22.0,
                    colour: 0,
                    shape: 0,
                    name: String::new(),
                    kind: BlipKind::Selected,
                },
            ],
            heading: 30.0,
            coords: Some((42.1, -33.6)),
            game_time: Some(("Morningthaw 3, 10 P.Y.".into(), "Midsong".into())),
            fellowship: vec![
                (
                    "Aurelia Vale".into(),
                    Vital {
                        current: 214,
                        max: 260,
                    },
                    Vital {
                        current: 301,
                        max: 380,
                    },
                    Vital {
                        current: 188,
                        max: 240,
                    },
                    true,
                ),
                (
                    "Borin Stonefist".into(),
                    Vital {
                        current: 310,
                        max: 330,
                    },
                    Vital {
                        current: 200,
                        max: 290,
                    },
                    Vital {
                        current: 90,
                        max: 120,
                    },
                    false,
                ),
            ],
            shortcuts: [
                ("Healing Kit", None),
                ("Mana Potion", Some((12.0, 30.0))),
                ("Stamina Elixir", None),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (name, cooldown))| Shortcut {
                index: u32::try_from(i).unwrap_or(0),
                name: name.into(),
                object: Some(pyreal_primitives::ObjectId(
                    0x8000_0100 + u32::try_from(i).unwrap_or(0),
                )),
                spell: None,
                ac_icon: None,
                cooldown,
                look: None,
            })
            .collect(),
            new_chat: chat
                .iter()
                .map(|(t, s)| ChatLine {
                    chat_type: *t,
                    text: (*s).into(),
                    window: 0,
                })
                .collect(),
            ..Self::default()
        }
    }
}

impl GameState {
    /// The line saying the character has not trained `school`'s skill. `None` while it is
    /// trained, or before the character's skills are known.
    #[must_use]
    pub fn untrained_school_line(&self, school: u32) -> Option<String> {
        let skill = pyreal_client_runtime::scroll_learning::school_skill(school)?;
        let trained = self.skills.iter().any(|s| s.id == skill && s.training >= 2);
        (!self.skills.is_empty() && !trained)
            .then(|| pyreal_presentation::spell::untrained_school_line(school))
    }

    /// Whether the player's option `o` is on.
    #[must_use]
    pub fn option(&self, o: pyreal_client_contract::view::PlayerOption) -> bool {
        self.options.iter().any(|(p, on)| *p == o && *on)
    }

    /// Everything in the open chest or corpse: its items, its packs and what each pack holds.
    pub fn loot_items(&self) -> impl Iterator<Item = &Item> {
        self.loot
            .iter()
            .flat_map(|(_, _, items)| items.iter())
            .chain(
                self.loot_packs
                    .iter()
                    .flat_map(|(pack, items)| std::iter::once(pack).chain(items.iter())),
            )
    }

    /// The pack places the open chest has, when it has a number of them: none for a corpse,
    /// which says ten but takes nothing put in it.
    #[must_use]
    pub fn loot_pack_slots(&self) -> Option<usize> {
        let d = self.loot_look.as_ref()?.decoration.as_ref()?;
        if d.bitfield & crate::ui::awareness::bits::CORPSE != 0 {
            return None;
        }
        usize::try_from(d.containers_capacity)
            .ok()
            .filter(|c| *c > 0)
    }

    /// Whether the loot window lists packs: the chest holds some, or has places for them.
    #[must_use]
    pub fn loot_shows_packs(&self) -> bool {
        !self.loot_packs.is_empty() || self.loot_pack_slots().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{ChatLine, GameState, Skill};

    #[test]
    fn a_school_is_untrained_until_its_skill_is_trained_or_specialized() {
        let skill = |id, training| Skill {
            id,
            training,
            ..Skill::default()
        };
        let mut g = GameState::default();
        assert_eq!(g.untrained_school_line(1), None, "no skills yet");
        g.skills = vec![skill(34, 2), skill(33, 3), skill(32, 1)];
        assert_eq!(g.untrained_school_line(1), None, "War trained");
        assert_eq!(g.untrained_school_line(2), None, "Life specialized");
        assert_eq!(
            g.untrained_school_line(3).as_deref(),
            Some("You are not trained in Item Enchantment.")
        );
        assert_eq!(
            g.untrained_school_line(4).as_deref(),
            Some("You are not trained in Creature Enchantment."),
            "a skill missing from the list"
        );
        assert_eq!(
            g.untrained_school_line(5).as_deref(),
            Some("You are not trained in Void Magic.")
        );
        assert_eq!(g.untrained_school_line(0), None, "no school");
    }

    #[test]
    fn a_line_the_game_ends_with_a_line_break_shows_without_an_empty_line_after_it() {
        let line = ChatLine::from_message(pyreal_client_contract::chat::interface::ChatMessage {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            ty: 0x15,
            body: "You hit the Drudge for 12 points of damage!\n".into(),
            prefix: None,
            window: 0,
            spell_words: false,
        });
        assert_eq!(line.text, "You hit the Drudge for 12 points of damage!");
    }
}

#[cfg(test)]
mod world_feature_tests {
    use super::GameState;
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};

    #[test]
    fn a_feature_the_world_turns_off_is_refused_with_the_worlds_note() {
        let mut state = GameState::default();
        assert!(state.allows_feature("sense"));
        assert_eq!(state.feature_refusal("sense"), None);
        let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
        policy.features.insert("sense".into(), FeatureRule::Deny);
        policy.notes = Some("Finding things past the radar is not allowed here.".into());
        state.world_policy = std::sync::Arc::new(policy);
        assert!(!state.allows_feature("sense"));
        assert!(state.allows_feature("dungeon_map"));
        assert_eq!(
            state.feature_refusal("sense").as_deref(),
            Some("Disabled by the server. Finding things past the radar is not allowed here.")
        );
    }
}
