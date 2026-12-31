//! What a route does at each kind of point, and whether a point is in the character's area: a
//! port of RynthAi's point handlers (`NavigationEngine` `HandlePortalOrRecall`, `HandleChat`,
//! `NavigationEngine.NpcTalk.cs` and `NavigationEngine.VendorVisit.cs`), its recall retry
//! (`RecallRetry.cs`) and its area hold (`AreaMismatchHold` and `NavRecoveryPlanner.CheckArea`). A
//! portal or a recall stands still a moment, then uses the portal or casts until the character is
//! somewhere else, and waits out the post-portal delay. A person or a vendor is used by name once
//! the point is reached, and the route goes on when they have answered. A point in another area
//! holds the route until the area matches again, or carries it on from the first point ahead that
//! is where the character is.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{walk, Route, RouteKind, Sent, State, Waypoint};
use crate::action::{Action, ActionKind};
use crate::activity::{Answer, Step};
use crate::command::Command;
use crate::world::{Observation, Place};

/// How long the character stands still before a portal, a recall, a person or a vendor
/// (`SettleDelayMs`).
pub(super) const SETTLE: Duration = Duration::from_millis(600);
/// How long a portal or a recall has to take the character somewhere (`ActionTimeoutMs`); the
/// post-portal delay comes on top.
pub(super) const ACTION_TIMEOUT: Duration = Duration::from_secs(60);
/// How often a portal, a person or a vendor not found yet is looked for again
/// (`PortalNpcRetryMs`).
pub(super) const USE_RETRY: Duration = Duration::from_millis(1500);
/// A portal used this long ago with no teleport, by a character still for so long and no farther
/// than this, metres, is used again from an earlier point of the route (`RetryUnansweredPortal`).
const PORTAL_UNANSWERED: Duration = Duration::from_secs(8);
const PORTAL_STILL: Duration = Duration::from_secs(3);
const PORTAL_STILL_WITHIN: f32 = 0.5;
/// How far back that point may be, metres, how near the step back comes to it, how long it takes at
/// most, and how many times a portal is used again.
const STEP_BACK_LEAST: f32 = 5.0;
const STEP_BACK_MOST: f32 = 20.0;
const STEP_BACK_NEAR: f32 = 1.5;
const STEP_BACK_FOR: Duration = Duration::from_secs(4);
const STEP_BACKS: u8 = 2;
/// How many times an item is used that takes the character nowhere, before its point is given up.
const ITEM_TRIES: u8 = 3;
/// How long after an arrival, or after a refusal as too soon, a route uses the next portal, where
/// RynthAi uses it as soon as it stands there: the server counts 3.5 seconds from its own word of the arrival, and says so at
/// most once in as long.
pub(super) const BETWEEN_PORTALS: Duration = Duration::from_millis(3750);
/// Moved this far since the portal was used or the recall cast, metres, the character went
/// through.
pub(super) const TELEPORT_MOVED: f32 = 50.0;
/// How much farther than when it was used a portal may be and the move still be the walk to it,
/// metres (`StillWalkingToPortal`).
const STILL_WALKING_EXTRA: f32 = 5.0;
/// A portal used from farther than this, metres, gives no walk to tell from a teleport.
const STILL_WALKING_FARTHEST: f32 = 1000.0;
/// Moved this far while the route was held, metres, the recall or portal fired before the hold
/// went off meanwhile (`FiredTeleportHappened`).
const HELD_TELEPORT_MOVED: f32 = 250.0;

/// After a person is used, the least wait before going on, and the most while the client is busy
/// (`NpcTalkMinMs`, `NpcTalkMaxMs`).
pub(super) const NPC_TALK_LEAST: Duration = Duration::from_secs(3);
pub(super) const NPC_TALK_MOST: Duration = Duration::from_secs(20);
/// How long a person or a vendor is looked for before the route goes on without them
/// (`NpcFindTimeoutMs`).
pub(super) const FIND_TIMEOUT: Duration = Duration::from_secs(15);
/// After a vendor is used, how long its shop may take to open (`VendorOpenMaxMs`), and how long
/// the route stays once it is open (`VendorAfterOpenMs`).
pub(super) const VENDOR_OPEN_MOST: Duration = Duration::from_secs(20);
pub(super) const VENDOR_AFTER_OPEN: Duration = Duration::from_secs(2);

/// While a point is held as in another area, it is looked at again this often
/// (`AreaRecheckMs`), and this often while the game's data can't answer yet.
const AREA_RECHECK: Duration = Duration::from_secs(3);
const AREA_UNKNOWN_RECHECK: Duration = Duration::from_secs(2);
/// At the last point before an area change, the route walks on through it for this long so a
/// walk-in portal there can fire (`AreaGraceMs`), from this near the point (`AreaGraceNearYd`),
/// to this far past it (`AreaGraceOverYd`), metres.
const AREA_GRACE: Duration = Duration::from_secs(6);
const AREA_GRACE_NEAR: f32 = 10.0;
const AREA_GRACE_OVER: f32 = 4.0;
/// A point this near one of a dungeon's cells, metres, is in that dungeon (`AreaCellReachYd`).
pub const AREA_CELL_REACH: f32 = 60.0;
/// How far a dungeon's cells go past its own landblock, landblocks east and south: their places run
/// on from its corner that way. These are the farthest of the end of retail's dungeons (0x0019,
/// 0x0033 and 0x02AC among them).
const DUNGEON_EAST: u16 = 4;
const DUNGEON_SOUTH: u16 = 9;
/// How long a route waits for the landblocks its next point may be in to be read, before it walks on
/// without them.
const AREA_READ: Duration = Duration::from_secs(5);
/// Landblocks the area check keeps at most before it reads them afresh.
const BLOCKS_KEPT: usize = 2048;

/// RynthAi's off-track distance, metres (`NavOffTrackYards`, never below `OffTrackMinYards`): a
/// route point farther than this is not one to walk on to after a portal that did not take.
const OFF_TRACK: f32 = 170.0;
const OFF_TRACK_LEAST: f32 = 160.0;
/// How many points ahead the far-off check looks for the next one to walk to.
const LOOK_AHEAD: usize = 12;

/// When a recall point casts its recall again (`RecallRetry`). A cast the server has not answered
/// gets up to [`recall_retry::UNANSWERED_MOST`]; a refusal is cast again soon; a clean answer
/// gets [`recall_retry::ANSWERED_GRACE`] for the teleport to arrive. Without the server's answers
/// a plain timer decides.
pub mod recall_retry {
    use std::time::Duration;

    pub const PLAIN: Duration = Duration::from_secs(4);
    pub const UNANSWERED_MOST: Duration = Duration::from_secs(15);
    pub const REFUSED: Duration = Duration::from_secs(1);
    pub const ANSWERED_GRACE: Duration = Duration::from_secs(5);

    /// Whether to cast again now (`RecallRetry.Due`). `cast_at` is when the last cast went out,
    /// `answered` whether the server's answers are counted, `answered_at` when its answer came
    /// and `refused` whether that answer was a refusal.
    #[must_use]
    pub fn due(
        now: Duration,
        cast_at: Option<Duration>,
        answered: bool,
        answered_at: Option<Duration>,
        refused: bool,
    ) -> bool {
        let Some(cast_at) = cast_at else {
            return true;
        };
        if !answered {
            return now.saturating_sub(cast_at) > PLAIN;
        }
        match answered_at {
            None => now.saturating_sub(cast_at) > UNANSWERED_MOST,
            Some(at) => now.saturating_sub(at) > if refused { REFUSED } else { ANSWERED_GRACE },
        }
    }
}

/// What the game's data says of one landblock, for the area check.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Landblock {
    /// It has no land of its own (ACE's test, as RynthAi's `IsDungeonLandblock`): every height
    /// 0, at least one interior cell and no building, outside the far north-west corner.
    pub dungeon: bool,
    /// Every height of its land is 0: the open sea, or the place of a dungeon.
    pub flat: bool,
    /// Where its interior cells stand.
    pub cells: Vec<Place>,
}

/// Whether a route point is in the character's area (`NavAreaCheck`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AreaCheck {
    Match,
    /// Elsewhere: where the point is ("dungeon 0x01D9", "the landscape") and where the
    /// character is ("in dungeon 0x01D9", "on the landscape").
    Mismatch {
        route: String,
        player: String,
    },
    /// The game's data can't answer yet.
    Unknown,
}

/// Whether `target` is in the area of a character standing in `player_cell`
/// (`NavRecoveryPlanner.ClassifyArea`), given whether a landblock is a dungeon's and whether a
/// place is near one of a landblock's cells; either is `None` when the data can't say. A
/// character in a dungeon matches its own landblock and any point near one of its cells. One in a
/// building matches anything, as a building's rooms can map onto a neighbouring dungeon. One on
/// the landscape is elsewhere only from a point near a dungeon's cells.
pub fn classify_area(
    player_cell: u32,
    target: &Place,
    dungeon: impl Fn(u16) -> Option<bool>,
    near_cell: impl Fn(u16, &Place) -> Option<bool>,
) -> AreaCheck {
    if player_cell == 0 {
        return AreaCheck::Unknown;
    }
    let block = |cell: u32| u16::try_from(cell >> 16).unwrap_or(0);
    let (t_lb, p_lb) = (block(target.cell), block(player_cell));
    let indoors = player_cell & 0xFFFF >= 0x0100;
    let Some(player_dungeon) = (if indoors { dungeon(p_lb) } else { Some(false) }) else {
        return AreaCheck::Unknown;
    };
    if player_dungeon {
        if t_lb == p_lb {
            return AreaCheck::Match;
        }
        match near_cell(p_lb, target) {
            None => return AreaCheck::Unknown,
            Some(true) => return AreaCheck::Match,
            Some(false) => {}
        }
        let route = if dungeon(t_lb) == Some(true) {
            format!("dungeon 0x{t_lb:04X}")
        } else {
            "the landscape".to_owned()
        };
        return AreaCheck::Mismatch {
            route,
            player: format!("in dungeon 0x{p_lb:04X}"),
        };
    }
    if indoors {
        return AreaCheck::Match;
    }
    match (dungeon(t_lb), near_cell(t_lb, target)) {
        (None, _) => AreaCheck::Unknown,
        (Some(false), _) | (_, Some(false)) => AreaCheck::Match,
        (_, None) => AreaCheck::Unknown,
        (Some(true), Some(true)) => AreaCheck::Mismatch {
            route: format!("dungeon 0x{t_lb:04X}"),
            player: "on the landscape".to_owned(),
        },
    }
}

/// "in dungeon 0x5756" or "on the landscape" as a place: "dungeon 0x5756" (`PlaceName`).
fn place_name(player_area: &str) -> &str {
    player_area
        .strip_prefix("in ")
        .or_else(|| player_area.strip_prefix("on "))
        .unwrap_or(player_area)
}

/// Whether the name `seen` is one a point named `wanted` uses: the same, or holding it, any case
/// (`FirePortalNpcUse`).
#[must_use]
pub fn name_matches(seen: &str, wanted: &str) -> bool {
    let wanted = wanted.trim();
    !wanted.is_empty()
        && (seen.eq_ignore_ascii_case(wanted)
            || seen.to_lowercase().contains(&wanted.to_lowercase()))
}

/// Where a portal or a recall point has got to (`PortalState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Standing still before the portal is used or the recall cast.
    Settling,
    /// Using the portal or casting, until the character is somewhere else.
    Firing,
    /// Through: the post-portal delay.
    Through,
}

/// A portal or a recall point under way.
#[derive(Debug, Clone)]
pub(super) struct Teleport {
    route: Arc<Route>,
    idx: usize,
    phase: Phase,
    /// When the phase began.
    since: Duration,
    /// Where the character stood when the firing began.
    from: Option<Place>,
    /// The character went into portal space since then.
    portal_space: bool,
    /// The portal's use went out, and the portal and how far it was when it was used, when
    /// known.
    used: bool,
    tried_at: Option<Duration>,
    /// The server refused that use as too soon after the last portal.
    too_soon: bool,
    portal: Option<(u32, f32)>,
    /// When that use was answered, where the character has stood still since and from when, the
    /// steps back made, and one just ended.
    used_at: Option<Duration>,
    still: Option<(Place, Duration)>,
    step_backs: u8,
    stepped_back: bool,
    /// The times the point's item was used.
    tries: u8,
    /// The last cast, or use of the point's item, when the server answered it and whether it
    /// refused it.
    cast_at: Option<Duration>,
    answered_at: Option<Duration>,
    refused: bool,
    /// Why no recall can be cast yet was said.
    said_why: bool,
}

/// A recall or a portal fired before a hold, which may have gone off meanwhile
/// (`RememberFiredPortalAction`).
#[derive(Debug, Clone)]
struct Fired {
    route: Arc<Route>,
    idx: usize,
    from: Place,
    cell: u32,
    portal: Option<(u32, f32)>,
}

/// A person or a vendor point being handled (`BeginNpcTalk`, `BeginVendorVisit`).
#[derive(Debug, Clone)]
struct Visit {
    route: Arc<Route>,
    idx: usize,
    vendor: bool,
    start: Duration,
    tried_at: Option<Duration>,
    used_at: Option<Duration>,
    opened_at: Option<Duration>,
}

/// The area check of the point walked to (`AreaMismatchHold`'s fields): worked out again only
/// when one of its inputs changes or a recheck is due, and said once per hold.
#[derive(Debug, Clone, Default)]
struct AreaHold {
    route: Option<Arc<Route>>,
    idx: usize,
    block: u32,
    indoors: bool,
    recheck_at: Option<Duration>,
    /// The next point's landblocks were still to be read from then.
    unread_since: Option<Duration>,
    held: bool,
    since: Duration,
    message: String,
    said: String,
    route_area: String,
    player_area: String,
    /// The look along the route for a point here, once per route, landblock and indoors or out,
    /// and whether it found none.
    scan: Option<(Arc<Route>, u32, bool)>,
    none_here: bool,
}

/// The point handlers' state, kept beside the route's.
#[derive(Debug, Clone, Default)]
pub(super) struct Points {
    teleport: Option<Teleport>,
    /// A teleport confirmed at this point whose post-portal delay was cut short
    /// (`_teleportedRoute`).
    through: Option<(Arc<Route>, usize)>,
    fired: Option<Fired>,
    visit: Option<Visit>,
    area: AreaHold,
    /// What the game's data says of the landblocks asked about; `None` for one it can't read.
    blocks: BTreeMap<u16, Option<Arc<Landblock>>>,
    /// The client asks which landblocks to read, so what is not read yet will be.
    pub(super) blocks_asked: bool,
    /// Where the character was at the last tick.
    here: Option<Place>,
    /// The hold found nothing of the route here, in a dungeon: the Patrol key is the way on.
    pub(super) offers_patrol: bool,
    /// The character was arriving at the last tick.
    arriving: bool,
    /// When the server takes the next portal's use.
    portal_from: Duration,
}

fn same(a: &Arc<Route>, b: &Arc<Route>) -> bool {
    Arc::ptr_eq(a, b)
}

fn landblock(cell: u32) -> u16 {
    u16::try_from(cell >> 16).unwrap_or(0)
}

impl Points {
    /// Whether a portal, recall or a person's or vendor's visit is under way.
    pub(super) const fn busy(&self) -> bool {
        self.teleport.is_some() || self.visit.is_some()
    }
}

impl Points {
    /// Whether a route portal or recall point owns a teleport under way or just made, so the
    /// route-wide teleport watch leaves it to that point.
    pub(super) fn owns_teleport(&self) -> bool {
        self.teleport.is_some() || self.through.is_some()
    }

    /// Whether a portal's use went out and no teleport came of it yet.
    pub(super) fn waits_for_portal(&self) -> bool {
        self.teleport
            .as_ref()
            .is_some_and(|t| t.phase == Phase::Firing && t.used && !t.portal_space)
    }

    /// Point `idx` of `route` took the character through without being used: the next time it
    /// comes up the route goes on after it.
    pub(super) fn walked_through(&mut self, route: Arc<Route>, idx: usize) {
        self.through = Some((route, idx));
        self.fired = None;
    }

    /// A new route, or a new point chosen: nothing under way carries over.
    pub(super) fn clear(&mut self) {
        self.teleport = None;
        self.through = None;
        self.fired = None;
        self.visit = None;
        self.area = AreaHold::default();
        self.offers_patrol = false;
    }

    /// The route stopped for something else (a fight, a loot, the player): a recall cast or a
    /// portal used is remembered, to tell on the way back whether it went off meanwhile, and the
    /// portal or recall starts over (`Stop`, `RememberFiredPortalAction`, `ResetPortalState`). A
    /// person or a vendor visit and a teleport already seen are kept.
    pub(super) fn stopped(&mut self) {
        if let Some(t) = self.teleport.take() {
            let fired = t.cast_at.is_some() || t.used;
            if let (Phase::Firing, true, Some(from)) = (t.phase, fired, t.from) {
                self.fired = Some(Fired {
                    route: t.route,
                    idx: t.idx,
                    from,
                    cell: self.here.map_or(0, |h| h.cell),
                    portal: t.portal,
                });
            }
        }
    }

    /// The landblocks the area check wants read, of the route's points and where the character
    /// stands.
    pub(super) fn blocks_wanted(&self, route: Option<&Route>) -> Vec<u16> {
        let of_points: BTreeSet<u16> = route
            .into_iter()
            .flat_map(|r| r.points.iter())
            .filter_map(|p| p.place().map(|p| landblock(p.cell)))
            .collect();
        // Asked only of a character on the land.
        let on_land = self.here.is_some_and(|h| !h.indoors());
        let large = of_points.iter().copied();
        let large = large.filter(|b| on_land && self.is_flat(*b));
        let mut want: Vec<u16> = of_points
            .iter()
            .copied()
            .chain(large.flat_map(reaching))
            .chain(self.here.map(|h| landblock(h.cell)))
            .filter(|b| !self.blocks.contains_key(b))
            .collect();
        want.sort_unstable();
        want.dedup();
        want
    }

    pub(super) fn learn_block(&mut self, block: u16, land: Option<Landblock>) {
        if self.blocks.len() >= BLOCKS_KEPT {
            self.blocks.clear();
        }
        self.blocks.insert(block, land.map(Arc::new));
    }

    pub(super) fn area_hold_offers_patrol(&self) -> bool {
        self.area.held && self.offers_patrol
    }

    /// Whether a landblock the check of `target` asks about is still to be read.
    fn unread(&self, target: &Place) -> bool {
        let own = landblock(target.cell);
        let read = |b: u16| self.blocks.contains_key(&b);
        !read(own) || (self.is_flat(own) && reaching(own).any(|b| !read(b)))
    }

    fn is_flat(&self, block: u16) -> bool {
        matches!(self.blocks.get(&block), Some(Some(l)) if l.flat)
    }

    fn check(&self, player_cell: u32, target: &Place) -> AreaCheck {
        let block = |b: u16| self.blocks.get(&b).and_then(Option::as_deref);
        let near = |b: u16, p: &Place| {
            block(b).map(|l| l.cells.iter().any(|c| c.across(p) <= AREA_CELL_REACH))
        };
        let check = classify_area(player_cell, target, |b| block(b).map(|l| l.dungeon), near);
        // Pyreal's own: most of a large dungeon stands past its own landblock, over others with
        // no land of theirs, where the check above finds no dungeon and walks across the world.
        let own = landblock(target.cell);
        let on_land = player_cell & 0xFFFF < 0x0100;
        if check != AreaCheck::Match || !on_land || !self.is_flat(own) {
            return check;
        }
        let whose = reaching(own)
            .find(|&b| block(b).is_some_and(|l| l.dungeon) && near(b, target) == Some(true));
        match whose {
            Some(b) => AreaCheck::Mismatch {
                route: format!("dungeon 0x{b:04X}"),
                player: "on the landscape".to_owned(),
            },
            None if self.unread(target) => AreaCheck::Unknown,
            None => check,
        }
    }
}

/// The landblocks whose dungeon may reach over `block`: those up to [`DUNGEON_EAST`] west and
/// [`DUNGEON_SOUTH`] north of it, itself left out.
fn reaching(block: u16) -> impl Iterator<Item = u16> {
    let (x, y) = (block >> 8, block & 0xFF);
    (0..=DUNGEON_EAST)
        .flat_map(move |w| (0..=DUNGEON_SOUTH).map(move |n| (w, n)))
        .filter(move |(w, n)| *w <= x && y + n <= 0xFF)
        .map(move |(w, n)| (x - w) << 8 | (y + n))
        .filter(move |b| *b != block)
}

/// The points after `i` in the order they are walked, each with whether it is reached walking
/// back on a linear route (`WalkOrderAfter`). At most one lap; `i` itself is left out.
fn walk_order_after(route: &Route, i: usize, backward: bool) -> Vec<(usize, bool)> {
    let n = route.points.len();
    match route.kind {
        RouteKind::Circular => (1..n).map(|s| ((i + s) % n, false)).collect(),
        RouteKind::Once | RouteKind::Follow => (i + 1..n).map(|k| (k, false)).collect(),
        RouteKind::Linear => {
            let ahead: Vec<usize> = if backward {
                (0..i).rev().collect()
            } else {
                (i + 1..n).collect()
            };
            let behind: Vec<usize> = if backward {
                (i + 1..n).collect()
            } else {
                (0..i).rev().collect()
            };
            ahead
                .into_iter()
                .map(|k| (k, backward))
                .chain(behind.into_iter().map(|k| (k, !backward)))
                .collect()
        }
    }
}

/// Whether a point is one the route walks to (`IsWalkTarget`): a walk point, or a jump's.
fn walk_target(p: &Waypoint) -> Option<&Place> {
    match p {
        Waypoint::Walk(p) | Waypoint::Doorway(p) | Waypoint::Jump { at: Some(p), .. } => Some(p),
        _ => None,
    }
}

impl State {
    /// The point before `i` in walking order (`PrevIndex`).
    fn previous(&self, route: &Route, i: usize) -> Option<usize> {
        let n = route.points.len();
        match route.kind {
            RouteKind::Circular => (n > 1).then(|| (i + n - 1) % n),
            RouteKind::Linear if self.backward => (i + 1 < n).then_some(i + 1),
            RouteKind::Linear | RouteKind::Once | RouteKind::Follow => i.checked_sub(1),
        }
    }

    /// The point after `i` in walking order, with no turn at a linear route's end
    /// (`NextInOrder`).
    fn following(&self, route: &Route, i: usize) -> Option<usize> {
        let n = route.points.len();
        match route.kind {
            RouteKind::Circular => (n > 1).then(|| (i + 1) % n),
            RouteKind::Linear if self.backward => i.checked_sub(1),
            RouteKind::Linear | RouteKind::Once | RouteKind::Follow => (i + 1 < n).then_some(i + 1),
        }
    }

    /// The farthest a route point may be from the character, metres, and still be walked on to
    /// after a portal or a recall that did not take (`OffTrackYards`).
    pub(super) fn off_track() -> f32 {
        OFF_TRACK.max(OFF_TRACK_LEAST)
    }

    /// The first point the route would walk to after `i`, at most a dozen points ahead, when it
    /// is farther than `limit` from `here`: its index and how far it is
    /// (`NextWalkTargetBeyond`).
    pub(super) fn next_walk_beyond(
        &self,
        route: &Route,
        i: usize,
        here: Option<Place>,
        limit: f32,
    ) -> Option<(usize, f32)> {
        let here = here?;
        let mut k = i;
        for _ in 0..LOOK_AHEAD {
            k = self.following(route, k)?;
            if k == i {
                return None;
            }
            if let Some(p) = route.points.get(k).and_then(walk_target) {
                let metres = here.across(p);
                return (metres > limit).then_some((k, metres));
            }
        }
        None
    }

    /// The route's point handlers see the tick: where the character is, whether it went into
    /// portal space, and whether a vendor's shop opened (`NoteVendorOpened`).
    pub(super) fn see_points(&mut self, w: &Observation, now: Duration) {
        self.pts.here = w.position.or(self.pts.here);
        if w.portal_space {
            if let Some(t) = self.pts.teleport.as_mut() {
                if t.phase == Phase::Firing {
                    t.portal_space = true;
                }
            }
        }
        let arrived = std::mem::replace(&mut self.pts.arriving, w.arriving) && !w.arriving;
        if arrived || w.portal_too_soon {
            self.pts.portal_from = now + BETWEEN_PORTALS;
        }
        if w.portal_too_soon {
            if let Some(t) = self.pts.teleport.as_mut() {
                // Kept until the use is answered, which can come after it.
                t.too_soon = t.tried_at.is_some();
            }
        }
        let shop = w.inventory.as_ref().is_some_and(|i| i.shop.is_some());
        if let Some(v) = self.pts.visit.as_mut() {
            if v.vendor && v.used_at.is_some() && v.opened_at.is_none() && shop {
                v.opened_at = Some(now);
                self.details.push(format!(
                    "A vendor's shop opened for the vendor point {}.",
                    v.idx + 1
                ));
            }
        }
    }

    /// The current point is a step of another kind than a portal or a recall: what those kept
    /// is let go (the standard waypoint's resets in `Tick`). A person or vendor visit goes too
    /// unless it is this point's.
    pub(super) fn on_other_point(&mut self, route: &Arc<Route>, i: usize) {
        self.pts.teleport = None;
        self.pts.through = None;
        self.pts.fired = None;
        if !self
            .pts
            .visit
            .as_ref()
            .is_some_and(|v| same(&v.route, route) && v.idx == i)
        {
            self.pts.visit = None;
        }
    }

    /// A recall or portal point whose teleport already happened, before a fight or a loot cut
    /// the wait after it short, or while the route was held: on to the next point instead of
    /// firing it again (`TeleportAlreadyDone`).
    fn teleport_already_done(&mut self, route: &Arc<Route>, i: usize, w: &Observation) -> bool {
        if self.pts.teleport.is_some() {
            return false;
        }
        let confirmed = self
            .pts
            .through
            .take()
            .is_some_and(|(r, k)| same(&r, route) && k == i);
        let fired = self.pts.fired.take();
        let moved = if confirmed {
            None
        } else {
            fired.and_then(|f| fired_went_off(&f, route, i, w))
        };
        if !confirmed && moved.is_none() {
            return false;
        }
        let line = match moved {
            None => format!(
                "The teleport at point {} completed before the route stopped. Resuming at the next point.",
                i + 1
            ),
            Some(m) => format!(
                "Point {} triggered while paused (you moved {m:.0} m). Resuming.",
                i + 1
            ),
        };
        self.details.push(line);
        true
    }

    /// A portal or a recall point (`HandlePortalOrRecall`): stand still a moment, use the
    /// portal or cast until the character is somewhere else, then wait out the post-portal delay
    /// and stop completely before the next point. With no teleport in a minute (and the delay),
    /// the route goes on when its next point is near, and stops when it is far.
    pub(super) fn portal_or_recall<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        if self.teleport_already_done(route, i, w) {
            return self.advanced();
        }
        let point = &route.points[i];
        let recall = match point {
            Waypoint::Recall { spell, .. } => Some(*spell),
            _ => None,
        };
        let item = matches!(point, Waypoint::UseItem { .. });
        let (name, spot) = match point {
            Waypoint::Portal { name, spot, .. } => (name.clone(), *spot),
            Waypoint::UseItem { name, .. } => (name.clone(), None),
            _ => (String::new(), None),
        };
        let here = w.position;
        let post = self.settings.post_portal;
        let mine = self
            .pts
            .teleport
            .as_ref()
            .is_some_and(|t| same(&t.route, route) && t.idx == i);
        if !mine {
            self.pts.teleport = Some(Teleport {
                route: Arc::clone(route),
                idx: i,
                phase: Phase::Settling,
                since: now,
                from: here,
                portal_space: false,
                used: false,
                tried_at: None,
                too_soon: false,
                portal: None,
                used_at: None,
                still: None,
                step_backs: 0,
                stepped_back: false,
                tries: 0,
                cast_at: None,
                answered_at: None,
                refused: false,
                said_why: false,
            });
            return Step::Working;
        }
        let Some(t) = self.pts.teleport.as_mut() else {
            return Step::Working;
        };
        match t.phase {
            Phase::Settling => {
                if now.saturating_sub(t.since) > SETTLE {
                    t.phase = Phase::Firing;
                    t.since = now;
                    t.from = here;
                }
                self.say(format!("Standing still at point {}.", i + 1), false);
                Step::Working
            }
            Phase::Through => {
                if now.saturating_sub(t.since) <= post {
                    self.say(format!("Settling after point {}.", i + 1), false);
                    return Step::Working;
                }
                // Stopped completely, with nothing of the walk before kept, before the next point.
                self.pts.teleport = None;
                self.pts.through = None;
                if !self.advance() {
                    return Step::Done("came to the route's end".into());
                }
                self.sent = Some(Sent::Settle);
                Step::Act(Action::command(
                    ActionKind::Move,
                    Some(AutoDomain::Nav),
                    C::from(Command::Stop),
                    "stopping after a teleport",
                ))
            }
            Phase::Firing => {
                if now.saturating_sub(t.since) > ACTION_TIMEOUT + post {
                    let name = recall.is_none().then_some(name.as_str());
                    return self.teleport_timed_out(route, i, name, ACTION_TIMEOUT, here);
                }
                self.after_step_back(w, now);
                if self.went_through(w) {
                    let line = match recall {
                        Some(_) => format!("Recalled at point {}.", i + 1),
                        None if item => format!("Used {name}."),
                        None => format!("Went through {name}."),
                    };
                    self.note(line);
                    if let Some(t) = self.pts.teleport.as_mut() {
                        t.phase = Phase::Through;
                        t.since = now;
                    }
                    self.pts.through = Some((Arc::clone(route), i));
                    self.pts.fired = None;
                    return Step::Working;
                }
                match recall {
                    Some(spell) => self.cast_recall(i, spell, w, now),
                    None if item => self.use_item(route, i, &name, w, now),
                    None => match self.step_back(route, i, &name, w, now) {
                        Some(step) => step,
                        None => self.use_portal(i, &name, spot.as_ref(), w, now),
                    },
                }
            }
        }
    }

    /// Whether the portal or recall under way has taken the character somewhere: out of portal
    /// space, moved [`TELEPORT_MOVED`] from where it fired or into another landblock. A move
    /// while a used portal is still in sight and no farther than when it was used is the walk
    /// to it.
    fn went_through(&self, w: &Observation) -> bool {
        let Some(t) = self.pts.teleport.as_ref() else {
            return false;
        };
        if t.portal_space && !w.portal_space {
            return true;
        }
        let moved = match (t.from, w.position) {
            (Some(from), Some(here)) => {
                here.across(&from) > TELEPORT_MOVED || landblock(here.cell) != landblock(from.cell)
            }
            _ => false,
        };
        moved && !self.still_walking_to_portal(w)
    }

    /// The portal's use went out and the portal is still in sight, no farther than when it was
    /// used and a little: the character is on its way to it (`StillWalkingToPortal`).
    fn still_walking_to_portal(&self, w: &Observation) -> bool {
        let Some(t) = self.pts.teleport.as_ref() else {
            return false;
        };
        let Some((id, used_from)) = t.portal.filter(|_| t.used) else {
            return false;
        };
        if !used_from.is_finite() || used_from > STILL_WALKING_FARTHEST {
            return false;
        }
        w.field
            .as_ref()
            .and_then(|f| f.fixtures.iter().find(|x| x.id == id))
            .is_some_and(|x| x.distance <= used_from + STILL_WALKING_EXTRA)
    }

    /// A portal used with no teleport while the character stands still: a step back to an earlier
    /// point of the route, to use it again from there (`RetryUnansweredPortal`). Only for a portal
    /// still in sight, since the same point also talks to people.
    fn step_back<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        name: &str,
        w: &Observation,
        now: Duration,
    ) -> Option<Step<C>> {
        let here = w.position?;
        let t = self.pts.teleport.as_mut()?;
        if !t.used || t.portal_space || w.portal_space || t.step_backs >= STEP_BACKS {
            return None;
        }
        let since = match t.still {
            Some((at, since)) if here.across(&at) <= PORTAL_STILL_WITHIN => since,
            _ => {
                t.still = Some((here, now));
                return None;
            }
        };
        let (id, _) = t.portal?;
        if now.saturating_sub(t.used_at?) < PORTAL_UNANSWERED
            || now.saturating_sub(since) < PORTAL_STILL
            || !w
                .field
                .as_ref()?
                .fixtures
                .iter()
                .any(|x| x.id == id && x.kind == crate::combat::FixtureKind::Portal)
        {
            return None;
        }
        let mut to = None;
        for p in route.points[..i].iter().rev() {
            match p {
                Waypoint::Walk(p) | Waypoint::Doorway(p) => {
                    let back = here.across(p);
                    if back > STEP_BACK_MOST {
                        break;
                    }
                    if back >= STEP_BACK_LEAST {
                        to = Some(*p);
                        break;
                    }
                }
                Waypoint::Portal { name: n, .. } if n == name => {}
                // The far side of a recall or another portal.
                _ => break,
            }
        }
        let to = to?;
        t.step_backs += 1;
        t.still = None;
        self.details.push(format!(
            "Travel through {name} at point {} failed. Moving back a few steps before retrying.",
            i + 1
        ));
        self.sent = Some(Sent::StepBack);
        self.say(
            format!("Moving away from {name} before trying again."),
            false,
        );
        Some(Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::Walk {
                    to,
                    within: STEP_BACK_NEAR,
                    drops: true,
                }),
                format!("stepping back from {name}"),
            )
            .with_timeout(STEP_BACK_FOR),
        ))
    }

    /// A step back ended: it is no teleport, so one is watched for from here, and the portal is
    /// used again. One that went off meanwhile stands.
    fn after_step_back(&mut self, w: &Observation, now: Duration) {
        let Some(t) = self.pts.teleport.as_mut() else {
            return;
        };
        if !std::mem::take(&mut t.stepped_back) || t.portal_space || w.portal_space {
            return;
        }
        let near = matches!((t.from, w.position),
            (Some(from), Some(here)) if here.across(&from) <= TELEPORT_MOVED);
        if near {
            t.from = w.position;
            t.used = false;
            t.used_at = None;
            t.tried_at = Some(now);
        }
    }

    /// No teleport within the time, `took`, by the portal or item `name` or a recall: the next
    /// point is far, so the route stops, or near, so it goes on.
    fn teleport_timed_out<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        name: Option<&str>,
        took: Duration,
        here: Option<Place>,
    ) -> Step<C> {
        self.pts.teleport = None;
        let what = format!("{} at point {}", name.unwrap_or("The recall"), i + 1);
        let secs = took.as_secs();
        if let Some((far, metres)) = self.next_walk_beyond(route, i, here, Self::off_track()) {
            self.stop_route(format!(
                "{what} did not take you anywhere in {secs} seconds, and the next point, {}, is {metres:.0} meters away, so the route stopped.",
                far + 1
            ));
            return Step::Done("the teleport didn't happen".into());
        }
        self.details.push(format!(
            "{what} did not take you anywhere in {secs} seconds, so the route goes on."
        ));
        self.advanced()
    }

    /// A recall's cast, from the magic stance with a caster in hand, again when the last cast
    /// was refused or answered with no teleport ([`recall_retry::due`]).
    fn cast_recall<C: From<Command>>(
        &mut self,
        i: usize,
        spell: u32,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        if let Some(step) = self.ready_to_cast(w, i, now) {
            return step;
        }
        let Some(t) = self.pts.teleport.as_mut() else {
            return Step::Working;
        };
        if !recall_retry::due(now, t.cast_at, true, t.answered_at, t.refused) {
            self.say(
                format!("Waiting for the recall at point {} to complete.", i + 1),
                false,
            );
            return Step::Working;
        }
        if let Some(cast) = t.cast_at {
            let why = match t.answered_at {
                None => format!(
                    "no answer from the server in {} seconds",
                    now.saturating_sub(cast).as_secs()
                ),
                Some(_) if t.refused => "the server refused it".to_owned(),
                Some(at) => format!(
                    "answered {} seconds ago with no teleport",
                    now.saturating_sub(at).as_secs()
                ),
            };
            self.details
                .push(format!("Recalling again at point {}: {why}.", i + 1));
        }
        if let Some(t) = self.pts.teleport.as_mut() {
            t.cast_at = Some(now);
            t.answered_at = None;
            t.refused = false;
        }
        self.sent = Some(Sent::Recall);
        self.say(format!("Recalling at point {}.", i + 1), false);
        Step::Act(
            Action::command(
                ActionKind::Cast,
                Some(AutoDomain::Nav),
                C::from(Command::Cast {
                    spell,
                    target: None,
                }),
                format!("recalling at point {}", i + 1),
            )
            .with_timeout(recall_retry::UNANSWERED_MOST),
        )
    }

    /// An item's use from peace, again when the last was refused or answered with no teleport
    /// ([`recall_retry::due`]); after [`ITEM_TRIES`] of them the point is given up.
    fn use_item<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        name: &str,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        let (Some(c), Some(t)) = (w.character.as_ref(), self.pts.teleport.as_mut()) else {
            return Step::Working;
        };
        if w.portal_space
            || t.portal_space
            || !recall_retry::due(now, t.cast_at, true, t.answered_at, t.refused)
        {
            self.say(
                format!("Waiting for travel with {name} to complete."),
                false,
            );
            return Step::Working;
        }
        if t.tries >= ITEM_TRIES {
            let took = now.saturating_sub(t.since);
            return self.teleport_timed_out(route, i, Some(name), took, w.position);
        }
        if c.stance != crate::character::Stance::Peace {
            self.sent = Some(Sent::Ready);
            return Step::Act(Action::command(
                ActionKind::Mode,
                Some(AutoDomain::Nav),
                C::from(Command::Fight(false)),
                format!("switching to peace mode to use {name}"),
            ));
        }
        if c.busy {
            self.say(format!("Waiting to use {name}."), false);
            return Step::Working;
        }
        t.cast_at = Some(now);
        t.answered_at = None;
        t.refused = false;
        t.tries += 1;
        self.sent = Some(Sent::Item);
        self.say(format!("Using {name}."), false);
        Step::Act(
            Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::UseCarried(name.to_owned())),
                format!("using {name}"),
            )
            .with_timeout(recall_retry::UNANSWERED_MOST),
        )
    }

    /// Why no recall can be cast yet, said once while the route waits.
    pub(super) fn cannot_cast_yet(&mut self, i: usize, why: &str) {
        let first = self
            .pts
            .teleport
            .as_mut()
            .is_some_and(|t| !std::mem::replace(&mut t.said_why, true));
        if first {
            self.note(format!("Point {} can't be recalled at yet: {why}.", i + 1));
        }
        self.say(
            format!("Waiting at point {} for a way to cast its recall.", i + 1),
            true,
        );
    }

    /// The portal's use, of its name in sight, else of its name anywhere, looked for again until
    /// a use goes out (`FirePortalNpcUse`). Of several, the one named exactly, then the one
    /// nearest the portal's `spot`, then the nearest ([`super::target_pick`]).
    fn use_portal<C: From<Command>>(
        &mut self,
        i: usize,
        name: &str,
        spot: Option<&Place>,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        let Some(t) = self.pts.teleport.as_mut() else {
            return Step::Working;
        };
        if std::mem::take(&mut t.too_soon) {
            t.used = false;
            t.tried_at = None;
            self.details.push(format!(
                "The server rejected {name} because the previous portal was used too recently. Retrying."
            ));
        }
        if t.used
            || t.tried_at
                .is_some_and(|at| now.saturating_sub(at) <= USE_RETRY)
        {
            self.say(format!("Waiting to go through {name}."), false);
            return Step::Working;
        }
        if w.arriving || now < self.pts.portal_from {
            self.say(
                format!(
                    "Waiting to use {name}. The server requires a short delay between portals."
                ),
                false,
            );
            return Step::Working;
        }
        t.tried_at = Some(now);
        let unnamed = name == super::UNNAMED_PORTAL;
        let seen = w.field.as_ref().and_then(|f| {
            let mut found: Vec<(&crate::combat::Fixture, super::target_pick::Candidate)> = f
                .fixtures
                .iter()
                .filter_map(|x| {
                    let exact = if unnamed {
                        (x.kind == crate::combat::FixtureKind::Portal).then_some(true)
                    } else {
                        super::target_pick::name_match(&x.name, name)
                    }?;
                    let c = super::target_pick::Candidate::new(
                        x.id,
                        exact,
                        f64::from(x.distance),
                        Some(&x.place),
                        spot,
                    );
                    Some((x, c))
                })
                .collect();
            // The same pick each time where two tie.
            found.sort_by_key(|(x, _)| x.id);
            let cs: Vec<_> = found.iter().map(|(_, c)| *c).collect();
            super::target_pick::pick(&cs).map(|k| (found[k].0.id, found[k].0.distance))
        });
        t.portal = seen;
        let command = match seen {
            Some((id, _)) => Command::Use(id),
            None if unnamed => {
                self.details.push(format!(
                    "No portal is in sight at point {}, so it is looked for again.",
                    i + 1
                ));
                return Step::Working;
            }
            None => Command::UseNamed {
                name: name.to_owned(),
                within: f32::INFINITY,
                spot: spot.copied(),
            },
        };
        self.sent = Some(Sent::Portal);
        self.say(format!("Using {name}."), false);
        Step::Act(Action::command(
            ActionKind::Use,
            Some(AutoDomain::Nav),
            C::from(command),
            format!("using {name}"),
        ))
    }

    /// The portal's use or the recall's cast answered.
    pub(super) fn teleport_answered(&mut self, sent: &Sent, answer: &Answer, now: Duration) {
        let Some(t) = self.pts.teleport.as_mut() else {
            return;
        };
        match sent {
            // A use the client did not send, or of nothing found, is looked for again; one
            // sent counts, whatever the server makes of it.
            Sent::Portal => {
                t.used = matches!(answer, Answer::Done | Answer::TimedOut);
                t.used_at = t.used.then_some(now);
                t.still = None;
            }
            Sent::StepBack => t.stepped_back = true,
            Sent::Recall | Sent::Item => match answer {
                Answer::Done => t.answered_at = Some(now),
                Answer::Failed(why) | Answer::Refused(why) => {
                    t.answered_at = Some(now);
                    t.refused = true;
                    if why.contains(Command::COOLING_DOWN) {
                        // Waited out: no try of the item's.
                        t.tries = t.tries.saturating_sub(1);
                    } else if why.contains(Command::NOT_CARRIED) {
                        t.tries = ITEM_TRIES;
                    }
                }
                Answer::TimedOut => {}
            },
            _ => {}
        }
    }

    /// A person or a vendor point reached (`BeginNpcTalk`, `BeginVendorVisit`): the route stops
    /// there and uses them before it goes on. One with no name is passed.
    pub(super) fn begin_visit(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        vendor: bool,
        name: &str,
        now: Duration,
    ) -> bool {
        if name.trim().is_empty() {
            return false;
        }
        self.pts.visit = Some(Visit {
            route: Arc::clone(route),
            idx: i,
            vendor,
            start: now,
            tried_at: None,
            used_at: None,
            opened_at: None,
        });
        let what = if vendor {
            "opening the vendor"
        } else {
            "using them"
        };
        self.details.push(format!(
            "At point {}, {}: {what} before going on.",
            i + 1,
            name.trim()
        ));
        true
    }

    /// Whether this point's person or vendor visit is under way.
    pub(super) fn visiting(&self, route: &Arc<Route>, i: usize) -> bool {
        self.pts
            .visit
            .as_ref()
            .is_some_and(|v| same(&v.route, route) && v.idx == i)
    }

    /// A person or vendor point's visit (`HandleNpcTalk`, `HandleVendorVisit`): stand still a
    /// moment, use them by name until a use goes out, and say so when none is found in the time.
    /// A person has answered after a few seconds with the client no longer busy; a vendor once
    /// its shop has stood open a moment. A shop that never opens is said.
    pub(super) fn visit<C: From<Command>>(
        &mut self,
        i: usize,
        name: &str,
        spot: Option<Place>,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        let Some(v) = self.pts.visit.clone() else {
            return Step::Working;
        };
        let name = name.trim();
        let (who, what) = if v.vendor {
            ("vendor", "vendor")
        } else {
            ("person", "NPC")
        };
        let Some(used) = v.used_at else {
            if now.saturating_sub(v.start) < SETTLE {
                self.say(format!("Standing still at point {}.", i + 1), false);
                return Step::Working;
            }
            if now.saturating_sub(v.start) > FIND_TIMEOUT {
                self.note(format!(
                    "The {what} {name} at point {} wasn't found in {} seconds, so the route goes on without them.",
                    i + 1,
                    FIND_TIMEOUT.as_secs()
                ));
                return self.end_visit();
            }
            if v.tried_at
                .is_some_and(|at| now.saturating_sub(at) < USE_RETRY)
            {
                return Step::Working;
            }
            if let Some(v) = self.pts.visit.as_mut() {
                v.tried_at = Some(now);
            }
            self.sent = Some(Sent::Visit);
            let doing = if v.vendor {
                format!("Opening {name}'s shop.")
            } else {
                format!("Talking to {name}.")
            };
            self.say(doing, false);
            return Step::Act(Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::UseNamed {
                    name: name.to_owned(),
                    within: f32::INFINITY,
                    spot,
                }),
                format!("using the {who} {name}"),
            ));
        };
        let since = now.saturating_sub(used);
        if v.vendor {
            if let Some(opened) = v.opened_at {
                self.say(format!("At {name}'s shop."), false);
                if now.saturating_sub(opened) >= VENDOR_AFTER_OPEN {
                    self.details.push(format!(
                        "Done at {name}'s shop, open {} seconds, so the route goes on.",
                        now.saturating_sub(opened).as_secs()
                    ));
                    return self.end_visit();
                }
                return Step::Working;
            }
            if since >= VENDOR_OPEN_MOST {
                self.note(format!(
                    "The vendor {name} at point {} didn't open their shop in {} seconds, so the route goes on without them.",
                    i + 1,
                    VENDOR_OPEN_MOST.as_secs()
                ));
                return self.end_visit();
            }
            self.say(format!("Waiting for {name}'s shop to open."), false);
            return Step::Working;
        }
        let busy = w.character.as_ref().is_some_and(|c| c.busy);
        if (since >= NPC_TALK_LEAST && !busy) || since >= NPC_TALK_MOST {
            let still = if busy {
                " (the client still reads busy)"
            } else {
                ""
            };
            self.details.push(format!(
                "Talked to {name} {} seconds ago{still}, so the route goes on.",
                since.as_secs()
            ));
            return self.end_visit();
        }
        self.say(format!("Talking to {name}."), false);
        Step::Working
    }

    /// The person's or vendor's use answered: one sent counts; one the client did not send, or
    /// of nobody found, is tried again.
    pub(super) fn visit_answered(&mut self, answer: &Answer, now: Duration) {
        if let Some(v) = self.pts.visit.as_mut() {
            if matches!(answer, Answer::Done | Answer::TimedOut) {
                v.used_at = Some(now);
            }
        }
    }

    fn end_visit<C>(&mut self) -> Step<C> {
        self.pts.visit = None;
        self.advanced()
    }

    /// On to the next point, or the route's end.
    pub(super) fn advanced<C>(&mut self) -> Step<C> {
        if self.advance() {
            Step::Working
        } else {
            Step::Done("came to the route's end".into())
        }
    }

    /// Whether route point `i`, at `target`, is in another area than the character, and what to
    /// do about it (`AreaMismatchHold`): `None` when it is not, and the route walks to it. Held,
    /// it is looked at again every few seconds and goes on by itself once it matches. At the
    /// last point before the change it walks on through a few metres for a walk-in portal;
    /// elsewhere it carries on from the first point ahead that is here, else waits and says what
    /// to do.
    pub(super) fn area_hold<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        target: &Place,
        w: &Observation,
        now: Duration,
    ) -> Option<Step<C>> {
        let Some(here) = w.position else {
            return self.pts.area.held.then_some(Step::Working);
        };
        let (block, indoors) = (here.cell >> 16, here.indoors());
        // On the land, nothing is walked to before the client has read whose ground it is: a walk
        // once begun goes on to its end.
        if !indoors && self.pts.blocks_asked && self.pts.unread(target) {
            let since = *self.pts.area.unread_since.get_or_insert(now);
            if now.saturating_sub(since) < AREA_READ {
                self.say("Looking up where the route's next point is.", false);
                return Some(Step::Working);
            }
        } else {
            self.pts.area.unread_since = None;
        }
        let a = &self.pts.area;
        let changed = !a.route.as_ref().is_some_and(|r| same(r, route))
            || a.idx != i
            || a.block != block
            || a.indoors != indoors;
        if changed || a.recheck_at.is_some_and(|t| now >= t) {
            let was = a.held;
            let result = self.pts.check(here.cell, target);
            let a = &mut self.pts.area;
            a.route = Some(Arc::clone(route));
            a.idx = i;
            a.block = block;
            a.indoors = indoors;
            a.recheck_at = None;
            if result == AreaCheck::Unknown {
                a.recheck_at = Some(now + AREA_UNKNOWN_RECHECK);
                // Read again at the recheck: the data may answer by then.
                for b in [landblock(here.cell), landblock(target.cell)] {
                    if self.pts.blocks.get(&b).is_some_and(Option::is_none) {
                        self.pts.blocks.remove(&b);
                    }
                }
            }
            let a = &mut self.pts.area;
            a.held = matches!(result, AreaCheck::Mismatch { .. });
            if let AreaCheck::Mismatch {
                route: r,
                player: p,
            } = result
            {
                a.recheck_at = Some(now + AREA_RECHECK);
                if !was {
                    a.since = now;
                }
                a.message = format!(
                    "Point {} of {} is in a different area ({r}) and you are {p}, so the route waits.",
                    i + 1,
                    route.name
                );
                a.route_area = r;
                a.player_area = p;
            } else if was {
                a.said.clear();
                self.pts.offers_patrol = false;
                self.note(format!(
                    "Point {} of {} is in your area again, so the route goes on.",
                    i + 1,
                    route.name
                ));
            }
        }
        if !self.pts.area.held {
            return None;
        }
        if let Some(prev) = self.at_area_boundary(route, i, &here) {
            // The route's own way into the other area: walk on through, then wait.
            if now.saturating_sub(self.pts.area.since) < AREA_GRACE {
                return Some(self.area_grace_walk(route, i, prev, &here));
            }
        } else if self.carry_on_here(route, i, &here) {
            return Some(Step::Working);
        } else if self.pts.area.none_here {
            let a = &mut self.pts.area;
            let what = if indoors {
                "load a route for this dungeon, or press Patrol to patrol it"
            } else {
                "load a route for here"
            };
            a.message = format!(
                "{} is a route for a different area ({}) and nothing ahead on it is where you are ({}). The route waits: {what}.",
                route.name,
                a.route_area,
                place_name(&a.player_area)
            );
            self.pts.offers_patrol = indoors;
        }
        if self.pts.area.message != self.pts.area.said {
            let line = self.pts.area.message.clone();
            self.pts.area.said = line.clone();
            self.note(line);
        }
        let doing = if self.pts.area.none_here {
            format!(
                "{} is a route for {}: load a route for here{}.",
                route.name,
                self.pts.area.route_area,
                if indoors { " or press Patrol" } else { "" }
            )
        } else {
            "The route's next point is in a different area, so it waits.".to_owned()
        };
        self.say(doing, true);
        Some(Step::Working)
    }

    /// The walk point just before `i` when the character stands within [`AREA_GRACE_NEAR`] of
    /// it: the route's own way into the other area (`AtAreaBoundary`).
    fn at_area_boundary(&self, route: &Route, i: usize, here: &Place) -> Option<usize> {
        let prev = self.previous(route, i)?;
        let p = walk_target(&route.points[prev])?;
        (here.across(p) <= AREA_GRACE_NEAR).then_some(prev)
    }

    /// Walk on through the last point before the area change, [`AREA_GRACE_OVER`] past it the
    /// way the route came in, so a walk-in portal there can fire (`AreaGraceWalk`).
    fn area_grace_walk<C: From<Command>>(
        &mut self,
        route: &Arc<Route>,
        i: usize,
        prev: usize,
        here: &Place,
    ) -> Step<C> {
        let Some(&p) = walk_target(&route.points[prev]) else {
            return Step::Working;
        };
        let mut to = p;
        if let Some(q) = self
            .previous(route, prev)
            .filter(|&pp| pp != i)
            .and_then(|pp| walk_target(&route.points[pp]))
        {
            let len = p.across(q);
            if len > 0.5 {
                let (px, py, _) = p.global();
                let (qx, qy, _) = q.global();
                let k = AREA_GRACE_OVER / len;
                to = p.offset((px - qx) * k, (py - qy) * k);
            }
        }
        self.say(
            "The next point is in another area, so walking on through the last one.",
            false,
        );
        let metres = here.across(&to);
        if metres < 1.0 {
            return Step::Working;
        }
        self.sent = Some(Sent::Grace);
        self.walk_goal = None;
        walk(to, 0.5, metres, "walking on through the last point")
    }

    /// The route looked along from `i` in walking order for the first point of any kind in the
    /// character's area: found, the route carries on from it, said once (`TryCarryOnHere`). A
    /// look that finds none is not made again until the route or the character's area changes.
    fn carry_on_here(&mut self, route: &Arc<Route>, i: usize, here: &Place) -> bool {
        let (block, indoors) = (here.cell >> 16, here.indoors());
        let a = &self.pts.area;
        if a.none_here
            && a.scan
                .as_ref()
                .is_some_and(|(r, b, x)| same(r, route) && *b == block && *x == indoors)
        {
            return false;
        }
        self.pts.area.scan = Some((Arc::clone(route), block, indoors));
        self.pts.area.none_here = false;
        // Only a clear match counts: the data answered for the point walked to, so an unknown
        // here is a point off the map.
        let found = walk_order_after(route, i, self.backward)
            .into_iter()
            .find(|&(k, _)| {
                route.points[k]
                    .place()
                    .is_some_and(|p| self.pts.check(here.cell, p) == AreaCheck::Match)
            });
        let Some((k, backward)) = found else {
            self.pts.area.none_here = true;
            return false;
        };
        self.note(format!(
            "Point {} of {} is in another area ({}); point {} is here ({}), so the route carries on from it.",
            i + 1,
            route.name,
            self.pts.area.route_area,
            k + 1,
            place_name(&self.pts.area.player_area)
        ));
        self.next = Some(k);
        if route.kind == RouteKind::Linear {
            self.backward = backward;
        }
        self.pts.area.held = false;
        self.pts.area.said.clear();
        self.pts.offers_patrol = false;
        self.fails = 0;
        self.door = None;
        self.at_jump = false;
        true
    }
}

/// Whether a recall or a portal fired before a hold took the character away meanwhile: moved
/// over [`HELD_TELEPORT_MOVED`], or into or out of a dungeon; for a portal, also the portal out
/// of reach (`FiredTeleportHappened`). When unsure, no.
fn fired_went_off(f: &Fired, route: &Arc<Route>, i: usize, w: &Observation) -> Option<f32> {
    if !same(&f.route, route) || f.idx != i {
        return None;
    }
    let here = w.position?;
    let moved = here.across(&f.from);
    let indoor = |cell: u32| cell & 0xFFFF >= 0x0100;
    let hop =
        f.cell != 0 && here.cell >> 16 != f.cell >> 16 && (indoor(here.cell) || indoor(f.cell));
    if moved <= HELD_TELEPORT_MOVED && !hop {
        return None;
    }
    if matches!(route.points[i], Waypoint::Portal { .. }) {
        let (id, used_from) = f.portal?;
        let near = w
            .field
            .as_ref()
            .and_then(|fl| fl.fixtures.iter().find(|x| x.id == id))
            .map(|x| x.distance);
        let out_of_reach =
            near.is_none_or(|d| used_from.is_finite() && d > used_from + STILL_WALKING_EXTRA);
        if !out_of_reach {
            return None;
        }
    }
    Some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// RecallRetryTests: an unanswered cast waits up to 15 s; a refusal goes again in 1 s; a
    /// clean answer waits 5 s for the teleport.
    #[test]
    fn a_recall_is_cast_again_as_rynthai_retries_it() {
        use recall_retry::due;
        assert!(due(ms(1000), None, true, None, false), "no cast yet: cast");
        // The report: cast at 17.9 s, answered at 22.9 s, teleport at 23.8 s.
        let cast = Some(ms(17_934));
        assert!(
            !due(ms(21_946), cast, true, None, false),
            "4 s in, unanswered"
        );
        assert!(
            !due(ms(17_934 + 15_000), cast, true, None, false),
            "15 s: the limit"
        );
        assert!(
            due(ms(17_934 + 15_001), cast, true, None, false),
            "past 15 s: again"
        );
        let clean = Some(ms(22_925));
        assert!(
            !due(ms(23_800), cast, true, clean, false),
            "teleport due: wait"
        );
        assert!(
            !due(ms(27_925), cast, true, clean, false),
            "5 s after: waiting"
        );
        assert!(due(ms(27_926), cast, true, clean, false), "past 5 s: again");
        let refused = Some(ms(18_500));
        assert!(
            !due(ms(19_000), cast, true, refused, true),
            "refused 0.5 s ago"
        );
        assert!(
            due(ms(19_501), cast, true, refused, true),
            "refused 1 s ago"
        );
        assert!(
            !due(ms(21_934), cast, false, None, false),
            "no answers: the 4 s timer"
        );
        assert!(due(ms(21_935), cast, false, None, false), "past 4 s");
    }

    fn at(block: u16, x: f32, y: f32) -> Place {
        Place {
            cell: (u32::from(block) << 16) | 0x0021,
            x,
            y,
            z: 0.0,
        }
    }

    /// RynthAi's `ClassifyArea` test, with places for its coordinates: landblock 0x01D9 and
    /// 0x01DA are dungeons, and 0x01D9's cells reach two places, one over its edge.
    #[test]
    fn a_point_is_in_the_characters_area_as_rynthai_classifies_it() {
        const DUNGEON: u16 = 0x01D9;
        let cell_a = at(DUNGEON, 100.0, 100.0);
        let cell_b = at(0x01DA, 10.0, 100.0);
        let dungeon = |b: u16| Some(b == DUNGEON || b == 0x01DA);
        let near = |b: u16, p: &Place| {
            Some(b == DUNGEON && (p.across(&cell_a) < 1.0 || p.across(&cell_b) < 1.0))
        };
        let classify = |cell: u32, p: &Place| classify_area(cell, p, dungeon, near);
        let (in_dungeon, outside, in_building) = (0x01D9_0105, 0xA9B4_001C, 0xA9B4_0105);
        assert_eq!(
            classify(in_dungeon, &cell_a),
            AreaCheck::Match,
            "same landblock"
        );
        assert_eq!(
            classify(in_dungeon, &cell_b),
            AreaCheck::Match,
            "in the next landblock but near one of this dungeon's cells"
        );
        assert_eq!(
            classify(in_dungeon, &at(0x01DA, 60.0, 60.0)),
            AreaCheck::Mismatch {
                route: "dungeon 0x01DA".into(),
                player: "in dungeon 0x01D9".into()
            }
        );
        assert_eq!(
            classify(in_dungeon, &at(0xA9B4, 84.0, 84.0)),
            AreaCheck::Mismatch {
                route: "the landscape".into(),
                player: "in dungeon 0x01D9".into()
            }
        );
        assert_eq!(
            classify(outside, &cell_a),
            AreaCheck::Mismatch {
                route: "dungeon 0x01D9".into(),
                player: "on the landscape".into()
            }
        );
        assert_eq!(
            classify(outside, &at(DUNGEON, 10.0, 10.0)),
            AreaCheck::Match,
            "in a dungeon landblock but near none of its cells"
        );
        assert_eq!(classify(outside, &at(0xA9B4, 90.0, 90.0)), AreaCheck::Match);
        assert_eq!(
            classify(in_building, &at(0xA9B4, 90.0, 90.0)),
            AreaCheck::Match
        );
        assert_eq!(
            classify(in_building, &cell_a),
            AreaCheck::Match,
            "in a cell of a landblock with land: never provably elsewhere"
        );
        assert_eq!(
            classify(outside, &at(0x2050, 90.0, 90.0)),
            AreaCheck::Match,
            "a landscape point across the world"
        );
        assert_eq!(
            classify_area(outside, &cell_a, |_| None, |_, _| None),
            AreaCheck::Unknown,
            "the data can't answer"
        );
    }

    #[test]
    fn a_name_is_used_when_it_is_the_points_or_holds_it() {
        assert!(name_matches("Portal to Town Network", "town network"));
        assert!(name_matches("Shopkeeper", "SHOPKEEPER"));
        assert!(!name_matches("Portal to Town Network", "Holtburg"));
        assert!(!name_matches("Anything", "  "));
    }
}
