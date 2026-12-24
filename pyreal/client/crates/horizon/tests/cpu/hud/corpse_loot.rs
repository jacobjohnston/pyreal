//! The loot icon after a selected corpse's name: one picture and tooltip for each state, the count
//! in its badge, and Show Corpse Loot.

use pyreal_client_contract::view::CorpseLoot;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Relation, Target};
use pyreal_primitives::ObjectId;

use crate::Harness;

const ICONS: [&str; 3] = ["icon.loot-tied", "icon.loot-items", "icon.loot-empty"];

fn selected(name: &str, loot: Option<CorpseLoot>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        target: Some(Target {
            id: ObjectId(0x8000_0C01),
            name: name.into(),
            relation: Relation::Object,
            loot,
            ..Target::default()
        }),
        ..GameState::default()
    }
}

fn at_scale(k: f32) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = (1920.0 * k, 1080.0 * k);
    h.ui.options.scale = Some(k);
    h
}

/// The loot icons drawn this frame, by name and place.
fn icons(h: &Harness, k: f32) -> Vec<(&'static str, Rect)> {
    ICONS
        .into_iter()
        .flat_map(|name| {
            let s = h.ui.art.piece(name, k).expect("a built-in icon");
            h.list
                .quads
                .iter()
                .filter(move |q| q.tex == Some(s.tex) && q.src == s.src)
                .map(move |q| (name, q.dst))
        })
        .collect()
}

/// The badge's ground, if one is drawn.
fn badge(h: &Harness) -> Option<Rect> {
    h.list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && q.colour == pyreal_horizon::ui::GROUP_BADGE)
        .map(|q| q.dst)
}

/// The icon drawn for `state` and its tooltip.
fn shown(h: &mut Harness, state: &GameState, k: f32) -> (&'static str, String) {
    h.frame(state);
    let drawn = icons(h, k);
    assert_eq!(drawn.len(), 1, "one icon: {drawn:?}");
    let (name, r) = drawn[0];
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    let (title, lines) = h.ui.hud.shown_tip().expect("the icon's tooltip");
    assert!(lines.is_empty(), "{lines:?}");
    (name, title.to_owned())
}

#[test]
fn the_icon_and_its_tooltip_follow_the_corpse_from_unopened_to_empty() {
    for k in [1.0, 2.0] {
        let mut h = at_scale(k);
        for (loot, icon, tip, badged) in [
            (CorpseLoot::Unopened, ICONS[0], "Loot Not Opened", false),
            (
                CorpseLoot::Items(3),
                ICONS[1],
                "Loot Opened (3 Items to Loot)",
                true,
            ),
            (
                CorpseLoot::Items(1),
                ICONS[1],
                "Loot Opened (1 Item to Loot)",
                true,
            ),
            (CorpseLoot::Empty, ICONS[2], "Loot Opened (Empty)", false),
        ] {
            let state = selected("Corpse of Drudge Prowler", Some(loot));
            assert_eq!(shown(&mut h, &state, k), (icon, tip.to_owned()), "at {k}");
            assert_eq!(badge(&h).is_some(), badged, "{loot:?} at {k}");
        }
    }
}

#[test]
fn a_thing_that_is_no_corpse_has_no_loot_icon() {
    let mut h = at_scale(1.0);
    h.frame(&selected("Chest", None));
    assert_eq!(icons(&h, 1.0), []);
    assert_eq!(badge(&h), None);
}

#[test]
fn show_corpse_loot_off_leaves_the_icon_out() {
    let mut h = at_scale(1.0);
    let state = selected("Corpse of Drudge Prowler", Some(CorpseLoot::Items(3)));
    h.frame(&state);
    assert_eq!(icons(&h, 1.0).len(), 1, "on by default");
    h.ui.options.corpse_loot = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(icons(&h, 1.0), []);
    assert_eq!(badge(&h), None);
}

#[test]
fn a_long_name_is_cut_short_so_the_icon_and_a_large_count_stay_in_the_bar() {
    for k in [1.0, 2.0] {
        let mut h = at_scale(k);
        let long = "Corpse of the Most Honorable Grand Master of the Ancient Falatacot Order";
        h.frame(&selected(long, Some(CorpseLoot::Items(102))));
        let (_, icon) = icons(&h, k)[0];
        let count = badge(&h).expect("the count");
        // The target bar's width, in the middle of the screen.
        assert!(
            icon.x > 740.0 * k && count.right() <= 1180.0 * k + 0.5,
            "at {k}: {icon:?} {count:?}"
        );
        assert!(
            count.x > icon.x && count.bottom() <= icon.bottom() + 0.5,
            "at {k}: {icon:?} {count:?}"
        );
    }
}
