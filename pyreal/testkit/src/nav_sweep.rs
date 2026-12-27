//! Seeded random journeys, planned as Navigate plans them: `pyreal-nav-sweep`.
//!
//! Each journey is drawn from the seed and its own number alone, so one can be planned again by
//! itself. It starts at one of the era's own map places, on open land or in a dungeon a portal leads
//! into, and goes to the map coordinates of another place, as Navigate does. Each is planned by a
//! planner of its own, as a client that has just come into the world plans it. With the walks
//! checked, every walk of the plan is then planned to its end a window at a time, as the body
//! would have it on the way.
//!
//! A journey's record is one line of JSON.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pyreal_client_runtime::planning::{Answer, Goal, Job, NoWay, Planning};
use pyreal_client_runtime::travel::{LIFESTONE_RECALL, PORTAL_RECALL};
use pyreal_dat::RetailDatStore;
use pyreal_navigation::{
    global_distance, portal_list, sender_list, CharacterState, EdgeSource, Journey, LandAreas, Leg,
    MarkKind, PkStatus, PlaceMark, PlaceStore, PortalEdge, PortalStore, PortalWorld, Realm, Recall,
};
use pyreal_physics::land::WaterType;
use pyreal_primitives::{CellId, Frame, LandblockId, Position, Quat, Vec3};
use pyreal_world_data::land_source::DatLandSource;
use serde_json::{json, Value};

/// The character's name in the journeys' portal store.
const NAME: &str = "Sweep";
/// The character's pace, metres a second, as the journey search has it.
const PACE: f64 = 5.0;
/// The most windows a walk is checked through.
const MOST_WINDOWS: usize = 240;
/// The longest a plan is waited for.
const WAIT: Duration = Duration::from_secs(240);
/// How far round an end a walk that fails is tried, metres.
const AROUND: f64 = 40.0;
/// How far short of a portal Navigate stops a walk to it, metres.
const SHORT: f32 = 6.0;
/// How near a portal is too near to set out from, metres.
const OFF_PORTAL: f32 = 5.0;
/// How far apart a walk is looked at for deep water, metres.
const LOOK: f32 = 4.0;

/// Numbers in an order the seed alone decides (splitmix64).
#[derive(Debug, Clone)]
pub struct Dice(u64);

impl Dice {
    /// The dice of journey `index` of `seed`.
    #[must_use]
    pub fn of(seed: u64, index: u64) -> Self {
        let mut d = Self(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ index);
        d.next();
        d
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n.max(1) as u64)).unwrap_or(0)
    }

    /// From 0 up to 1.
    #[allow(clippy::cast_precision_loss)]
    fn share(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        (!of.is_empty()).then(|| &of[self.below(of.len())])
    }
}

/// A character the journeys are planned for.
#[derive(Debug, Clone, Copy)]
pub struct Who {
    pub name: &'static str,
    pub level: i32,
    /// How fast its best jump leaves the ground, metres a second.
    pub jump: f32,
    /// It has a lifestone and `/lifestone`.
    pub lifestone: bool,
    /// It knows Lifestone Recall and Portal Recall.
    pub recalls: bool,
}

/// New to the world, young, grown and high: with and without recalls.
pub const WHO: [Who; 6] = [
    who("new", 5, 7.0, false, false),
    who("young", 20, 8.0, true, false),
    who("grown", 45, 9.5, true, true),
    who("grown, no recalls", 80, 10.5, false, false),
    who("high", 126, 12.0, true, true),
    who("highest", 275, 13.5, true, true),
];

/// The character the scenarios walk with, for plans to hold beside its walks.
pub const WALKER: Who = who("walker", 90, 10.5, false, false);

const fn who(name: &'static str, level: i32, jump: f32, lifestone: bool, recalls: bool) -> Who {
    Who {
        name,
        level,
        jump,
        lifestone,
        recalls,
    }
}

/// An end of a journey.
#[derive(Debug, Clone)]
pub struct Place {
    pub kind: String,
    pub name: String,
    pub at: Position,
}

/// One journey to plan.
#[derive(Debug, Clone)]
pub struct Trip {
    pub index: u64,
    pub who: Who,
    pub from: Place,
    pub to: Place,
    /// Where its lifestone and its last portal lead.
    pub lifestone: Option<Position>,
    pub portal: Option<Position>,
}

impl Trip {
    /// The journey as a rynth-sim party scenario of one player, made from `recipe`, who gives it
    /// at most `minutes`. With `up`, the plan aims at that height in place of 0.
    #[must_use]
    pub fn scenario(
        &self,
        seed: u64,
        recipe: &str,
        minutes: f64,
        goal: Option<Position>,
    ) -> String {
        let quoted = |s: &str| Value::from(s).to_string();
        let (o, (ns, ew)) = (self.from.at.frame.origin, map_spot(&self.to.at));
        let up = goal
            .map(|g| format!(" {:.3} {:08X}", g.frame.origin.z, g.cell.0))
            .unwrap_or_default();
        let about = format!(
            "Navigate from {} ({}) to {} ({}): journey {} of seed {seed}.",
            self.from.name, self.from.kind, self.to.name, self.to.kind, self.index
        );
        format!(
            "name = \"journey-{}\"\nabout = {}\nminutes = {minutes:.1}\n\n[[player]]\nname = \"Walker\"\n\
             recipe = {}\nat = \"0x{:08X} {:.3} {:.3} {:.3}\"\n\n[[player.step]]\nafter = 5\n\
             act = [\"navigate {ns:.4} {ew:.4}{up}\"]\n\n[[player.step]]\nuntil = \"navigated\"\n\
             max_wait = {:.0}\nor_go_on = true\n",
            self.index,
            quoted(&about),
            quoted(recipe),
            self.from.at.cell.0,
            o.x,
            o.y,
            o.z,
            minutes * 60.0,
        )
    }
}

/// An era's data and places, shared by every journey.
#[derive(Debug)]
pub struct World {
    pub list: PortalWorld,
    store: Arc<RetailDatStore>,
    region: pyreal_assets::Region,
    land: DatLandSource,
    areas: LandAreas,
    marks: Vec<PlaceMark>,
    /// Dungeon cells a portal leads into, with the portal's name.
    dungeons: Vec<(String, Position)>,
}

/// The game's coordinates `(ns, ew)` of `at`, as the map writes them.
#[must_use]
pub fn map_spot(at: &Position) -> (f64, f64) {
    let (bx, by) = (at.cell.0 >> 24, (at.cell.0 >> 16) & 0xFF);
    let unit = |b: u32, m: f32| (f64::from(b) * 192.0 + f64::from(m)) / 240.0 - 101.95;
    (unit(by, at.frame.origin.y), unit(bx, at.frame.origin.x))
}

/// The position Navigate asks for at map coordinates: on its land cell, at no height.
#[must_use]
pub fn map_position(ns: f64, ew: f64) -> Option<Position> {
    let (gx, gy) = ((ew + 101.95) * 240.0, (ns + 101.95) * 240.0);
    if !(0.0..192.0 * 255.0).contains(&gx) || !(0.0..192.0 * 255.0).contains(&gy) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (bx, by) = ((gx / 192.0) as u32, (gy / 192.0) as u32);
    let (ox, oy) = (gx - f64::from(bx) * 192.0, gy - f64::from(by) * 192.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (cx, cy) = ((ox / 24.0) as u32, (oy / 24.0) as u32);
    #[allow(clippy::cast_possible_truncation)]
    Some(Position::new(
        CellId((bx << 24) | (by << 16) | (cx * 8 + cy + 1)),
        Frame::new(Vec3::new(ox as f32, oy as f32, 0.0), Quat::IDENTITY),
    ))
}

const fn outdoors(p: &Position) -> bool {
    p.cell.0 & 0xFFFF < 0x0100
}

fn block(p: &Position) -> LandblockId {
    LandblockId(u16::try_from(p.cell.0 >> 16).unwrap_or(0))
}

fn told(p: &Position) -> Value {
    let o = p.frame.origin;
    let (ns, ew) = map_spot(p);
    json!({
        "cell": format!("0x{:08X}", p.cell.0),
        "at": [round(f64::from(o.x)), round(f64::from(o.y)), round(f64::from(o.z))],
        "map": outdoors(p).then(|| format!("{:.2}{} {:.2}{}", ns.abs(), if ns < 0.0 { "S" } else { "N" },
            ew.abs(), if ew < 0.0 { "W" } else { "E" })),
    })
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl World {
    /// An era's data from `dats`, its map places from `places` (the client's own list's text).
    ///
    /// # Errors
    /// The data or the places do not read.
    pub fn open(list: PortalWorld, dats: &Path, places: &str) -> Result<Self, String> {
        let store = match list {
            PortalWorld::Eor => RetailDatStore::open_dir(dats),
            _ => RetailDatStore::open_classic_dir(dats),
        }
        .map_err(|e| format!("{}: {e}", dats.display()))?;
        let store = Arc::new(store);
        let region =
            pyreal_world_data::landblock::load_region(&store).map_err(|e| e.to_string())?;
        let land = DatLandSource::new(Arc::clone(&store), &region).map_err(|e| e.to_string())?;
        let wade = pyreal_navigation::NavConfig::default().wade;
        let areas = LandAreas::build(&mut |id| land.landblock_unkept(id), wade);
        let marks = PlaceStore::from_text(places)
            .map_err(|e| e.to_string())?
            .marks()
            .to_vec();
        // A dungeon's landblock holds no land a body stands on: a portal into a building's cell on
        // the land is no dungeon.
        let mut dungeons: Vec<(String, Position)> = portal_list(list)
            .iter()
            .filter(|e| !e.shut())
            .filter_map(|e| Some((e.name.clone(), e.to?)))
            .filter(|(_, to)| !outdoors(to))
            .collect();
        dungeons.sort_by_key(|(_, p)| p.cell.0);
        dungeons.dedup_by_key(|(_, p)| p.cell.0);
        Ok(Self {
            list,
            store,
            region,
            land,
            areas,
            marks,
            dungeons,
        })
    }

    /// `p` on the ground, where it is outdoors.
    fn grounded(&self, mut p: Position) -> Position {
        if outdoors(&p) {
            let o = p.frame.origin;
            if let Some(z) = self.land.ground_height(block(&p), o.x, o.y) {
                p.frame.origin.z = z;
            }
        }
        p
    }

    /// Where Navigate asks for `place`: where its list has it, on the land where that gives no height.
    #[must_use]
    pub fn goal(&self, place: &Place) -> Position {
        let mut at = place.at;
        at.frame.origin.z = self.height(place);
        at
    }

    /// The height of `place`: its list's, or the land's where the list gives none.
    #[must_use]
    pub fn height(&self, place: &Place) -> f32 {
        let p = place.at;
        if outdoors(&p) && p.frame.origin.z == 0.0 {
            self.grounded(p).frame.origin.z
        } else {
            p.frame.origin.z
        }
    }

    /// Whether a body stands on the land at `p`: ground flat enough, not deep water.
    fn standable(&self, p: &Position) -> bool {
        let Some(b) = self.land.landblock_unkept(block(p)) else {
            return false;
        };
        b.water_type != WaterType::EntirelyWater
            && b.find_terrain_poly(p.cell.index(), p.frame.origin)
                .is_some_and(|t| t.plane.normal.z >= pyreal_physics::globals::FLOOR_Z)
            && self.areas.area_at(p).is_some()
    }

    fn open_land(&self, d: &mut Dice) -> Option<Place> {
        (0..400).find_map(|_| {
            let (ns, ew) = (d.share() * 203.0 - 101.5, d.share() * 203.0 - 101.5);
            let at = self.grounded(map_position(ns, ew)?);
            self.standable(&at).then(|| Place {
                kind: "land".into(),
                name: "open land".into(),
                at,
            })
        })
    }

    fn mark(&self, d: &mut Dice, kinds: &[MarkKind]) -> Option<Place> {
        let kind = *d.pick(kinds)?;
        let of: Vec<&PlaceMark> = self.marks.iter().filter(|m| m.kind == kind).collect();
        let m = d.pick(&of)?;
        Some(Place {
            kind: format!("{kind:?}").to_lowercase(),
            name: m.name.clone(),
            at: if m.at.frame.origin.z.abs() < 1e-4 {
                self.grounded(m.at)
            } else {
                m.at
            },
        })
    }

    fn end(&self, d: &mut Dice, start: bool) -> Option<Place> {
        const OTHER: [MarkKind; 11] = [
            MarkKind::Portal,
            MarkKind::Vendor,
            MarkKind::Npc,
            MarkKind::Collector,
            MarkKind::Camp,
            MarkKind::Spawn,
            MarkKind::Drop,
            MarkKind::Cottage,
            MarkKind::Villa,
            MarkKind::MeetingHall,
            MarkKind::Bindstone,
        ];
        match d.below(100) {
            0..=24 => self.mark(d, &[MarkKind::Town]),
            25..=39 => self.mark(d, &[MarkKind::Lifestone]),
            40..=54 if start => {
                let (name, at) = d.pick(&self.dungeons)?.clone();
                Some(Place {
                    kind: "inside".into(),
                    name,
                    at,
                })
            }
            40..=59 => self.mark(d, &[MarkKind::Dungeon]),
            60..=69 => self.mark(d, &[MarkKind::Landmark]),
            70..=84 => self.mark(d, &OTHER),
            _ => self.open_land(d),
        }
    }

    /// Journey `index` of `seed`.
    #[must_use]
    pub fn trip(&self, seed: u64, index: u64) -> Trip {
        let mut d = Dice::of(seed, index);
        let who = WHO[d.below(WHO.len())];
        // An era without a kind of place draws again.
        let mut end = |start: bool| loop {
            if let Some(p) = self.end(&mut d, start) {
                break p;
            }
        };
        let mut from = end(true);
        let mut to = end(false);
        while global_distance(&from.at, &to.at) < 100.0 {
            to = end(false);
        }
        let lifestone = self
            .mark(&mut d, &[MarkKind::Lifestone])
            .map(|p| p.at)
            .filter(|_| who.lifestone);
        let portal = self
            .mark(&mut d, &[MarkKind::Town])
            .map(|p| p.at)
            .filter(|_| who.recalls);
        // No one sets out from on a portal: a step aside, else from another place.
        let mut again = Dice::of(!seed, index);
        while let Some(at) = self.off_portals(&from.at) {
            if let Some(at) = at {
                from.at = at;
                break;
            }
            from = self.end(&mut again, true).unwrap_or(from);
        }
        Trip {
            index,
            who,
            from,
            to,
            lifestone,
            portal,
        }
    }

    /// `None` where `at` is clear of every portal, else the land beside it that is, if any.
    fn off_portals(&self, at: &Position) -> Option<Option<Position>> {
        let on = |p: &Position| {
            portal_list(self.list).iter().any(|e| {
                e.from.cell.0 >> 16 == p.cell.0 >> 16 && global_distance(&e.from, p) < OFF_PORTAL
            })
        };
        if !on(at) {
            return None;
        }
        let g = pyreal_navigation::global(at);
        let aside = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].map(|(x, y)| {
            let away = f64::from(OFF_PORTAL) * 1.5;
            let spot = |g: f32, d: f64| (f64::from(g) + d * away) / 240.0 - 101.95;
            map_position(spot(g.y, y), spot(g.x, x)).map(|p| self.grounded(p))
        });
        Some(aside.into_iter().flatten().find(|p| {
            outdoors(at) && self.standable(p) && !on(p) && global_distance(at, p) < 3.0 * OFF_PORTAL
        }))
    }

    /// The portals as a client knows them: the server's own table, or with `hints` the list for
    /// its kind of server.
    fn portals(&self, hints: bool) -> PortalStore {
        let list = portal_list(self.list);
        let mut s = PortalStore::new("sweep");
        s.merge(list.iter().map(|e| PortalEdge {
            source: if hints {
                EdgeSource::Hint
            } else {
                EdgeSource::Published
            },
            ..e.clone()
        }));
        s.merge(sender_list(self.list).iter().cloned());
        s.fill_known(list);
        s
    }

    /// Plan `trip`, with its walks checked when `check`.
    ///
    /// # Errors
    /// The planner does not come up, or does not answer.
    #[allow(clippy::too_many_lines)]
    pub fn plan(&self, trip: &Trip, hints: bool, check: bool, flat: bool) -> Result<Value, String> {
        let mut store = self.portals(hints);
        let mut c = CharacterState {
            name: NAME.into(),
            level: Some(trip.who.level),
            mana: Some(500),
            can_cast: true,
            jump_speed: Some(trip.who.jump),
            health: Some(200),
            pk: Some(PkStatus::Npk),
            ..CharacterState::default()
        };
        if let Some(at) = &trip.lifestone {
            if self.list != PortalWorld::Launch {
                store.learn_recall(NAME, Recall::Lifestone, at, 1);
                c.recall_commands
                    .push((Recall::Lifestone, "Lifestone".into()));
            }
            if trip.who.recalls {
                store.learn_recall(NAME, Recall::Spell(LIFESTONE_RECALL), at, 1);
                c.recall_spells
                    .push((LIFESTONE_RECALL, "Lifestone Recall".into(), 50));
            }
        }
        if let Some(at) = &trip.portal {
            store.learn_recall(NAME, Recall::Spell(PORTAL_RECALL), at, 1);
            c.recall_spells
                .push((PORTAL_RECALL, "Portal Recall".into(), 50));
        }
        let portals: Vec<PortalEdge> = store
            .routable_for(c.level, c.pk)
            .into_iter()
            .cloned()
            .collect();
        let (ns, ew) = map_spot(&trip.to.at);
        let flat_goal = map_position(ns, ew).ok_or("the goal is off the map")?;
        let goal = if flat { flat_goal } else { self.goal(&trip.to) };
        let left_out: Vec<PortalEdge> = portal_list(self.list)
            .iter()
            .filter(|e| {
                let refused = !e.admits(c.level) || !e.admits_status(c.pk) || e.shut();
                refused && e.to.is_some() && !portals.iter().any(|u| u.same_portal(e.wcid, &e.from))
            })
            .cloned()
            .collect();
        let land =
            DatLandSource::new(Arc::clone(&self.store), &self.region).map_err(|e| e.to_string())?;
        let mut planner = Planner::new(Arc::new(land), &self.store)?;
        let ask = |portals: Vec<PortalEdge>| Job::Journey {
            id: 0,
            from: trip.from.at,
            to: Goal::Place(goal),
            portals,
            teleports: c.teleports(&store, &[]),
            hand_backs: Vec::new(),
            reach: None,
            highest_drop: c.highest_drop(0.0),
            falls: c.fall_cost(0.0),
            pk: c.pk,
            copy: 0,
            route: (!flat).then(|| left_out.clone()),
        };
        let began = Instant::now();
        let Answer::Journey {
            to,
            journey,
            first,
            stands,
            no_way,
            ..
        } = planner.ask(ask(portals.clone()))?
        else {
            return Err("another answer".into());
        };
        let waited = began.elapsed().as_secs_f64() * 1000.0;
        let straight = f64::from(global_distance(&trip.from.at, &self.grounded(goal)));
        let mut out = json!({
            "index": trip.index,
            "who": trip.who.name,
            "level": trip.who.level,
            "from": {"kind": trip.from.kind, "name": trip.from.name, "place": told(&trip.from.at)},
            "to": {"kind": trip.to.kind, "name": trip.to.name, "place": told(&trip.to.at)},
            "goal": to.as_ref().map(told),
            "goal_off": to.as_ref().map(|t| round(f64::from(global_distance(t, &self.grounded(goal))))),
            "straight": round(straight),
            "ms": round(waited),
        });
        let Some((journey, search_ms)) = journey else {
            out["result"] = json!(if to.is_none() { "no_goal" } else { "no_path" });
            out["told"] = json!(no_way.map(|w| match w {
                NoWay::Refused(e) => format!("refused: {}", e.name),
                other => format!("{other:?}"),
            }));
            let realms = [
                planner.realm(trip.from.at)?,
                planner.realm(to.unwrap_or(goal))?,
            ];
            out["realms"] = json!(realms.map(|r| r.map(|r| self.realm_said(r))));
            if to.is_some() {
                out["why"] = json!(self.why_no_path(&mut planner, &ask, &realms, &portals)?);
            }
            return Ok(out);
        };
        out["result"] = json!("planned");
        out["search_ms"] = json!(round(search_ms));
        out["seconds"] = json!(round(f64::from(journey.seconds)));
        if let Some(Err(e)) = first {
            out["first_walk"] = json!(e.to_string());
        }
        let (legs, seconds) = self.legs(&mut planner, trip, &journey, &stands, check)?;
        out["legs"] = json!(legs);
        if check {
            out["walked_seconds"] = json!(round(seconds));
        }
        Ok(out)
    }

    fn realm_said(&self, r: Realm) -> String {
        match r {
            Realm::Land(a) => format!("Land({a}) of {} triangles", self.areas.size(a).unwrap_or(0)),
            other => format!("{other:?}"),
        }
    }

    /// Why no chain reaches the goal: the character's level, no portal into the goal's land, none
    /// out of the start's, or a gap between.
    fn why_no_path(
        &self,
        planner: &mut Planner,
        ask: &dyn Fn(Vec<PortalEdge>) -> Job,
        realms: &[Option<Realm>; 2],
        used: &[PortalEdge],
    ) -> Result<String, String> {
        let every = [portal_list(self.list), sender_list(self.list)].concat();
        if let Answer::Journey {
            journey: Some((j, _)),
            ..
        } = planner.ask(ask(every.clone()))?
        {
            let barred: Vec<String> = j
                .legs
                .iter()
                .filter_map(|l| match l {
                    Leg::Portal { edge }
                        if !used
                            .iter()
                            .any(|u| u.wcid == edge.wcid && u.from == edge.from) =>
                    {
                        Some(format!(
                            "{} {:?} {}",
                            edge.name,
                            edge.levels,
                            asks(edge).join("; ")
                        ))
                    }
                    _ => None,
                })
                .collect();
            return Ok(format!("barred: {}", barred.join(" | ")));
        }
        let mut into = 0;
        let mut out_of = 0;
        for e in &every {
            let near = |p: &Position, r: Option<Realm>| match r {
                Some(Realm::Land(a)) => outdoors(p) && self.areas.area_at(p) == Some(a),
                Some(Realm::Dungeon(b)) => !outdoors(p) && p.cell.0 >> 16 == u32::from(b),
                Some(Realm::Part(c) | Realm::Set { part: c, .. }) => {
                    !outdoors(p) && p.cell.0 >> 16 == c.0 >> 16
                }
                _ => false,
            };
            into += u32::from(e.to.as_ref().is_some_and(|t| near(t, realms[1])));
            out_of += u32::from(near(&e.from, realms[0]));
        }
        Ok(match (out_of, into) {
            (_, 0) => "no portal into the goal's land".into(),
            (0, _) => "no portal out of the start's land".into(),
            _ => format!("a gap: {out_of} portals out of the start's land, {into} into the goal's"),
        })
    }

    /// Every leg's record, and the seconds the journey takes by the walks' true lengths.
    fn legs(
        &self,
        planner: &mut Planner,
        trip: &Trip,
        journey: &Journey,
        stands: &[Option<Position>],
        check: bool,
    ) -> Result<(Vec<Value>, f64), String> {
        let mut at = trip.from.at;
        let mut seconds = 0.0;
        let mut out = Vec::new();
        // Where the last walk set out from.
        let mut walked = None;
        for (i, leg) in journey.legs.iter().enumerate() {
            match leg {
                Leg::Walk { to } => {
                    let mut v = json!({
                        "leg": "walk",
                        "from": told(&at),
                        "to": told(to),
                        "straight": round(f64::from(global_distance(&at, to))),
                    });
                    if check {
                        let length = self.walk(planner, at, *to, &mut v)?;
                        seconds += length / PACE;
                    }
                    out.push(v);
                    walked = Some(at);
                    at = *to;
                }
                Leg::Portal { edge } => {
                    seconds += 8.0;
                    let stand = match walked.take() {
                        Some(from) if check => {
                            let found = stands.get(i).copied().flatten();
                            self.stand(planner, &from, &edge.from, found)?
                        }
                        _ => None,
                    };
                    let ends = |p: &Position| (p.cell.0 >> 16) as u16;
                    out.push(json!({
                        "leg": "portal",
                        "name": edge.name,
                        "from": told(&edge.from),
                        "to": edge.to.as_ref().map(told),
                        "avoided": edge.avoided(
                            u32::from(ends(&trip.from.at)),
                            trip.to.at.cell.0 >> 16,
                            Some(PkStatus::Npk),
                        ),
                        "past_lock": edge.past_lock(),
                        "stand": stand,
                        "asks": asks(edge),
                        "levels": [edge.levels.0, edge.levels.1],
                    }));
                    at = edge.to.unwrap_or(at);
                }
                Leg::Teleport { teleport } => {
                    seconds += 12.0;
                    out.push(json!({
                        "leg": "recall",
                        "name": teleport.name,
                        "to": told(&teleport.to),
                    }));
                    at = teleport.to;
                }
                Leg::HandBack { hand_back } => at = hand_back.to,
                Leg::Drop { drop } => {
                    seconds += 3.0;
                    out.push(json!({
                        "leg": "drop",
                        "from": told(&drop.stand),
                        "to": told(&drop.land),
                        "height": round(f64::from(drop.height)),
                    }));
                    at = drop.land;
                }
            }
        }
        Ok((out, seconds))
    }

    /// Plan the walk from `from` to `to` to its end, a window at a time; its length. `v` is told
    /// how it went.
    fn walk(
        &self,
        planner: &mut Planner,
        from: Position,
        to: Position,
        v: &mut Value,
    ) -> Result<f64, String> {
        let mut at = from;
        let mut length = 0.0;
        let mut wet = 0.0;
        let mut slowest = 0.0_f64;
        let mut ends: Vec<Position> = Vec::new();
        let mut why = None;
        let mut windows = 0;
        loop {
            windows += 1;
            let Answer::Route { route, ms, .. } = planner.ask(Job::Route {
                id: 0,
                from: at,
                to: Goal::Place(to),
                reach: None,
                snap: Some(6.0),
                from_snap: (windows == 1).then_some(6.0),
                floor: false,
            })?
            else {
                return Err("another answer".into());
            };
            slowest = slowest.max(ms);
            let (path, whole) = match route {
                Ok(r) => r,
                Err(e) => {
                    why = Some(e.to_string());
                    break;
                }
            };
            length += f64::from(path.length());
            wet += self.wet(&path);
            let Some(end) = path.waypoints.last().map(|w| w.position) else {
                break;
            };
            at = end;
            if whole {
                break;
            }
            if ends.iter().any(|e| global_distance(e, &end) < 8.0) {
                why = Some("goes round in a circle".into());
                break;
            }
            ends.push(end);
            if windows >= MOST_WINDOWS {
                why = Some("no end to it".into());
                break;
            }
        }
        v["length"] = json!(round(length));
        v["windows"] = json!(windows);
        v["slowest_ms"] = json!(round(slowest));
        if wet > 0.0 {
            v["wet"] = json!(round(wet));
        }
        let short = f64::from(global_distance(&at, &to));
        if let Some(why) = why {
            v["fails"] = json!(why);
            v["stops_at"] = told(&at);
            v["start_opens"] = json!(self.opens(planner, at)?);
            v["goal_opens"] = json!(self.opens(planner, to)?);
            v["goal_above"] = json!(self.above(&to));
            v["short_by"] = json!(round(short));
        } else if short > 8.0 {
            v["ends_off"] = json!(round(short));
        }
        Ok(length)
    }

    /// The walk from where Navigate stops a walk short of `portal`, at the spot the plan `found` or
    /// on the line from where it set out, to the portal: its length, or why there is none. `None` for a walk no longer than that.
    fn stand(
        &self,
        planner: &mut Planner,
        from: &Position,
        portal: &Position,
        found: Option<Position>,
    ) -> Result<Option<Value>, String> {
        let (f, p) = (
            pyreal_navigation::global(from),
            pyreal_navigation::global(portal),
        );
        let long = pyreal_primitives::num::math::hypot(f64::from(f.x - p.x), f64::from(f.y - p.y));
        if long <= f64::from(SHORT) + 1.0 {
            return Ok(None);
        }
        let back = f64::from(SHORT) / long;
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres within a landblock.
        let (dx, dy) = (
            (f64::from(f.x - p.x) * back) as f32,
            (f64::from(f.y - p.y) * back) as f32,
        );
        let mut at = *portal;
        at.frame.origin.x += dx;
        at.frame.origin.y += dy;
        if outdoors(&at) {
            pyreal_physics::landdefs::adjust_to_outside(&mut at.cell, &mut at.frame.origin);
            at = self.grounded(at);
        }
        let at = found.unwrap_or(at);
        let ask = Job::Route {
            id: 0,
            from: at,
            to: Goal::Place(*portal),
            reach: None,
            snap: Some(3.0),
            from_snap: Some(3.0),
            floor: false,
        };
        Ok(Some(match planner.ask(ask)? {
            Answer::Route { route: Ok(r), .. } => json!(round(f64::from(r.0.length()))),
            Answer::Route { route: Err(e), .. } => json!(e.to_string()),
            _ => json!("another answer"),
        }))
    }

    /// How many of eight places [`AROUND`] metres round `at` a walk from it reaches: none where it
    /// is closed in.
    fn opens(&self, planner: &mut Planner, at: Position) -> Result<u32, String> {
        let g = pyreal_navigation::global(&at);
        let mut n = 0;
        for (x, y) in [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ] {
            let long = AROUND / f64::from(x * x + y * y).sqrt();
            let (e, m) = (
                f64::from(g.x) + f64::from(x) * long,
                f64::from(g.y) + f64::from(y) * long,
            );
            let Some(p) = map_position(m / 240.0 - 101.95, e / 240.0 - 101.95) else {
                continue;
            };
            let ask = Job::Route {
                id: 0,
                from: at,
                to: Goal::Place(self.grounded(p)),
                reach: None,
                snap: Some(6.0),
                from_snap: Some(6.0),
                floor: false,
            };
            if let Answer::Route { route: Ok(_), .. } = planner.ask(ask)? {
                n += 1;
            }
        }
        Ok(n)
    }

    /// How far above the land `p` is, metres.
    fn above(&self, p: &Position) -> Option<f64> {
        let o = p.frame.origin;
        let z = self.land.ground_height(block(p), o.x, o.y)?;
        Some(round(f64::from(o.z - z)))
    }

    /// How many metres of `path` cross land cells that are all water.
    fn wet(&self, path: &pyreal_navigation::NavPath) -> f64 {
        let mut wet = 0.0;
        for w in path.waypoints.windows(2) {
            let (a, b) = (w[0].position, w[1].position);
            if !outdoors(&a) || !outdoors(&b) {
                continue;
            }
            let long = global_distance(&a, &b);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let steps = (long / LOOK).ceil().max(1.0) as u32;
            let (ga, gb) = (pyreal_navigation::global(&a), pyreal_navigation::global(&b));
            for i in 0..steps {
                #[allow(clippy::cast_precision_loss)]
                let t = (i as f32 + 0.5) / steps as f32;
                let (x, y) = (ga.x + (gb.x - ga.x) * t, ga.y + (gb.y - ga.y) * t);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (bx, by) = ((x / 192.0) as u16, (y / 192.0) as u16);
                let Some(l) =
                    pyreal_physics::LandSource::landblock(&self.land, LandblockId((bx << 8) | by))
                else {
                    continue;
                };
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (cx, cy) = (
                    ((x - f32::from(bx) * 192.0) / 24.0) as usize,
                    ((y - f32::from(by) * 192.0) / 24.0) as usize,
                );
                if l.cell_water.get(8 * cx + cy) == Some(&WaterType::EntirelyWater) {
                    wet += f64::from(long) / f64::from(steps);
                }
            }
        }
        wet
    }
}

/// What a portal asks and is, in the lists' own words.
fn asks(e: &PortalEdge) -> Vec<String> {
    e.requires
        .iter()
        .map(ToString::to_string)
        .chain(e.traits.iter().map(ToString::to_string))
        .collect()
}

/// A planner asked one thing at a time.
struct Planner {
    planning: Planning,
    next: u64,
}

impl Planner {
    /// Ready once it knows the land's areas, so that its first journey is not kept waiting.
    fn new(land: Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> Result<Self, String> {
        let mut p = Self {
            planning: Planning::new(&land, store)?,
            next: 0,
        };
        p.realm(Position::new(
            CellId(0xA9B4_0001),
            Frame::new(Vec3::new(1.0, 1.0, 0.0), Quat::IDENTITY),
        ))?;
        Ok(p)
    }

    /// Ask `job`, numbered anew, and wait for its answer.
    fn ask(&mut self, mut job: Job) -> Result<Answer, String> {
        self.next += 1;
        let n = self.next;
        match &mut job {
            Job::Journey { id, .. } | Job::Route { id, .. } | Job::Where { id, .. } => *id = n,
            _ => return Err("not a job that answers".into()),
        }
        self.planning.ask(job);
        let until = Instant::now() + WAIT;
        while Instant::now() < until {
            for a in self.planning.answers() {
                match a {
                    Answer::Journey { id, .. }
                    | Answer::Route { id, .. }
                    | Answer::Where { id, .. }
                        if id == n =>
                    {
                        return Ok(a)
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        Err(format!("no answer in {} s", WAIT.as_secs()))
    }

    fn realm(&mut self, at: Position) -> Result<Option<Realm>, String> {
        match self.ask(Job::Where { id: 0, at })? {
            Answer::Where { realm, .. } => Ok(realm),
            _ => Err("another answer".into()),
        }
    }
}

#[cfg(test)]
#[path = "nav_sweep_tests.rs"]
mod tests;
