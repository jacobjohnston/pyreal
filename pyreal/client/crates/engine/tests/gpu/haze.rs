//! A spell's haze bends what is behind it without hiding it: a clear body drawn with the ice
//! stays seen through a Shock Wave's impact.

use std::sync::Arc;

use glam::Vec3;
use pyreal_animation::data::AnimAssets;
use pyreal_engine::body::Body;
use pyreal_engine::particles::Look;
use pyreal_engine::world::AssetLoader;
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::{DataId, Frame, Quat, Vec3 as DVec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

use super::engine;

/// A golem, undressed in the ice golems' pictures.
const GOLEM: DataId = DataId(0x0200_07D7);
/// A Shock Wave's piece, and its largest impact (Explode at level VI and up).
const SHOCK_WAVE: DataId = DataId(0x0200_03FA);
const SHOCK_IMPACT: DataId = DataId(0x3300_0126);

/// A pack making the golem's pictures clear, as the gem and ice golems' materials are.
fn clear_golem_pack() -> pyreal_engine::pack::EnginePack {
    let manifest = "[pack]\nname = \"Clear\"\nformat = 1\n[[material]]\n\
         texture = [\"0x050018D0\", \"0x050018D1\", \"0x050016D7\"]\nbase_color = \"b.png\"\n\
         keep_retail_picture = true\nclear = 0.7\nrefraction = 2.0\n\
         author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n";
    let pack = pyreal_art_pack::ArtPack::open(manifest, &mut |p| Err(format!("no {p}")))
        .expect("the pack opens");
    pyreal_engine::pack::EnginePack::new(Arc::new(pack))
}

fn standing(at: Vec3) -> Frame {
    Frame::new(DVec3::new(at.x, at.y, at.z), Quat::IDENTITY)
}

/// A clear golem behind a Shock Wave's impact: the shell of haze its burst throws out bends the
/// golem, and most of the golem's pixels still show it rather than the sky behind it.
#[test]
fn a_clear_body_stays_seen_through_a_shock_waves_haze() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(1.0);
    let mut loader = AssetLoader::with_pack(clear_golem_pack());
    let camera = Camera {
        position: Vec3::new(0.0, 0.0, 1.4),
        far: 100.0,
        ..Camera::default()
    };
    let light = SkyLight::default();
    let size = (240, 135);
    let frame = |engine: &mut Engine| {
        engine
            .render_to_rgba(&camera, &light, size)
            .expect("a frame")
    };
    let sky = frame(&mut engine);
    let mut golem = Body::new(
        Arc::clone(&assets),
        GOLEM,
        None,
        standing(Vec3::new(0.0, 6.0, 0.0)),
    )
    .expect("a golem");
    golem.place(&mut engine, &mut loader, &store);
    let ice = golem.instances().iter().flatten().any(|&slot| {
        engine
            .scene
            .instance(slot)
            .and_then(|i| engine.scene.mesh(i.mesh))
            .is_some_and(|m| {
                m.draws
                    .iter()
                    .any(|d| d.pipeline == pyreal_engine::scene::PipelineKind::Ice)
            })
    });
    assert!(ice, "the golem is drawn with the ice");
    let whole = frame(&mut engine);
    // The impact a metre in front of the golem's chest, a quarter of a second in: the haze alone
    // is kept, so what the golem's pixels show is the golem or the sky.
    let at = Vec3::new(0.0, 5.0, 1.4);
    let mut piece =
        Body::new(Arc::clone(&assets), SHOCK_WAVE, None, standing(at)).expect("a Shock Wave");
    assert!(
        piece.driver.play_script_id(SHOCK_IMPACT),
        "its impact plays"
    );
    let mut hazes = 0;
    for _ in 0..8 {
        piece.advance(1.0 / 30.0);
        piece.driver.update_parts(&piece.frame);
        piece.driver.update_scripts();
        piece.driver.update_particles(true);
        let _ = piece.driver.take_events();
        let _ = piece.driver.take_effects();
        engine.particles.forget_gathered();
        for g in engine.particles.missing_sprites(&piece.driver) {
            pyreal_engine::particles::prepare_sprite(&mut engine, &mut loader, &store, g);
        }
        engine.particles.gather(
            &piece.driver,
            pyreal_engine::cells::OUTSIDE,
            Vec3::ZERO,
            camera.position,
            false,
            false,
            &pyreal_engine::fountains::Pools::default(),
        );
        engine
            .particles
            .external
            .retain(|d| matches!(d.look, Look::Haze { .. }));
        hazes = engine.particles.external.len();
    }
    assert!(hazes > 0, "the impact throws out a shell of haze");
    let struck = frame(&mut engine);
    let differs = |a: &[u8; 4], b: &[u8; 4], by: u8| (0..3).any(|c| a[c].abs_diff(b[c]) > by);
    let (mut body, mut kept) = (0, 0);
    for ((s, w), h) in sky
        .as_chunks::<4>()
        .0
        .iter()
        .zip(whole.as_chunks::<4>().0)
        .zip(struck.as_chunks::<4>().0)
    {
        if differs(w, s, 24) {
            body += 1;
            kept += usize::from(differs(h, s, 12));
        }
    }
    assert!(body > 400, "the golem covers {body} pixels");
    assert!(
        kept * 10 >= body * 6,
        "{kept} of the golem's {body} pixels still show it through the haze"
    );
}
