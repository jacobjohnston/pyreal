//! The game commands the engine's own activities send, which the client's world carries out.

use pyreal_plugin_api::combat::Height;

use crate::world::Place;

/// How a route is walked: RynthAi's steering settings, under its names and with its defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steering {
    /// Off the way to the point by more than this many degrees, it stands and turns first.
    pub stop_turn: f32,
    /// Standing to turn, it runs again once it is off by no more than this many degrees.
    pub resume_turn: f32,
    /// Off by no more than this many degrees, it does not turn at all.
    pub dead_zone: f32,
    /// A point gone by within this many times its reach counts as reached.
    pub sweep: f32,
    /// The most before a point it starts to aim toward the one after, metres; 0 for never.
    pub lookahead: f32,
    /// How fast it turns, degrees a second.
    pub turn_rate: f32,
}

impl Default for Steering {
    fn default() -> Self {
        Self {
            stop_turn: 20.0,
            resume_turn: 10.0,
            dead_zone: 4.0,
            sweep: 2.5,
            lookahead: 4.0,
            turn_rate: 270.0,
        }
    }
}

/// One walk of a route, from the point before to `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leg {
    /// The point walked to.
    pub to: Place,
    /// The point the route walks to after it, with no step between: it is run on to without
    /// stopping.
    pub next: Option<Place>,
    /// Whether `next` is a plain walk point, whose corner may be rounded (RynthAi's lookahead
    /// blends only toward a plain waypoint).
    pub round: bool,
    /// How near `to` is reached, metres.
    pub within: f32,
    /// A point to be reached closely, such as the edge a jump leaps from.
    pub tight: bool,
    /// The first leg after a teleport: it turns in place until it faces the point, from any
    /// angle past the one it runs again at (RynthAi's `_postTeleport`).
    pub turn_first: bool,
    pub steering: Steering,
}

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
    /// Answer the server's chance question about one of the character's own combines.
    Confirm { question: u32, yes: bool },
    /// Ask the server to appraise an object.
    Appraise(u32),
    /// Ask the server to appraise several objects at once, waiting for none of the answers.
    AppraiseAll(Vec<u32>),
    /// Wield an item from the pack.
    Wield(u32),
    /// Wield a second weapon from the pack in the off hand, where [`Self::Wield`] would take the
    /// main hand.
    WieldOff(u32),
    /// Wear armor, clothing or jewelry from the pack: armor on all it covers, a ring or a bracelet
    /// on the side `slots` names.
    Wear { item: u32, slots: u32 },
    /// Into the stance the held item gives (`true`), or to peace.
    Fight(bool),
    /// Into the stance the held weapon gives, to fight with it.
    Ready,
    /// Stop the attack under way, so the server's attack lets go of its target.
    CancelAttack,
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
        /// Off a ledge on the way there too.
        drops: bool,
    },
    /// Follow an object in view, keeping within `range` metres of it, until stopped.
    Follow { object: u32, range: f32 },
    /// Move an item into one of the character's packs.
    Take { item: u32, container: u32 },
    /// Put an item onto a stack of the same thing.
    Join { item: u32, target: u32 },
    /// Move `count` of a stack onto another of the same thing.
    JoinSome { item: u32, target: u32, count: u32 },
    /// Salvage items with the salvaging tool in the pack.
    Salvage(Vec<u32>),
    /// Use the salvaging tool in the pack, which opens the salvage panel.
    OpenSalvagePanel,
    /// Put items in the open salvage panel and salvage them from it.
    SalvageInPanel(Vec<u32>),
    /// Sell items to the vendor whose wares are open.
    Sell(Vec<u32>),
    /// Buy from the vendor whose wares are open: each ware and how many.
    Buy(Vec<(u32, u32)>),
    /// Close the vendor's wares.
    CloseShop,
    /// Shut the open corpse or chest.
    CloseContainer(u32),
    /// Tidy the main pack, as the inventory's Tidy button does.
    Tidy,
    /// Walk or run to an object until within `metres` of it.
    WalkTo { object: u32, metres: f32 },
    /// Walk or run to a place.
    WalkBack(Place),
    /// Go to a place by the cheapest journey: walking, portals and recalls.
    Journey(Place),
    /// Walk to within `within` metres of a place: straight where the line there is clear, else
    /// by the walking route round walls and through doors. With `drops` that route may go down a
    /// ledge where nothing else leads there, which may be no way back.
    Walk { to: Place, within: f32, drops: bool },
    /// Walk a route's leg, steering as RynthAi does: straight where the line there is clear,
    /// else by the walking route, as [`Command::Walk`] goes.
    Leg(Box<Leg>),
    /// A route's chat line, carried out as if the player typed it: a bot's command (`/ra`,
    /// `/vt`, `/mt`, `/ub`) by the client itself and never sent to the server, another
    /// extension's command as typed, and anything else where a typed line goes (the game's own
    /// commands run, the rest is said).
    BotLine(String),
    /// Walk to each place in turn by the walking route, without stopping between them.
    WalkThrough(Vec<Place>),
    /// Charge a jump for `hold` seconds and leap: facing `heading` (degrees clockwise from north)
    /// with the forward key held (and the walk key when `walk`), or with no heading, in place
    /// as the character faces ([`Command::JUMP_IN_PLACE`]).
    Jump {
        heading: Option<f32>,
        hold: f32,
        walk: bool,
    },
    /// A jump in place with no charge, answered as the character leaves the ground: a pickup sent
    /// next goes while it is in the air (Jump When Looting).
    TapJump,
    /// Step aside for a moment, facing the same way ([`Command::SIDESTEP_FOR`]).
    Sidestep { left: bool },
    /// Turn at once to face this heading, degrees clockwise from north.
    Face(f32),
    /// Stop the character where it stands: the walk under way and the run lock let go, as after
    /// a teleport (RynthAi's `StopCompletely`).
    Stop,
    /// Use the object named `name` within `within` metres (a person to talk to): the one named
    /// exactly first, then the one nearest `spot` where the step kept its object's, then the
    /// nearest ([`crate::hunt::target_pick`]).
    UseNamed {
        name: String,
        within: f32,
        spot: Option<Place>,
    },
    /// Use the carried item of this name; answered [`Command::NOT_CARRIED`] with none, and
    /// [`Command::COOLING_DOWN`] while its cooldown runs.
    UseCarried(String),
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

impl Command {
    /// In the answer to [`Command::UseCarried`] of an item the character has none of.
    pub const NOT_CARRIED: &'static str = "is not in your pack";
    /// In the answer to [`Command::UseCarried`] of an item whose cooldown still runs.
    pub const COOLING_DOWN: &'static str = "is still on cooldown";

    /// A jump in place: it breaks a cast the server is stuck on.
    pub const JUMP_IN_PLACE: Self = Self::Jump {
        heading: None,
        hold: 0.2,
        walk: false,
    };
    /// How long [`Self::Sidestep`] holds the strafe key, seconds (RynthAi's `ResyncStepMs`).
    pub const SIDESTEP_FOR: f64 = 0.3;
}

impl From<Command> for String {
    fn from(c: Command) -> Self {
        format!("{c:?}")
    }
}
