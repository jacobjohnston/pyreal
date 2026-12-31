//! Auto-Combat's parts the RynthAi windows show and change: the monster rules, the ranges, where to
//! hunt and what happens after a death.
//!
//! Horizon only draws: the run controller fills the [`CombatPage`] and takes the player's
//! [`CombatRequest`]s ([`super::Automation::take_combat_requests`]).

/// What weapon a rule fights with, as the editor shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum WeaponPick {
    /// What the fight's settings say.
    #[default]
    Default,
    /// The best of the player's weapons for the rule's damage.
    Auto,
    Named(String),
}

/// One monster rule as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleView {
    /// The monster's name; empty for the rule for anything else.
    pub name: String,
    /// It covers every monster whose name holds `name`; off, the one monster of that name.
    pub part: bool,
    /// Higher is fought first; -1 leaves it alone.
    pub priority: i32,
    pub attack: bool,
    /// The damage type's key ("fire"); `None` picks it.
    pub damage: Option<String>,
    pub weapon: WeaponPick,
    /// The debuffs' keys, in the order they are cast.
    pub debuffs: Vec<String>,
    /// How it is fought, by key ("melee", "war"); empty as its weapon fights.
    pub style: String,
    /// The attack height's key; `None` as the fight says.
    pub height: Option<String>,
    /// A power mode's key ("reckless") or a percent; empty as the fight says.
    pub power: String,
    /// The second vulnerability's damage type key; `None` casts none.
    pub second_vulnerability: Option<String>,
    /// The off hand's key; `None` as the fight says.
    pub off_hand: Option<String>,
    /// The spell shapes it may be fought with, by key; empty for bolts.
    pub shapes: Vec<String>,
    /// Attack spells are cast at it; off, a caster only debuffs it.
    pub spells: bool,
    /// The item it holds in the off hand, by name, over `off_hand`; `None` names none.
    pub off_hand_item: Option<String>,
    /// A match expression (VTank's, as RynthAi reads it) the monster must also meet; empty
    /// matches by name alone.
    pub expression: String,
    /// Pull it away before fighting it; `None` as the rule for anything else says.
    pub kite: Option<bool>,
    /// The element of the pet summoned against it, by key; `None` as the fight says.
    pub pet_damage: Option<String>,
    /// Debuffs the player typed in, by spell name or base name.
    pub custom_debuffs: Vec<String>,
    /// What the rule says to do, in a sentence.
    pub sentence: String,
}

impl Default for RuleView {
    fn default() -> Self {
        Self {
            name: String::new(),
            part: false,
            priority: 1,
            attack: true,
            damage: None,
            weapon: WeaponPick::Default,
            debuffs: Vec::new(),
            style: String::new(),
            height: None,
            power: String::new(),
            second_vulnerability: None,
            off_hand: None,
            shapes: Vec::new(),
            spells: true,
            off_hand_item: None,
            expression: String::new(),
            kite: None,
            pet_damage: None,
            custom_debuffs: Vec::new(),
            sentence: String::new(),
        }
    }
}

impl RuleView {
    /// Its name for the player.
    #[must_use]
    pub fn title(&self) -> &str {
        if self.name.trim().is_empty() {
            "Anything else"
        } else {
            &self.name
        }
    }
}

/// What the run controller says of Auto-Combat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CombatPage {
    pub rules: Vec<RuleView>,
    /// The weapons and casters carried, by name, for a rule's weapon.
    pub weapons: Vec<String>,
    /// The monster the player has selected: its id and name.
    pub selected: Option<(u32, String)>,
    /// The monster being fought: its id, its name and, once told, its health in percent.
    pub fought: Option<(u32, String, Option<u8>)>,
    /// What the last Test said.
    pub tested: Vec<String>,
    /// What happens after a death.
    pub safe: SafeView,
    /// Where to hunt: the route, the area and the rooms.
    pub hunt: HuntView,
    /// The ranges the RynthAi window sets, while a character is in the world.
    pub reach: Option<ReachView>,
}

/// The ranges as the engine holds them, in whole metres but the nav reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReachView {
    /// How far off a monster is fought.
    pub monster: u32,
    /// How near monsters stand for a ring; 0 casts none.
    pub ring: u32,
    /// How far out a blast counts monsters; 0 sets no limit of its own.
    pub blast: u32,
    /// How near a nav point counts as reached, in tenths of a metre.
    pub nav_tenths: u32,
}

/// A range the player changed, in [`ReachView`]'s units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachAsk {
    Monster(u32),
    Ring(u32),
    Blast(u32),
    /// Tenths of a metre.
    Nav(u32),
}

/// Where to hunt, as the run controller fills it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HuntView {
    /// The route files, by name.
    pub routes: Vec<String>,
    /// The chosen route, by its place in `routes`.
    pub route: Option<usize>,
    /// Hunting a route has a route to walk: the one chosen, a meta's or one loaded.
    pub has_route: bool,
    /// Hunting a route walks Navigate's To Waypoint and has not come to its end.
    pub to_waypoint: bool,
    /// How many of Navigate's trips were stopped to be planned again, and why the last was.
    pub trip_again: (u32, String),
    /// What the route is, or why it can't be followed.
    pub route_line: String,
    /// The area's radius, metres; 0 for anywhere.
    pub radius: u32,
    /// How far a hunt outdoors goes for its next monster, metres (RynthAi's Hunt Range).
    pub range: u32,
    /// With no monster in range it roams the area; off, it waits where it is.
    pub roam: bool,
    /// Which monster it goes for: nearest, biggest pack or most XP, by place.
    pub pick: usize,
    /// Hunting an area, with Auto-Combat, goes on at login (RynthAi's Hunt On Login).
    pub on_login: bool,
    /// The dungeon patrol starts at login (RynthAi's Patrol On Login).
    pub patrol_on_login: bool,
    /// Hunting an area was started by the Patrol key.
    pub patrol: bool,
    /// How a route is walked, by [`Tune::ALL`]'s order, in hundredths.
    pub walking: [u32; Tune::ALL.len()],
    /// How far the hunt has got, in a sentence; empty while it is not hunting.
    pub progress: String,
    /// While a meta is on, what it chose: "The meta chooses where to hunt. Now: the route Colier
    /// Loop, from its state Hunt." The route pick is greyed.
    pub meta_says: Option<String>,
}

impl Default for HuntView {
    fn default() -> Self {
        Self {
            routes: Vec::new(),
            route: None,
            has_route: false,
            to_waypoint: false,
            trip_again: (0, String::new()),
            route_line: NO_ROUTES.into(),
            radius: 60,
            range: 192,
            roam: true,
            pick: 0,
            on_login: false,
            patrol_on_login: false,
            patrol: false,
            walking: [
                2000, 1000, 400, 250, 400, 27000, 400, 100, 0, 0, 500, 0, 100, 0, 2000, 1000, 1000,
            ],
            progress: String::new(),
            meta_says: None,
        }
    }
}

/// What the route line says with no route files.
pub const NO_ROUTES: &str = "There are no routes yet. Record one in the Navigation window.";

/// How a route is walked, as RynthAi's Navigation settings tune it. Their values are carried in
/// hundredths; a switch is 0 or 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tune {
    StopTurn,
    ResumeTurn,
    DeadZone,
    Sweep,
    Lookahead,
    TurnRate,
    PostPortal,
    ClosestWaypoint,
    BoostNav,
    OpenDoors,
    DoorRange,
    DoorsOnPath,
    UnlockDoors,
    /// 0 whole dungeon, 1 loops only, 2 everything, 3 sweep.
    Coverage,
    Sight,
    DeadEnds,
    LookIn,
}

impl Tune {
    pub const ALL: [Self; 17] = [
        Self::StopTurn,
        Self::ResumeTurn,
        Self::DeadZone,
        Self::Sweep,
        Self::Lookahead,
        Self::TurnRate,
        Self::PostPortal,
        Self::ClosestWaypoint,
        Self::BoostNav,
        Self::OpenDoors,
        Self::DoorRange,
        Self::DoorsOnPath,
        Self::UnlockDoors,
        Self::Coverage,
        Self::Sight,
        Self::DeadEnds,
        Self::LookIn,
    ];

    #[must_use]
    pub const fn says(self) -> &'static str {
        match self {
            Self::StopTurn => "stop and turn angle",
            Self::ResumeTurn => "resume run angle",
            Self::DeadZone => "dead zone",
            Self::Sweep => "sweep detect",
            Self::Lookahead => "lookahead",
            Self::TurnRate => "turn rate",
            Self::PostPortal => "post-portal delay",
            Self::ClosestWaypoint => "go to closest waypoint",
            Self::BoostNav => "boost nav priority",
            Self::OpenDoors => "open doors",
            Self::DoorRange => "door range",
            Self::DoorsOnPath => "only doors on my path",
            Self::UnlockDoors => "unlock doors",
            Self::Coverage => "dungeon coverage",
            Self::Sight => "sight distance",
            Self::DeadEnds => "skip dead ends",
            Self::LookIn => "walk into rooms from",
        }
    }
}

/// What the player asked of Where to Hunt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuntAsk {
    /// Follow the route at this place in the list; a place past its end is no route.
    Route(usize),
    Radius(u32),
    /// How far a hunt outdoors goes for its next monster, metres.
    Range(u32),
    /// Roam the area with no monster in range, or wait.
    Roam(bool),
    /// Which monster it goes for, by place: nearest, biggest pack, most XP.
    Pick(usize),
    /// Hunting an area, with Auto-Combat, on at login or not. On turns Patrol On Login off.
    OnLogin(bool),
    /// The dungeon patrol starts at login or not. On turns Hunt On Login off.
    PatrolOnLogin(bool),
    /// Hunting an area patrols the dungeon the character is in (the Patrol key), or not.
    Patrol(bool),
    /// The Hunt key pressed in a dungeon: the Patrol key on, and the client says the patrol
    /// hunts there.
    PatrolForHunt,
    /// One of how a route is walked, in hundredths.
    Walking(Tune, u32),
}

/// What happens after a death.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SafeChoice {
    /// 0 takes the corpse back, 1 leaves it, 2 stops the run.
    pub after_death: usize,
}

/// What happens after a death, as the run controller fills it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SafeView {
    pub choice: SafeChoice,
}

/// What the player asked of Auto-Combat's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatRequest {
    /// Change rule `at`, or add one before the rule for anything else.
    SetRule {
        at: Option<usize>,
        rule: Box<RuleView>,
    },
    RemoveRule(usize),
    /// Say what the rules would do with the monster of this id.
    Test(u32),
    /// What happens after a death changed.
    StaySafe(SafeChoice),
    /// Where to Hunt changed.
    Hunt(HuntAsk),
    /// One of the RynthAi window's ranges changed.
    Reach(ReachAsk),
    /// A summoning or pull-away setting changed, from the Monsters window.
    Pets(PetsAsk),
    /// A change to the route open in the Navigation window.
    Nav(crate::ui::panels::navigation::NavRequest),
}

/// A summoning or pull-away setting the player changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetsAsk {
    Summon(bool),
    /// How near the monsters stand for a pet, metres.
    Range(u32),
    /// How many monsters must be near.
    Monsters(u32),
    /// Refill an empty essence with an Encapsulated Spirit.
    Refill(bool),
    /// Between fights, refill one at or under this many charges too; 0 only empty ones.
    RefillAt(u32),
    /// The element preferred where a rule names none, by key; `None` by the monster's weakness.
    Element(Option<String>),
    /// How far a pull-away drags a monster, metres.
    KiteMetres(u32),
    /// Land a hit before fleeing.
    KiteTagFirst(bool),
}
