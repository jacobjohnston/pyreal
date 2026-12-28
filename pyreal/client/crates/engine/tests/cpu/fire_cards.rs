//! Bodies of fire as cards (`pyreal_engine::fire_cards`): the method, the records and the shader.

use glam::Vec3;
use pyreal_engine::body_fire::{frame, frame_by, BodyFire, FirePoint};
use pyreal_engine::diagnose::Diagnose;
use pyreal_engine::effects::Method;
use pyreal_engine::fire_cards::{
    figure, first, march, share_bits, shares, CARDS, MARCHED, MARCH_WITHIN, SPARKS,
};
use pyreal_engine::flames::FlameKind;
use pyreal_engine::renderer::source;

fn cone(at: Vec3, part: u32) -> FirePoint {
    FirePoint {
        at,
        radius: 0.2,
        height: 0.8,
        tip: 0.05,
        swirl: 0.0,
        part,
        run: Vec3::ZERO,
    }
}

fn body(points: Vec<FirePoint>) -> BodyFire {
    BodyFire {
        points,
        colour: Vec3::new(1.0, 0.5, 0.1),
        cell: 0,
        seed: 7,
        size: 0.2,
        spin: 0.0,
        object: 0,
        hearth: None,
        unlit: false,
    }
}

/// A creature's figure: flames on eight of its parts, standing at `x` east of the eye.
fn creature(x: f32) -> BodyFire {
    #[allow(clippy::cast_precision_loss)] // a few parts
    let flames = (0..8u32).map(|part| cone(Vec3::new(x, 0.0, 0.2 * part as f32), part));
    body(flames.collect())
}

/// Only Volumetric marches bodies of fire, a few, and `diagnose.txt` can ask for cards alone.
#[test]
fn only_volumetric_marches_and_a_word_asks_for_cards_alone() {
    assert_eq!(march(Method::Volumetric), MARCHED);
    assert_eq!(march(Method::Enhanced), 0);
    assert_eq!(march(Method::Original), 0);
    assert!(!Diagnose::parse("").fire_cards);
    let d = Diagnose::parse("FireCards");
    assert!(d.fire_cards);
    assert_eq!(d.words(), ["firecards"]);
}

/// A figure is a creature's fire on many parts: not a hearth's, a placed object's, a whirling
/// pillar's or a wisp's on a part or two.
#[test]
fn a_figure_burns_on_many_parts_and_stands_still() {
    assert!(figure(&creature(0.0)));
    assert!(!figure(&body(vec![cone(Vec3::ZERO, 0), cone(Vec3::Z, 1)])));
    let mut hearth = creature(0.0);
    hearth.hearth = Some(6.0);
    let mut wreath = creature(0.0);
    wreath.object = 0x7000_0001;
    let mut pillar = creature(0.0);
    pillar.spin = 2.0;
    assert!(!figure(&hearth) && !figure(&wreath) && !figure(&pillar));
}

/// The nearest few figures close by are marched, their records first; every other body is
/// marked for cards, and with none marched every body is.
#[test]
fn only_the_nearest_figures_close_by_march() {
    let mut hearth = creature(0.5);
    hearth.hearth = Some(6.0);
    let fires = [
        creature(MARCH_WITHIN + 3.0),
        creature(4.0),
        hearth,
        creature(1.0),
        creature(3.0),
        creature(2.0),
    ];
    let eye = Vec3::new(0.0, 0.0, 0.8);
    let (flames, lamps) = frame_by(&fires, &[], eye, |_| true, 256, Some(MARCHED));
    assert_eq!(lamps.len(), 5, "a hearth brings no lamp");
    let bodies: Vec<(FlameKind, f32, bool)> = flames
        .iter()
        .filter(|f| !matches!(f.kind, FlameKind::Point))
        .map(|f| (f.kind, f.base.x, f.object == CARDS))
        .collect();
    assert_eq!(
        bodies,
        [
            (FlameKind::Body, 1.0, false),
            (FlameKind::Body, 2.0, false),
            (FlameKind::Body, 3.0, false),
            (FlameKind::Hearth, 0.5, true),
            (FlameKind::Body, 4.0, true),
            (FlameKind::Body, MARCH_WITHIN + 3.0, true),
        ]
    );
    assert_eq!(first(&flames), 3 * 9);
    let (cards, _) = frame_by(&fires, &[], eye, |_| true, 256, Some(0));
    assert_eq!(first(&cards), 0);
    assert_eq!(cards.len(), flames.len());
    // The frame the character screens take marches every body.
    let (all, _) = frame(&fires, &[], eye, |_| true, 256);
    assert_eq!(first(&all), all.len());
}

/// A cone alone gives all its light; cones standing in one another share it, the more the nearer.
#[test]
fn a_lone_cone_keeps_its_light_and_covered_cones_share_it() {
    let far = shares(&[cone(Vec3::ZERO, 0), cone(Vec3::new(5.0, 0.0, 0.0), 1)]);
    assert_eq!(far, [1.0, 1.0]);
    let same = shares(&[cone(Vec3::ZERO, 0), cone(Vec3::ZERO, 1)]);
    assert!((same[0] - 0.5f32.sqrt()).abs() < 1e-5);
    let near = shares(&[cone(Vec3::ZERO, 0), cone(Vec3::new(0.2, 0.0, 0.0), 1)]);
    assert!(near[0] > same[0] && near[0] < 1.0);
    // One over the other, their flames not meeting, covers nothing.
    let over = shares(&[cone(Vec3::ZERO, 0), cone(Vec3::new(0.0, 0.0, 2.0), 1)]);
    assert_eq!(over, [1.0, 1.0]);
    assert_eq!(share_bits(1.0), 0xFFFF);
    assert_eq!(share_bits(-1.0), 0);
}

/// A frame's bodies follow its card flames, and each point's record says how far back its body's
/// is and carries its share, in bits the march leaves alone.
#[test]
fn a_points_record_finds_its_body() {
    let fires = [
        body(vec![cone(Vec3::ZERO, 0), cone(Vec3::new(0.1, 0.0, 0.0), 1)]),
        body(vec![cone(Vec3::new(9.0, 0.0, 0.0), 0)]),
    ];
    let (flames, lamps) = frame_by(
        &fires,
        &[],
        Vec3::new(0.0, -5.0, 0.0),
        |_| true,
        64,
        Some(0),
    );
    assert_eq!(lamps.len(), 2);
    let kinds: Vec<FlameKind> = flames.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [
            FlameKind::Body,
            FlameKind::Point,
            FlameKind::Point,
            FlameKind::Body,
            FlameKind::Point
        ]
    );
    assert_eq!(first(&flames), 0);
    for (i, f) in flames.iter().enumerate() {
        if f.kind == FlameKind::Point {
            let back = usize::try_from(f.spin).unwrap();
            assert_eq!(flames[i - back].kind, FlameKind::Body);
            assert!(flames[i - back + 1..i]
                .iter()
                .all(|p| p.kind == FlameKind::Point));
        }
    }
    assert!(flames[1].count < 0xFFFF && flames[2].count < 0xFFFF);
    assert_eq!(flames[4].count, 0xFFFF);
    assert_eq!(first(&[]), 0);
}

/// The cards' pixel never marches or loops: a fixed cost, two looks into the baked noise.
#[test]
fn a_fire_cards_pixel_never_loops() {
    let src = source::forward();
    let from = src.find("fn fire_card_seen(").expect("the cards' pixel");
    let seen = &src[from..from + src[from..].find("@fragment").expect("its entry point")];
    for word in ["for (", "loop {", "while "] {
        assert!(!seen.contains(word), "{word} in the cards' pixel");
    }
    assert_eq!(seen.matches("vapour_noise_at(").count(), 2);
    assert!(src.contains(&format!("const FIRE_CARD_SPARKS: u32 = {SPARKS}u;")));
    for entry in ["vs_fire_card", "fs_fire_card", "fs_fire_card_oit"] {
        assert!(src.contains(&format!("fn {entry}(")));
    }
}
