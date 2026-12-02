//! The game commands the engine's own activities send, which the client's world carries out.

use pyreal_plugin_api::combat::Height;

use crate::world::Place;

/// One game command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Cast a spell: on oneself (`None`) or at an object.
    Cast { spell: u32, target: Option<u32> },
    /// Use an item or an object: drink a potion, eat food, open a corpse or a chest, or show a
    /// vendor's wares.
    Use(u32),
    /// Use one item on another (a mana stone on a worn item, a healing kit on oneself, one
    /// salvage bag on another).
    UseOn { item: u32, target: u32 },
    /// Ask the server to appraise an object.
    Appraise(u32),
    /// Wield an item from the pack.
    Wield(u32),
    /// Into the stance the held item gives (`true`), or to peace.
    Fight(bool),
    /// Into the stance the held weapon gives, to fight with it.
    Ready,
    /// Attack a monster: a swing or a shot at `height`, at `power` (0 to 1).
    Attack {
        target: u32,
        height: Height,
        power: f32,
    },
    /// Move to within `range` metres of an object in view, else of a place.
    MoveTo {
        object: Option<u32>,
        place: Place,
        range: f32,
    },
    /// Move an item into one of the character's packs.
    Take { item: u32, container: u32 },
    /// Put an item onto a stack of the same thing.
    Join { item: u32, target: u32 },
    /// Salvage items with the salvaging tool in the pack.
    Salvage(Vec<u32>),
    /// Sell items to the vendor whose wares are open.
    Sell(Vec<u32>),
    /// Buy from the vendor whose wares are open: each ware and how many.
    Buy(Vec<(u32, u32)>),
    /// Close the vendor's wares.
    CloseShop,
    /// Tidy the main pack, as the inventory's Tidy button does.
    Tidy,
    /// Walk or run to an object until within `metres` of it.
    WalkTo { object: u32, metres: f32 },
    /// Walk or run to a place.
    WalkBack(Place),
    /// Go to a place by the cheapest journey: walking, portals and recalls.
    Journey(Place),
    /// Walk to within `within` metres of a place: straight where the line there is clear, else
    /// by the walking route round walls and through doors.
    Walk { to: Place, within: f32 },
    /// Find the rooms of the dungeon the character is in; they come in the observation.
    FindRooms,
    /// Split `count` off a carried stack, into the main pack.
    Split { item: u32, count: u32 },
    /// Open a trade with a player.
    TradeOpen(u32),
    /// Put a carried item in the trade window.
    TradeAdd(u32),
    /// Accept the trade as it stands.
    TradeAccept,
    /// Clear both sides of the trade to start it over.
    TradeReset,
    /// Close the trade window.
    TradeClose,
}

impl From<Command> for String {
    fn from(c: Command) -> Self {
        format!("{c:?}")
    }
}
