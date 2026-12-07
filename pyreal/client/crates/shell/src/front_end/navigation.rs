//! The Navigation window in the shell: the route open in the automation host's route editor as
//! the window shows it, and the window's asks carried to it.

use pyreal_horizon::ui::panels::navigation::{
    NavAt, NavEnd, NavKind, NavNewStep, NavPicked, NavPointView, NavRequest, NavView,
};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::route_edit::{
    self as edit, At, End, Kind, NavAsk, NewStep, NPC_CLASS, PORTAL_CLASS, VENDOR_CLASS,
};
use pyreal_plugin_host::automation::Native;

/// The commands of other bots a chat step may hold, which Hunting a route does not send.
const BOT_COMMANDS: [&str; 4] = ["/vt", "/ra", "/mt", "/ub"];

#[allow(clippy::cast_possible_truncation)]
fn narrow(v: f64) -> f32 {
    v as f32
}

fn whole(v: f64) -> u32 {
    u32::try_from(pyreal_primitives::num::to_i32(narrow(v.round()))).unwrap_or(0)
}

/// One step as the window lists it.
fn point_view(id: u64, p: &pyreal_plugin_api::Value) -> NavPointView {
    let (label, detail) = edit::step_words(p);
    let kind = match Kind::of(p) {
        Kind::Point => NavKind::Point,
        Kind::Checkpoint => NavKind::Checkpoint,
        Kind::Portal => NavKind::Portal,
        Kind::Recall => NavKind::Recall,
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
                format!("{first} is another bot's command: Hunting a route does not send it, and passes this step over.")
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
        ms: whole(ms_f),
        text,
        heading: whole(p.get("heading").as_f64().unwrap_or(0.0)) % 360,
        power: (whole(ms_f) / 10).min(100),
        shift: p.get("shift").as_bool() == Some(true),
        spell: u32::try_from(p.get("spell").as_i64().unwrap_or(0)).unwrap_or(0),
        warn,
    }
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
        pyreal_plugin_host::places::coords(p).map(|(ns, ew)| (narrow(ns), narrow(ew)))
    };
    let here = n.nav_here().and_then(|p| at(&p));
    let picked = n.nav_picked().map(|p| NavPicked {
        name: p.name.clone(),
        portal: p.class == PORTAL_CLASS,
        vendor: p.class == VENDOR_CLASS,
        person: p.class == NPC_CLASS || p.class == VENDOR_CLASS,
        placed: p.at.is_some(),
    });
    NavView {
        in_world: n.nav_here().is_some(),
        file: e.file.clone(),
        name: e.name(),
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
        NavRequest::Open(f) => NavAsk::Open(f),
        NavRequest::Save => NavAsk::Save,
        NavRequest::SaveAs(n) => NavAsk::SaveAs(n),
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
    }
}

#[cfg(test)]
mod tests {
    use pyreal_horizon::ui::panels::navigation::{NavAt, NavEnd, NavKind, NavNewStep, NavRequest};
    use pyreal_plugin_host::automation::route_edit::{At, End, NavAsk, NewStep};
    use pyreal_plugin_host::automation::Native;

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
}
