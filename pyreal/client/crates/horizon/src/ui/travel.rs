//! Travel: a trip to a place by walking, the world's portals and the character's recalls, planned
//! and carried out by the client's journey planner, the one plugins' journeys use. The window
//! finds the place (a town, a place on the map, or coordinates), shows the plan's steps and walks
//! it on Go. Walking moves the character, so a world must allow the `nav` domain on a click as
//! well as the feature itself ([`FEATURE`], and [`WALK_FEATURE`] for walking to a spot).

use crate::ui::panels::map::{Place, PlaceKind};

/// The world policy's keys for the Travel window and for walking to a spot on the map.
pub const FEATURE: &str = "travel";
pub const WALK_FEATURE: &str = "walk_to";
/// Whether the Map offers the Travel window; off while Travel is held back.
pub const TRAVEL_ENABLED: bool = false;
/// Whether the radar offers Walk to Waypoint; off while walking to a place is held back.
pub const WALK_TO_ENABLED: bool = false;
/// The most places the search lists.
pub const MOST_FOUND: usize = 6;
/// The tooltip of a Travel or Walk There button a world turns off.
pub const REFUSED: &str = "This server does not allow this feature.";
/// What a walk-only trip turns off for its length: fighting, looting and buffing.
pub const WALK_ONLY_OFF: [pyreal_plugin_api::BotFeature; 3] = [
    pyreal_plugin_api::BotFeature::Combat,
    pyreal_plugin_api::BotFeature::Loot,
    pyreal_plugin_api::BotFeature::SelfBuff,
];
/// Seconds a trip asked for may take to start before the switches it turned off are put back.
pub const START_WAIT: f64 = 30.0;

/// A place to travel to.
#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    pub name: String,
    pub ns: f64,
    pub ew: f64,
}

/// The Travel window's state across frames.
#[derive(Debug)]
pub struct Travel {
    /// Whether the window is offered: [`TRAVEL_ENABLED`], or on for a test.
    pub enabled: bool,
    pub typing: String,
    pub focus: u32,
    pub chosen: Option<Destination>,
    pub portals: bool,
    pub recalls: bool,
    /// Walk only: no fighting, looting or buffing on the way.
    pub walk_only: bool,
    /// The trip the player last asked for, until it ends.
    pub trip: Option<Trip>,
    /// The way to [`Self::chosen`] is to be asked for when the window next draws.
    pub plan_wanted: bool,
    /// The first place [`Self::typing`] finds is to be picked when the window next draws.
    pub pick_first: bool,
    /// The window's, the card's and the strip's controls this frame by name, and the lines they
    /// showed, for tests.
    pub controls: Vec<(String, crate::draw::Rect)>,
    pub texts: Vec<String>,
}

impl Default for Travel {
    fn default() -> Self {
        Self {
            enabled: TRAVEL_ENABLED,
            typing: String::new(),
            focus: 0,
            chosen: None,
            portals: true,
            recalls: true,
            walk_only: true,
            trip: None,
            plan_wanted: false,
            pick_first: false,
            controls: Vec::new(),
            texts: Vec::new(),
        }
    }
}

/// A trip the player asked for: where to, and the switches it turned off.
#[derive(Debug, Clone, PartialEq)]
pub struct Trip {
    /// Where it goes, as the strip names it.
    pub to: String,
    /// When it was asked for, and how many trips had ended then.
    pub asked_at: f64,
    pub finished_before: u32,
    /// The trip has been seen under way.
    pub seen_going: bool,
    /// The features a walk-only trip turned off, to turn back on when it ends.
    pub held: Vec<pyreal_plugin_api::BotFeature>,
}

impl Trip {
    /// Whether the trip is over: it ran and stopped, it ended before it started, or it never
    /// started in [`START_WAIT`] seconds.
    #[must_use]
    pub fn over(&self, t: &TravelState, now: f64) -> bool {
        if self.seen_going {
            return !t.going;
        }
        !t.going && (t.finished != self.finished_before || now - self.asked_at > START_WAIT)
    }
}

/// The strip's line for a trip to `to` under way: the step it is on, and about how long is left
/// once `elapsed` seconds have gone.
#[must_use]
pub fn trip_line(to: &str, t: &TravelState, elapsed: f64) -> String {
    let mut line = format!("Travelling to {to}");
    if let Some(s) = t.steps.get(t.step) {
        let kind = match s.kind {
            StepKind::Walk => "walk",
            StepKind::Portal => "portal",
            StepKind::Recall => "recall",
            StepKind::Door | StepKind::HandBack => "step",
        };
        line.push_str(&format!(": {kind} {} of {}", t.step + 1, t.steps.len()));
        let left = f64::from(t.seconds) - elapsed;
        if left >= 90.0 {
            line.push_str(&format!(", about {:.0} minutes left", left / 60.0));
        } else if left > 0.0 {
            line.push_str(", about a minute left");
        }
    }
    line
}

/// Whether the HUD offers walking to a place: [`WALK_TO_ENABLED`], or on for a test.
#[derive(Debug, Clone, Copy)]
pub struct WalkTo {
    pub enabled: bool,
}

impl Default for WalkTo {
    fn default() -> Self {
        Self {
            enabled: WALK_TO_ENABLED,
        }
    }
}

/// How early a kind of place comes in the search: towns first.
const fn rank(kind: PlaceKind) -> u8 {
    match kind {
        PlaceKind::Town => 0,
        PlaceKind::Dungeon => 1,
        PlaceKind::Landmark => 2,
        PlaceKind::Lifestone | PlaceKind::Bindstone => 3,
        PlaceKind::Portal => 4,
        _ => 5,
    }
}

/// The places `typed` finds: the coordinates it is, if it is some, then the places whose names
/// have it, towns first, at most [`MOST_FOUND`].
#[must_use]
pub fn find(places: &[Place], typed: &str) -> Vec<Destination> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(((ns, ew), rest)) = pyreal_client_model::cmd::waypoint::read_place(typed) {
        if rest.trim().is_empty() {
            out.push(Destination {
                name: pyreal_client_model::cmd::waypoint::place_text(ns, ew),
                ns,
                ew,
            });
            return out;
        }
    }
    let low = typed.to_lowercase();
    let mut hits: Vec<&Place> = places
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&low))
        .collect();
    hits.sort_by(|a, b| {
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.name.len().cmp(&b.name.len()))
            .then_with(|| a.name.cmp(&b.name))
    });
    hits.dedup_by(|a, b| a.name == b.name && a.kind == b.kind);
    out.extend(hits.into_iter().take(MOST_FOUND).map(|p| Destination {
        name: p.name.clone(),
        ns: p.ns,
        ew: p.ew,
    }));
    out
}

/// One step of a trip, as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    /// What to do, and a line under it.
    pub text: String,
    pub detail: Option<String>,
}

/// What a step is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Walk,
    Door,
    Portal,
    Recall,
    HandBack,
}

/// The trip the interface asked for, as the travel last told it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TravelState {
    /// The plan's steps, and the seconds it is expected to take.
    pub steps: Vec<Step>,
    pub seconds: f32,
    /// A plan has been asked for and not answered.
    pub planning: bool,
    /// The trip is being walked, and which step it is on.
    pub going: bool,
    pub step: usize,
    /// How the last plan or trip ended: why there was no way, or that it arrived.
    pub ended: Option<String>,
    /// The way still to go, as map coordinates: the walk under way, then each later step's end.
    pub route: Vec<(f64, f64)>,
    /// Where the first step goes, for the waypoint.
    pub first: Option<(f64, f64)>,
    /// How many of the interface's trips have arrived or stopped.
    pub finished: u32,
}

impl TravelState {
    /// Keep up with what the travel told this frame: only of the journeys the interface asked
    /// for ([`NATIVE_TRIP`]).
    pub fn follow(&mut self, status: &pyreal_client_runtime::travel::TravelStatus) {
        use pyreal_client_runtime::travel::TravelEvent as E;
        for e in &status.events {
            let id = match e {
                E::Planned { id, .. }
                | E::Answer { id, .. }
                | E::Route { id, .. }
                | E::Leg { id, .. }
                | E::Learned { id, .. }
                | E::Arrived { id, .. }
                | E::Failed { id, .. }
                | E::Rooms { id, .. } => *id,
            };
            if id & NATIVE_TRIP == 0 {
                continue;
            }
            match e {
                E::Planned { plan, .. } | E::Answer { plan: Ok(plan), .. } => {
                    self.planning = false;
                    self.ended = None;
                    self.steps = plan.legs.iter().map(step_of).collect();
                    self.seconds = plan.seconds;
                    self.first = plan
                        .legs
                        .iter()
                        .find_map(|l| l.end())
                        .and_then(|p| map_spot(&p));
                }
                E::Answer { plan: Err(why), .. } => {
                    self.planning = false;
                    self.steps.clear();
                    self.seconds = 0.0;
                    self.first = None;
                    self.ended = Some(no_way(why));
                }
                E::Leg { index, .. } => {
                    self.going = true;
                    self.step = *index;
                }
                E::Arrived { .. } => {
                    self.going = false;
                    self.finished += 1;
                    self.ended = Some("You have arrived.".to_owned());
                }
                E::Failed { reason, .. } => {
                    self.going = false;
                    self.finished += 1;
                    self.ended = Some(no_way(reason));
                }
                E::Route { .. } | E::Learned { .. } | E::Rooms { .. } => {}
            }
        }
        match status.trip.as_ref().filter(|t| t.id & NATIVE_TRIP != 0) {
            Some(t) => {
                self.going = true;
                self.step = t.leg;
                self.route = t.route.iter().filter_map(map_spot).collect();
            }
            None => {
                self.going = false;
                self.route.clear();
            }
        }
    }
}

/// The bit the travel marks the interface's journeys with.
pub const NATIVE_TRIP: u64 = pyreal_client_runtime::travel::NATIVE_TRIP;

/// Where `p` is on the map, when it is outdoors.
fn map_spot(p: &pyreal_primitives::Position) -> Option<(f64, f64)> {
    (p.cell.0 & 0xFFFF < 0x0100).then(|| crate::ui::panels::map::spot(p))
}

/// A place as a step says it: its coordinates outdoors, or "a dungeon" indoors.
fn place_words(p: &pyreal_primitives::Position) -> String {
    map_spot(p).map_or_else(
        || "inside".to_owned(),
        |(ns, ew)| pyreal_client_model::cmd::waypoint::place_text(ns, ew),
    )
}

/// A leg of the travel's plan as a step of the window's.
fn step_of(leg: &pyreal_client_runtime::travel::TravelLeg) -> Step {
    use pyreal_client_runtime::travel::TravelLeg as L;
    match leg {
        L::Walk { to, .. } => Step {
            kind: StepKind::Walk,
            text: match map_spot(to) {
                Some((ns, ew)) => format!(
                    "Walk to {}.",
                    pyreal_client_model::cmd::waypoint::place_text(ns, ew)
                ),
                None => "Walk on inside.".to_owned(),
            },
            detail: None,
        },
        L::Door { .. } => Step {
            kind: StepKind::Door,
            text: "Open the door.".to_owned(),
            detail: None,
        },
        L::Portal { name, to, .. } => Step {
            kind: StepKind::Portal,
            text: format!("Use the {name}."),
            detail: to
                .as_ref()
                .map(|t| format!("It leads to {}.", place_words(t))),
        },
        L::Recall { name, to, .. } => Step {
            kind: StepKind::Recall,
            text: format!("Recall with {name}."),
            detail: Some(format!("It lands at {}.", place_words(to))),
        },
        L::HandBack { name, .. } => Step {
            kind: StepKind::HandBack,
            text: format!("Hand the token back to {name}."),
            detail: Some("You cannot come back to the Academy.".to_owned()),
        },
        L::Drop { .. } => Step {
            kind: StepKind::Walk,
            text: "Drop off the ledge.".to_owned(),
            detail: Some("You land on the floor below.".to_owned()),
        },
    }
}

/// Why a trip found no way or stopped, in a sentence.
fn no_way(reason: &str) -> String {
    match reason.split(':').next().unwrap_or(reason) {
        "no_path" => "No known way reaches that place.".to_owned(),
        "no_route" => "No walk reaches that place.".to_owned(),
        "interrupted" => "You moved, so the trip stopped.".to_owned(),
        "stopped" | "replaced" => "The trip stopped.".to_owned(),
        "dead" => "The trip stopped when you died.".to_owned(),
        "stuck" => "The trip stopped. Something is in the way.".to_owned(),
        "door_shut" => "A door on the way would not open.".to_owned(),
        "declined" => "You chose to stay in the Academy.".to_owned(),
        "only_by_drop" => "Only a fall that would hurt you reaches that place.".to_owned(),
        "drop_blocked" | "drop_failed" => "The trip stopped at a ledge.".to_owned(),
        "no_position" | "no_world" => "The trip cannot start yet.".to_owned(),
        _ => format!("The trip stopped ({}).", reason.replace('_', " ")),
    }
}

/// Whether the world lets the interface walk the character to a spot on a click.
#[must_use]
pub fn walk_allowed(state: &crate::ui::game::GameState) -> bool {
    state.allows_feature(WALK_FEATURE)
        && state
            .world_policy
            .allows(pyreal_plugin_api::AutoDomain::Nav, true)
}

/// Whether the world lets the Travel window walk the character on a click; and whether a trip may
/// cast recall spells.
#[must_use]
pub fn travel_allowed(state: &crate::ui::game::GameState) -> (bool, bool) {
    let policy = &state.world_policy;
    (
        state.allows_feature(FEATURE) && policy.allows(pyreal_plugin_api::AutoDomain::Nav, true),
        policy.allows(pyreal_plugin_api::AutoDomain::Buff, true),
    )
}

/// The request that walks to `(ns, ew)` on a click: no portal and no recall.
#[must_use]
pub fn walk_to(ns: f64, ew: f64) -> Option<pyreal_client_contract::UiRequest> {
    Some(pyreal_client_contract::UiRequest::TravelGo {
        target: crate::ui::panels::map::position_at(ns, ew)?,
        portals: false,
        recalls: false,
        spells: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(kind: PlaceKind, name: &str) -> Place {
        Place {
            kind,
            name: name.into(),
            ns: 1.0,
            ew: 2.0,
            detail: None,
            on_era_map: false,
        }
    }

    #[test]
    fn a_trip_shows_its_plan_its_step_and_its_end_and_a_plugin_s_is_left_alone() {
        use pyreal_client_runtime::travel::{
            TravelEvent, TravelLeg, TravelPlan, TravelStatus, TripStats,
        };
        let at =
            |ns: f64, ew: f64| crate::ui::panels::map::position_at(ns, ew).expect("on the map");
        let plan = TravelPlan {
            legs: vec![
                TravelLeg::Recall {
                    name: "Lifestone Recall".into(),
                    recall: pyreal_navigation::Recall::Lifestone,
                    item: None,
                    to: at(42.3, 33.3),
                },
                TravelLeg::Walk {
                    to: at(31.8, 27.4),
                    path: Vec::new(),
                },
            ],
            seconds: 130.0,
        };
        let mut t = TravelState {
            planning: true,
            ..TravelState::default()
        };
        // A plugin's journey tells nothing to the window.
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: 3,
                plan: Ok(plan.clone()),
            }],
            trip: None,
        });
        assert!(t.planning && t.steps.is_empty());
        let me = NATIVE_TRIP | 1;
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: me,
                plan: Ok(plan),
            }],
            trip: None,
        });
        assert!(!t.planning);
        assert_eq!(t.steps[0].text, "Recall with Lifestone Recall.");
        assert_eq!(t.steps[1].text, "Walk to 31.8N 27.4E.");
        assert_eq!(t.seconds, 130.0);
        let first = t.first.expect("the first step's place");
        assert!((first.0 - 42.3).abs() < 0.01 && (first.1 - 33.3).abs() < 0.01);
        // A place with no way there leaves no first step of the last plan behind.
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: me,
                plan: Err("no_path".into()),
            }],
            trip: None,
        });
        assert!(t.steps.is_empty() && t.first.is_none());
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Failed {
                id: me,
                reason: "interrupted".into(),
                stats: TripStats::default(),
            }],
            trip: None,
        });
        assert_eq!(t.ended.as_deref(), Some("You moved, so the trip stopped."));
        assert!(!t.going);
    }

    #[test]
    fn a_spot_on_the_map_is_a_position_that_reads_back_as_itself() {
        let p = crate::ui::panels::map::position_at(42.27, 33.31).expect("on the map");
        let (ns, ew) = crate::ui::panels::map::spot(&p);
        assert!((ns - 42.27).abs() < 1e-6 && (ew - 33.31).abs() < 1e-6);
        assert_eq!(p.cell.0 >> 16, 0xA9B4);
        assert!(crate::ui::panels::map::position_at(200.0, 0.0).is_none());
    }

    #[test]
    fn coordinates_are_a_place_and_names_find_towns_first() {
        let places = [
            place(PlaceKind::Portal, "Holtburg Portal"),
            place(PlaceKind::Town, "Holtburg"),
            place(PlaceKind::Dungeon, "Holtburg Dungeon"),
        ];
        let found = find(&places, "holt");
        assert_eq!(
            found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Holtburg", "Holtburg Dungeon", "Holtburg Portal"]
        );
        let spot = find(&places, "42.1N 33.6E");
        assert_eq!(spot.len(), 1);
        assert!((spot[0].ns - 42.1).abs() < 1e-9 && (spot[0].ew - 33.6).abs() < 1e-9);
        assert!(find(&places, "  ").is_empty());
    }
}
