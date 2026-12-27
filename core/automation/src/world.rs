//! The world the engine acts on: what it reads each tick and what it can ask for.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{PolicyOrigin, WorldPolicy};

use crate::action::{Action, ActionId};
use crate::activity::{BuffRun, Fight, Signal};
use crate::character::Character;
use crate::clock::WallTime;
use crate::combat::Field;
use crate::follow::Party;
use crate::inventory::Inventory;

/// A place in the world: a cell and a point in it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub cell: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// The length of a landblock's side, metres.
const BLOCK: f32 = 192.0;

impl Place {
    /// The place in metres from the world's corner, across landblocks: the block's x and y from
    /// the cell's top bytes.
    #[must_use]
    pub fn global(&self) -> (f32, f32, f32) {
        let bx = f32::from(u8::try_from((self.cell >> 24) & 0xFF).unwrap_or(0));
        let by = f32::from(u8::try_from((self.cell >> 16) & 0xFF).unwrap_or(0));
        (bx * BLOCK + self.x, by * BLOCK + self.y, self.z)
    }

    /// The distance to `other` in metres, across landblocks.
    #[must_use]
    pub fn distance(&self, other: &Self) -> f32 {
        let (ax, ay, az) = self.global();
        let (bx, by, bz) = other.global();
        ((ax - bx).powi(2) + (ay - by).powi(2) + (az - bz).powi(2)).sqrt()
    }

    /// The distance to `other` across the ground, in metres, heights aside.
    #[must_use]
    pub fn across(&self, other: &Self) -> f32 {
        let (ax, ay, _) = self.global();
        let (bx, by, _) = other.global();
        ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt()
    }

    /// Whether it is inside a building or a dungeon: an interior cell.
    #[must_use]
    pub const fn indoors(&self) -> bool {
        self.cell & 0xFFFF >= 0x0100
    }

    /// The place `east` and `north` metres off across the ground, in the cell's landblock space
    /// and the land cell it falls in; outdoors only.
    #[must_use]
    pub fn offset(&self, east: f32, north: f32) -> Self {
        let (gx, gy, z) = self.global();
        let (gx, gy) = (gx + east, gy + north);
        let bx = (gx / BLOCK).floor().clamp(0.0, 254.0);
        let by = (gy / BLOCK).floor().clamp(0.0, 254.0);
        let (x, y) = (gx - bx * BLOCK, gy - by * BLOCK);
        let block = u32::from(whole(bx)) << 24 | u32::from(whole(by)) << 16;
        let cell = 1
            + u32::from(whole((x / 24.0).floor().clamp(0.0, 7.0))) * 8
            + u32::from(whole((y / 24.0).floor().clamp(0.0, 7.0)));
        Self {
            cell: block | cell,
            x,
            y,
            z,
        }
    }

    /// Whether `other` is somewhere else: another cell, or more than `metres` away in this one.
    #[must_use]
    pub fn moved_from(&self, other: &Self, metres: f32) -> bool {
        let (dx, dy, dz) = (self.x - other.x, self.y - other.y, self.z - other.z);
        self.cell != other.cell || dx * dx + dy * dy + dz * dz > metres * metres
    }
}

/// A whole number 0 to 254 held in a float, as a byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(v: f32) -> u8 {
    v.round().clamp(0.0, 254.0) as u8
}

/// A journey the world finished, and how it went.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Journey {
    pub portals: u32,
    pub recalls: u32,
    /// Metres walked.
    pub walked: f64,
    pub seconds: f64,
}

/// What the world says this tick.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub connected: bool,
    /// How long the client has been lagging (no word from the server, or frames far too slow).
    pub lagging_for: Duration,
    pub player_killer: bool,
    pub position: Option<Place>,
    /// The way the character faces, degrees clockwise from north.
    pub heading: Option<f32>,
    /// Deaths since the character logged in.
    pub deaths: u32,
    /// The vitae penalty, in percent (0 for none).
    pub vitae: u32,
    pub experience: u64,
    pub luminance: u64,
    /// The pack has no room for more loot.
    pub pack_full: bool,
    /// A spell component an activity needs has run out.
    pub components_out: bool,
    /// Progress the world saw since the last tick that the watchdog can't read from the fields
    /// above (a target's health changed, a buff landed, a queue entry was served).
    pub signals: Vec<Signal>,
    /// The server's answers to actions since the last tick: done, or failed and why.
    pub answers: Vec<(ActionId, Result<(), String>)>,
    /// The route leg the host's navigation is still walking. It has no timeout while it does,
    /// since RynthAi's route walk gets itself unstuck for as long as it takes.
    pub working: Option<ActionId>,
    /// What the client knows of the character, for the activities that cast and use items.
    pub character: Option<Arc<Character>>,
    /// What the client knows of the character's things, for the activities that loot and sell.
    pub inventory: Option<Arc<Inventory>>,
    /// Who is about, for Follow and Assist: fellows and the player's other characters.
    pub party: Option<Arc<Party>>,
    /// The other players in view, by name and object id, while a route is hunted.
    pub people: Vec<(String, u32)>,
    /// The monsters about and the character's weapons and combat spells, for Auto-Combat.
    pub field: Option<Arc<Field>>,
    /// What the fights did since the last tick, monsters told by object id.
    pub combat: Vec<pyreal_plugin_api::CombatEvent>,
    /// Lines of the server's since the last tick that tell of the character's blows and come as
    /// no event of the fights': Dirty Fighting's.
    pub fight_lines: Vec<String>,
    /// The game's chat lines, for the Rynth looter: what a key or a stone did.
    pub loot_lines: Vec<String>,
    /// What lava, acid and the like did to the character since the last tick, as the server said.
    pub hazard_hits: Vec<crate::hazard::HazardHit>,
    /// What the game said of healing kits used on the character since the last tick.
    pub kit_results: Vec<crate::heal::KitResult>,
    /// What the server said of pet summons and essence refills since the last tick.
    pub pet_lines: Vec<crate::combat::PetLine>,
    /// Every chat line since the last tick, for the ammunition crafter, which reads the server's
    /// line for each combine from the chat as RynthAi's does.
    pub craft_lines: Vec<String>,
    /// What Make kits uses and makes, as carried and not worn, while it is wanted.
    pub kit_pack: Vec<crate::kits::Stack>,
    /// The craft questions about the character's own combines the server asked.
    pub craft_questions: Vec<crate::kits::Question>,
    /// The tinkering calculator's items with a workmanship and full salvage bags, not worn, and
    /// the augmentations its chances count.
    pub tinker_items: Vec<crate::tinker::Item>,
    pub tinker_bags: Vec<crate::tinker::Bag>,
    pub tinker_bonus: crate::tinker::Bonus,
    /// Journeys the world finished since the last tick, with the answer to their action.
    pub journeys: Vec<Journey>,
    /// The rooms of the dungeon the character is in, once the world has found them.
    pub rooms: Option<Arc<crate::hunt::Rooms>>,
    /// The character is in portal space: from the server's teleport until the client has placed
    /// it at its destination.
    pub portal_space: bool,
    /// The server has yet to be told the character has arrived: from its teleport until the
    /// tunnel has played out, some seconds after [`Self::portal_space`] ends.
    pub arriving: bool,
    /// The server refused a portal since the last tick as too soon after the last one.
    pub portal_too_soon: bool,
    /// The character is off the ground: in a jump, or falling.
    pub airborne: bool,
    /// The character walks or runs: the client sends no shot until it stands.
    pub on_foot: bool,
    /// The engine's cast the server has yet to answer, and once more as its answer comes.
    pub open_cast: Option<crate::stuck_cast::OpenCast>,
    /// The client is recalling the character after a death: nothing new starts until it lands.
    pub recalling: bool,
    /// The player's own trip from the interface's Travel is under way: automation waits until a
    /// moment after it ends.
    pub travelling: bool,
    /// Whether the character is in a fight, filled by the controller each tick.
    pub fight: Fight,
    /// Auto-Buff's round of buffs under way, filled by the controller each tick.
    pub buff_run: Option<BuffRun>,
    /// A route is under way with Boost Nav Priority, so it only follows the route, filled by the
    /// controller each tick.
    pub route_boosted: bool,
    /// The run is going: a feature is on and the run is not paused (RynthAi's macro running),
    /// filled by the controller each tick.
    pub run_going: bool,
    /// The reachable monsters about and whether the fight is engaged, filled by the controller
    /// each tick.
    pub threat: crate::fight::Threat,
    /// Combat has the turn because no heal has landed for a while: a heal changes no stance or
    /// wield meanwhile. Filled by the controller each tick.
    pub heal_hold: bool,
    /// The player took this combat stance by hand, so Peace Mode When Idle waits. Filled by the
    /// client.
    pub stance_held: bool,
    /// A corpse or chest near is to be looted, as an activity said last tick: a stance change
    /// now would cancel the server's walk or turn to it. Filled by the controller each tick.
    pub looting: bool,
    /// The looting turn goes before combat (Boost Loot Priority): set by the controller.
    pub loot_first: bool,
    /// Auto-Heal's Heal At, in percent of health, filled by the controller each tick from the
    /// activity that heals (RynthAi's HealAt): buffs and Boost Loot weigh health against it. None
    /// where nothing heals, and nothing counts as under it then.
    pub heal_at: Option<u32>,
    /// Auto-Heal's lines, filled by the controller each tick from the activity that heals, for
    /// the ammunition top-off's wait for the vitals. None where nothing heals.
    pub vital_lines: Option<crate::heal::VitalLines>,
    /// The id of the activity that had the turn at the last decision, filled by the controller
    /// each tick. The ammunition top-off waits while buffing, healing or a vendor has it.
    pub turn: Option<String>,
    /// The time of day, filled by the controller each tick.
    pub wall: Option<WallTime>,
}

impl Default for Observation {
    fn default() -> Self {
        Self {
            connected: true,
            lagging_for: Duration::ZERO,
            player_killer: false,
            position: None,
            heading: None,
            deaths: 0,
            vitae: 0,
            experience: 0,
            luminance: 0,
            pack_full: false,
            components_out: false,
            stance_held: false,
            signals: Vec::new(),
            answers: Vec::new(),
            working: None,
            character: None,
            inventory: None,
            party: None,
            people: Vec::new(),
            field: None,
            combat: Vec::new(),
            fight_lines: Vec::new(),
            loot_lines: Vec::new(),
            hazard_hits: Vec::new(),
            kit_results: Vec::new(),
            pet_lines: Vec::new(),
            craft_lines: Vec::new(),
            kit_pack: Vec::new(),
            craft_questions: Vec::new(),
            tinker_items: Vec::new(),
            tinker_bags: Vec::new(),
            tinker_bonus: crate::tinker::Bonus::default(),
            journeys: Vec::new(),
            rooms: None,
            portal_space: false,
            arriving: false,
            portal_too_soon: false,
            airborne: false,
            on_foot: false,
            open_cast: None,
            recalling: false,
            travelling: false,
            fight: Fight::None,
            buff_run: None,
            route_boosted: false,
            run_going: false,
            threat: crate::fight::Threat::default(),
            heal_hold: false,
            looting: false,
            loot_first: false,
            heal_at: None,
            vital_lines: None,
            turn: None,
            wall: None,
        }
    }
}

/// The world the engine acts on. The client's is the game session and the plugin host's policy
/// (step 4a); tests give a scripted one.
pub trait World {
    /// The world's own commands, which activities build and the world sends.
    type Command;

    /// The policy in force, and where it came from.
    fn policy(&self) -> &WorldPolicy;
    fn policy_origin(&self) -> &PolicyOrigin;
    /// This tick's facts and the answers since the last.
    fn observe(&mut self) -> Observation;
    /// Send an action to the server: its id for the answer, or why the client refused to send it.
    ///
    /// # Errors
    /// Why the client could not send it (the host's own gate, the player moving).
    fn send(&mut self, action: &Action<Self::Command>) -> Result<ActionId, String>;
    /// Stop moving and casting.
    fn halt(&mut self);
    /// Stop the action `id` in flight for another: an attack is aborted where the client can, and
    /// anything else stops as [`Self::halt`] stops it.
    fn cancel(&mut self, _id: ActionId) {
        self.halt();
    }
    /// Stop as [`Self::halt`] does, for a pause or the run's end: the attack the engine started,
    /// which repeats after its answer, is aborted too.
    fn end_fight(&mut self) {
        self.halt();
    }
    /// Abort the attack the engine started, and leave everything else going.
    fn end_attack(&mut self) {}
    /// The engine stopped waiting for the action `id`, which had no answer in its time: the world
    /// lets go of it if it still holds it, as RynthAi's pacer does, and leaves the rest alone.
    fn timed_out(&mut self, _id: ActionId) {}
    /// Ask for peace mode.
    fn peace(&mut self);
    /// Get unstuck: back up, turn and jump.
    fn unstick(&mut self);
    /// Turn at once to face `heading`, degrees clockwise from north.
    fn face(&mut self, _heading: f32) {}
    /// Jump in place, which breaks a cast the server is stuck on.
    fn jump(&mut self) {}
    /// Walk or run back to `place`.
    fn go_to(&mut self, place: &Place);
    /// Recall to the character's bound place; whether it could.
    fn recall(&mut self) -> bool;
    /// Whether [`Self::recall`] can work at all here: the watchdog passes over the step when not.
    fn can_recall(&self) -> bool {
        true
    }
    /// The game's own sentence for a refusal code an answer carried (`failed (0x0402)`), for the
    /// log.
    fn refusal_words(&self, _code: u32) -> Option<String> {
        None
    }
    fn log_out(&mut self);
    /// Show the player a line in chat, sent to no one.
    fn tell(&mut self, line: &str);
}
