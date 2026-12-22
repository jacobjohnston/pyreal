//! The Rolling Death balls shed their element as they roll, and stop when they burst or go.

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::MotionDriver;
use pyreal_engine::cells::OUTSIDE;
use pyreal_engine::particles::Particles;
use pyreal_engine::rolling_death::{self as rd, Element};
use pyreal_primitives::{CellId, DataId, Frame, Position, Quat, ServerTime, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// Rolling Death's four setups and the element each sheds.
const BALLS: [(u32, Element); 4] = [
    (0x0200_0DDC, Element::Acid),
    (0x0200_0DDD, Element::Fire),
    (0x0200_0DDE, Element::Frost),
    (0x0200_0DDF, Element::Lightning),
];

fn ball(assets: &Arc<dyn AnimAssets>, setup: u32) -> MotionDriver {
    let mut d = MotionDriver::new(Arc::clone(assets));
    assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
    d.scale = 2.25;
    d.env.in_cell = true;
    d
}

/// Each setup gets its own element's effect, its pictures are made ready with it, and it is as
/// wide as the ball: Rolling Death's 0.8 m sphere at its weenie's 2.25.
#[test]
fn each_rolling_death_ball_gets_its_elements_effect() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let p = Particles::default();
    for (setup, element) in BALLS {
        let d = ball(&assets, setup);
        assert_eq!(rd::element(&d), Some(element), "{setup:08X}");
        assert!((rd::radius(&d) - 1.8).abs() < 1e-3, "{setup:08X}");
        let wanted: Vec<u32> = p.missing_sprites(&d).iter().map(|g| g.0).collect();
        assert!(
            rd::pictures(element).iter().all(|g| wanted.contains(g)),
            "{setup:08X}: {wanted:08X?}"
        );
    }
    // The thrown Ball of Fire is the same sphere, unrolled: no effect.
    assert_eq!(rd::element(&ball(&assets, 0x0200_17E0)), None);
}

/// One ball rolled at 4 m/s, gathered each frame at 60 a second; at `burst` (frames) its part
/// is hidden as its impact hides it, from `going` it dissolves as the client dissolves a piece
/// with no impact of its own (then hidden), and from `gone` it is no longer gathered (deleted).
/// Each frame: what it has shed (puffs, embers and sparks), its flames, its arcs alive and
/// the bursts flashing.
fn roll(
    assets: &Arc<dyn AnimAssets>,
    setup: u32,
    burst: Option<u32>,
    going: Option<u32>,
    gone: Option<u32>,
) -> Vec<(usize, usize, usize, usize)> {
    let mut d = ball(assets, setup);
    let mut p = Particles {
        smoke: true,
        spells: true,
        fire_bodies: true,
        ..Particles::default()
    };
    let none = (Vec::new(), Vec::new());
    let mut seen = Vec::new();
    for k in 0..360u32 {
        let t = f64::from(k) / 60.0;
        #[allow(clippy::cast_possible_truncation)]
        let frame = Frame::new(Vec3::new(30.0 + 4.0 * t as f32, 40.0, 1.8), Quat::IDENTITY);
        if Some(k) == burst {
            d.part_array.set_no_draw_internal(true);
        }
        p.show = match going {
            Some(g) if k >= g => {
                let age = f32::from(u16::try_from(k - g).unwrap_or(0)) / 60.0;
                if age >= pyreal_engine::appear::VANISH_SECONDS {
                    d.part_array.set_no_draw_internal(true);
                }
                pyreal_engine::appear::Show::Going { age }
            }
            _ => pyreal_engine::appear::Show::Whole,
        };
        d.env.position = Position::new(CellId(0x1134_0025), frame);
        d.cur_time = ServerTime(1000.0 + t);
        d.update_parts(&frame);
        p.clock = t;
        p.forget_gathered();
        if gone.is_none_or(|g| k < g) {
            p.gather(
                &d,
                OUTSIDE,
                glam::Vec3::ZERO,
                glam::Vec3::new(30.0, 30.0, 3.0),
                false,
                false,
                &none,
            );
        }
        p.rolling.step(t);
        let shed = p.rolling.puffs.len() + p.rolling.embers.len() + p.rolling.sparks.len();
        let flames = p.rolling.flames.len();
        let arcs = p
            .strikes
            .values()
            .filter(|s| t - s.born < f64::from(s.life))
            .count();
        seen.push((shed, flames, arcs, p.rolling.bursts.len()));
        // As the frame's collect does.
        p.strikes.retain(|_, s| t - s.born < f64::from(s.life));
    }
    seen
}

/// While a ball rolls it sheds and burns (or crackles); once it bursts (hidden by its impact, or
/// dissolving) it explodes once and sheds nothing more, its flames and arcs go with it, and what
/// it shed has died away within its longest life; deleted, the same without the explosion.
#[test]
fn a_rolling_death_balls_effect_ends_with_it() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    for (setup, element) in BALLS {
        for (burst, going, gone) in [
            (Some(90), None, None),
            (None, Some(90), None),
            (None, None, Some(90)),
        ] {
            let seen = roll(&assets, setup, burst, going, gone);
            let rolling = &seen[30..90];
            match element {
                Element::Lightning => {
                    assert!(
                        rolling.iter().all(|s| s.0 == 0),
                        "{setup:08X} sheds nothing"
                    );
                    assert!(rolling.iter().all(|s| s.2 > 3), "{setup:08X} crackles");
                }
                Element::Fire => {
                    assert!(
                        rolling.iter().all(|s| s.0 > 0 && s.1 > 0),
                        "{setup:08X} burns"
                    );
                }
                _ => assert!(rolling.iter().all(|s| s.0 > 0 && s.1 == 0), "{setup:08X}"),
            }
            let after = &seen[90..];
            // Its flames lick up no more and die within their second.
            assert!(
                after[1..].windows(2).all(|w| w[1].1 <= w[0].1)
                    && after[60..].iter().all(|s| s.1 == 0),
                "{setup:08X}: its flames go"
            );
            // Dissolving, its arcs dim away with it; hidden, they go at once.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let dissolved =
                (f64::from(pyreal_engine::appear::VANISH_SECONDS) * 60.0).ceil() as usize;
            let out = if going.is_some() { dissolved + 1 } else { 0 };
            // A strike already alive lives out its fraction of a second, unless the ball is hidden.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let spent = (f64::from(rd::ARC_LIFE) * 60.0).ceil() as usize + 1;
            if burst.is_some() {
                assert!(
                    after.iter().all(|s| s.2 == 0),
                    "{setup:08X}: its arcs go with it"
                );
            }
            assert!(
                after[out + spent..].iter().all(|s| s.2 == 0),
                "{setup:08X}: its arcs go"
            );
            let bursts = after.iter().map(|s| s.3).max().unwrap_or(0);
            assert_eq!(
                bursts,
                usize::from(gone.is_none()),
                "{setup:08X}: bursts once"
            );
            assert!(
                seen[..90].iter().all(|s| s.3 == 0),
                "{setup:08X}: not before"
            );
            // Its burst throws its element out in the frame it bursts, then nothing more.
            assert!(
                after[1..].windows(2).all(|w| w[1].0 <= w[0].0),
                "{setup:08X}: it sheds nothing more ({burst:?} {going:?} {gone:?})"
            );
            assert!(
                after[240..].iter().all(|s| s.0 == 0),
                "{setup:08X}: its trail dies away"
            );
        }
    }
}
