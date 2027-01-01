//! RynthAi's Camp in the client, ported from its `RynthAiPlugin.Camp.cs`: the character takes a
//! free spot of the dungeon, walks there once and holds it, fighting and looting only near it. The
//! spots and the choice are [`pyreal_navigation::dungeon::camp`]'s, Camp from one look to the next
//! is [`pyreal_navigation::dungeon::camp_run`]'s. Here are the words, the spots' file, what is
//! learnt of where monsters appear, the walks asked of the travel and the route held. Camp is off
//! at every login. Places are world metres.

use crate::trace::cat_log;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use pyreal_automation::{Place, Route, RouteKind, Waypoint};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::known_servers::is_fighting_mule;
use pyreal_navigation::dungeon::camp::{players_near, CampAnswer, CampAsk, SpotKey, StandMemo};
use pyreal_navigation::dungeon::camp_run::REPATH;
use pyreal_navigation::dungeon::explore_run::{shut_door_why, DoorSighting};
use pyreal_navigation::dungeon::explore_travel::DoorCandidate;
use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::hunt_travel::HuntWalk;
use pyreal_navigation::dungeon::{
    CampInput, CampOrder, CampPoint, CampRun, CampSpot, CampSpotData, CampSpotKind, CampState,
    PatrolAsk, PatrolOutcome, RouteAnswer, RouteAsk,
};
use pyreal_plugin_api::{BotFeature, LogCat};

use super::dun_patrol::{
    patrol_replacement_name, Do, DunPatrol, Facts, PATROL_DOORS_LOOK_MS, PATROL_FOLLOW_DEATH_MS,
};
use super::hunt::{CampSettings, CAMP_EMPTY};

/// What Camp's routes are called.
pub const ROUTE_NAME: &str = "Camp";

/// What `/ra camp` answers.
pub const USAGE: &str = "/ra camp [start|stop|status|panel], /ra camp mark [name], /ra camp forget [spot], or /ra camp radius <meters>.";

/// Camp looks this often (`CampTickMs`), learns where monsters appear this often (`CampLearnMs`),
/// builds its spots again no sooner than this (`CampRebuildMs`) and keeps what it learnt this long
/// after (`CampSaveDelayMs`), milliseconds.
const TICK_MS: i64 = 250;
const LEARN_MS: i64 = 1000;
const REBUILD_MS: i64 = 3000;
const SAVE_DELAY_MS: i64 = 10_000;
/// A start waits this long for the dungeon's map.
const MAP_WAIT_MS: i64 = 20_000;
/// Without the map the spots are asked for again this often.
const MAP_AGAIN_MS: i64 = 1000;
/// The travel's answer is waited for no longer than this.
const ANSWER_MS: i64 = 30_000;
/// `/ra camp forget` alone takes a spot this near, metres.
const FORGET_NEAR: f64 = 20.0;
/// Monsters known by sight, before they are all forgotten.
const SEEN_KEPT: usize = 20_000;
/// The folder in a server's folder the spots are kept in, a file for each dungeon.
const FOLDER: &str = "CampSpots";

/// `/ra camp` with what follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampWord {
    Toggle,
    Start,
    Stop,
    Status,
    Mark(String),
    /// By its id or its key; empty for the nearest.
    Forget(String),
    /// The window opened or closed.
    Window,
    /// Empty Radius, read with none.
    Radius(Option<String>),
}

impl CampWord {
    /// The words after `/ra camp` (`HandleCampCommand`).
    ///
    /// # Errors
    /// The usage line.
    pub fn read(args: &[String]) -> Result<Self, String> {
        let rest = args.get(1..).unwrap_or_default().join(" ");
        let first = args.first().map(|a| a.to_ascii_lowercase());
        Ok(match first.as_deref().unwrap_or_default() {
            "" => Self::Toggle,
            "on" | "start" => Self::Start,
            "off" | "stop" => Self::Stop,
            "status" => Self::Status,
            "mark" => Self::Mark(rest.trim().to_owned()),
            "forget" => Self::Forget(rest.trim().to_owned()),
            "panel" | "window" | "settings" => Self::Window,
            "radius" => Self::Radius(Some(rest).filter(|r| !r.trim().is_empty())),
            other => return Err(format!("Unknown /ra camp option {other}. {USAGE}")),
        })
    }
}

/// Whether the words only read, or open the window.
#[must_use]
pub fn only_reads(args: &[String]) -> bool {
    matches!(
        CampWord::read(args),
        Ok(CampWord::Status | CampWord::Window | CampWord::Radius(None)) | Err(_)
    )
}

/// Whether the words start Camp, as alone they do.
#[must_use]
pub fn starts(args: &[String]) -> bool {
    matches!(CampWord::read(args), Ok(CampWord::Toggle | CampWord::Start))
}

/// A spot as the Camp window lists it (`CampSpotRow`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampRow {
    pub id: String,
    pub label: String,
    pub marked: bool,
    /// Other players within Empty Radius of it.
    pub players: usize,
    /// Metres from the character.
    pub distance: f64,
    /// Camp holds it, or walks to it.
    pub chosen: bool,
    pub unreachable: bool,
    /// How its stand point was found.
    pub note: String,
}

/// What the Camp window shows (`CampView`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampView {
    pub in_dungeon: bool,
    pub landblock: u16,
    pub active: bool,
    /// It stands on its spot or steps back to it.
    pub holding: bool,
    pub status: String,
    pub detail: String,
    pub rows: Vec<CampRow>,
    pub spawn_points: usize,
    pub sightings: u32,
    /// Where the spots are kept.
    pub path: String,
    /// The stand points were looked for on the dungeon's map.
    pub map: bool,
}

/// This frame's facts beyond the patrol's.
#[derive(Debug, Clone, Default)]
pub struct CampFacts {
    /// The other players in view in this dungeon, fellows left out when they don't count.
    pub players: Vec<CampPoint>,
    /// The monsters in view: each one's id, cell and place.
    pub monsters: Vec<(u32, u32, CampPoint)>,
    /// Something ahead of the route walk has the character.
    pub busy: bool,
    /// The player moves the character, or did a moment ago.
    pub by_hand: bool,
    /// The route walked is at its end.
    pub finished: bool,
    /// Automation is paused.
    pub paused: bool,
    /// Auto-Combat is on.
    pub combat: bool,
    pub settings: CampSettings,
    /// How near a route's point is reached, metres.
    pub arrive: f64,
    /// The server's folder and its name, none without a settings folder.
    pub folder: Option<PathBuf>,
    pub world: String,
}

/// What the travel was asked.
#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    /// The spots built from the data at this version.
    Spots(u32),
    /// The target in sight, for [`CampInput::in_sight`].
    Sight,
    /// The target in sight, so near that the held route walks there.
    Near(SpotKey),
    Walk(SpotKey),
}

#[derive(Debug, Clone, Copy)]
struct Sent {
    id: u64,
    what: What,
    at: i64,
}

/// How things were before Camp started a run that was not on, to put back when Camp is stopped by
/// hand (`_campStartedMacro`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    paused: bool,
    combat: bool,
}

/// Camp and the spots of the dungeon the character is in.
#[derive(Debug, Default)]
pub struct Camp {
    run: CampRun,
    data: Option<CampSpotData>,
    landblock: u16,
    path: Option<PathBuf>,
    world: String,
    /// The version kept in the file, and when a newer one is kept.
    saved: u32,
    save_at: Option<i64>,
    spots: Vec<CampSpot>,
    stands: StandMemo,
    /// The version `spots` was built from, and whether on the dungeon's map.
    built: Option<(u32, bool)>,
    build_at: i64,
    seen: BTreeSet<u32>,
    learn_at: i64,
    tick_at: i64,
    sent: Option<Sent>,
    sight: Option<bool>,
    route: Option<Arc<Route>>,
    /// `route` is the one point held.
    holds: bool,
    /// The run and the route walk were seen on since Camp started.
    begun: bool,
    /// The walk was given up on, or a door on it was.
    stuck: bool,
    /// The walk is laid again from where the character is.
    again: bool,
    /// The words not done yet, and since when the first waits.
    words: Vec<CampWord>,
    words_at: Option<i64>,
    before: Option<Before>,
    /// The dungeon Camp starts again in after a death (`_campAfterDeathLb`).
    after_death: Option<u16>,
    /// The doors the opener gave up on, with why, and those the last refused walk was shut by.
    refused: BTreeMap<u32, String>,
    shut: BTreeSet<u32>,
    doors_at: i64,
    last_death: Option<i64>,
    deaths: Option<u32>,
    /// The Camp window is open, so where monsters appear is learnt with Camp off too.
    pub window: bool,
    view: Arc<CampView>,
}

fn block_of(cell: u32) -> u16 {
    u16::try_from(cell >> 16).unwrap_or(0)
}

fn point_of(p: &Place) -> CampPoint {
    CampPoint::from_local(p.cell, f64::from(p.x), f64::from(p.y), f64::from(p.z))
}

/// Where `s` has the character stand, in its cell or else some cell of its dungeon.
fn place_of_spot(s: &CampSpot, block: u16) -> Place {
    let cell = if s.cell == 0 {
        (u32::from(block) << 16) | 0x0100
    } else {
        s.cell
    };
    let (x, y, z) = s.stand.local(cell);
    // LINT-OK: places in a landblock's own space.
    #[allow(clippy::cast_possible_truncation)]
    Place {
        cell,
        x: x as f32,
        y: y as f32,
        z: z as f32,
    }
}

const fn s(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

impl Camp {
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.run.active()
    }

    /// On, or about to be: the Camp key's light.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.is_active() || self.words.contains(&CampWord::Start)
    }

    /// Camp waits for the way back after a death.
    #[must_use]
    pub const fn waits(&self) -> bool {
        self.after_death.is_some()
    }

    /// Whether `route` is Camp's own.
    #[must_use]
    pub fn walks(&self, route: Option<&Arc<Route>>) -> bool {
        matches!((&self.route, route), (Some(a), Some(b)) if self.is_active() && Arc::ptr_eq(a, b))
    }

    /// Whether the travel's answer `id` is Camp's.
    #[must_use]
    pub fn owns(&self, id: u64) -> bool {
        self.sent.is_some_and(|s| s.id == id)
    }

    /// The travel took the ask just made under `id`.
    pub fn asked_as(&mut self, id: u64) {
        if let Some(s) = &mut self.sent {
            s.id = id;
        }
    }

    #[must_use]
    pub fn view(&self) -> Arc<CampView> {
        Arc::clone(&self.view)
    }

    /// Where the character holds, for the fights and the looting kept near it (`CampHeldSpot`).
    #[must_use]
    pub fn held(&self) -> Option<Place> {
        self.run.held().map(|s| place_of_spot(s, self.landblock))
    }

    /// A word for the next look.
    pub fn word(&mut self, w: CampWord) {
        let w = match w {
            CampWord::Toggle if self.is_on() || self.waits() => CampWord::Stop,
            CampWord::Toggle => CampWord::Start,
            w => w,
        };
        if matches!(w, CampWord::Start | CampWord::Stop) {
            self.words.retain(|x| *x != CampWord::Start);
        }
        if self.words.len() < 8 {
            self.words.push(w);
        }
        self.tick_at = 0;
    }

    /// A door the opener gave up on (`why`): the walk goes round it.
    pub fn note_door_refused(&mut self, id: u32, why: &str) {
        if self.is_active() && self.refused.insert(id, why.to_owned()).is_none() {
            self.again |= self.run.state() == CampState::Walking;
        }
    }

    /// Whether a frame's facts are worth gathering now.
    #[must_use]
    pub fn due(&self, now: i64) -> bool {
        // The clock starts over with a new session.
        now >= self.tick_at || self.tick_at > now + SAVE_DELAY_MS
    }

    fn wanted(&self) -> bool {
        self.is_active() || self.window || self.waits() || !self.words.is_empty()
    }

    /// Ends Camp from outside its look: `why` in chat, with `clear` its route taken off.
    pub fn end(&mut self, why: &str, clear: bool) -> Vec<Do> {
        let mut out = Vec::new();
        self.words.retain(|w| *w != CampWord::Start);
        self.after_death = None;
        self.stop(why, clear, &mut out);
        out
    }

    /// Hunting a route went off: that ends Camp, unless Camp is still turning it on.
    pub fn route_off(&mut self) -> Vec<Do> {
        if self.begun {
            self.end("Hunting a route was turned off", true)
        } else {
            Vec::new()
        }
    }

    fn stop(&mut self, why: &str, clear: bool, out: &mut Vec<Do>) {
        if !self.is_active() {
            return;
        }
        self.run.stop(why);
        if let Some(r) = self.route.take().filter(|_| clear) {
            out.push(Do::Clear(r));
        }
        self.holds = false;
        self.before = None;
        self.sent = self.sent.filter(|s| matches!(s.what, What::Spots(_)));
        self.save();
        self.publish(None, &CampFacts::default());
        out.push(Do::Say(format!("Camp ended: {why}.")));
    }

    /// Camp stopped by its key, its window or `/ra camp stop`: a run Camp started stops with it.
    fn stop_by_hand(&mut self, out: &mut Vec<Do>) {
        self.after_death = None;
        if !self.is_active() {
            out.push(Do::Say("Camp is off.".to_owned()));
            return;
        }
        let before = self.before;
        let mut dos = Vec::new();
        self.stop("stopped", true, &mut dos);
        dos.retain(|d| !matches!(d, Do::Say(_)));
        out.append(&mut dos);
        let said = match before {
            Some(b) if b.paused => {
                out.push(Do::Pause);
                "Camp stopped. Automation is paused again."
            }
            Some(b) if !b.combat => {
                out.push(Do::Switch(BotFeature::Combat, false));
                "Camp stopped. Auto-Combat is off again."
            }
            _ => "Camp stopped.",
        };
        out.push(Do::Say(said.to_owned()));
    }

    // ── The spots' file ────────────────────────────────────────────────────────────────────

    /// The spots of dungeon `lb`, read when the character comes into it (`EnsureCampData`).
    fn open(&mut self, lb: u16, x: &CampFacts) {
        if self.data.is_some() && lb == self.landblock && x.world == self.world {
            return;
        }
        self.save();
        self.path = x
            .folder
            .as_ref()
            .map(|d| d.join(FOLDER).join(format!("{lb:04X}.txt")));
        self.world.clone_from(&x.world);
        self.landblock = lb;
        let data = self
            .path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| CampSpotData::read(&t))
            .unwrap_or_default();
        self.saved = data.version();
        self.data = Some(data);
        self.close_spots();
    }

    fn close_spots(&mut self) {
        self.save_at = None;
        self.spots.clear();
        self.stands.clear();
        self.built = None;
        self.build_at = 0;
        self.seen.clear();
        self.sent = None;
        self.shut.clear();
        self.refused.clear();
    }

    /// The spots kept, when they changed (`SaveCampNow`).
    fn save(&mut self) {
        self.save_at = None;
        let (Some(d), Some(p)) = (&self.data, &self.path) else {
            return;
        };
        if d.version() == self.saved {
            return;
        }
        self.saved = d.version();
        let text = d.write(&self.world, self.landblock);
        if let Err(e) = super::files::layout::write_file(p, text.as_bytes()) {
            cat_log!(
                warn,
                "automation",
                LogCat::Navigation,
                "The camp spots could not be kept: {e}"
            );
        }
    }

    /// Each monster's first sighting in the dungeon is one of where monsters appear
    /// (`LearnCampSpawns`).
    fn learn(&mut self, now: i64, monsters: &[(u32, u32, CampPoint)]) {
        let Some(d) = &mut self.data else { return };
        if self.seen.len() > SEEN_KEPT {
            self.seen.clear();
        }
        let before = d.version();
        for (id, cell, at) in monsters {
            if self.seen.insert(*id) && block_of(*cell) == self.landblock && cell & 0xFFFF >= 0x0100
            {
                d.add_sighting(*at, *cell);
            }
        }
        if d.version() != before && self.save_at.is_none() {
            self.save_at = Some(now + SAVE_DELAY_MS);
        }
    }

    // ── The travel ─────────────────────────────────────────────────────────────────────────

    fn ask(&mut self, what: What, camp: CampAsk, mut ask: PatrolAsk, now: i64, out: &mut Vec<Do>) {
        ask.route = Some(RouteAsk::Camp(Box::new(camp)));
        self.sent = Some(Sent {
            id: 0,
            what,
            at: now,
        });
        out.push(Do::Ask(Box::new(ask)));
    }

    /// The spots asked for again when they changed, at most once in [`REBUILD_MS`]
    /// (`RebuildCampSpots`), or while the map is not there.
    fn build(&mut self, here: &Place, now: i64, out: &mut Vec<Do>) {
        let Some(d) = &self.data else { return };
        let version = d.version();
        let stale = self.built != Some((version, true));
        if self.sent.is_some() || !stale || now < self.build_at {
            return;
        }
        let camp = CampAsk::Spots {
            data: Box::new(d.clone()),
            stands: self.stands.clone(),
        };
        self.build_at = now + REBUILD_MS;
        self.ask(What::Spots(version), camp, ask_from(here), now, out);
    }

    /// The travel answered `id`.
    pub fn answered(&mut self, id: u64, outcome: &PatrolOutcome) -> Vec<Do> {
        let mut out: Vec<Do> = outcome.log.iter().cloned().map(Do::Log).collect();
        let Some(sent) = self.sent.take_if(|s| s.id == id) else {
            return out;
        };
        self.tick_at = 0;
        let Some(RouteAnswer::Camp(a)) = outcome.route.as_deref() else {
            if let What::Walk(_) = sent.what {
                let why = "the dungeon's map isn't loaded yet";
                self.run.mark_unreachable(why, false);
            }
            return out;
        };
        let target = self.run.target().map(CampSpot::key);
        match (sent.what, &**a) {
            (What::Spots(version), CampAnswer::Spots { spots, stands, map }) => {
                self.spots.clone_from(spots);
                self.stands.clone_from(stands);
                self.built = Some((version, *map));
                if !map {
                    self.build_at = sent.at + MAP_AGAIN_MS;
                }
            }
            (What::Sight, CampAnswer::Look(clear)) => self.sight = Some(*clear),
            (What::Near(key), CampAnswer::Look(clear)) if target == Some(key) => {
                if *clear {
                    self.hold(&mut out);
                } else {
                    self.again = true;
                    self.sight = Some(false);
                }
            }
            (What::Walk(key), CampAnswer::Walk(walk)) if target == Some(key) => match walk {
                Ok(w) => self.walk(w, &mut out),
                Err(no) => {
                    out.push(Do::Log(format!("Camp: no walk to the spot ({}).", no.why)));
                    self.run.mark_unreachable(&no.why, no.behind_door);
                }
            },
            _ => {}
        }
        out
    }

    // ── The routes ─────────────────────────────────────────────────────────────────────────

    fn install(&mut self, kind: RouteKind, points: Vec<Waypoint>, holds: bool, out: &mut Vec<Do>) {
        let route = Arc::new(Route {
            name: ROUTE_NAME.to_owned(),
            kind,
            points,
        });
        self.route = Some(Arc::clone(&route));
        self.holds = holds;
        self.stuck = false;
        self.again = false;
        self.sight = None;
        out.push(Do::Install { route, start: 0 });
    }

    /// The one point of the spot, held as a route of one point is (`InstallCampHold`).
    fn hold(&mut self, out: &mut Vec<Do>) {
        let Some(t) = self.run.target() else { return };
        let at = place_of_spot(t, self.landblock);
        let same = self.holds
            && self
                .route
                .as_ref()
                .is_some_and(|r| r.points == [Waypoint::Walk(at)]);
        if !same {
            self.install(RouteKind::Linear, vec![Waypoint::Walk(at)], true, out);
        }
    }

    /// Nothing to walk, and no other route walked meanwhile (`ClearCampRoute`).
    fn stand(&mut self, out: &mut Vec<Do>) {
        if self.route.as_ref().is_none_or(|r| !r.points.is_empty()) {
            self.install(RouteKind::Once, Vec::new(), false, out);
        }
    }

    /// The walk the travel laid, its last point where the character stands on the spot.
    fn walk(&mut self, w: &HuntWalk, out: &mut Vec<Do>) {
        let Some(t) = self.run.target() else { return };
        let end = place_of_spot(t, self.landblock);
        // LINT-OK: places in a landblock's own space.
        #[allow(clippy::cast_possible_truncation)]
        let mut points: Vec<Waypoint> = w
            .route
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let cell = w.cells.get(i).copied().filter(|&c| c != 0);
                let at = Place {
                    cell: cell.unwrap_or(end.cell),
                    x: p.x as f32,
                    y: p.y as f32,
                    z: p.z as f32,
                };
                if p.doorway {
                    Waypoint::Doorway(at)
                } else {
                    Waypoint::Walk(at)
                }
            })
            .collect();
        let there = |p: &Waypoint| matches!(p, Waypoint::Walk(p) | Waypoint::Doorway(p) if p.distance(&end) < 0.05);
        if !points.last().is_some_and(there) {
            points.push(Waypoint::Walk(end));
        }
        self.install(RouteKind::Once, points, false, out);
    }

    /// The way to the target: near, whether it is in sight, else a walk (`InstallCampWalk`).
    fn go(
        &mut self,
        here: &Place,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let Some(t) = self.run.target() else { return };
        let (to, key) = (t.stand, t.key());
        let seen = self.sight.take();
        self.again = false;
        if to.distance(point_of(here)) <= REPATH && seen != Some(false) {
            self.ask(
                What::Near(key),
                CampAsk::Look(to),
                ask_from(here),
                f.now_ms,
                out,
            );
            return;
        }
        let doors: Vec<DoorCandidate> = self
            .doors(f)
            .filter(|d| !d.open)
            .filter_map(|d| {
                let refused = self.refused.get(&d.id).map(String::as_str);
                shut_door_why(d.puzzle, d.usable, refused)
                    .map(|why| DoorCandidate { sighting: d, why })
            })
            .collect();
        self.shut = doors.iter().map(|d| d.sighting.id).collect();
        let ask = patrol.base_ask(*here, f, store, out);
        let camp = CampAsk::Walk {
            to,
            doors,
            locked: !f.unlock_doors,
        };
        self.ask(What::Walk(key), camp, ask, f.now_ms, out);
    }

    /// The doors seen in this dungeon.
    fn doors<'a>(&self, f: &'a Facts<'_>) -> impl Iterator<Item = DoorSighting> + 'a {
        let lb = self.landblock;
        f.world
            .doors()
            .into_iter()
            .filter(move |d| block_of(d.cell) == lb)
    }

    /// The doors that shut a spot off looked at: one open lets it be tried again.
    fn look_at_doors(&mut self, f: &Facts<'_>) {
        if f.now_ms < self.doors_at || (self.shut.is_empty() && self.refused.is_empty()) {
            return;
        }
        self.doors_at = f.now_ms + PATROL_DOORS_LOOK_MS;
        let open: Vec<u32> = self.doors(f).filter(|d| d.open).map(|d| d.id).collect();
        for id in open {
            self.refused.remove(&id);
            if self.shut.remove(&id) {
                self.run.door_opened();
            }
        }
    }

    // ── The look ───────────────────────────────────────────────────────────────────────────

    /// One look (`TickCamp`).
    pub fn tick(
        &mut self,
        f: &Facts<'_>,
        x: &CampFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
    ) -> Vec<Do> {
        let mut out = Vec::new();
        if self.deaths.is_some_and(|d| f.deaths > d) {
            self.last_death = Some(f.now_ms);
        }
        self.deaths = Some(f.deaths);
        self.stuck |= !f.given_up.is_empty();
        if !self.due(f.now_ms) {
            return out;
        }
        self.tick_at = f.now_ms + TICK_MS;
        self.sent = self.sent.filter(|s| f.now_ms - s.at < ANSWER_MS);
        if !self.wanted() && self.data.is_none() {
            return out;
        }
        let Some(here) = f.here.filter(|h| h.cell != 0) else {
            return out;
        };
        let lb = block_of(here.cell);
        if self.is_active() && (!here.indoors() || lb != self.landblock) {
            // Its own route is still the one in `f` this once.
            self.left(f, &here, &mut out);
        } else {
            self.after_death(f, x, &here, &mut out);
        }
        if !here.indoors() {
            self.save();
            self.data = None;
            self.close_spots();
            self.words_outdoors(x, &mut out);
            self.publish(None, x);
            return out;
        }
        self.open(lb, x);
        let me = point_of(&here);
        if self.wanted() && f.now_ms >= self.learn_at {
            self.learn_at = f.now_ms + LEARN_MS;
            self.learn(f.now_ms, &x.monsters);
        }
        self.do_words(f, x, &here, &mut out);
        if self.save_at.is_some_and(|t| f.now_ms >= t) {
            self.save();
        }
        if self.is_active() {
            self.run_camp(f, x, &here, patrol, store, &mut out);
        }
        if self.wanted() {
            self.build(&here, f.now_ms, &mut out);
        }
        self.publish(Some(me), x);
        out
    }

    /// The character is out of Camp's dungeon: Camp ends, and after a death with Keep Hunting After
    /// Death on it waits to start again there.
    fn left(&mut self, f: &Facts<'_>, here: &Place, out: &mut Vec<Do>) {
        let died = self
            .last_death
            .is_some_and(|t| (0..PATROL_FOLLOW_DEATH_MS).contains(&(f.now_ms - t)));
        let was = self.landblock;
        if died && f.keep_after_death && f.running {
            let why = "you died. It starts again when you are back in the dungeon";
            self.stop(why, true, out);
            self.after_death = Some(was);
        } else if here.indoors() {
            self.stop("you went into another dungeon", true, out);
        } else {
            self.stop("you left the dungeon", true, out);
        }
    }

    /// Back in the dungeon after a death, with nothing else on: Camp starts again
    /// (`TickCampAfterDeath`).
    fn after_death(&mut self, f: &Facts<'_>, x: &CampFacts, here: &Place, out: &mut Vec<Do>) {
        let Some(lb) = self.after_death.filter(|_| !self.is_active()) else {
            return;
        };
        let other = f.hunt_route.as_ref().is_some_and(|r| !r.points.is_empty());
        let drop = if !f.keep_after_death {
            Some(String::new())
        } else if !f.running {
            Some("automation is not running".to_owned())
        } else if other {
            Some(format!(
                "{} is the route now",
                patrol_replacement_name(&f.nav_path)
            ))
        } else {
            None
        };
        if let Some(why) = drop {
            self.after_death = None;
            if !why.is_empty() {
                out.push(Do::Say(format!(
                    "Camp did not start again after the death: {why}."
                )));
            }
            return;
        }
        // The death recall, the way to the corpse and the armor put on again go first.
        if !here.indoors() || block_of(here.cell) != lb || f.portaling || x.busy {
            return;
        }
        self.after_death = None;
        out.push(Do::Say(
            "Camp starts again now that you are back in the dungeon.".to_owned(),
        ));
        self.word(CampWord::Start);
    }

    fn words_outdoors(&mut self, x: &CampFacts, out: &mut Vec<Do>) {
        for w in std::mem::take(&mut self.words) {
            match w {
                CampWord::Stop => self.stop_by_hand(out),
                CampWord::Status => {
                    out.push(Do::Say(format!("Camp is off. {}", settings_line(x))));
                }
                _ => out.push(Do::Say(
                    "Camp works inside a dungeon. You are outdoors.".to_owned(),
                )),
            }
        }
        self.words_at = None;
    }

    /// The words waiting, once the spots they speak of are built.
    fn do_words(&mut self, f: &Facts<'_>, x: &CampFacts, here: &Place, out: &mut Vec<Do>) {
        if self.words.is_empty() {
            self.words_at = None;
            return;
        }
        let waited = f.now_ms - *self.words_at.get_or_insert(f.now_ms);
        let map = self.built.is_some_and(|(_, map)| map);
        for w in std::mem::take(&mut self.words) {
            let ready = match w {
                CampWord::Start => map || self.is_active(),
                CampWord::Status | CampWord::Forget(_) => map || self.built.is_some(),
                _ => true,
            };
            if !ready && waited < MAP_WAIT_MS {
                self.words.push(w);
                continue;
            }
            match w {
                CampWord::Start | CampWord::Toggle if ready => self.start(f, x, out),
                CampWord::Start | CampWord::Toggle => out.push(Do::Say(
                    "Camp did not start because the dungeon's map is not loaded yet. Try again in a few seconds."
                        .to_owned(),
                )),
                CampWord::Stop => self.stop_by_hand(out),
                CampWord::Status => self.say_status(x, here, out),
                CampWord::Mark(name) => self.mark(here, &name, out),
                CampWord::Forget(which) => self.forget(here, &which, out),
                CampWord::Window | CampWord::Radius(_) => {}
            }
        }
        if self.words.is_empty() {
            self.words_at = None;
        }
    }

    fn start(&mut self, f: &Facts<'_>, x: &CampFacts, out: &mut Vec<Do>) {
        if self.is_active() {
            out.push(Do::Say(format!(
                "Camp is already on. {}",
                self.run.status()
            )));
            return;
        }
        self.after_death = None;
        self.before = (!f.running).then_some(Before {
            paused: x.paused,
            combat: x.combat,
        });
        out.push(Do::StandDown);
        self.run.start();
        self.begun = false;
        self.route = None;
        self.refused.clear();
        self.shut.clear();
        self.stand(out);
        out.push(Do::TurnOn);
        let n = self.spots.len();
        let none = if n == 0 {
            " Stand on one and use /ra camp mark, or wait while it learns where monsters appear."
        } else {
            ""
        };
        out.push(Do::Say(format!(
            "Camp started. {n} spot{} known in this dungeon.{none}",
            s(n)
        )));
    }

    /// The running Camp's look (`RunCamp`).
    fn run_camp(
        &mut self,
        f: &Facts<'_>,
        x: &CampFacts,
        here: &Place,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let started = out.iter().any(|d| matches!(d, Do::TurnOn));
        let ours = started || self.walks(f.hunt_route.as_ref());
        if !ours {
            let why = if f.hunt_route.is_some() {
                format!("{} is the route now", patrol_replacement_name(&f.nav_path))
            } else {
                "its route was taken off".to_owned()
            };
            self.stop(&why, false, out);
            return;
        }
        self.look_at_doors(f);
        // Paused, or its switches not on yet: Camp waits, still the mode.
        if started || !f.running || !f.route_on {
            return;
        }
        self.begun = true;
        if x.by_hand {
            self.again |= self.run.state() == CampState::Walking;
            return;
        }
        if self.sent.is_some_and(|s| !matches!(s.what, What::Spots(_))) {
            return;
        }
        if self.again && self.run.state() == CampState::Walking && !x.busy {
            self.go(here, f, patrol, store, out);
            return;
        }
        let me = point_of(here);
        let walking = self.run.state() == CampState::Walking && !self.holds;
        let walk_stopped = walking && (x.finished || self.stuck);
        let arrive = x.arrive.max(0.5) + 1.0;
        if self.sight.is_none() && self.run.wants_sight(me, x.busy, walk_stopped, arrive) {
            if let Some(t) = self.run.target() {
                let to = t.stand;
                self.ask(
                    What::Sight,
                    CampAsk::Look(to),
                    ask_from(here),
                    f.now_ms,
                    out,
                );
                return;
            }
        }
        let sight = self.sight;
        let order = self.run.tick(&CampInput {
            now_ms: f.now_ms,
            me,
            spots: &self.spots,
            players: &x.players,
            empty: f64::from(x.settings.empty),
            busy: x.busy,
            in_sight: sight.unwrap_or(true),
            walk_stopped,
            arrive,
        });
        match order {
            CampOrder::WalkTo => {
                out.push(Do::Log(format!("Camp: {}", self.run.status())));
                self.go(here, f, patrol, store, out);
            }
            CampOrder::Hold => {
                out.push(Do::Log(format!("Camp: {}", self.run.status())));
                self.hold(out);
            }
            CampOrder::StandStill => self.stand(out),
            CampOrder::None => {}
        }
        self.sight = None;
        if self.run.state() == CampState::Holding {
            self.hold(out);
        }
    }

    // ── Mark, forget, status ───────────────────────────────────────────────────────────────

    /// Where the character stands is a spot of this dungeon (`CampMarkHere`).
    fn mark(&mut self, here: &Place, name: &str, out: &mut Vec<Do>) {
        let Some(d) = &mut self.data else { return };
        if !d.mark(point_of(here), here.cell, name) {
            out.push(Do::Say(
                "There is a marked camp spot here already.".to_owned(),
            ));
            return;
        }
        let n = d.marked.len();
        let called = if name.is_empty() {
            String::new()
        } else {
            format!(", {name}")
        };
        self.changed();
        out.push(Do::Say(format!(
            "Camp spot M{n}{called} marked where you stand."
        )));
    }

    /// The spots changed by hand: kept, and built again at once.
    fn changed(&mut self) {
        self.save();
        self.build_at = 0;
    }

    /// Forgets a spot by its id, or the nearest (`CampForget`).
    fn forget(&mut self, here: &Place, which: &str, out: &mut Vec<Do>) {
        let me = point_of(here);
        let found = if which.is_empty() {
            self.spots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.stand.distance(me) <= FORGET_NEAR)
                .min_by(|a, b| a.1.stand.distance(me).total_cmp(&b.1.stand.distance(me)))
                .map(|(i, _)| i)
        } else {
            self.spots
                .iter()
                .position(|s| s.id.eq_ignore_ascii_case(which))
        };
        let (Some(i), Some(d)) = (found, &mut self.data) else {
            let ids: Vec<&str> = self.spots.iter().map(|s| s.id.as_str()).collect();
            let known = if ids.is_empty() {
                "None are known here.".to_owned()
            } else {
                format!("The spots here are {}.", ids.join(", "))
            };
            out.push(Do::Say(if which.is_empty() {
                format!("There is no camp spot within 20 meters of you. {known}")
            } else {
                format!("There is no camp spot {which} here. {known}")
            }));
            return;
        };
        let spot = self.spots.remove(i);
        let how = match spot.kind {
            CampSpotKind::Marked => {
                if let Some(m) = spot.marked {
                    d.forget_marked(m);
                }
                // The marked ones after it move up, as the next list has them.
                for s in self.spots.iter_mut().filter(|s| s.marked > spot.marked) {
                    let n = s.marked.map_or(0, |m| m - 1);
                    s.marked = Some(n);
                    s.id = format!("M{}", n + 1);
                }
                ""
            }
            CampSpotKind::Learned => {
                d.forget_learned(spot.centre);
                " It will not be offered again."
            }
        };
        self.changed();
        out.push(Do::Say(format!("Camp spot {} forgotten.{how}", spot.id)));
    }

    /// `/ra camp status` (`CampStatusLines`).
    fn say_status(&self, x: &CampFacts, here: &Place, out: &mut Vec<Do>) {
        let on = if self.is_active() { "on" } else { "off" };
        let mut lines = vec![
            format!("Camp is {on}. {} {}", self.run.status(), self.run.detail())
                .trim_end()
                .to_owned(),
        ];
        lines.push(settings_line(x));
        let n = self.spots.len();
        let (points, seen) = self
            .data
            .as_ref()
            .map_or((0, 0), |d| (d.spawns.len(), d.sightings()));
        lines.push(format!(
            "{n} camp spot{} in this dungeon. Monsters were seen appearing at {points} place{}, {seen} time{}.",
            s(n),
            s(points),
            if seen == 1 { "" } else { "s" }
        ));
        for r in self.rows(point_of(here), x) {
            let taken = match r.players {
                0 => "free".to_owned(),
                n => format!("taken by {n} player{}", s(n)),
            };
            lines.push(format!(
                "{}: {taken}, {:.0} m away{}{}.",
                r.label,
                r.distance,
                if r.chosen { ", chosen" } else { "" },
                if r.unreachable { ", out of reach" } else { "" }
            ));
        }
        out.extend(lines.into_iter().map(Do::Say));
    }

    fn rows(&self, me: CampPoint, x: &CampFacts) -> Vec<CampRow> {
        let target = self.run.target().map(CampSpot::key);
        self.spots
            .iter()
            .map(|sp| CampRow {
                id: sp.id.clone(),
                label: sp.label(),
                marked: sp.kind == CampSpotKind::Marked,
                players: players_near(sp.stand, &x.players, f64::from(x.settings.empty)),
                distance: sp.stand.distance(me),
                chosen: target == Some(sp.key()),
                unreachable: self.run.unreachable().contains(&sp.key()),
                note: sp.note.clone(),
            })
            .collect()
    }

    /// What the window shows, from where the character is, or outside a dungeon
    /// (`PublishCampView`).
    fn publish(&mut self, me: Option<CampPoint>, x: &CampFacts) {
        let mut v = CampView {
            active: self.is_active(),
            holding: self.run.held().is_some(),
            status: self.run.status().to_owned(),
            detail: self.run.detail().to_owned(),
            ..CampView::default()
        };
        if self.words.contains(&CampWord::Start) {
            v.status = "Starting: waiting for the dungeon's map.".to_owned();
        }
        match (me, &self.data) {
            (Some(me), Some(d)) => {
                v.in_dungeon = true;
                v.landblock = self.landblock;
                v.rows = self.rows(me, x);
                v.spawn_points = d.spawns.len();
                v.sightings = d.sightings();
                v.path = self
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                v.map = self.built.is_none_or(|(_, map)| map);
            }
            // Ended between looks: the list stays till the next.
            _ if self.data.is_some() => {
                v = CampView {
                    active: v.active,
                    holding: v.holding,
                    status: v.status,
                    detail: v.detail,
                    ..(*self.view).clone()
                };
                for r in &mut v.rows {
                    r.chosen = false;
                }
            }
            _ => {}
        }
        if *self.view != v {
            self.view = Arc::new(v);
        }
    }
}

/// What was learnt in the last seconds is kept at logout too.
impl Drop for Camp {
    fn drop(&mut self) {
        self.save();
    }
}

/// An ask that reads only the map, from where the character stands.
fn ask_from(here: &Place) -> PatrolAsk {
    PatrolAsk::new(
        here.cell,
        f64::from(here.x),
        f64::from(here.y),
        f64::from(here.z),
    )
}

fn settings_line(x: &CampFacts) -> String {
    let c = &x.settings;
    let fight = if c.fight > 0.0 {
        format!("{:.0} m", c.fight)
    } else {
        "Monster Range".to_owned()
    };
    format!(
        "Empty Radius: {:.0} m. Fight Radius: {fight}. Loot Reach: {:.0} m. Fellows Count As Other Players is {}.",
        c.empty,
        c.loot,
        if c.fellows { "on" } else { "off" }
    )
}

// ── Camp in the client ──────────────────────────────────────────────────────────────────────

impl super::Native {
    /// `/ra camp` with what follows it, and the window's buttons.
    ///
    /// # Errors
    /// The words are none of its.
    pub fn camp_word(&mut self, args: &[String]) -> Result<String, String> {
        match CampWord::read(args)? {
            CampWord::Window => {
                self.camp_window = true;
                Ok(String::new())
            }
            CampWord::Radius(v) => self.camp_radius(v.as_deref()),
            w => {
                self.camp.word(w);
                Ok(String::new())
            }
        }
    }

    fn camp_radius(&mut self, v: Option<&str>) -> Result<String, String> {
        let (lo, hi) = CAMP_EMPTY;
        let said = |r: f32| format!("Camp's Empty Radius is {r:.0} meters.");
        let Some(v) = v else {
            return Ok(said(self.where_to_hunt.camp.empty));
        };
        let v = v
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("It is a number of meters, {lo:.0} to {hi:.0}."))?
            .clamp(lo, hi);
        let mut w = self.where_to_hunt.clone();
        w.camp.empty = v;
        self.set_where_to_hunt(w);
        Ok(said(v))
    }

    /// Camp's look, and the fights and the looting kept near the spot it holds.
    pub(super) fn camp_step(&mut self, frame: &HookFrame<'_>, f: &Facts<'_>) -> Vec<Do> {
        let x = if self.camp.due(f.now_ms) {
            self.camp_facts(frame)
        } else {
            CampFacts::default()
        };
        let store = self.hazard_store();
        let dos = self.camp.tick(f, &x, &mut self.dun_patrol, store.as_ref());
        self.leash();
        dos
    }

    /// Fight Radius and Loot Reach round the spot held, none while none is.
    pub(super) fn leash(&mut self) {
        let c = self.where_to_hunt.camp;
        let held = self.camp.held();
        self.combat
            .set_leash(held.filter(|_| c.fight > 0.0).map(|p| (p, c.fight)));
        self.looting.leash = held.map(|p| (p, c.loot));
    }

    fn camp_facts(&self, frame: &HookFrame<'_>) -> CampFacts {
        let settings = self.where_to_hunt.camp;
        let mut x = CampFacts {
            busy: self.engine.current().is_some_and(|a| a != "hunt-route"),
            by_hand: self.engine.player_has_controls(),
            finished: self.hunt.route_finished(),
            paused: matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }),
            combat: self.engine.is_on(BotFeature::Combat),
            settings,
            arrive: f64::from(self.where_to_hunt.arrive),
            folder: self
                .files
                .as_ref()
                .map(super::files::layout::Files::server_dir),
            world: self
                .files
                .as_ref()
                .map(|f| f.world.clone())
                .unwrap_or_default(),
            ..CampFacts::default()
        };
        let Some(lb) = self
            .world
            .obs
            .position
            .filter(Place::indoors)
            .map(|p| block_of(p.cell))
            .filter(|_| self.camp.wanted())
        else {
            return x;
        };
        let fellows = frame.view.fellowship().filter(|_| !settings.fellows);
        for (id, w) in frame.world.tables.weenies.iter() {
            let class = crate::reads::class_of(w).1;
            // DreamWeave describes a fighting mule as a player.
            let player = class == "Player"
                && Some(id) != frame.world.player
                && !is_fighting_mule(id, &w.pwd.name);
            // A summoned pet appears where its owner is.
            let monster = class == "Monster" && w.pwd.pet_owner.is_none_or(|o| o.0 == 0);
            if !player && !monster {
                continue;
            }
            let Some(at) = frame.places.object(id).filter(|p| block_of(p.cell.0) == lb) else {
                continue;
            };
            let o = at.frame.origin;
            let p =
                CampPoint::from_local(at.cell.0, f64::from(o.x), f64::from(o.y), f64::from(o.z));
            if monster {
                x.monsters.push((id.0, at.cell.0, p));
            } else if !fellows
                .as_ref()
                .is_some_and(|f| f.members.iter().any(|m| m.id == id))
            {
                x.players.push(p);
            }
        }
        x
    }

    /// The patrol, the dungeon hunt, the explore and Follow stand down for Camp, their route left
    /// for Camp's to take the place of.
    pub(super) fn rounds_give_way_to_camp(&mut self) {
        const WHY: &str = "Camp was started";
        self.follow_gives_way();
        self.dun_patrol.cancel_start();
        self.dun_nav_to.cancel_start();
        self.dun_explore.cancel_start();
        let mut dos = self.dun_hunt.end(WHY, true, false);
        if self.dun_patrol.is_active() {
            self.dun_patrol.stand_down();
            dos.push(Do::Say(format!("Dungeon Patrol ended: {WHY}.")));
        }
        if self.dun_explore.is_active() {
            let running = self.engine.phase() == pyreal_automation::Phase::Running;
            self.dun_explore.end(
                pyreal_navigation::dungeon::DunExploreState::Stopped,
                WHY,
                false,
                running,
                &mut dos,
            );
        }
        let said = self.said_of(dos);
        if !said.is_empty() {
            self.world.told.push(said);
        }
        self.set_patrol_flag(false);
    }

    /// Camp ended with whatever else walks the character.
    pub(super) fn end_camp(&mut self, why: &str) {
        let dos = self.camp.end(why, true);
        let said = self.said_of(dos);
        if !said.is_empty() {
            self.world.told.push(said);
        }
        self.leash();
    }

    /// Whether the Camp window was asked for since the last call, by `/ra camp panel`.
    pub fn take_camp_window(&mut self) -> bool {
        std::mem::take(&mut self.camp_window)
    }
}

#[cfg(test)]
#[path = "camp_tests.rs"]
mod tests;
