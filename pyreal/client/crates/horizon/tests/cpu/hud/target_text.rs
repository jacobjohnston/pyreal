//! The name and the health over the target bar: the two never meet, whatever their lengths.

use pyreal_horizon::ui::game::{GameState, Relation, Target};
use pyreal_horizon::ui::plates::Assessed;
use pyreal_primitives::ObjectId;

use crate::Harness;

const DUMMY: ObjectId = ObjectId(0x8000_0A11);
/// A hostile creature's name, and the health.
const NAME: u32 = 0xFFF3_D36C;
const HEALTH: u32 = 0xFFFF_FFFF;

/// The left and right ends of some letters.
type Ends = (f32, f32);

fn facing(name: &str, level: Option<u32>, health: Option<f32>, most: Option<u32>) -> GameState {
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        target: Some(Target {
            id: DUMMY,
            name: name.into(),
            level,
            relation: Relation::Hostile,
            health,
            ..Target::default()
        }),
        ..GameState::default()
    };
    state.assessed.insert(
        DUMMY,
        Assessed {
            max_health: most,
            ..Assessed::default()
        },
    );
    state
}

/// The left and right ends of the letters of `colour` over the target bar at scale `k`.
fn ends(h: &Harness, k: f32, colour: u32) -> Option<Ends> {
    h.list
        .quads
        .iter()
        .filter(|q| q.tex.is_some() && q.colour == colour)
        .map(|q| q.dst)
        .filter(|r| r.x > 735.0 * k && r.right() < 1185.0 * k)
        .filter(|r| r.y > 45.0 * k && r.bottom() < 80.0 * k)
        .map(|r| (r.x, r.right()))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The ends of the name and of the health, drawn, and the tooltip's title over the bar.
fn drawn(state: &GameState, k: f32) -> (Ends, Option<Ends>, Option<String>) {
    let mut h = Harness::with_built_in_art();
    h.screen = (1920.0 * k, 1080.0 * k);
    h.ui.options.scale = Some(k);
    h.frame(state);
    h.move_to(1000.0 * k, 70.0 * k);
    h.frame(state);
    let tip = h.ui.hud.shown_tip().map(|(title, _)| title.to_owned());
    let name = ends(&h, k, NAME).expect("the name");
    (name, ends(&h, k, HEALTH), tip)
}

#[test]
fn a_long_name_is_cut_short_before_a_large_health_and_shown_whole_in_the_tooltip() {
    let name = "Ascendant Training Dummy";
    for k in [1.0, 1.5, 2.0] {
        for level in [None, Some(275)] {
            for health in [1.0, 0.999_997] {
                let state = facing(name, level, Some(health), Some(1_000_000_000));
                let (left, right, tip) = drawn(&state, k);
                let right = right.expect("the health");
                assert!(
                    left.1 < right.0,
                    "scale {k}, {level:?}: {left:?} and {right:?}"
                );
                assert_eq!(tip.as_deref(), Some(name), "scale {k}, {level:?}");
            }
        }
    }
}

#[test]
fn a_name_with_room_beside_its_health_is_whole() {
    let short = |health, most| drawn(&facing("Drudge Prowler", Some(12), health, most), 1.0);
    let (bare, none, tip) = short(None, None);
    assert_eq!((none, tip), (None, None), "no health told, none drawn");
    for most in [None, Some(4_000)] {
        let (name, health, tip) = short(Some(0.5), most);
        assert_eq!(name, bare, "as long as with no health beside it");
        assert!(name.1 < health.expect("the health").0);
        assert_eq!(tip, None);
    }
    // With no health, a long name has the whole line.
    let long = facing("Ascendant Training Dummy", None, None, Some(1_000_000_000));
    assert_eq!(drawn(&long, 1.0).2, None);
}
