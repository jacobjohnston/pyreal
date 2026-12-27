//! The Navigation window in the shell: the route open in the automation host's route editor as
//! the window shows it, and the window's asks carried to it.

use pyreal_horizon::ui::panels::navigation::{
    MapSpot, NavAt, NavEnd, NavHuntArea, NavKind, NavNewStep, NavPicked, NavPlanned, NavPointView,
    NavRequest, NavView,
};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::following::FollowAsk;
use pyreal_plugin_host::automation::route_edit::{
    self as edit, At, End, Kind, NavAsk, NewStep, PlannedStep, Spot, NPC_CLASS, PLAYER_CLASS,
    PORTAL_CLASS, VENDOR_CLASS,
};
use pyreal_plugin_host::automation::Native;
use pyreal_plugin_host::places;

/// The commands of other bots a chat step may hold, which Hunting a route does not send.
const BOT_COMMANDS: [&str; 4] = ["/vt", "/ra", "/mt", "/ub"];

#[allow(clippy::cast_possible_truncation)]
fn narrow(v: f64) -> f32 {
    v as f32
}

fn whole(v: f64) -> u32 {
    u32::try_from(pyreal_primitives::num::to_i32(narrow(v.round()))).unwrap_or(0)
}

/// The place and height a step keeps as `{ns, ew, z}`.
fn spot_of(v: &pyreal_plugin_api::Value) -> Option<MapSpot> {
    let metres = |units: f64| (units + places::ORIGIN) * places::UNIT;
    Some(MapSpot::of(
        metres(v.get("ew").as_f64()?),
        metres(v.get("ns").as_f64()?),
        v.get("z").as_f64().unwrap_or(0.0),
    ))
}

/// One step as the window lists it.
fn point_view(id: u64, p: &pyreal_plugin_api::Value) -> NavPointView {
    let (label, detail) = edit::step_words(p);
    let kind = match Kind::of(p) {
        Kind::Point => NavKind::Point,
        Kind::Checkpoint => NavKind::Checkpoint,
        Kind::Portal => NavKind::Portal,
        Kind::Recall => NavKind::Recall,
        Kind::Item => NavKind::Item,
        Kind::Pause => NavKind::Pause,
        Kind::Chat => NavKind::Chat,
        Kind::Vendor => NavKind::Vendor,
        Kind::Npc => NavKind::Npc,
        Kind::Jump => NavKind::Jump,
        Kind::Other => NavKind::Other,
    };
    let text = p.get("text").as_str().unwrap_or_default().to_owned();
    let warn = match kind {
        NavKind::Chat => {
            let first = text
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_lowercase();
            BOT_COMMANDS.contains(&first.as_str()).then(|| {
                format!("Pyreal processes the {first} command locally when the route reaches this step.")
            })
        }
        NavKind::Other => Some("Hunting a route passes over this kind of step.".to_owned()),
        _ => None,
    };
    let ms_f = p.get("ms").as_f64().unwrap_or(0.0);
    NavPointView {
        id,
        kind,
        label,
        detail,
        at: edit::coords_of(p).map(|(ns, ew)| (narrow(ns), narrow(ew))),
        spot: spot_of(p.get("position")),
        exit: (kind == NavKind::Portal)
            .then(|| spot_of(p.get("exit")))
            .flatten(),
        ms: whole(ms_f),
        text,
        heading: whole(p.get("heading").as_f64().unwrap_or(0.0)) % 360,
        power: (whole(ms_f) / 10).min(100),
        shift: p.get("shift").as_bool() == Some(true),
        spell: u32::try_from(p.get("spell").as_i64().unwrap_or(0)).unwrap_or(0),
        warn,
    }
}

/// The area Hunting an area keeps to, as the maps draw it.
fn hunt_area(hunt: &pyreal_automation::HuntHandle) -> Option<NavHuntArea> {
    let (c, radius) = hunt.hunt_area()?;
    let (east, north, up) = c.global();
    let (east, north) = (f64::from(east), f64::from(north));
    let coords = |m: f64| narrow(m / places::UNIT - places::ORIGIN);
    Some(NavHuntArea {
        at: (coords(north), coords(east)),
        spot: MapSpot::of(east, north, f64::from(up)),
        radius_metres: radius,
    })
}

/// The route open in `n`'s route editor, as the Navigation window shows it.
#[must_use]
pub(crate) fn nav_view(n: &Native) -> NavView {
    let e = &n.route_edit;
    let hunts = n.nav_is_hunts();
    let points: Vec<NavPointView> = e
        .ids()
        .iter()
        .zip(e.points())
        .map(|(id, p)| point_view(*id, p))
        .collect();
    let progress = if hunts && n.engine.is_on(BotFeature::CombatRoute) {
        let p = n.hunt.progress();
        match p.rounds {
            0 => String::new(),
            1 => "1 round so far.".to_owned(),
            r => format!("{r} rounds so far."),
        }
    } else {
        String::new()
    };
    let said = if hunts {
        n.route_trouble.clone().or_else(|| e.said.clone())
    } else {
        e.said.clone()
    };
    let at = |p: &pyreal_primitives::Position| {
        places::coords(p).map(|(ns, ew)| (narrow(ns), narrow(ew)))
    };
    let here = n.nav_here().and_then(|p| at(&p));
    let picked = n.nav_picked().map(|p| NavPicked {
        name: p.name.clone(),
        portal: p.class == PORTAL_CLASS,
        vendor: p.class == VENDOR_CLASS,
        person: p.class == NPC_CLASS || p.class == VENDOR_CLASS,
        placed: p.at.is_some(),
        player: p.class == PLAYER_CLASS,
    });
    NavView {
        in_world: n.nav_here().is_some(),
        file: e.file.clone(),
        name: e.name(),
        to_waypoint: e.to_waypoint,
        dirty: e.dirty,
        routes: n.route_names(),
        end: match e.end() {
            End::Once => NavEnd::Once,
            End::Loop => NavEnd::Loop,
            End::BackAndForth => NavEnd::BackAndForth,
            End::Follow => NavEnd::Follow,
        },
        follow_target: e.value().get("target").as_str().map(str::to_owned),
        points,
        next: if hunts { n.hunt.next_point() } else { None },
        hunts,
        running: n.engine.is_on(BotFeature::CombatRoute),
        following: n.follow_doing(),
        follow_refused: None,
        no_route: n.hunt.route().is_none(),
        meta_says: n.engine.meta().map(|m| match &m.route {
            Some(r) => format!("The meta chooses the route: now {r}."),
            None => "The meta chooses the route: now none.".to_owned(),
        }),
        progress,
        said,
        can_undo: e.can_undo(),
        recording: e.recording(),
        spacing_tenths: whole(f64::from(e.spacing) * 10.0),
        crumbs_on: e.crumbs_on,
        crumbs: e
            .crumbs()
            .iter()
            .filter_map(|c| at(&c.at).map(|(ns, ew)| (ns, ew, c.after_teleport)))
            .collect(),
        here,
        picked,
        in_dungeon: n.nav_in_dungeon(),
        rooms_waited: n.nav_rooms_waited(),
        reach_tenths: whole(f64::from(n.nav_reach()) * 10.0),
        recalls: n.nav_recalls.clone(),
        run_refused: None,
        hunt_area: if n.nav_here().is_some() && n.engine.is_on(BotFeature::CombatRoam) {
            hunt_area(&n.hunt)
        } else {
            None
        },
    }
}

/// A spot picked on a map, in metres.
fn spot(s: MapSpot) -> Spot {
    let (east, north, up) = s.metres();
    Spot {
        east,
        north,
        up,
        cell: None,
    }
}

/// The window's ask as the route editor's.
#[must_use]
pub(crate) fn ask_of(r: NavRequest) -> NavAsk {
    let at = |a: NavAt| match a {
        NavAt::End => At::End,
        NavAt::Before(id) => At::Before(id),
        NavAt::After(id) => At::After(id),
    };
    let tenths = |t: u32| f32::from(u16::try_from(t).unwrap_or(u16::MAX)) / 10.0;
    match r {
        NavRequest::New => NavAsk::New,
        NavRequest::Follow(None) => NavAsk::Follow(FollowAsk::Leader),
        NavRequest::Follow(Some(name)) => NavAsk::Follow(FollowAsk::Named(name)),
        NavRequest::FollowOff => NavAsk::Follow(FollowAsk::Off),
        NavRequest::Open(f) => NavAsk::Open(f),
        NavRequest::Save => NavAsk::Save,
        NavRequest::SaveAs(n) => NavAsk::SaveAs(n),
        NavRequest::SaveOver(n) => NavAsk::SaveOver(n),
        NavRequest::AddOnMap(s, a) => NavAsk::AddOnMap(spot(s), at(a)),
        NavRequest::MoveOnMap(id, s) => NavAsk::MoveOnMap(id, spot(s)),
        NavRequest::Rename(n) => NavAsk::Rename(n),
        NavRequest::Delete(f) => NavAsk::Delete(f),
        NavRequest::End(e) => NavAsk::End(match e {
            NavEnd::Once => End::Once,
            NavEnd::Loop => End::Loop,
            NavEnd::BackAndForth => End::BackAndForth,
            NavEnd::Follow => End::Follow,
        }),
        NavRequest::Add(step, a) => NavAsk::Add(
            match step {
                NavNewStep::Point => NewStep::Point,
                NavNewStep::Checkpoint => NewStep::Checkpoint,
                NavNewStep::Portal => NewStep::Portal,
                NavNewStep::Recall(s) => NewStep::Recall(s),
                NavNewStep::Pause(ms) => NewStep::Pause(ms),
                NavNewStep::Chat(t) => NewStep::Chat(t),
                NavNewStep::Jump => NewStep::Jump,
                NavNewStep::Vendor => NewStep::Vendor,
                NavNewStep::Npc => NewStep::Npc,
                NavNewStep::AtTarget => NewStep::AtTarget,
                NavNewStep::Fitted => NewStep::Fitted,
            },
            at(a),
        ),
        NavRequest::Remove(ids) => NavAsk::Remove(ids),
        NavRequest::Move(ids, d) => NavAsk::Move(ids, d),
        NavRequest::Duplicate(ids) => NavAsk::Duplicate(ids),
        NavRequest::MoveToMe(id) => NavAsk::MoveToMe(id),
        NavRequest::Chat(id, t) => NavAsk::Chat(id, t),
        NavRequest::Pause(id, ms) => NavAsk::Pause(id, ms),
        NavRequest::Jump {
            id,
            heading,
            power,
            shift,
        } => NavAsk::Jump(id, f64::from(heading), power.min(100) * 10, shift),
        NavRequest::JumpMine(id) => NavAsk::JumpMine(id),
        NavRequest::TryJump(id) => NavAsk::TryJump(id),
        NavRequest::Recall(id, s) => NavAsk::Recall(id, s),
        NavRequest::Reverse => NavAsk::Reverse,
        NavRequest::Tidy(t) => NavAsk::Tidy(tenths(t)),
        NavRequest::Clear => NavAsk::Clear,
        NavRequest::Undo => NavAsk::Undo,
        NavRequest::Record(on) => NavAsk::Record(on),
        NavRequest::Spacing(t) => NavAsk::Spacing(tenths(t)),
        NavRequest::GoTo(id) => NavAsk::GoTo(id),
        NavRequest::Nearest => NavAsk::Nearest,
        NavRequest::Restart => NavAsk::Restart,
        NavRequest::Crumbs(on) => NavAsk::Crumbs(on),
        NavRequest::ClearCrumbs => NavAsk::ClearCrumbs,
        NavRequest::TrailToRoute { back } => NavAsk::TrailToRoute { back },
        NavRequest::DungeonRoute => NavAsk::DungeonRoute,
        NavRequest::NewRoute {
            steps,
            said,
            to_waypoint,
        } => NavAsk::NewRoute {
            steps: steps
                .into_iter()
                .map(|(step, at, cell)| {
                    let step = match step {
                        NavPlanned::Point => PlannedStep::Point,
                        NavPlanned::Portal { name, exit, sender } => PlannedStep::Portal {
                            name,
                            exit: spot(exit),
                            sender,
                        },
                        NavPlanned::Recall { spell, lands } => PlannedStep::Recall {
                            spell,
                            lands: Some(spot(lands)),
                        },
                        NavPlanned::Item {
                            name,
                            recall,
                            lands,
                        } => PlannedStep::Item {
                            name,
                            recall,
                            lands: spot(lands),
                        },
                        NavPlanned::Chat(t) => PlannedStep::Chat(t),
                        NavPlanned::Pause(ms) => PlannedStep::Pause(ms),
                    };
                    (step, Spot { cell, ..spot(at) })
                })
                .collect(),
            said,
            to_waypoint,
        },
    }
}

#[cfg(test)]
mod tests {
    use pyreal_horizon::ui::panels::navigation::{
        MapSpot, NavAt, NavEnd, NavKind, NavNewStep, NavRequest,
    };
    use pyreal_plugin_host::automation::route_edit::{At, End, NavAsk, NewStep};
    use pyreal_plugin_host::automation::Native;

    #[test]
    fn a_portal_step_tells_the_maps_where_it_lands() {
        use pyreal_plugin_host::automation::route_edit::{step_value, Step};
        use pyreal_plugin_host::places;
        let at = |ns, ew| places::from_coords(ns, ew, 50.0).expect("on the map");
        let portal = Step::Portal {
            name: "Far Claw Villas Portal".into(),
            class: 13104,
            exit: at(54.42, 59.52),
        };
        let view = super::point_view(1, &step_value(&portal, &at(32.87, 59.43)));
        assert_eq!(view.kind, NavKind::Portal);
        let (east, north, _) = view.exit.expect("its landing").metres();
        let coords = |m: f64| m / places::UNIT - places::ORIGIN;
        assert!(
            (coords(north) - 54.42).abs() < 1e-3 && (coords(east) - 59.52).abs() < 1e-3,
            "{view:?}"
        );
        // Any other step has none.
        let point = super::point_view(2, &step_value(&Step::Point, &at(32.87, 59.43)));
        assert_eq!(point.exit, None);
    }

    #[test]
    fn the_windows_asks_reach_the_route_editor_in_its_units() {
        assert_eq!(
            super::ask_of(NavRequest::Add(NavNewStep::Pause(5000), NavAt::After(3))),
            NavAsk::Add(NewStep::Pause(5000), At::After(3))
        );
        assert_eq!(super::ask_of(NavRequest::Tidy(25)), NavAsk::Tidy(2.5));
        assert_eq!(super::ask_of(NavRequest::Spacing(80)), NavAsk::Spacing(8.0));
        assert_eq!(
            super::ask_of(NavRequest::Jump {
                id: 4,
                heading: 90,
                power: 45,
                shift: true
            }),
            NavAsk::Jump(4, 90.0, 450, true)
        );
        assert_eq!(
            super::ask_of(NavRequest::End(NavEnd::BackAndForth)),
            NavAsk::End(End::BackAndForth)
        );
    }

    #[test]
    fn the_view_lists_the_route_open_and_flags_a_step_the_hunt_passes_over() {
        let mut n = Native::open(None, "Thistledown", "Mira");
        let text = "uTank2 NAV 1.2\r\n4\r\n2\r\n0\r\n33.5\r\n42.1\r\n0\r\n0\r\n\
                    4\r\n33.5\r\n42.1\r\n0\r\n0\r\n/vt nav load x\r\n";
        n.route_edit.open_text("Short.nav", text).expect("reads");
        let v = super::nav_view(&n);
        assert_eq!(v.name, "Short");
        assert_eq!(v.end, NavEnd::Once);
        assert_eq!(v.points.len(), 2);
        assert_eq!(v.points[0].kind, NavKind::Point);
        assert_eq!(v.points[0].at, Some((42.1, 33.5)));
        assert_eq!(v.points[1].kind, NavKind::Chat);
        assert!(v.points[1].warn.as_deref().unwrap_or("").contains("/vt"));
        assert!(!v.hunts, "no settings folder: nothing is followed");
        assert!(!v.in_world);
    }

    #[test]
    fn a_spot_picked_on_the_map_comes_back_to_the_window_where_it_was_picked() {
        let mut n = Native::open(None, "Thistledown", "Mira");
        // A room of a dungeon whose floor runs south of its landblock's corner.
        let picked = MapSpot::of(192.0 + 50.0, 246.0 * 192.0 - 100.0, -12.0);
        n.nav_ask(super::ask_of(NavRequest::AddOnMap(picked, NavAt::End)));
        let v = super::nav_view(&n);
        let shown = v.points[0].spot.expect("a place");
        assert!((shown.east - picked.east).abs() <= 25, "{shown:?}");
        assert!((shown.north - picked.north).abs() <= 25, "{shown:?}");
        assert_eq!(shown.up, picked.up);
    }

    /// The hunt's own state reaches the view the maps read: the middle where Hunting an area
    /// started, in map coordinates and as a spot, and its radius in metres; none once it stops,
    /// and the new middle when it starts again elsewhere.
    #[test]
    fn the_maps_get_the_area_hunting_an_area_keeps_to() {
        use pyreal_automation::sample_hunt::Beat;
        use pyreal_plugin_api::BotFeature;
        let n = Native::open(None, "Thistledown", "Mira");
        assert_eq!(super::nav_view(&n).hunt_area, None, "not in the world");
        let mut b = Beat::new(vec![]);
        b.switch(BotFeature::Combat, true).expect("allowed");
        b.switch(BotFeature::CombatRoam, true).expect("allowed");
        b.run_for(2.0);
        let a = super::hunt_area(&b.hunt).expect("hunting an area");
        // Block A9B4 at 60, 60 metres in.
        assert!(
            (a.at.0 - 42.3).abs() < 1e-3 && (a.at.1 - 33.5).abs() < 1e-3,
            "{a:?}"
        );
        assert_eq!(
            a.spot,
            MapSpot::of(169.0 * 192.0 + 60.0, 180.0 * 192.0 + 60.0, 0.0)
        );
        assert!((a.radius_metres - 60.0).abs() < f32::EPSILON);
        b.switch(BotFeature::CombatRoam, false).expect("allowed");
        b.run_for(1.0);
        assert_eq!(super::hunt_area(&b.hunt), None, "stopped");
        b.stand(Beat::off(240.0, 0.0));
        b.switch(BotFeature::CombatRoam, true).expect("allowed");
        b.run_for(1.0);
        let moved = super::hunt_area(&b.hunt).expect("hunting again");
        assert!(
            (moved.at.1 - 34.5).abs() < 0.01,
            "a map unit east: {moved:?}"
        );
        assert!((moved.at.0 - 42.3).abs() < 0.01, "{moved:?}");
    }
}
