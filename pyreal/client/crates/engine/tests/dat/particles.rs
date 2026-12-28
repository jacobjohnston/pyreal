//! A scripted object's particles step as the client's scene steps them.

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::MotionDriver;
use pyreal_dat::DbType;
use pyreal_engine::cells::OUTSIDE;
use pyreal_engine::particles::{script_sprites, Particles};
use pyreal_primitives::{CellId, DataId, Frame, Position, Quat, ServerTime, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// The first setup (by id) whose default script starts emitters that never stop: a torch's, a
/// brazier's flame.
fn scripted_setup(assets: &dyn AnimAssets, store: &pyreal_dat::RetailDatStore) -> DataId {
    store
        .ids_of(DbType::Setup)
        .into_iter()
        .find(|&id| {
            assets
                .setup(id)
                .and_then(|s| s.default_script)
                .is_some_and(|s| !script_sprites(assets, s).is_empty())
        })
        .expect("a setup whose default script starts emitters")
}

/// A scripted static, stepped by the engine's particles over three seconds of frames, holds the
/// same particles (place, scale and translucency, slot by slot) as a motion driver stepped the
/// way the client's scene steps a scripted static (`EmitterHost`: parts placed, scripts run,
/// particles updated, ramps advanced); and its particles change from frame to frame.
#[test]
fn a_scripted_objects_particles_step_as_the_clients_do() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let setup = scripted_setup(&*assets, &store);
    let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);

    let mut engine = Particles {
        assets: Some(Arc::clone(&assets)),
        ..Particles::default()
    };
    assert!(engine.spawn(setup, frame, 1.0, OUTSIDE, 7), "{setup}");

    let mut client = MotionDriver::new(Arc::clone(&assets));
    assert!(client.set_setup(assets.setup(setup).expect("the setup")));
    client.env.in_cell = true;
    client.env.position = Position::new(CellId(0), frame);
    client.update_parts(&frame);

    let eye = glam::Vec3::new(31.0, 41.0, 13.0);
    let mut seen: Vec<Vec<(f32, f32, f32, f32)>> = Vec::new();
    for k in 0..90 {
        let now = 1000.0 + f64::from(k) / 30.0;
        engine.step(now, eye);
        client.cur_time = ServerTime(now);
        client.update_parts(&frame);
        client.update_scripts();
        client.update_particles(true);
        client.update_fp_hooks();

        let host = &engine.hosts[0].driver.particles;
        assert_eq!(host.len(), client.particles.len(), "emitters at frame {k}");
        for (a, b) in host.iter().zip(client.particles.iter()) {
            assert_eq!(a.particles, b.particles, "particles at frame {k}");
        }
        seen.push(
            client
                .particles
                .iter()
                .flat_map(|e| e.live())
                .map(|p| {
                    (
                        p.frame.origin.x,
                        p.frame.origin.y,
                        p.frame.origin.z,
                        p.scale,
                    )
                })
                .collect(),
        );
    }
    let live: usize = client.particles.iter().map(|e| e.live().count()).sum();
    assert!(live > 0, "{setup}: no live particles");
    assert!(
        seen.windows(2).filter(|w| w[0] != w[1]).count() > 30,
        "{setup}: its particles hardly changed"
    );
}

/// A server's portal (setup 0x020001B3, Holtburg's) is its default script's swirl, its one part's
/// picture wholly clipped away: stepped as a moving object's particles are, the swirl lives.
#[test]
fn a_portals_swirl_lives_when_stepped_as_a_moving_object() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let engine = Particles {
        assets: Some(Arc::clone(&assets)),
        ..Particles::default()
    };
    let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
    let mut portal = MotionDriver::new(Arc::clone(&assets));
    assert!(portal.set_setup(assets.setup(DataId(0x0200_01B3)).expect("the portal")));
    portal.env.in_cell = true;
    portal.env.position = Position::new(CellId(0), frame);
    let at = glam::Vec3::new(30.0, 40.0, 12.0);
    let eye = glam::Vec3::new(30.0, 30.0, 13.0);
    for k in 0..90 {
        portal.cur_time = ServerTime(1000.0 + f64::from(k) / 30.0);
        portal.update_parts(&frame);
        portal.update_scripts();
        engine.step_object(&mut portal, at, eye);
    }
    let live: usize = portal.particles.iter().map(|e| e.live().count()).sum();
    assert!(live >= 6, "the swirl's particles: {live}");
}

/// A brazier's and a tower top's beds of fire (retail's billowing fire puffs) are drawn as their
/// puffs, not as flame cards, while a street torch keeps its drawn flame; the puff picture is
/// fire and a lamp's soft glow picture is not, so a glow's emitters keep their retail look.
#[test]
fn beds_of_fire_burn_as_puffs_and_torches_as_flames() {
    use pyreal_engine::flames::examine;
    let store = pyreal_dat::testing::open_store_or_fail();
    for bed in [0x0200_0624, 0x0200_0485, 0x0200_05AE] {
        let flames = examine(&store, DataId(bed));
        assert!(!flames.is_empty(), "{bed:#X} burns");
        assert!(
            flames.iter().all(|f| !f.kind.carded()),
            "{bed:#X}: {flames:?}"
        );
    }
    let torch = examine(&store, DataId(0x0200_05D8));
    assert!(
        !torch.is_empty() && torch.iter().all(|f| f.kind.carded()),
        "{torch:?}"
    );
    let fire = |g: u32| pyreal_engine::body_fire::fire_picture(&store, DataId(g));
    assert!(fire(0x0100_0FF4).is_some(), "the fire puff is fire");
    assert!(fire(0x0100_16FD).is_none(), "a lamp's glow is not fire");
}

/// Broad glows are not flames: the dungeons' warm haze 0x02000694 (an invisible marker whose glow
/// swells to metres as it drifts), the swirling orbs 0x02000BF3 and 0x02000C1B and the floor's
/// sheet of light 0x020007EA burn nowhere, and a glow with no light of its own lights steadily.
/// A wall torch keeps its flame and flickering light, and a fire bed's puffs stay fire.
#[test]
fn broad_glows_burn_nowhere_and_light_steadily() {
    use pyreal_engine::flames;
    use pyreal_engine::lamps::{self, Flicker};
    let store = pyreal_dat::testing::open_store_or_fail();
    for glow in [0x0200_0694, 0x0200_0BF3, 0x0200_0C1B, 0x0200_07EA] {
        assert!(
            flames::examine(&store, DataId(glow)).is_empty(),
            "{glow:#X}"
        );
    }
    let haze = lamps::examine(&store, DataId(0x0200_0694));
    assert!(
        !haze.is_empty() && haze.iter().all(|l| l.flicker == Flicker::Steady),
        "{haze:?}"
    );
    let torch = DataId(0x0200_039C);
    assert!(flames::examine(&store, torch)
        .iter()
        .any(|f| f.kind.carded()));
    let lit = lamps::examine(&store, torch);
    assert!(lit.iter().any(|l| l.flicker == Flicker::Flame), "{lit:?}");
    assert!(
        !flames::examine(&store, DataId(0x0200_16F9)).is_empty(),
        "a fire bed burns"
    );
}

/// A hearth's bed of fire (the arrival hall's fireplace 0x0200034D in the Training Academy, and
/// its twin 0x02000344) burns as a body of fire on its coals: two rows of flames across its bed,
/// the middle ones tallest, flickering with its lamp, which stands for its light. The same emitter
/// on a campfire or tower top (0x02000485, which burns as a forge's fire only placed in a forge's
/// mouth), the braziers, the hanging coal baskets 0x0200034C and 0x02000346, the lava shrine
/// 0x020007CB and the volcano's fire 0x02000840 stay beds of fire puffs.
#[test]
fn hearths_burn_as_bodies_of_fire_and_other_beds_as_puffs() {
    use pyreal_engine::body_fire;
    use pyreal_engine::flames::{examine, FlameKind};
    let store = pyreal_dat::testing::open_store_or_fail();
    for hearth in [0x0200_034D, 0x0200_0344] {
        let flames = examine(&store, DataId(hearth));
        assert!(
            flames.len() == 1 && flames[0].kind == FlameKind::Hearth,
            "{hearth:#X}: {flames:?}"
        );
        let s = flames[0];
        assert!(!s.kind.carded(), "{hearth:#X} has no flame card");
        assert!((s.bed.x - 0.6).abs() < 1e-3, "its bed spreads 0.6 m: {s:?}");
        assert!(s.bed.y > 0.2 && (0.8..1.4).contains(&s.bed.z), "{s:?}");
        assert!(
            s.tint.x >= s.tint.y && s.tint.y >= s.tint.z,
            "orange: {s:?}"
        );
        let fire = body_fire::hearth(&s, &glam::Affine3A::IDENTITY, 3, 7, 42, 12.0);
        assert_eq!(
            (fire.hearth, fire.seed, fire.object, fire.cell),
            (Some(12.0), 42, 7, 3)
        );
        assert_eq!(fire.points.len(), 9);
        for p in &fire.points {
            assert!(p.at.z < s.offset.z, "its flames stand on its coals: {p:?}");
            assert!((p.at - s.offset).truncate().length() <= s.bed.x, "{p:?}");
        }
        let tallest = fire.points.iter().map(|p| p.height).fold(0.0, f32::max);
        let ends = fire.points[0].height.max(fire.points[4].height);
        assert!(tallest > ends, "its middle licks highest");
        // Drawn as a hearth's body, which brings no lamp: its own lamp lights the room.
        let (records, lamps) = body_fire::frame(
            std::slice::from_ref(&fire),
            &[],
            glam::Vec3::new(0.0, -4.0, 1.0),
            |_| true,
            64,
        );
        assert_eq!(records[0].kind, FlameKind::Hearth);
        assert_eq!(
            (records[0].count, records[0].spin, records[0].seed),
            (9, 12, 42)
        );
        assert!(lamps.is_empty(), "{lamps:?}");
    }
    for bed in [
        0x0200_0485,
        0x0200_0624,
        0x0200_05AE,
        0x0200_034C,
        0x0200_0346,
        0x0200_07CB,
        0x0200_0840,
    ] {
        let flames = examine(&store, DataId(bed));
        assert!(
            flames.iter().any(|f| f.kind == FlameKind::Brazier)
                && flames.iter().all(|f| f.kind != FlameKind::Hearth),
            "{bed:#X}: {flames:?}"
        );
    }
}

/// The Holtburg casino's two fireplaces, cold coals in retail, burn the Academy hearth's fire:
/// each stands in its room, burns nothing of its own, the fire stands over its coals and its light
/// before them, out of the mouth at -x where 2005's glow stood.
#[test]
fn the_casinos_cold_fireplaces_burn_on_their_coals() {
    use pyreal_assets::{Decode, GfxObj};
    use pyreal_engine::flames::{self, FlameKind, LIT_HEARTHS};
    let store = pyreal_dat::testing::open_store_or_fail();
    let fire = flames::examine(&store, DataId(0x0200_034D))
        .into_iter()
        .find(|f| f.kind == FlameKind::Hearth)
        .expect("the Academy hearth's fire");
    assert_eq!(LIT_HEARTHS.len(), 2);
    for h in LIT_HEARTHS {
        let d = pyreal_world_data::env_cells::EnvCellLoader::new()
            .load_cell(&store, CellId(h.cell))
            .unwrap_or_else(|| panic!("room {:#010X} loads", h.cell));
        assert!(
            d.cell.static_objects.iter().any(|o| o.id.0 == h.model),
            "{:#010X} places {:#010X}",
            h.cell,
            h.model
        );
        assert!(flames::examine(&store, DataId(h.model)).is_empty());
        assert_eq!(flames::lit_hearth(h.cell, h.model), Some(h));
        // The coals: the model's luminous faces.
        let bytes = store
            .read_typed(DbType::GfxObj, DataId(h.model))
            .expect("the fireplace");
        let g = GfxObj::decode_payload_in(store.era_of(DataId(h.model)), DataId(h.model), &bytes)
            .expect("the fireplace decodes");
        let coal = g
            .surfaces
            .iter()
            .position(|s| s.0 == 0x0800_01CB)
            .expect("the coals' surface");
        let (mut lo, mut hi) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
        for p in g
            .polygons
            .iter()
            .filter(|p| usize::from(p.pos_surface) == coal)
        {
            for &i in &p.vertex_ids {
                let v = g.vertex_array.vertices[usize::from(i)].position;
                let v = glam::Vec3::new(v.x, v.y, v.z);
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        let at = h.frame().transform_point3(fire.offset);
        assert!(
            (lo.x..=hi.x).contains(&at.x) && (lo.y..=hi.y).contains(&at.y),
            "{at} over the coals {lo}..{hi}"
        );
        assert!(
            (hi.z + 0.1..=hi.z + 0.5).contains(&at.z),
            "{at} just over the coals {lo}..{hi}"
        );
        for l in pyreal_engine::lamps::examine(&store, DataId(h.burns_as)) {
            let lit = h.frame().transform_point3(l.offset);
            assert!(
                lit.x < lo.x && lit.y.abs() < 0.5,
                "{lit} before the coals {lo}..{hi}"
            );
        }
    }
    assert!(flames::lit_hearth(0xA9B2_0113, 0x0200_034D).is_none());
    assert!(flames::lit_hearth(0xA9B4_0113, 0x0100_0A2F).is_none());
}

/// A hearth's fire throws its own warm light from its coals onto its firebox, hearthstones and the
/// floor before it: a share of its lamp's, reaching a few metres and flickering on its seed.
#[test]
fn a_hearths_coals_light_round_it() {
    use pyreal_engine::lamps::{Flicker, LampKind};
    let store = pyreal_dat::testing::open_store_or_fail();
    let s = pyreal_engine::flames::examine(&store, DataId(0x0200_034D))[0];
    let glow = pyreal_engine::body_fire::hearth_lamp(
        &s,
        &glam::Affine3A::IDENTITY,
        3,
        7,
        (42, 12.0, 100.0),
    );
    assert_eq!(
        (glow.kind, glow.flicker, glow.seed),
        (LampKind::Flame, Flicker::Flame, 42)
    );
    assert_eq!((glow.cell, glow.object), (3, 7));
    assert!((glow.range - 4.5).abs() < 1e-3, "{glow:?}");
    assert!(
        (glow.retail.truncate().max_element() - 30.0).abs() < 1e-3,
        "a share of its lamp's: {glow:?}"
    );
    assert!(glow.position.z < s.offset.z && glow.position.z > s.offset.z - s.bed.y);
    assert!(
        glow.colour.x > glow.colour.y && glow.colour.y > glow.colour.z,
        "{glow:?}"
    );
}

/// A torch's flame of another colour than fire's (retail's torch flame recoloured) burns as a
/// flame of its colour: the Training Academy's blue pole torch 0x020009A3, the dungeons' blue
/// torches 0x020011F8 and 0x020005C1, the green 0x020005C0 and the violet 0x02001A7D, each
/// flickering with its lamp. Fire's own torches carry no colour, and a lamp's blue glow and the
/// fire puff are not torch flames.
#[test]
fn coloured_torches_burn_as_flames_of_their_colour() {
    use pyreal_engine::flames::{self, FlameKind};
    use pyreal_engine::lamps::{self, Flicker};
    let store = pyreal_dat::testing::open_store_or_fail();
    let blue = |c: glam::Vec3| c.z > 0.99 && c.x < 0.5 && c.y < 0.6;
    let green = |c: glam::Vec3| c.y > 0.99 && c.x < 0.5 && c.z < 0.6;
    let violet = |c: glam::Vec3| c.z > 0.99 && c.x > c.y;
    let coloured: [(u32, &dyn Fn(glam::Vec3) -> bool); 5] = [
        (0x0200_09A3, &blue),
        (0x0200_11F8, &blue),
        (0x0200_05C1, &blue),
        (0x0200_05C0, &green),
        (0x0200_1A7D, &violet),
    ];
    for (id, hue) in coloured {
        let f = flames::examine(&store, DataId(id));
        assert_eq!(f.len(), 1, "{id:#X}: {f:?}");
        assert_eq!(f[0].kind, FlameKind::Torch, "{id:#X}");
        assert!(hue(f[0].tint), "{id:#X}: {:?}", f[0].tint);
        let lit = lamps::examine(&store, DataId(id));
        assert!(
            lit.iter().any(|l| l.flicker == Flicker::Flame),
            "{id:#X}: {lit:?}"
        );
        let placed = flames::place(&f[0], &glam::Affine3A::IDENTITY, 0, id, &[]);
        assert_ne!(placed.colour, 0, "{id:#X}");
        let bytes = flames::flame_bytes(&placed, true);
        assert_eq!(bytes[28..32], placed.colour.to_le_bytes(), "{id:#X}");
    }
    for id in [
        0x0200_05D8,
        0x0200_026E,
        0x0200_01E5,
        0x0200_0DB6,
        0x0200_039C,
    ] {
        let f = flames::examine(&store, DataId(id));
        assert!(!f.is_empty(), "{id:#X}");
        for s in &f {
            assert_eq!(s.tint, glam::Vec3::ZERO, "{id:#X}: fire's own");
            let placed = flames::place(s, &glam::Affine3A::IDENTITY, 0, id, &[]);
            assert_eq!(placed.colour, 0, "{id:#X}");
        }
    }
    let torch = |g: u32| pyreal_engine::body_fire::torch_picture(&store, DataId(g));
    assert!(torch(0x0100_174C).is_some(), "the blue torch flame");
    assert!(torch(0x0100_1749).is_none(), "a lamp's blue glow");
    assert!(torch(0x0100_0FF4).is_none(), "the fire puff");
}

/// A torch whose flame retail grows larger than its usual torch flame burns taller: the Training
/// Academy's blue pole torch 0x020009A3 (to 5.4 of the usual 3) and the tall torch 0x02000AA0 (to
/// 7.5), less than in proportion since retail's puffs fade as they grow. Other torches and beds
/// of fire stand as they did.
#[test]
fn a_torch_burns_as_tall_as_retail_grows_its_flame() {
    use pyreal_engine::flames;
    let store = pyreal_dat::testing::open_store_or_fail();
    let grow = |id: u32| {
        let f = flames::examine(&store, DataId(id));
        assert!(!f.is_empty(), "{id:#X}");
        f[0].grow
    };
    assert!((grow(0x0200_09A3) - 1.8_f32.sqrt()).abs() < 1e-3);
    assert!((grow(0x0200_0AA0) - 2.5_f32.sqrt()).abs() < 1e-3);
    for id in [
        0x0200_11F8,
        0x0200_05C0,
        0x0200_026E,
        0x0200_0DB6,
        0x0200_0B8D,
        0x0200_0624,
        0x0200_034D,
    ] {
        assert!((grow(id) - 1.0).abs() < 1e-6, "{id:#X}");
    }
    let s = flames::examine(&store, DataId(0x0200_09A3))[0];
    let placed = flames::place(&s, &glam::Affine3A::IDENTITY, 0, 0, &[]);
    assert!(
        (placed.height - 0.32 * 1.8_f32.sqrt()).abs() < 1e-3,
        "{placed:?}"
    );
}

/// The objects room `cell` places, each where (its block's space).
fn cell_objects(store: &pyreal_dat::RetailDatStore, cell: u32) -> Vec<(u32, glam::Affine3A)> {
    use pyreal_assets::Decode;
    let id = DataId(cell);
    let bytes = store.read_typed(DbType::Cell, id).expect("the cell");
    let room = pyreal_assets::world::EnvCell::decode_payload_in(store.era_of(id), id, &bytes)
        .expect("a room");
    room.static_objects
        .iter()
        .map(|o| {
            let (r, p) = (o.frame.rotation, o.frame.origin);
            let at = glam::Affine3A::from_rotation_translation(
                glam::Quat::from_xyzw(r.x, r.y, r.z, r.w),
                glam::Vec3::new(p.x, p.y, p.z),
            );
            (o.id.0, at)
        })
        .collect()
}

/// The Training Academy smithy's forge 0x0200033C (cell 0x7F0301F6) burns the bed of fire placed
/// in its mouth (0x02000485, a campfire's) as a body of fire shaped to its firebox: rows of flames
/// across its coals, inside its walls, tallest at its mouth where its roof is highest, flickering
/// with the fire's lamp, and its coals light its firebox and the floor before it. A cauldron's
/// tripod (0x02000345) is no forge, and the growing fire puffs 0x02001681 in a forge stay puffs.
#[test]
fn a_forges_fire_burns_in_its_firebox() {
    use pyreal_engine::body_fire;
    use pyreal_engine::flames::{examine, forge_of, FlameKind, FORGES};
    use pyreal_engine::lamps::{Flicker, LampKind};
    let store = pyreal_dat::testing::open_store_or_fail();
    let objects = cell_objects(&store, 0x7F03_01F6);
    let find = |id: u32| objects.iter().find(|(o, _)| *o == id).expect("placed").1;
    let (fire_at, forge_at) = (find(0x0200_0485), find(0x0200_033C));
    let s = examine(&store, DataId(0x0200_0485))[0];
    assert_eq!(s.kind, FlameKind::Brazier, "a bed of fire puffs on its own");
    let forges = [(0x0200_033C, forge_at)];
    let (forge, there) = forge_of(&s, &fire_at, &forges).expect("it burns in the forge");
    assert_eq!((forge.setup, there), (0x0200_033C, forge_at));
    let fire = body_fire::forge(&s, forge, &there, 3, 7, 42, 12.0);
    assert_eq!(
        (fire.hearth, fire.seed, fire.object, fire.cell),
        (Some(12.0), 42, 7, 3)
    );
    let inside = there.inverse();
    let run = (forge.mouth - forge.back).truncate();
    for p in &fire.points {
        let q = inside.transform_point3(p.at);
        let ahead = (q - forge.back).truncate().dot(run.normalize());
        assert!(
            (0.0..run.length()).contains(&ahead) && q.x.abs() + p.radius < forge.mouth_half,
            "in its firebox: {q:?}"
        );
        assert!((q.z - forge.mouth.z).abs() < 0.1, "on its coals: {q:?}");
        // Up into its roof, which hides their tips, and no further.
        assert!(p.height < forge.mouth_roof * 2.0, "{p:?}");
    }
    let front = fire.points.first().expect("flames").height;
    let back = fire.points.last().expect("flames").height;
    assert!(front > back, "it licks highest at its mouth");
    let (records, lamps) = body_fire::frame(
        std::slice::from_ref(&fire),
        &[],
        there.transform_point3(glam::Vec3::new(0.0, -4.0, 1.5)),
        |_| true,
        64,
    );
    assert_eq!(
        records[0].kind,
        FlameKind::Hearth,
        "drawn as a hearth's fire"
    );
    assert!(lamps.is_empty(), "{lamps:?}");
    let glow = body_fire::forge_lamp(forge, &there, 3, 7, 42);
    assert_eq!(
        (glow.kind, glow.flicker, glow.seed, glow.cell, glow.object),
        (LampKind::Flame, Flicker::Flame, 42, 3, 7)
    );
    let g = inside.transform_point3(glow.position);
    assert!(
        (forge.back.y.min(forge.mouth.y)..forge.back.y.max(forge.mouth.y)).contains(&g.y)
            && g.z > forge.mouth.z,
        "over its coals: {g:?}"
    );
    // A cauldron's tripod is no forge, and puffs that grow are no bed on coals.
    let tripod = cell_objects(&store, 0x0144_0139);
    let near = |id: u32| tripod.iter().find(|(o, _)| *o == id).expect("placed").1;
    assert!(forge_of(&s, &near(0x0200_0485), &[(0x0200_0345, near(0x0200_0345))]).is_none());
    let forge_cell = cell_objects(&store, 0x005F_0185);
    let at = |id: u32| forge_cell.iter().find(|(o, _)| *o == id).expect("placed").1;
    let billows = examine(&store, DataId(0x0200_1681))[0];
    assert!(forge_of(
        &billows,
        &at(0x0200_1681),
        &[(0x0200_033C, at(0x0200_033C))]
    )
    .is_none());
    assert!(FORGES.iter().all(|f| f.setup != 0x0200_0345));
}

/// The Training Academy kitchen's fire pit 0x02000354 (cell 0x7F03032A), a ring of stones round a
/// mound of coals under a cauldron's tripod, burns the bed of fire placed on it (0x02000485) as a
/// body of fire on its coals: a flame in the middle and a ring round it, the middle tallest, drawn
/// as a hearth's, and its coals light round it. So does one standing at a pit's edge (0x01440139).
#[test]
fn a_fire_pits_fire_burns_on_its_coals() {
    use pyreal_engine::body_fire;
    use pyreal_engine::flames::{examine, firebox_of, holds_fire, Firebox, FlameKind};
    use pyreal_engine::lamps::{Flicker, LampKind};
    let store = pyreal_dat::testing::open_store_or_fail();
    let s = examine(&store, DataId(0x0200_0485))[0];
    for cell in [0x7F03_032A, 0x0144_0139] {
        let objects = cell_objects(&store, cell);
        let find = |id: u32| objects.iter().find(|(o, _)| *o == id).expect("placed").1;
        let holders: Vec<_> = objects
            .iter()
            .filter(|(id, _)| holds_fire(*id))
            .copied()
            .collect();
        let pit_at = find(0x0200_0354);
        let (b, there) = firebox_of(&s, &find(0x0200_0485), &holders).expect("it burns on the pit");
        let Firebox::Pit(pit) = b else {
            panic!("{cell:#X}: a pit's, not {b:?}");
        };
        assert_eq!((pit.setup, there), (0x0200_0354, pit_at));
        let (fire, glow) = body_fire::in_firebox(&s, b, &there, 3, 7, (42, 12.0));
        assert_eq!(
            (fire.hearth, fire.seed, fire.object, fire.cell),
            (Some(12.0), 42, 7, 3)
        );
        let inside = there.inverse();
        for p in &fire.points {
            let q = inside.transform_point3(p.at) - pit.coals;
            assert!(
                q.truncate().length() <= pit.radius && p.radius < pit.radius,
                "on its coals: {q:?}"
            );
            assert!(q.z <= 0.0 && q.z > -0.1, "its feet in its coals: {q:?}");
        }
        let middle = fire.points[0].height;
        assert!(
            fire.points[1..].iter().all(|p| p.height < middle),
            "its middle licks highest"
        );
        let (records, _) = body_fire::frame(
            std::slice::from_ref(&fire),
            &[],
            there.transform_point3(glam::Vec3::new(0.0, -3.0, 1.5)),
            |_| true,
            64,
        );
        assert_eq!(records[0].kind, FlameKind::Hearth);
        assert_eq!(
            (glow.kind, glow.flicker, glow.seed),
            (LampKind::Flame, Flicker::Flame, 42)
        );
        assert!(
            inside.transform_point3(glow.position).z > pit.coals.z,
            "over its coals"
        );
    }
    // A cauldron's tripod alone is no firebox.
    assert!(!holds_fire(0x0200_0345));
}

/// A dungeon's steam vent 0x02000AB4 swarms its puffs about a slow rise (retail's swarm swings
/// them by `b` and `c` about `a`'s path), so its steam is steam, not a frost elemental's sinking
/// snow; drawn as thin as retail's puffs, born three quarters clear. Its room's purple haze
/// 0x02000695 is a haze, and a torch's flame is neither.
#[test]
fn a_vents_steam_rises_thinly_and_a_rooms_haze_is_haze() {
    use pyreal_engine::puffs::{placed_kind, vent_strength, HAZE, STEAM};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let kind = |emitter: u32, picture: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        (placed_kind(&store, DataId(picture), &e), e)
    };
    let (steam, vent) = kind(0x3200_01AE, 0x0100_0FC3);
    assert_eq!(steam, Some(STEAM), "the vent's steam");
    let thin = vent_strength(&vent);
    assert!((thin - 0.25).abs() < 1e-3, "{thin}");
    let (haze, _) = kind(0x3200_0406, 0x0100_192E);
    assert_eq!(haze, Some(HAZE), "the purple haze");
    let (torch, _) = kind(0x3200_002F, 0x0100_1689);
    assert_eq!(torch, None, "a torch's flame");
}

/// The Emissary of Asheron's body 0x020009BB is a few small glows (emitters 0x32000586 and
/// 0x32000587, picture 0x0100205C, grey with a cold cast) that retail draws as pictures: no frost
/// mist, nor any other volume. A pillar of frost 0x020009DD's big cold puffs stay frost.
#[test]
fn the_emissarys_small_cold_glows_are_no_frost_mist() {
    use pyreal_engine::puffs::{placed_kind, FROST};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let kind = |emitter: u32, picture: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        placed_kind(&store, DataId(picture), &e)
    };
    assert!(pyreal_engine::lamps::tone(&store, DataId(0x0100_205C)).cool);
    for emitter in [0x3200_0586, 0x3200_0587] {
        assert_eq!(kind(emitter, 0x0100_205C), None, "{emitter:#010X}");
    }
    assert_eq!(
        kind(0x3200_05B2, 0x0100_10A3),
        Some(FROST),
        "the pillar's mist"
    );
}

/// Asheron's spirits (setup 0x020009BB, the Emissary of Asheron's body) are figures of light: their
/// glows 0x0100205C are drawn as light, and light nothing round them. A Glacial Knight's chest glow
/// of the same picture (0x02001482) stays its picture.
#[test]
fn an_emissary_is_a_figure_of_light_that_lights_nothing() {
    use pyreal_engine::particles::Look;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let picture = pyreal_engine::glow::SPIRIT_PICTURE;
    let drawn = |setup: u32| -> (Vec<Look>, usize) {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
        d.env.in_cell = true;
        let mut p = Particles {
            smoke: true,
            ..Particles::default()
        };
        p.sprites.insert(
            picture,
            Some(pyreal_engine::particles::Sprite {
                mesh: pyreal_engine::scene::MeshId(0),
                draws: Vec::new(),
                cards: Vec::new(),
                mode: 0,
                reach: 100.0,
                tone: pyreal_engine::lamps::Tone::default(),
                size: 0.5,
                colour: glam::Vec3::splat(0.05),
                slender: false,
                half: 0.5,
                bound: 1.0,
                fire: None,
                glow: None,
                soft: false,
                beam: None,
                spark: None,
            }),
        );
        let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
        for k in 0..120 {
            d.env.position = Position::new(CellId(0x1134_0025), frame);
            d.cur_time = ServerTime(1000.0 + f64::from(k) / 60.0);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
        }
        let none = (Vec::new(), Vec::new());
        p.gather(
            &d,
            OUTSIDE,
            glam::Vec3::ZERO,
            glam::Vec3::new(30.0, 35.0, 13.0),
            false,
            false,
            &none,
        );
        let looks = p
            .external
            .iter()
            .filter(|x| x.sprite == picture)
            .map(|x| x.look)
            .collect();
        (looks, p.glow_lamps.len())
    };
    let (spirit, lamps) = drawn(0x0200_09BB);
    assert!(!spirit.is_empty(), "its glows show");
    assert!(
        spirit.iter().all(|l| matches!(l, Look::Glow(_))),
        "{spirit:?}"
    );
    assert_eq!(lamps, 0, "it lights nothing");
    let (knight, _) = drawn(0x0200_1482);
    assert!(!knight.is_empty(), "the knight's glow shows");
    assert!(
        knight.iter().all(|l| !matches!(l, Look::Glow(_))),
        "{knight:?}"
    );
}

/// A dungeon's mist 0x02000401 (emitter 0x3200013A, wide grey puffs that add their light, born
/// three quarters clear) is a veil, drawn at retail's strength. The vent's steam of the same
/// picture stays steam, and a mist of puffs that shrink or a torch's flame is no veil.
#[test]
fn a_dungeons_mist_is_a_veil_and_steam_and_flames_are_not() {
    use pyreal_engine::particles::placed_veil;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let veil = |emitter: u32, picture: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        placed_veil(&store, DataId(picture), &e)
    };
    for e in [
        0x3200_013A,
        0x3200_0138,
        0x3200_013C,
        0x3200_013D,
        0x3200_013F,
    ] {
        assert!(veil(e, 0x0100_0FC3), "{e:#010X}");
    }
    assert!(!veil(0x3200_01AE, 0x0100_0FC3), "the vent's steam");
    assert!(!veil(0x3200_0012, 0x0100_0FC3), "puffs that shrink");
    assert!(!veil(0x3200_002F, 0x0100_1689), "a torch's flame");
}

/// A pool's small wisps (0x0200086B's emitter 0x320004B3 and 0x3200027B, the mist's picture
/// 0x01000FC3 grown to half a metre) are steam: they rise by their `a` alone, as their particle
/// type moves them, and show from their birth. A vent's steam is no pool, and a small cold puff
/// (0x32000585, a spirit's) is still no frost.
#[test]
fn a_pools_small_wisps_are_steam_shown_from_their_birth() {
    use pyreal_engine::puffs::{is_pool, placed_alpha, placed_kind, STEAM};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let emitter = |id: u32| assets.emitter_info(DataId(id)).expect("the emitter");
    for id in [0x3200_04B3, 0x3200_027B] {
        let e = emitter(id);
        assert_eq!(
            placed_kind(&store, DataId(0x0100_0FC3), &e),
            Some(STEAM),
            "{id:#010X}"
        );
        assert!(is_pool(&e), "{id:#010X}");
    }
    let pool = emitter(0x3200_04B3);
    assert!(
        placed_alpha(&pool, 1.0, 0.05, false) > 0.9,
        "a wisp shows at once"
    );
    let vent = emitter(0x3200_01AE);
    assert!(!is_pool(&vent), "the vent's steam");
    assert!(
        placed_alpha(&vent, 1.0, 0.05, false) < 0.1,
        "a vent's puff swells into being"
    );
    assert_eq!(
        placed_kind(&store, DataId(0x0100_205C), &emitter(0x3200_0585)),
        None
    );
}

/// Every emitter blowing the dungeons' green gas (picture 0x01000FF9: the vents 0x02000AB3 and
/// 0x02000AB4, 0x0200028D's, the gas pits 0x02000994) is drawn as gas, and no other laid-over
/// puffs are: a coal basket's smoke, a brown dust, a waterfall's spray.
#[test]
fn a_vents_green_gas_is_gas_and_other_laid_over_puffs_are_not() {
    use pyreal_engine::puffs::{placed_kind, GAS, STEAM};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let kind = |emitter: u32, picture: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        placed_kind(&store, DataId(picture), &e)
    };
    for e in [
        0x3200_0010,
        0x3200_01AB,
        0x3200_01AC,
        0x3200_01AD,
        0x3200_055A,
        0x3200_074B,
        0x3200_074C,
        0x3200_0760,
    ] {
        assert_eq!(kind(e, 0x0100_0FF9), Some(GAS), "{e:#010X}");
    }
    assert_eq!(
        kind(0x3200_01AE, 0x0100_0FC3),
        Some(STEAM),
        "the vent's steam"
    );
    assert_eq!(
        kind(0x3200_01B0, 0x0100_0FBF),
        None,
        "a coal basket's smoke"
    );
    assert_eq!(kind(0x3200_021D, 0x0100_1318), None, "brown dust");
    assert_eq!(kind(0x3200_04A2, 0x0100_109E), None, "a waterfall's spray");
}

/// A green brazier's flame (0x020005B5's 0x3200039E, retail's flame puff recoloured) is drawn as
/// retail's pictures, not as an acid cloud; an acid elemental's (0x02000BEE's 0x3200066E) and a
/// placed acid cloud's (0x02000BF7's 0x3200067D) still are. A rift's green balls are light.
#[test]
fn a_green_braziers_flame_is_no_acid_cloud() {
    use pyreal_assets::{Decode, GfxObj, Surface};
    use pyreal_engine::{body_fire, lamps, puffs};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let read = |kind, id: DataId| store.read_typed(kind, id).ok();
    let additive = |gid: DataId| {
        read(DbType::GfxObj, gid)
            .and_then(|b| GfxObj::decode_payload_in(store.era_of(gid), gid, &b).ok())
            .is_some_and(|g| {
                g.surfaces.iter().any(|&s| {
                    read(DbType::Surface, s)
                        .and_then(|b| Surface::decode_payload_in(store.era_of(s), s, &b).ok())
                        .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
                })
            })
    };
    let acid = |emitter: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        let gid = DataId(pyreal_engine::particles::sprite_of(&e).0);
        let additive = additive(gid);
        puffs::is_acid(
            lamps::tone(&store, gid).green,
            additive,
            body_fire::fire_picture(&store, gid).is_some(),
            pyreal_engine::glow::glow_of(&store, gid).is_some(),
            e.total_particles <= 0 && e.total_seconds <= 0.0,
            e.is_parent_local != 0,
            (e.start_scale, e.final_scale),
            e.lifespan,
            e.max_particles,
        )
    };
    assert!(!acid(0x3200_039E), "the green brazier's flame");
    assert!(acid(0x3200_066E), "an acid elemental's cloud");
    assert!(acid(0x3200_067D), "a placed acid cloud");
    assert!(acid(0x3200_06A5), "a Gout of Elemental Acid");
    // A rift's swarm of green balls (the Unstable Rift's 0x320005FF, the Tenebrous Rift's
    // 0x32000606) is light like its red swarm (0x32000600), not an acid cloud.
    for rift in [0x3200_05FF, 0x3200_0606, 0x3200_0600] {
        let e = assets.emitter_info(DataId(rift)).expect("the emitter");
        let gid = DataId(pyreal_engine::particles::sprite_of(&e).0);
        let glow = pyreal_engine::glow::glow_of(&store, gid).expect("a picture of light");
        assert_eq!(
            glow.kind,
            pyreal_engine::glow::GlowKind::Ball,
            "{rift:#010X}"
        );
        assert!(!acid(rift), "{rift:#010X}");
    }
}

/// A swamp vent's rising pictures (0x02000584 pink, 0x02000585 green, 0x02000586 brown) are its
/// wisps, and no other emitter in the dats is; its puffs at the mouth stay pictures. No vent draws
/// a flame, and the brown one's lamps glow at a tenth of a fire's.
#[test]
fn a_swamp_vents_rising_pictures_are_wisps_and_glow_faintly() {
    use pyreal_engine::puffs::{placed_kind, WISP};
    use pyreal_engine::{flames, lamps};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let mut wisps = Vec::new();
    for id in store.ids_of(DbType::ParticleEmitter) {
        let Some(e) = assets.emitter_info(id) else {
            continue;
        };
        let gfx = if e.hw_gfxobj_id.0 != 0 {
            e.hw_gfxobj_id
        } else {
            e.gfxobj_id
        };
        if placed_kind(&store, gfx, &e) == Some(WISP) {
            wisps.push(id.0);
        }
    }
    assert_eq!(wisps, [0x3200_02D0, 0x3200_02D1, 0x3200_02D2]);
    for (e, gfx) in [
        (0x3200_02A0, 0x0100_162B),
        (0x3200_02A2, 0x0100_1626),
        (0x3200_02A3, 0x0100_1627),
    ] {
        let info = assets.emitter_info(DataId(e)).expect("the emitter");
        assert_eq!(placed_kind(&store, DataId(gfx), &info), None, "{e:#010X}");
    }
    for vent in [0x0200_0584, 0x0200_0585, 0x0200_0586] {
        let vent = DataId(vent);
        assert!(
            flames::examine(&store, vent).is_empty(),
            "{vent:?}: a flame"
        );
        let lit = lamps::examine(&store, vent);
        if vent.0 == 0x0200_0586 {
            assert_eq!(lit.len(), 2, "the brown vent's two fire-coloured emitters");
            assert!(lit.iter().all(|l| l.kind == lamps::LampKind::Vent
                && (l.intensity - lamps::VENT_LIGHT).abs() < 1e-6));
        } else {
            assert!(lit.is_empty(), "{vent:?}: a lamp");
        }
    }
}

/// A floor grate 0x02000469's brown haze (emitter 0x3200021C, picture 0x01001318) is a fume, not
/// fire: it is drawn as a volume and makes no flame and no lamp. The same picture's dust
/// 0x3200021D and the vents' gas and steam are not fume.
#[test]
fn a_floor_grates_brown_haze_is_fume_not_fire() {
    use pyreal_engine::puffs::{placed_kind, FUME, GAS, STEAM};
    use pyreal_engine::{flames, lamps};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let kind = |emitter: u32, picture: u32| {
        let e = assets.emitter_info(DataId(emitter)).expect("the emitter");
        placed_kind(&store, DataId(picture), &e)
    };
    assert_eq!(
        kind(0x3200_021C, 0x0100_1318),
        Some(FUME),
        "the grate's haze"
    );
    assert_eq!(kind(0x3200_021D, 0x0100_1318), None, "brown dust");
    assert_eq!(kind(0x3200_01AC, 0x0100_0FF9), Some(GAS), "a vent's gas");
    assert_eq!(
        kind(0x3200_01AE, 0x0100_0FC3),
        Some(STEAM),
        "a vent's steam"
    );
    let grate = DataId(0x0200_0469);
    assert!(flames::examine(&store, grate).is_empty(), "no flame");
    assert!(lamps::examine(&store, grate).is_empty(), "no lamp");
}

/// A gas vent's jet 0x320001AB (and the jets 0x3200074B and 0x3200074C) falls as it swells, so it
/// is heavy gas that pours down and pools; the vent's rising haze 0x320001AC, its kin 0x32000010
/// and 0x320001AD, and the gas pits' clouds 0x3200055A and 0x32000760 do not pool.
#[test]
fn a_vents_falling_gas_pools_and_its_haze_and_a_pits_cloud_do_not() {
    use pyreal_engine::puffs::gas_pools;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let pools =
        |emitter: u32| gas_pools(&assets.emitter_info(DataId(emitter)).expect("the emitter"));
    for e in [0x3200_01AB, 0x3200_074B, 0x3200_074C] {
        assert!(pools(e), "{e:#010X} pools");
    }
    for e in [
        0x3200_01AC,
        0x3200_0010,
        0x3200_01AD,
        0x3200_055A,
        0x3200_0760,
    ] {
        assert!(!pools(e), "{e:#010X} does not pool");
    }
}

/// A geyser 0x020003CB throws its steam up from its foot (retail's explode type, about nine metres
/// a second), so it is a jet: steam, not snow, whole as it leaves the vent and thinning to a veil
/// as it spreads, its strength falling as the square of retail's fading opacity; its spray round
/// its foot 0x32000012 is drawn in its volume. The vent's slow steam and the lightning pillar
/// 0x02000C27 (retail's other fast type) are not jets, and a vent's strength is as it was.
#[test]
fn a_geysers_steam_is_a_jet_whole_at_its_foot_and_a_veil_above() {
    use pyreal_engine::puffs::{
        is_jet, is_spray, jet_share, placed_alpha, placed_kind, swell, JET_SHARE, STEAM,
    };
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let emitter = |id: u32| assets.emitter_info(DataId(id)).expect("the emitter");
    let picture = DataId(0x0100_0FC3);
    let jet = emitter(0x3200_0011);
    assert_eq!(
        placed_kind(&store, picture, &jet),
        Some(STEAM),
        "the geyser's steam"
    );
    assert!(is_jet(&jet));
    let spray = emitter(0x3200_0012);
    let tone = pyreal_engine::lamps::tone(&store, picture);
    assert!(!is_jet(&spray) && is_spray(tone, true, &spray), "its spray");
    let vent = emitter(0x3200_01AE);
    assert!(!is_jet(&vent) && !is_jet(&emitter(0x3200_06A8)));

    assert!(
        placed_alpha(&jet, 1.0, 0.03, false) > 0.95,
        "whole as it leaves the vent"
    );
    assert!((placed_alpha(&jet, 0.5, 0.5, false) - 0.25).abs() < 1e-3);
    assert!((jet_share(0.0) - 1.0).abs() < 1e-6 && (jet_share(0.6) - JET_SHARE).abs() < 1e-6);
    let v = placed_alpha(&vent, 0.8, 0.5, false);
    assert!(
        (v - 0.8 * 0.25 * swell(0.5)).abs() < 1e-6,
        "a vent's as it was: {v}"
    );
}

/// Redspire's fire, 0x02000B22 (two stacked on its spire, both eras): retail's fire puffs swarming
/// round the spire 1.5 m out, drawn as one band of fire whirling round it, which lights round it;
/// other beds of fire and hearths are not wreaths.
#[test]
fn redspires_fire_whirls_round_its_spire_as_a_wreath() {
    use pyreal_engine::body_fire;
    use pyreal_engine::flames::{examine, FlameKind};
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
    ] {
        let flames = examine(&store, DataId(0x0200_0B22));
        assert!(
            flames.len() == 1 && flames[0].kind == FlameKind::Wreath,
            "{flames:?}"
        );
        let s = flames[0];
        assert!(!s.kind.carded() && s.kind.placed_body(), "{s:?}");
        assert!((s.bed.x - 1.5).abs() < 1e-3, "its ring is 1.5 m out: {s:?}");
        assert!(s.bed.y > 1.0 && (3.0..3.6).contains(&s.bed.z), "{s:?}");
        assert!(
            s.tint.x >= s.tint.y && s.tint.y >= s.tint.z,
            "orange: {s:?}"
        );
        let fire = body_fire::wreath(&s, &glam::Affine3A::IDENTITY, 0, 7, 42);
        assert_eq!(
            (fire.hearth, fire.seed, fire.object, fire.cell),
            (None, 42, 7, 0)
        );
        assert!(fire.spin > 0.0, "it whirls");
        for p in &fire.points {
            let out = (p.at - s.offset).truncate().length();
            assert!((out - s.bed.x).abs() < 1e-3, "on its ring: {p:?}");
            assert!(
                p.at.z < s.offset.z,
                "its band stands round its puffs: {p:?}"
            );
        }
        let (records, lamps) = body_fire::frame(
            std::slice::from_ref(&fire),
            &[],
            glam::Vec3::new(0.0, -8.0, 1.0),
            |_| true,
            64,
        );
        assert_eq!(records[0].kind, FlameKind::Wreath);
        assert!(records[0].spin > 0, "{:?}", records[0]);
        assert_eq!(lamps.len(), 1, "it brings its own light");
        for other in [0x0200_0485, 0x0200_0624, 0x0200_034D, 0x0200_05D8] {
            let flames = examine(&store, DataId(other));
            assert!(
                flames.iter().all(|f| f.kind != FlameKind::Wreath),
                "{other:#X}: {flames:?}"
            );
        }
    }
}

/// Frost Bolt's mist, whose picture's alpha never falls under a tenth at its edge, is soft-edged;
/// a snowflake and a lightning streak are not, and of other emitters' pictures only its kin are.
#[test]
fn frost_mist_and_its_kin_are_soft_edged() {
    use pyreal_animation::data::AnimAssets;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    assert!(pyreal_engine::particles::soft_edge(
        &store,
        DataId(0x0100_0FC3)
    ));
    for hard in [0x0100_112F, 0x0100_1732] {
        assert!(
            !pyreal_engine::particles::soft_edge(&store, DataId(hard)),
            "{hard:#X}"
        );
    }
    let mut pictures: Vec<u32> = store
        .ids_of(DbType::ParticleEmitter)
        .into_iter()
        .filter_map(|id| assets.emitter_info(id))
        .flat_map(|e| [e.gfxobj_id.0, e.hw_gfxobj_id.0])
        .filter(|&g| g != 0)
        .collect();
    pictures.sort_unstable();
    pictures.dedup();
    let soft: Vec<String> = pictures
        .iter()
        .filter(|&&g| pyreal_engine::particles::soft_edge(&store, DataId(g)))
        .map(|g| format!("{g:#X}"))
        .collect();
    eprintln!("{} of {} soft: {soft:?}", soft.len(), pictures.len());
    assert!(soft.len() * 5 < pictures.len(), "{soft:?}");
}

/// Each ring spell's wave is told by its band and draws its dressing on the card, which its
/// script's pictures bring with it; an Acid Ring's brings its drops' picture too.
#[test]
fn every_ring_spells_wave_is_told_and_brings_its_card() {
    use pyreal_animation::data::AnimAssets;
    use pyreal_engine::spell_ring::{wave, Ring, CARD};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let rings = [
        (0x0200_0881, Ring::Flame),
        (0x0200_0882, Ring::Acid),
        (0x0200_0883, Ring::Frost),
        (0x0200_0884, Ring::Lightning),
        (0x0200_0885, Ring::Shock),
        (0x0200_0886, Ring::Blade),
        (0x0200_0887, Ring::Force),
    ];
    for (setup, ring) in rings {
        let script = assets
            .setup(DataId(setup))
            .and_then(|s| s.default_script)
            .expect("a ring's default script");
        let s = assets.script(script).expect("its script");
        let told: Vec<Ring> = s
            .steps
            .iter()
            .filter_map(|step| match &step.hook.kind {
                pyreal_animation::hooks::HookKind::CreateParticle(c) => {
                    assets.emitter_info(c.emitter_info_id)
                }
                _ => None,
            })
            .filter_map(|e| wave(pyreal_engine::particles::sprite_of(&e).0, &e))
            .collect();
        assert_eq!(told, vec![ring], "{setup:#X}");
        let pictures = script_sprites(&assets, script);
        assert!(pictures.contains(&DataId(CARD)), "{setup:#X}: {pictures:?}");
        assert_eq!(
            pictures.contains(&DataId(pyreal_engine::spell_acid::ACID[0])),
            ring == Ring::Acid,
            "{setup:#X}"
        );
    }
}

/// Each era's shield scripts (Armor and Imperil, and each element's Protection and Vulnerability),
/// in a player's script table and in the one 35 creature tables share, are told as their cast in
/// their colour from every row of their script type, bring the picture their suit is drawn on, and
/// are the scripts their level is read from. Item Magic's armour spells (Impenetrability,
/// Brittlemail, a bane, a lure) and Vitae are no cast.
#[test]
fn every_armour_spells_cast_is_told_and_brings_its_card() {
    use pyreal_animation::hooks::HookKind;
    use pyreal_engine::spell_armor::{sign, Kind, SHIELDS};
    use pyreal_world_data::effect_numbering::script_in_files;
    /// A script, its casts (kind, card, the scripts its level is read from) and its pictures.
    type Told = (DataId, Vec<(Kind, u32, [u32; 2])>, Vec<DataId>);
    for (era, store) in [
        ("end of retail", pyreal_dat::testing::open_store_or_fail()),
        ("2005", pyreal_dat::testing::open_classic_store_or_fail()),
        ("launch", pyreal_dat::testing::open_launch_store_or_fail()),
    ] {
        let store = Arc::new(store);
        let files = store.era();
        let assets = DatAnimAssets::new(Arc::clone(&store));
        for table_id in [0x3400_0004, 0x3400_0016] {
            let table = assets
                .script_table(DataId(table_id))
                .expect("a script table");
            // Each row of a later script type: the casts its scripts' emitters are told as.
            let told = |later: u32| -> Vec<Told> {
                let Some(rows) = script_in_files(files, later).and_then(|k| table.scripts.get(&k))
                else {
                    return Vec::new();
                };
                rows.iter()
                    .map(|row| {
                        let s = assets.script(row.script_id).expect("its script");
                        let mut casts: Vec<(Kind, u32, [u32; 2])> = s
                            .steps
                            .iter()
                            .filter_map(|step| match &step.hook.kind {
                                HookKind::CreateParticle(c) => {
                                    assets.emitter_info(c.emitter_info_id)
                                }
                                _ => None,
                            })
                            .filter_map(|e| sign(pyreal_engine::particles::sprite_of(&e).0, &e))
                            .map(|g| (g.kind, g.card, g.scripts))
                            .collect();
                        casts.dedup();
                        (row.script_id, casts, script_sprites(&assets, row.script_id))
                    })
                    .collect()
            };
            // Shield Up and Down Red, Orange, Yellow, Green, Blue, Purple, then Grey, from 0x2B.
            for (k, c) in [1, 2, 3, 4, 5, 6, 0].into_iter().enumerate() {
                let shield = &SHIELDS[c];
                #[allow(clippy::cast_possible_truncation)]
                let up = 0x2B + 2 * k as u32;
                for (later, kind, scripts) in [
                    (up, Kind::Buff, shield.up),
                    (up + 1, Kind::Debuff, shield.down),
                ] {
                    let rows = told(later);
                    let at = format!("{era} {table_id:#X} {later:#X}");
                    assert!(!rows.is_empty(), "{at}: no rows");
                    for (script, casts, pictures) in rows {
                        assert_eq!(casts, vec![(kind, shield.star, scripts)], "{at}");
                        assert!(pictures.contains(&DataId(shield.star)), "{at}");
                        assert!(scripts.contains(&script.0), "{at}: {script:?}");
                    }
                }
            }
            // Impenetrability, Brittlemail, Flame Bane and its lure, Vitae.
            for later in [0x8E, 0x8F, 0x39, 0x3A, 0x45] {
                assert!(
                    told(later).iter().all(|(_, c, _)| c.is_empty()),
                    "{era} {table_id:#X} {later:#X}"
                );
            }
        }
    }
}

/// A candle stand (0x020005D8, 0x020005D9, 0x020016B3) burns one candle's flame as tall as a
/// torch's, in every era, where it burned a torch's three tongues; the chandelier's candles and a
/// wall torch burn as they did.
#[test]
fn a_candle_stand_burns_one_flame() {
    use pyreal_engine::flames::{examine, FlameKind};
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        for id in [0x0200_05D8, 0x0200_05D9, 0x0200_16B3] {
            let f = examine(&store, DataId(id));
            if f.is_empty() && id == 0x0200_16B3 {
                continue;
            }
            assert!(
                f.len() == 1 && f[0].kind == FlameKind::Candle,
                "{id:#X}: {f:?}"
            );
            assert!((f[0].grow - 0.32 / 0.09).abs() < 1e-3, "{id:#X}: {f:?}");
        }
        let ring = examine(&store, DataId(0x0200_0081));
        assert!(
            ring.len() == 6
                && ring
                    .iter()
                    .all(|f| f.kind == FlameKind::Candle && (f.grow - 1.0).abs() < 1e-6),
            "{ring:?}"
        );
        let torch = examine(&store, DataId(0x0200_01E5));
        assert!(
            torch.len() == 1 && torch[0].kind == FlameKind::Torch,
            "{torch:?}"
        );
    }
}

/// The Graveyard's sky (landblock `0x482E`): each of its emitters keeps one particle alive, a dome
/// a kilometre high round the emitter's foot. Seen from inside it at every pitch up to straight
/// up, the dome stays in view though its foot does not; tested at its foot alone, it was dropped
/// looking up and the sky behind it showed.
#[test]
fn a_sky_dome_particle_stays_in_view_at_every_pitch() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let bound = pyreal_engine::particles::picture_bound(&store, DataId(0x0100_3FA7));
    assert!(bound > 1000.0, "the dome reaches {bound} m");
    // The developer's spot and the nearest of the block's emitters, a few metres lower.
    let foot = glam::Vec3::new(68.3, 157.2, 11.6);
    for degrees in [0.0_f32, 20.0, 45.0, 70.0, 85.0, 89.9] {
        let camera = pyreal_engine::camera::Camera {
            position: glam::Vec3::new(51.5, 121.9, 16.6),
            yaw: -3.5855,
            pitch: degrees.to_radians(),
            ..Default::default()
        };
        let planes = camera.frustum(16.0 / 9.0);
        assert!(
            pyreal_engine::particles::in_view(&planes, foot, 1.0, bound),
            "the dome is dropped at {degrees} degrees"
        );
    }
    let up = pyreal_engine::camera::Camera {
        position: glam::Vec3::new(51.5, 121.9, 16.6),
        pitch: 89.9_f32.to_radians(),
        ..Default::default()
    };
    assert!(
        !pyreal_engine::particles::in_view(&up.frustum(16.0 / 9.0), foot, 1.0, 0.0),
        "a card's reach keeps its foot out of view looking up"
    );
}

/// An ambience stands in for the Graveyard's domes by naming their emitter, `0x32000923`: the
/// emitter a dome's static runs is that record as the dats hold it, which is how the particles
/// know it to leave out.
#[test]
fn the_graveyards_dome_emitter_is_known_by_its_record() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let mut engine = Particles {
        assets: Some(Arc::clone(&assets)),
        ..Particles::default()
    };
    let frame = Frame::new(Vec3::new(68.3, 157.2, 11.6), Quat::IDENTITY);
    assert!(engine.spawn(DataId(0x0200_16D3), frame, 1.0, OUTSIDE, 7));
    for k in 0..30 {
        engine.step(
            1000.0 + f64::from(k) / 30.0,
            glam::Vec3::new(51.5, 121.9, 16.6),
        );
    }
    let dome = assets
        .emitter_info(DataId(0x3200_0923))
        .expect("the dome's emitter");
    let emitters: Vec<_> = engine.hosts[0].driver.particles.iter().collect();
    assert!(!emitters.is_empty(), "the static runs its emitter");
    assert!(emitters.iter().all(|e| *e.info == *dome));
    assert_eq!(dome.hw_gfxobj_id, DataId(0x0100_3FA7));
}

/// The Graveyard's ambience holds round its gravestones: End of Retail's landblocks place 366 of
/// the Graveyard's thirteen gravestones, each on the landblock it names.
#[test]
fn the_graveyards_gravestones_are_read_from_its_landblocks() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let stones: Vec<DataId> = (0x16AD..=0x16BA_u32)
        .filter(|&s| s != 0x16B3)
        .map(|s| DataId(0x0200_0000 | s))
        .collect();
    let blocks = vec![0x472C, 0x472D, 0x482C, 0x482D, 0x482E];
    let zone = pyreal_assets::art_pack::ManifestAmbience {
        name: "The Graveyard".to_owned(),
        blocks: blocks.clone(),
        around: stones,
        reach: 30.0,
        outline: 0.0,
        edge: 40.0,
        replaces: Vec::new(),
        look: pyreal_assets::art_pack::AmbienceLook::default(),
        credit: pyreal_assets::art_pack::Credit {
            author: "a".to_owned(),
            tool: "t".to_owned(),
            license: "CC0-1.0".to_owned(),
        },
    };
    let places = pyreal_engine::ambience::places(&zone, &store);
    assert_eq!(places.len(), 366);
    // Its sky turns about the glow under the citadel hanging over them.
    let eye = pyreal_engine::ambience::eye(&zone, &store).expect("the citadel's glow");
    assert!(
        eye.distance(glam::Vec2::new(13_883.9, 8_987.4)) < 0.1,
        "{eye}"
    );
    let block = |p: &glam::Vec2| (p / 192.0).floor();
    assert!(places.iter().all(|p| {
        let b = block(p);
        blocks
            .iter()
            .any(|&k| b == glam::Vec2::new(f32::from(k >> 8), f32::from(k & 0xFF)))
    }));
}

/// The Graveyard's outline, the one polygon through its outermost gravestones and the stones and
/// crystals of the Blight Rat pit at 60 metres a side, holds every one of them, and the rat pit's
/// and the candles' report spots.
#[test]
fn the_graveyards_outline_holds_its_gravestones_and_the_rat_pit() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let mut around: Vec<DataId> = (0x16AD..=0x16BA_u32)
        .filter(|&s| s != 0x16B3)
        .map(|s| DataId(0x0200_0000 | s))
        .collect();
    around.extend([0x0200_03BF, 0x0200_03C1, 0x0200_0441, 0x0200_0443].map(DataId));
    let zone = pyreal_assets::art_pack::ManifestAmbience {
        name: "The Graveyard".to_owned(),
        blocks: vec![0x472C, 0x472D, 0x482C, 0x482D, 0x482E, 0x482F],
        around,
        reach: 30.0,
        outline: 60.0,
        edge: 40.0,
        replaces: Vec::new(),
        look: pyreal_assets::art_pack::AmbienceLook::default(),
        credit: pyreal_assets::art_pack::Credit {
            author: "a".to_owned(),
            tool: "t".to_owned(),
            license: "CC0-1.0".to_owned(),
        },
    };
    let places = pyreal_engine::ambience::places(&zone, &store);
    assert_eq!(places.len(), 378);
    let ring = pyreal_engine::ambience::outline(&places, 60.0);
    assert!(ring.len() > 20, "{}", ring.len());
    let w = |p: glam::Vec2| pyreal_engine::ambience::weight_outline(&ring, 0.01, 0.0, p);
    assert!(places.iter().all(|&p| w(p) == 1.0));
    let at = |block: u16, x: f32, y: f32| {
        glam::Vec2::new(
            f32::from(block >> 8) * 192.0 + x,
            f32::from(block & 0xFF) * 192.0 + y,
        )
    };
    assert_eq!(w(at(0x482F, 28.6, 64.0)), 1.0, "the rat pit");
    let reach = |p: glam::Vec2| pyreal_engine::ambience::weight_outline(&ring, 30.0, 40.0, p);
    assert_eq!(reach(at(0x482F, 44.7, 12.6)), 1.0, "the candles");
    assert_eq!(reach(at(0x472C, -1.9, 19.6)), 1.0, "the south end");
}

/// A ring spell's wave (Cassius' Ring of Fire's, Flame Ring's) lights the ground as it flies.
/// Once it stops (its impact at its range) its dressing fades out over the vanish time, unless
/// the setting is off (it goes at once, as retail has none) or an impact of its own hid it.
#[test]
fn a_ring_waves_dressing_fades_out_once_it_stops() {
    use pyreal_engine::appear::VANISH_SECONDS;
    use pyreal_engine::spell_ring::{CARD, LIGHT_INTENSITY, WAVES};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let sprite = || pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::Tone::default(),
        size: 1.0,
        colour: glam::Vec3::new(1.0, 0.5, 0.1),
        slender: false,
        half: 1.0,
        bound: 1.0,
        fire: Some(glam::Vec3::new(1.0, 0.5, 0.1)),
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    // Its ground light, frame by frame: flying 0.5 s at 2 m/s, then stopped 0.6 s.
    let run = |fade_out: bool, impact: bool| -> Vec<f32> {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(0x0200_0881)).expect("the setup")));
        d.env.in_cell = true;
        let mut p = Particles {
            smoke: true,
            fade_out,
            ..Particles::default()
        };
        p.sprites.insert(WAVES[0].0, Some(sprite()));
        p.sprites.insert(CARD, Some(sprite()));
        let mut lights = Vec::new();
        for k in 0..66 {
            let t = f64::from(k) / 60.0;
            let y = 40.0 + 2.0 * t.min(0.5);
            #[allow(clippy::cast_possible_truncation)]
            let frame = Frame::new(Vec3::new(30.0, y as f32, 12.0), Quat::IDENTITY);
            if k == 30 && impact {
                d.script_table = Some(DataId(0x3400_0005));
                d.part_array.set_no_draw_internal(true);
            }
            d.env.position = Position::new(CellId(0x1134_0025), frame);
            d.cur_time = ServerTime(1000.0 + t);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
            p.clock = t;
            p.external.clear();
            p.glow_lamps.clear();
            let none = (Vec::new(), Vec::new());
            p.gather(
                &d,
                OUTSIDE,
                glam::Vec3::ZERO,
                glam::Vec3::new(30.0, 30.0, 14.0),
                false,
                false,
                &none,
            );
            lights.push(p.glow_lamps.iter().map(|l| l.intensity).fold(0.0, f32::max));
        }
        lights
    };
    let faded = run(true, false);
    assert!(
        faded[10..30]
            .iter()
            .all(|&l| (l - LIGHT_INTENSITY).abs() < 1e-3),
        "lit while it flies: {faded:?}"
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gone = 31 + (VANISH_SECONDS * 60.0).ceil() as usize;
    let fading = &faded[32..gone - 1];
    assert!(
        fading.iter().all(|&l| l > 0.0 && l < LIGHT_INTENSITY)
            && fading.windows(2).all(|w| w[1] <= w[0]),
        "dims once it stops: {faded:?}"
    );
    assert!(
        faded[gone + 1..].iter().all(|&l| l == 0.0),
        "then out: {faded:?}"
    );
    let retail = run(false, false);
    assert!(retail[10..30].iter().all(|&l| l > 0.0));
    assert!(
        retail[32..].iter().all(|&l| l == 0.0),
        "setting off: at once: {retail:?}"
    );
    let hit = run(true, true);
    assert!(
        hit[32..].iter().all(|&l| l == 0.0),
        "an impact of its own: at once: {hit:?}"
    );
}

/// Every band a ring streams along its wave (a per-metre emitter held to its body, on any
/// setup's default script) that is an arc is listed to be cut round, and nothing else is; each
/// one cut round keeps its points between its arc's own inner and outer edges, its turns no
/// wider than the step, and its picture places.
#[test]
fn every_ring_band_is_cut_round() {
    use pyreal_animation::data::BIRTHRATE_PER_METER;
    use pyreal_animation::hooks::HookKind;
    use pyreal_assets::{Decode, GfxObj};
    use pyreal_engine::spell_ring::{is_band, round_band, BANDS};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let mut streamed = std::collections::BTreeSet::new();
    for id in store.ids_of(DbType::Setup) {
        let Some(script) = assets.setup(id).and_then(|s| s.default_script) else {
            continue;
        };
        for step in assets
            .script(script)
            .map(|s| s.steps.clone())
            .unwrap_or_default()
        {
            if let HookKind::CreateParticle(c) = &step.hook.kind {
                if let Some(e) = assets.emitter_info(c.emitter_info_id) {
                    if e.emitter_type & BIRTHRATE_PER_METER != 0 && e.is_parent_local != 0 {
                        streamed.insert(pyreal_engine::particles::sprite_of(&e).0);
                    }
                }
            }
        }
    }
    let mesh = |g: u32| {
        let bytes = store.read_typed(DbType::GfxObj, DataId(g)).ok()?;
        let o = GfxObj::decode_payload_in(store.era_of(DataId(g)), DataId(g), &bytes).ok()?;
        Some(pyreal_engine::asset::mesh::gfxobj_mesh(&o))
    };
    let arcs: Vec<u32> = streamed
        .iter()
        .copied()
        .filter(|&g| mesh(g).as_ref().and_then(round_band).is_some())
        .collect();
    assert_eq!(arcs, BANDS.to_vec(), "the ring bands");
    assert!(!is_band(0x0100_116C), "Shock Wave's puff is flat");
    for g in BANDS {
        let m = mesh(g).expect("its mesh");
        let r = round_band(&m).expect("an arc");
        assert!(r.indices.len() > m.indices.len() * 10, "{g:#X}: cut finely");
        assert!(
            r.indices.len() < m.indices.len() * 80,
            "{g:#X}: not too finely"
        );
        let flat =
            |v: &pyreal_engine::asset::mesh::Vertex| glam::Vec2::new(v.position[0], v.position[1]);
        let (u_lo, u_hi) = m.vertices.iter().fold((f32::MAX, f32::MIN), |(l, h), v| {
            (l.min(v.uv[0]), h.max(v.uv[0]))
        });
        for v in &r.vertices {
            assert!(
                (u_lo - 1e-4..=u_hi + 1e-4).contains(&v.uv[0]),
                "{g:#X}: {v:?}"
            );
            let near = m
                .vertices
                .iter()
                .map(|o| flat(o).distance(flat(v)))
                .fold(f32::MAX, f32::min);
            assert!(near < 1.0, "{g:#X}: {v:?} wanders from the band");
        }
        let sub: usize = r.submeshes.iter().map(|s| s.index_count as usize).sum();
        assert_eq!(sub, r.indices.len(), "{g:#X}: its surfaces cover it");
        // Its edge (its picture's last row) turns a little at a time, where it had corners.
        let edge = |m: &pyreal_engine::asset::mesh::MeshData| {
            let top = m.vertices.iter().map(|v| v.uv[1]).fold(f32::MIN, f32::max);
            let mut row: Vec<(f32, glam::Vec3)> = m
                .vertices
                .iter()
                .filter(|v| (v.uv[1] - top).abs() < 1e-5)
                .map(|v| (v.uv[0], glam::Vec3::from(v.position)))
                .collect();
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            row.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4);
            row.windows(3)
                .map(|w| {
                    let (a, b) = ((w[1].1 - w[0].1).normalize(), (w[2].1 - w[1].1).normalize());
                    pyreal_primitives::num::math::acosf(a.dot(b).clamp(-1.0, 1.0))
                })
                .fold(0.0f32, f32::max)
        };
        let (was, now) = (edge(&m), edge(&r));
        assert!(
            was > 0.3 && now < 0.12,
            "{g:#X}: its sharpest turn {was} became {now}"
        );
    }
}

/// A Ring of Fire's eight waves flying out draw one spinning ring round where they set off, at
/// their distance, in place of their bands; with the enhanced looks off, their bands as retail.
#[test]
fn a_ring_casts_waves_draw_one_spinning_ring_in_place_of_their_bands() {
    use pyreal_engine::spell_ring::{hoop_id, hoop_of, hoop_radius, CARD, HOOP_STEPS, WAVES};
    use pyreal_primitives::num::math;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let sprite = || pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::Tone::default(),
        size: 1.0,
        colour: glam::Vec3::new(1.0, 0.5, 0.1),
        slender: false,
        half: 1.0,
        bound: 1.0,
        fire: Some(glam::Vec3::new(1.0, 0.5, 0.1)),
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let band = WAVES[0].0;
    let centre = glam::Vec3::new(30.0, 40.0, 12.0);
    let run = |enhanced: bool| -> (Vec<(u32, glam::Affine3A)>, usize) {
        let mut p = Particles {
            smoke: enhanced,
            spells: enhanced,
            ..Particles::default()
        };
        for id in [band, CARD]
            .into_iter()
            .chain((0..HOOP_STEPS).filter_map(|k| hoop_id(band, k)))
        {
            p.sprites.insert(id, Some(sprite()));
        }
        let mut waves: Vec<(MotionDriver, glam::Vec3)> = (0..8u8)
            .map(|k| {
                let mut d = MotionDriver::new(Arc::clone(&assets));
                assert!(d.set_setup(assets.setup(DataId(0x0200_0881)).expect("the setup")));
                d.env.in_cell = true;
                let a = f32::from(k) * std::f32::consts::FRAC_PI_4;
                (d, glam::Vec3::new(math::cosf(a), math::sinf(a), 0.0))
            })
            .collect();
        let mut drawn = Vec::new();
        let mut bands = 0;
        for k in 0..40 {
            let t = f64::from(k) / 60.0;
            p.clock = t;
            #[allow(clippy::cast_possible_truncation)]
            let out = 1.0 + 2.0 * t as f32;
            for (d, way) in &mut waves {
                let at = centre + *way * out;
                let frame = Frame::new(Vec3::new(at.x, at.y, at.z), Quat::IDENTITY);
                d.env.position = Position::new(CellId(0x1134_0025), frame);
                d.cur_time = ServerTime(1000.0 + t);
                d.update_parts(&frame);
                d.update_scripts();
                d.update_particles(true);
                let none = (Vec::new(), Vec::new());
                p.gather(
                    d,
                    OUTSIDE,
                    glam::Vec3::ZERO,
                    centre + glam::Vec3::new(0.0, -12.0, 6.0),
                    false,
                    false,
                    &none,
                );
            }
            bands = p.external.iter().filter(|d| d.sprite == band).count();
            p.collect(centre + glam::Vec3::new(0.0, -12.0, 6.0), &[], |_| true);
            drawn = p
                .drawn
                .iter()
                .filter(|d| hoop_of(d.sprite).is_some())
                .map(|d| (d.sprite, d.transform))
                .collect();
            bands += p.drawn.iter().filter(|d| d.sprite == band).count();
        }
        (drawn, bands)
    };
    let (hoops, bands) = run(true);
    assert_eq!(bands, 0, "its bands are drawn round its ring");
    assert!(!hoops.is_empty(), "its ring is drawn");
    // Its ring stands where they set off, as far out as they are, its echoes inside it.
    let out = |(id, t): &(u32, glam::Affine3A)| {
        hoop_radius(hoop_of(*id).expect("a hoop").1) * t.matrix3.x_axis.length()
    };
    for h in &hoops {
        assert!(
            glam::Vec3::from(h.1.translation).distance(centre) < 0.05,
            "{h:?}"
        );
    }
    let most = hoops.iter().map(out).fold(0.0, f32::max);
    assert!(
        (most - (1.0 + 2.0 * 39.0 / 60.0)).abs() < 0.05,
        "{most} m out"
    );
    assert!(hoops.len() > 4, "with its echoes");
    let (hoops, bands) = run(false);
    assert!(
        hoops.is_empty() && bands > 0,
        "as retail with the enhanced looks off"
    );
}

/// Searing Disc II's acid strikes flying out all round draw as the Acid Ring's spinning ring, their
/// trails of puffs left out; one strike alone draws its puffs as retail.
#[test]
fn acid_strikes_cast_all_round_draw_as_the_acid_ring() {
    use pyreal_engine::spell_ring::{band_of, hoop_id, hoop_of, Ring, CARD, HOOP_STEPS, STRIKES};
    use pyreal_primitives::num::math;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let sprite = || pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::Tone::default(),
        size: 1.0,
        colour: glam::Vec3::new(0.3, 1.0, 0.3),
        slender: false,
        half: 1.0,
        bound: 1.0,
        fire: None,
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let (band, puff) = (band_of(Ring::Acid), STRIKES[0].0);
    let centre = glam::Vec3::new(30.0, 40.0, 12.0);
    let eye = centre + glam::Vec3::new(0.0, -12.0, 6.0);
    let run = |n: u8| -> (Vec<u32>, usize) {
        let mut p = Particles {
            smoke: true,
            ..Particles::default()
        };
        for id in [band, puff, CARD, pyreal_engine::spell_acid::ACID[0]]
            .into_iter()
            .chain((0..HOOP_STEPS).filter_map(|k| hoop_id(band, k)))
        {
            p.sprites.insert(id, Some(sprite()));
        }
        let mut strikes: Vec<(MotionDriver, glam::Vec3)> = (0..n)
            .map(|k| {
                let mut d = MotionDriver::new(Arc::clone(&assets));
                assert!(d.set_setup(assets.setup(DataId(0x0200_040D)).expect("the setup")));
                d.env.in_cell = true;
                assert!(d.play_script_id(DataId(0x3300_08B8)), "its launch");
                let a = f32::from(k) * std::f32::consts::TAU / f32::from(n);
                (d, glam::Vec3::new(math::cosf(a), math::sinf(a), 0.0))
            })
            .collect();
        let (mut hoops, mut puffs) = (Vec::new(), 0);
        for k in 0..40 {
            let t = f64::from(k) / 60.0;
            p.clock = t;
            #[allow(clippy::cast_possible_truncation)]
            let out = 1.0 + 4.0 * t as f32;
            for (d, way) in &mut strikes {
                let at = centre + *way * out;
                let frame = Frame::new(Vec3::new(at.x, at.y, at.z), Quat::IDENTITY);
                d.env.position = Position::new(CellId(0x1134_0025), frame);
                d.cur_time = ServerTime(1000.0 + t);
                d.update_parts(&frame);
                d.update_scripts();
                d.update_particles(true);
                let none = (Vec::new(), Vec::new());
                p.gather(d, OUTSIDE, glam::Vec3::ZERO, eye, false, false, &none);
            }
            puffs = p.external.iter().filter(|d| d.sprite == puff).count();
            p.collect(eye, &[], |_| true);
            puffs += p.drawn.iter().filter(|d| d.sprite == puff).count();
            hoops = p
                .drawn
                .iter()
                .filter_map(|d| hoop_of(d.sprite))
                .map(|h| h.0)
                .collect();
        }
        (hoops, puffs)
    };
    let (hoops, puffs) = run(9);
    assert!(
        hoops.len() > 4 && hoops.iter().all(|&b| b == band),
        "{hoops:?}"
    );
    assert_eq!(puffs, 0, "its trails are drawn as its ring");
    let (hoops, puffs) = run(1);
    assert!(
        hoops.is_empty() && puffs > 0,
        "one strike is drawn as retail"
    );
}

/// Every ring band laid round a whole hoop at every step: closed all the way round, at its
/// step's radius, two-sided, and standing as a wall.
#[test]
fn every_ring_band_makes_a_whole_hoop() {
    use pyreal_assets::{Decode, GfxObj};
    use pyreal_engine::asset::mesh::Sides;
    use pyreal_engine::spell_ring::{hoop, hoop_id, hoop_of, hoop_radius, BANDS, HOOP_STEPS};
    use pyreal_primitives::num::math;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    for g in BANDS {
        let bytes = store
            .read_typed(DbType::GfxObj, DataId(g))
            .expect("its mesh");
        let o =
            GfxObj::decode_payload_in(store.era_of(DataId(g)), DataId(g), &bytes).expect("a mesh");
        let band = pyreal_engine::asset::mesh::gfxobj_mesh(&o);
        for step in 0..HOOP_STEPS {
            let id = hoop_id(g, step).expect("a band's hoop");
            assert_eq!(hoop_of(id), Some((g, step)));
            let r = hoop_radius(step);
            let h = hoop(&band, r).unwrap_or_else(|| panic!("{g:#X} step {step}: a hoop"));
            assert!(
                h.submeshes.iter().all(|s| s.sides == Sides::Both),
                "{g:#X}: two-sided"
            );
            // Seen from above, its points lie all the way round, near its radius.
            let mut turns: Vec<f32> = h
                .vertices
                .iter()
                .map(|v| math::atan2f(v.position[1], v.position[0]))
                .collect();
            turns.sort_by(f32::total_cmp);
            let gap = turns.windows(2).map(|w| w[1] - w[0]).fold(
                turns[0] + std::f32::consts::TAU - turns[turns.len() - 1],
                f32::max,
            );
            assert!(gap < 0.1, "{g:#X} step {step}: a gap of {gap} round it");
            for v in &h.vertices {
                let d = math::hypotf(v.position[0], v.position[1]);
                assert!((d - r).abs() < 1.5, "{g:#X} step {step}: {d} m out of {r}");
            }
            let (lo, hi) = h.vertices.iter().fold((f32::MAX, f32::MIN), |(l, x), v| {
                (l.min(v.position[2]), x.max(v.position[2]))
            });
            assert!(hi - lo > 0.4, "{g:#X}: stands {} m tall", hi - lo);
        }
    }
}

/// A dungeon's mist puff (0x3200013A, born three quarters clear and thinning to nothing) fades in
/// from nothing rather than appearing whole, and over its life it is as thick as retail draws it.
#[test]
fn a_mists_puff_fades_in_and_is_as_thick_as_retails() {
    use pyreal_engine::particles::veil_rise;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let e = assets.emitter_info(DataId(0x3200_013A)).expect("the mist");
    let retail = |t: f32| 1.0 - (e.start_trans + (e.final_trans - e.start_trans) * t);
    assert_eq!(veil_rise(0.0), 0.0, "nothing at its birth");
    let steps = 1000;
    let (mut ours, mut theirs, mut last, mut jump) = (0.0, 0.0, 0.0_f32, 0.0_f32);
    for k in 0..=steps {
        #[allow(clippy::cast_precision_loss)]
        let t = k as f32 / steps as f32;
        let a = retail(t) * veil_rise(t);
        jump = jump.max((a - last).abs());
        last = a;
        ours += a;
        theirs += retail(t);
    }
    assert!(
        (ours / theirs - 1.0).abs() < 0.02,
        "{ours} against {theirs}"
    );
    assert!(jump < 0.002, "no step in a frame of its life: {jump}");
}

/// A body of fire lights round it, and brings no lamp once the pack's own lights for its object
/// stand for its light (a crafting forge's coals).
#[test]
fn a_fire_the_pack_lights_brings_no_lamp_of_its_own() {
    use pyreal_engine::body_fire;
    use pyreal_engine::flames::examine;
    let store = pyreal_dat::testing::open_store_or_fail();
    let s = examine(&store, DataId(0x0200_034D))[0];
    let mut fire = body_fire::hearth(&s, &glam::Affine3A::IDENTITY, 3, 7, 42, 12.0);
    fire.hearth = None;
    let lamps = |f: &body_fire::BodyFire| {
        body_fire::frame(
            std::slice::from_ref(f),
            &[],
            glam::Vec3::new(0.0, -4.0, 1.0),
            |_| true,
            64,
        )
        .1
        .len()
    };
    assert_eq!(lamps(&fire), 1, "its own lamp");
    fire.unlit = true;
    assert_eq!(lamps(&fire), 0, "the pack's lights stand for it");
}

/// A thing gathered unseen (what the player holds, seen from their eyes) adds none of its
/// pictures, flames or strikes, and keeps its lights.
#[test]
fn a_thing_gathered_unseen_keeps_only_its_lights() {
    use pyreal_engine::spell_ring::{CARD, WAVES};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let sprite = || pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::Tone::default(),
        size: 1.0,
        colour: glam::Vec3::new(1.0, 0.5, 0.1),
        slender: false,
        half: 1.0,
        bound: 1.0,
        fire: Some(glam::Vec3::new(1.0, 0.5, 0.1)),
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let run = |unseen: bool| -> (usize, usize, usize) {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(0x0200_0881)).expect("the setup")));
        d.env.in_cell = true;
        let mut p = Particles {
            smoke: true,
            unseen,
            ..Particles::default()
        };
        p.sprites.insert(WAVES[0].0, Some(sprite()));
        p.sprites.insert(CARD, Some(sprite()));
        let mut most = (0, 0, 0);
        for k in 0..20 {
            let t = f64::from(k) / 60.0;
            #[allow(clippy::cast_possible_truncation)]
            let frame = Frame::new(Vec3::new(30.0, 40.0 + 2.0 * t as f32, 12.0), Quat::IDENTITY);
            d.env.position = Position::new(CellId(0x1134_0025), frame);
            d.cur_time = ServerTime(1000.0 + t);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
            p.clock = t;
            p.external.clear();
            p.pieces.clear();
            p.glow_lamps.clear();
            let none = (Vec::new(), Vec::new());
            p.gather(
                &d,
                OUTSIDE,
                glam::Vec3::ZERO,
                glam::Vec3::new(30.0, 30.0, 14.0),
                false,
                false,
                &none,
            );
            most.0 = most.0.max(p.external.len() + p.pieces.len());
            most.1 = most.1.max(p.fires.len() + p.strikes.len() + p.embers.len());
            most.2 = most.2.max(p.glow_lamps.len());
        }
        most
    };
    let seen = run(false);
    assert!(
        seen.0 > 0 && seen.2 > 0,
        "seen, it shows and lights: {seen:?}"
    );
    let unseen = run(true);
    assert_eq!(
        (unseen.0, unseen.1),
        (0, 0),
        "unseen, nothing shows: {unseen:?}"
    );
    assert_eq!(unseen.2, seen.2, "and it lights as much");
}

/// A fire weapon (0x020004EB, its blade's four fire emitters leaving their puffs where they were
/// born) carried at a run trails a tongue of flame from each emitter as long as the way it went in
/// [`body_fire::TRAIL_LIFE`] of its puffs' second, at 30, 60, 144 or 240 frames a second alike,
/// narrowing to a point, not a rope the whole second long.
#[test]
fn a_fire_weapons_trail_is_as_long_at_any_frame_rate() {
    use pyreal_engine::body_fire::{self, TRAIL};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    const SPEED: f32 = 4.0;
    // Each trail's length, how many trails, and whether each narrows to a point.
    let trail = |fps: u32| -> (f32, usize, bool) {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(0x0200_04EB)).expect("the weapon")));
        d.env.in_cell = true;
        for k in 0..=2 * fps {
            let t = f64::from(k) / f64::from(fps);
            #[allow(clippy::cast_possible_truncation)]
            let frame = Frame::new(
                Vec3::new(30.0, 40.0 + SPEED * t as f32, 12.0),
                Quat::IDENTITY,
            );
            d.env.position = Position::new(CellId(0x1134_0025), frame);
            d.cur_time = ServerTime(1000.0 + t);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
        }
        let orange = glam::Vec3::new(1.0, 0.5, 0.1);
        let burning = d.particles.iter().map(|e| (e, orange));
        let fire = body_fire::gather(&d, burning, glam::Vec3::ZERO, 0).expect("it burns");
        let lengths: Vec<_> = fire.points.iter().filter(|p| p.part == TRAIL).collect();
        // Each emitter's lengths in a row, from it: the last one ends narrowest.
        let ends: Vec<f32> = lengths
            .iter()
            .enumerate()
            .filter(|(k, p)| {
                lengths
                    .get(k + 1)
                    .is_none_or(|n| n.at.distance(p.at + p.run) > 1e-4)
            })
            .map(|(_, p)| p.tip)
            .collect();
        let widest = lengths
            .iter()
            .map(|p| p.radius.max(p.tip))
            .fold(0.0, f32::max);
        let tapers = ends.iter().all(|&e| e < 0.25 * widest);
        let run: f32 = lengths.iter().map(|p| p.run.length()).sum();
        #[allow(clippy::cast_precision_loss)]
        let trails = ends.len().max(1) as f32;
        (run / trails, ends.len(), tapers)
    };
    #[allow(clippy::cast_possible_truncation)] // a share of a second
    let full = SPEED * body_fire::TRAIL_LIFE as f32;
    let mut seen = Vec::new();
    for fps in [30, 60, 144, 240] {
        let (each, trails, tapers) = trail(fps);
        assert!(
            trails == 4 && tapers,
            "{fps} fps: {trails} trails, tapering {tapers}"
        );
        assert!(
            (0.9 * full..=1.1 * full).contains(&each),
            "{fps} fps: {each:.2} m behind each emitter, its tongue {full:.2} m"
        );
        seen.push(each);
    }
    let (lo, hi) = seen
        .iter()
        .fold((f32::MAX, 0.0f32), |(lo, hi), &s| (lo.min(s), hi.max(s)));
    assert!(hi < lo * 1.03, "as long at any frame rate: {seen:?}");
}

/// A vent 0x0200028D placed twice in one place (as cells 0x667901BC, 0x667901BD and 0x667901C0
/// place it) draws its gas once, by its first copy, whose balls carry the two copies (the shader
/// lays the volume over itself twice); a third a few metres off is a body of its own, once. Only
/// copies alike in setup, cell, place, turn and size are twins.
#[test]
fn a_vent_placed_twice_in_one_place_draws_its_gas_once_for_both() {
    use pyreal_engine::particles::{twin_key, Look};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let vent = DataId(0x0200_028D);
    let picture = DataId(0x0100_0FF9);
    let sprite = pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::tone(&store, picture),
        size: 1.5,
        colour: glam::Vec3::new(0.034, 0.128, 0.027),
        slender: false,
        half: 0.75,
        bound: 1.0,
        fire: None,
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let turn = Quat {
        w: -std::f32::consts::FRAC_1_SQRT_2,
        x: 0.0,
        y: 0.0,
        z: -std::f32::consts::FRAC_1_SQRT_2,
    };
    let here = Frame::new(Vec3::new(30.0, 40.0, 12.0), turn);
    let off = Frame::new(Vec3::new(36.0, 40.0, 12.0), turn);
    let mut p = Particles {
        assets: Some(Arc::clone(&assets)),
        smoke: true,
        ..Particles::default()
    };
    for id in [0x0100_0FF8, picture.0] {
        p.sprites.insert(id, Some(sprite.clone()));
    }
    for (k, f) in [here, here, off].into_iter().enumerate() {
        assert!(p.spawn(vent, f, 1.0, OUTSIDE, 7 + u32::try_from(k).unwrap_or(0)));
    }
    let eye = glam::Vec3::new(30.0, 28.0, 13.0);
    for k in 0..240 {
        p.step(1000.0 + f64::from(k) / 30.0, eye);
    }
    p.collect(eye, &[], |_| true);
    let gas: Vec<_> = p
        .drawn
        .iter()
        .filter(|d| d.look == Look::Puff(pyreal_engine::puffs::GAS))
        .collect();
    let mut bodies: Vec<u32> = gas.iter().map(|d| d.group).collect();
    bodies.sort_unstable();
    bodies.dedup();
    assert_eq!(
        bodies,
        vec![0x8000_0000, 0x8000_0002],
        "the first twin's gas and the other vent's"
    );
    for d in &gas {
        let copies = d.transform.matrix3.x_axis.z;
        let want = if d.group == 0x8000_0000 { 2.0 } else { 0.0 };
        assert!(
            (copies - want).abs() < 1e-6,
            "{copies} copies in {:#X}",
            d.group
        );
    }
    assert_eq!(p.puff_runs.len(), 2, "each body marched once");

    let key = |f: &Frame, scale: f32| twin_key(vent, OUTSIDE, f, scale);
    assert_eq!(key(&here, 1.0), key(&here, 1.0));
    let near = Frame::new(Vec3::new(30.02, 40.0, 12.0), turn);
    assert_ne!(key(&here, 1.0), key(&near, 1.0), "two centimetres apart");
    assert_ne!(key(&here, 1.0), key(&here, 1.2), "larger");
    assert_ne!(
        key(&here, 1.0),
        key(&Frame::new(here.origin, Quat::IDENTITY), 1.0),
        "turned"
    );
    let flipped = Quat {
        w: -turn.w,
        x: -turn.x,
        y: -turn.y,
        z: -turn.z,
    };
    assert_eq!(
        key(&here, 1.0),
        key(&Frame::new(here.origin, flipped), 1.0),
        "turned alike"
    );
    assert_eq!(
        twin_key(DataId(0), OUTSIDE, &here, 1.0),
        None,
        "a script played at a frame"
    );
}

/// The Umbraen and Penumbraen heads' smoke (emitters 0x320009CE and 0x320009CF, picture
/// 0x010043E5) and its black kin on the other Shadow bodies (0x320009CB and 0x320009CC, picture
/// 0x010043E4) are a crown's, and no other emitter in the dats is: small dark laid-over puffs riding
/// the head, rising, shrinking and fading over a second. A one-part object's black puffs
/// (0x32000A0C, twelve at most) are not. A crown's ball spreads as it rises and comes in at the
/// head.
#[test]
fn a_shadow_heritages_head_smoke_is_a_crown() {
    use pyreal_engine::puffs::{crown_ball, crown_of, picture, CROWN};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let read = |kind: DbType, id: DataId| {
        let bytes = store.read_typed(kind, id).ok()?;
        Some((store.era_of(id), bytes))
    };
    let additive = |gfx: DataId| {
        use pyreal_assets::Decode;
        let Some(g) = read(DbType::GfxObj, gfx)
            .and_then(|(era, b)| pyreal_assets::GfxObj::decode_payload_in(era, gfx, &b).ok())
        else {
            return false;
        };
        g.surfaces.iter().any(|s| {
            read(DbType::Surface, *s)
                .and_then(|(era, b)| pyreal_assets::Surface::decode_payload_in(era, *s, &b).ok())
                .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
        })
    };
    let mut crowns = Vec::new();
    for id in store.ids_of(DbType::ParticleEmitter) {
        let Some(e) = assets.emitter_info(id) else {
            continue;
        };
        let gfx = DataId(pyreal_engine::particles::sprite_of(&e).0);
        let (size, colour, _) = picture(&store, gfx);
        if crown_of(additive(gfx), colour, size, &e) == Some(CROWN) {
            crowns.push((id.0, gfx.0));
        }
    }
    assert_eq!(
        crowns,
        [
            (0x3200_09CB, 0x0100_43E4),
            (0x3200_09CC, 0x0100_43E4),
            (0x3200_09CE, 0x0100_43E5),
            (0x3200_09CF, 0x0100_43E5),
        ]
    );
    let (foot, born) = crown_ball(0.03, 0.0);
    let (top, kept) = crown_ball(0.03, 1.0);
    assert!(top > foot, "it spreads as it rises: {foot} to {top}");
    assert!(born.abs() < 1e-6 && (kept - 1.0).abs() < 1e-6);
}

/// Every vital spell's, regeneration spell's and vital transfer's sparks are its vitals' signs,
/// every weapon aura's (and the banes and lures sharing its scripts) its aura's sign, in all three
/// eras' player and creature tables; no other script's sparks are sigils.
#[test]
fn every_vital_and_aura_spark_is_a_sigil_and_no_other_is() {
    use pyreal_animation::hooks::HookKind;
    use pyreal_engine::spell_marks::mark;
    use pyreal_engine::spell_sigil::{sigil, Shape};
    use pyreal_world_data::effect_numbering::script_from_files;
    // The auras' Up and Down, from 0x39: red, orange, yellow, green, blue, purple.
    let auras = [
        Shape::Drop,
        Shape::Heart,
        Shape::Shield,
        Shape::Chevrons,
        Shape::Snowflake,
        Shape::Circle,
    ];
    for (era, store) in [
        ("end of retail", pyreal_dat::testing::open_store_or_fail()),
        ("2005", pyreal_dat::testing::open_classic_store_or_fail()),
        ("launch", pyreal_dat::testing::open_launch_store_or_fail()),
    ] {
        let store = Arc::new(store);
        let files = store.era();
        let assets = DatAnimAssets::new(Arc::clone(&store));
        for table_id in [0x3400_0004, 0x3400_0016] {
            let table = assets
                .script_table(DataId(table_id))
                .expect("a script table");
            for (&k, rows) in &table.scripts {
                let later = script_from_files(files, k);
                let at = format!("{era} {table_id:#X} {later:#X}");
                for row in rows {
                    let s = assets.script(row.script_id).expect("its script");
                    let mut sigils: Vec<(Shape, bool)> = s
                        .steps
                        .iter()
                        .filter_map(|step| match &step.hook.kind {
                            HookKind::CreateParticle(c) => assets.emitter_info(c.emitter_info_id),
                            _ => None,
                        })
                        .filter_map(|e| sigil(pyreal_engine::particles::sprite_of(&e).0, &e))
                        .map(|g| (g.shape, g.aura))
                        .collect();
                    sigils.dedup();
                    // Dirty Fighting's healing, attack and defense marks; no other script's.
                    let marks: Vec<usize> = s
                        .steps
                        .iter()
                        .filter_map(|step| match &step.hook.kind {
                            HookKind::CreateParticle(c) => assets.emitter_info(c.emitter_info_id),
                            _ => None,
                        })
                        .filter_map(|e| mark(pyreal_engine::particles::sprite_of(&e).0))
                        .collect();
                    let want: &[usize] = match later {
                        0xAA => &[2],
                        0xAB => &[0],
                        0xAC => &[1],
                        _ => &[],
                    };
                    assert_eq!(marks, want, "{at}");
                    match later {
                        // The void's curses: its sign with Health's, or alone.
                        0xA7 | 0xA8 => {
                            assert_eq!(
                                sigils,
                                vec![(Shape::Void, false), (Shape::Drop, false)],
                                "{at}"
                            );
                        }
                        0xA9 => assert_eq!(sigils, vec![(Shape::Void, false)], "{at}"),
                        // The black skill drops: some rows play Weakening Curse's dark stars.
                        0x1E | 0xA0 => assert!(
                            sigils.is_empty() || sigils == [(Shape::Void, false)],
                            "{at}"
                        ),
                        // Health, Stamina and Mana up and down, and Dirty Fighting's bleed.
                        0x1F..=0x24 | 0xAD => {
                            let shape = match later {
                                0x21 | 0x22 => Shape::Circle,
                                0x23 | 0x24 => Shape::Diamond,
                                _ => Shape::Drop,
                            };
                            assert_eq!(sigils, vec![(shape, false)], "{at}");
                        }
                        // Regeneration, Mana Renewal and Rejuvenation, up and down.
                        0x25..=0x2A => {
                            let shape = match later {
                                0x25 | 0x26 => Shape::Drop,
                                0x27 | 0x28 => Shape::Circle,
                                _ => Shape::Diamond,
                            };
                            assert_eq!(sigils, vec![(shape, false)], "{at}");
                        }
                        // The six transfers, each its two vitals' signs.
                        0x49..=0x4E => {
                            let signs = [Shape::Drop, Shape::Diamond, Shape::Circle];
                            assert!(!sigils.is_empty(), "{at}");
                            assert!(
                                sigils.iter().all(|&(g, aura)| !aura && signs.contains(&g)),
                                "{at}: {sigils:?}"
                            );
                        }
                        // Impenetrability and Brittlemail: the armour plate.
                        0x8E | 0x8F => assert_eq!(sigils, vec![(Shape::Triangle, true)], "{at}"),
                        0x39..=0x44 => {
                            #[allow(clippy::cast_possible_truncation)]
                            let shape = auras[((later - 0x39) / 2) as usize];
                            assert_eq!(sigils, vec![(shape, true)], "{at}");
                        }
                        _ => assert!(sigils.is_empty(), "{at}: {sigils:?}"),
                    }
                }
            }
        }
    }
}

/// Candeth Keep's pillars' glow stands on each column's axis: the middle of the column's top ring
/// in the pillar's model, within a centimetre, for every cap.
#[test]
fn the_pillars_glow_stands_on_their_columns() {
    use pyreal_assets::{Decode, GfxObj, Setup};
    use pyreal_engine::pillar_glow;
    let store = pyreal_dat::testing::open_store_or_fail();
    for &setup in &pillar_glow::SETUPS {
        let id = DataId(setup);
        let bytes = store.read_typed(DbType::Setup, id).expect("the pillar");
        let s = Setup::decode_payload_in(store.era_of(id), id, &bytes).expect("its setup");
        let part = s.parts[0];
        let bytes = store.read_typed(DbType::GfxObj, part).expect("its model");
        let g = GfxObj::decode_payload_in(store.era_of(part), part, &bytes).expect("its model");
        for cap in pillar_glow::caps(setup) {
            // The column's top ring under this cap: the model's points 4.25 to 4.46 m up near it.
            let ring: Vec<_> = g
                .vertex_array
                .vertices
                .iter()
                .map(|v| v.position)
                .filter(|p| (4.25..4.46).contains(&p.z) && (p.y - cap.y).abs() < 0.6)
                .collect();
            assert!(ring.len() >= 6, "{setup:#010X}: {} points", ring.len());
            let (lo, hi) = ring.iter().fold(
                ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)),
                |(lo, hi), p| {
                    (
                        (lo.0.min(p.x), lo.1.min(p.y)),
                        (hi.0.max(p.x), hi.1.max(p.y)),
                    )
                },
            );
            let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
            let off = pyreal_primitives::num::math::hypotf(mid.0 - cap.x, mid.1 - cap.y);
            assert!(
                off < 0.01,
                "{setup:#010X}: {cap:?} is {off} m off the column's {mid:?}"
            );
        }
    }
}

/// An armour spell's suit keeps to the body it lands on, whatever its size: on a player, a
/// Drudge, a Lugian, a Tusker, an Olthoi, the big four-legged beast and a rat, each in its combat
/// stance with a player standing at its reach (the two setups' radii apart, or just clear of the
/// beast's legs, which reach past its radius), every plate lies within the body's own mesh boxes
/// (and the suit's gap and a plate past them) and none on the player beside it.
#[test]
fn a_big_creatures_armour_keeps_to_its_own_body() {
    use pyreal_animation::MotionCommand;
    use pyreal_engine::asset::object::frame_affine;
    use pyreal_engine::body::Body;
    use pyreal_engine::spell_armor::plates;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let mut particles = Particles::default();
    // A body of `setup` moving by `table` at `scale` in its combat stance, at `at`.
    let stand = |particles: &mut Particles, setup: u32, table: u32, scale: f32, at: Vec3| {
        let frame = Frame::new(at, Quat::IDENTITY);
        let mut body = Body::new(Arc::clone(&assets), DataId(setup), None, frame).expect("a body");
        if table != 0 {
            assert!(body.driver.set_motion_table(DataId(table)), "{table:#X}");
        }
        body.driver.scale = scale;
        body.driver
            .part_array
            .set_scale_internal(Vec3::new(scale, scale, scale));
        if let Some(c) = MotionCommand::from_name("HandCombat") {
            let _ = body.command(c);
        }
        body.advance(0.6);
        let _ = body.pose();
        for p in &body.driver.part_array.parts {
            pyreal_engine::particles::prepare_box(particles, &store, p.gfxobj_id);
        }
        body
    };
    // Each part's mesh box where it stands: its own frame from the world's, and its corners.
    let boxes = |body: &Body, parts: &Particles| -> Vec<(glam::Affine3A, glam::Vec3, glam::Vec3)> {
        body.driver
            .part_array
            .parts
            .iter()
            .filter_map(|p| {
                let (lo, hi) = (*parts.part_boxes.get(&p.gfxobj_id.0)?)?;
                let s = glam::Vec3::new(p.gfxobj_scale.x, p.gfxobj_scale.y, p.gfxobj_scale.z);
                let to_part = frame_affine(&p.pos).inverse();
                Some((to_part, lo * s, hi * s))
            })
            .collect()
    };
    // Player: an Aluvian man; then the creatures (setup, motion table, scale).
    let man = (0x0200_0001, 0x0900_0001, 1.0);
    // How far his mesh reaches toward a creature beside him.
    let his_lo = {
        let him = stand(&mut particles, man.0, man.1, 1.0, Vec3::new(0.0, 0.0, 0.0));
        boxes(&him, &particles)
            .iter()
            .flat_map(|(to_part, lo, hi)| {
                let to_world = to_part.inverse();
                [*lo, *hi].map(|c| to_world.transform_point3(c).x)
            })
            .fold(0.0, f32::min)
    };
    for (name, (setup, table, scale)) in [
        ("player", man),
        ("drudge", (0x0200_0034, 0x0900_0008, 0.95)),
        ("lugian", (0x0200_0038, 0x0900_0006, 1.0)),
        ("tusker", (0x0200_0964, 0x0900_000C, 1.0)),
        ("olthoi", (0x0200_0419, 0x0900_0002, 1.2)),
        ("beast", (0x0200_1162, 0, 1.0)),
        ("rat", (0x0200_003D, 0x0900_000E, 2.1)),
    ] {
        let body = stand(
            &mut particles,
            setup,
            table,
            scale,
            Vec3::new(100.0, 100.0, 0.0),
        );
        let took = std::time::Instant::now();
        let shell = particles.fit(&body.driver);
        let took = took.elapsed();
        let place = frame_affine(&body.driver.particle_parent_frame());
        let to_body = place.inverse();
        let laid = plates(&shell, |k| match k {
            Some(k) => body
                .driver
                .part_array
                .parts
                .get(k)
                .map(|p| to_body * frame_affine(&p.pos)),
            None => Some(glam::Affine3A::IDENTITY),
        });
        assert!(laid.len() > 20, "{name}: {} plates", laid.len());
        // Within the body's own mesh boxes, the gap and a plate.
        let (lo, hi) = boxes(&body, &particles)
            .iter()
            .flat_map(|(to_part, lo, hi)| {
                let to_world = to_part.inverse();
                (0..8).map(move |c| {
                    to_body.transform_point3(to_world.transform_point3(glam::Vec3::new(
                        if c & 1 == 0 { lo.x } else { hi.x },
                        if c & 2 == 0 { lo.y } else { hi.y },
                        if c & 4 == 0 { lo.z } else { hi.z },
                    )))
                })
            })
            .fold(
                (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN)),
                |(l, m), p| (l.min(p), m.max(p)),
            );
        let reach = 0.05 * shell.size + laid.iter().map(|p| p.half.y).fold(0.0, f32::max);
        for p in &laid {
            assert!(
                p.at.cmpge(lo - reach).all() && p.at.cmple(hi + reach).all(),
                "{name}: {p:?} past {lo} {hi}"
            );
        }
        // A player at its reach: the two setups' radii apart, or just clear of its mesh and the
        // suit's gap where they reach into his (the beast's legs).
        let radius = |s: u32| assets.setup(DataId(s)).map_or(0.5, |d| d.radius);
        let apart =
            (radius(setup) * scale + radius(man.0)).max(hi.x + 0.05 * shell.size - his_lo + 0.02);
        let other = stand(
            &mut particles,
            man.0,
            man.1,
            1.0,
            Vec3::new(100.0 + apart, 100.0, 0.0),
        );
        let theirs = boxes(&other, &particles);
        for p in &laid {
            let w = place.transform_point3(p.at);
            let on = theirs.iter().any(|(to_part, lo, hi)| {
                let q = to_part.transform_point3(w);
                q.cmpge(*lo).all() && q.cmple(*hi).all()
            });
            assert!(!on, "{name}: a plate at {w} on the player {apart} m off");
        }
        let wide = laid
            .iter()
            .map(|p| p.at.truncate().length())
            .fold(0.0, f32::max);
        println!(
            "{name}: {} plates, size {:.2}, body {lo} {hi}, suit reaches {wide:.2} m, player {apart:.2} m off, fitted in {took:?}",
            laid.len(),
            shell.size
        );
    }
}

/// A frost elemental (0x02000CAC, 0x020018F5) is its snow, drawn as a volume; the same snow worn
/// by a solid body (0x02000D5F, a Glacial Knight 0x02001482, a drudge playing the elemental's
/// script) is retail's pictures, with the body seen through it.
#[test]
fn snow_worn_over_a_solid_body_is_drawn_as_pictures() {
    use pyreal_engine::particles::Look;
    use pyreal_engine::puffs::{picture, picture_half, SNOW};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let snow = DataId(0x0100_0FC3);
    let looks = |setup: u32, script: Option<DataId>| -> Vec<Look> {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
        d.env.in_cell = true;
        let (size, colour, slender) = picture(&store, snow);
        let mut p = Particles {
            smoke: true,
            ..Particles::default()
        };
        p.sprites.insert(
            snow.0,
            Some(pyreal_engine::particles::Sprite {
                mesh: pyreal_engine::scene::MeshId(0),
                cards: Vec::new(),
                draws: vec![pyreal_engine::scene::Draw {
                    first_index: 0,
                    index_count: 0,
                    material: 0,
                    pipeline: pyreal_engine::scene::PipelineKind::Additive,
                    marks: pyreal_engine::object_shaders::Effects::NONE,
                }],
                mode: 0,
                reach: 100.0,
                tone: pyreal_engine::lamps::tone(&store, snow),
                size,
                colour,
                slender,
                half: picture_half(&store, snow),
                bound: 1.0,
                fire: None,
                glow: None,
                soft: false,
                beam: None,
                spark: None,
            }),
        );
        let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
        for k in 0..120 {
            d.env.position = Position::new(CellId(0x1134_0025), frame);
            d.cur_time = ServerTime(1000.0 + f64::from(k) / 60.0);
            if let (1, Some(s)) = (k, script) {
                assert!(d.play_script_id(s), "the script plays");
            }
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
        }
        let none = (Vec::new(), Vec::new());
        p.gather(
            &d,
            OUTSIDE,
            glam::Vec3::ZERO,
            glam::Vec3::new(30.0, 35.0, 13.0),
            false,
            false,
            &none,
        );
        let drawn = p.external.iter().filter(|x| x.sprite == snow.0);
        drawn.map(|x| x.look).collect()
    };
    let volume = |l: &Look| matches!(l, Look::Puff(SNOW) | Look::Flake(_));
    for elemental in [0x0200_0CAC, 0x0200_18F5] {
        let l = looks(elemental, None);
        assert!(
            !l.is_empty() && l.iter().all(volume),
            "{elemental:#X}: {l:?}"
        );
    }
    let script = assets
        .setup(DataId(0x0200_18F5))
        .and_then(|s| s.default_script);
    for (body, plays) in [
        (0x0200_0D5F, None),
        (0x0200_1482, None),
        (0x0200_07DD, script),
    ] {
        let l = looks(body, plays);
        assert!(!l.is_empty() && !l.iter().any(volume), "{body:#X}: {l:?}");
    }
}

/// A knight wrapped in lightning (0x02000D60) lights what is round it in its sparks' violet, from the
/// arcs jumping between them too while spells are enhanced, and one wrapped in fire (0x02001483) in
/// its flames' orange, those drawn as retail's pictures; an archer with fire on one part (0x020012D1)
/// keeps a body of fire.
#[test]
fn a_solid_bodys_sparks_and_flames_light_what_is_round_it() {
    use pyreal_engine::puffs::{picture, picture_half};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let run =
        |setup: u32, spells: bool| -> (Vec<pyreal_engine::lamps::Lamp>, usize, usize, usize) {
            let mut d = MotionDriver::new(Arc::clone(&assets));
            assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
            d.env.in_cell = true;
            let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
            for k in 0..120 {
                d.env.position = Position::new(CellId(0x1134_0025), frame);
                d.cur_time = ServerTime(1000.0 + f64::from(k) / 60.0);
                d.update_parts(&frame);
                d.update_scripts();
                d.update_particles(true);
            }
            let mut p = Particles {
                smoke: true,
                fire_bodies: true,
                spells,
                clock: 1002.0,
                ..Particles::default()
            };
            for e in d.particles.iter() {
                let id = pyreal_engine::particles::sprite_of(&e.info);
                let (size, colour, slender) = picture(&store, id);
                p.sprites.insert(
                    id.0,
                    Some(pyreal_engine::particles::Sprite {
                        mesh: pyreal_engine::scene::MeshId(0),
                        cards: Vec::new(),
                        draws: vec![pyreal_engine::scene::Draw {
                            first_index: 0,
                            index_count: 0,
                            material: 0,
                            pipeline: pyreal_engine::scene::PipelineKind::Additive,
                            marks: pyreal_engine::object_shaders::Effects::NONE,
                        }],
                        mode: 0,
                        reach: 100.0,
                        tone: pyreal_engine::lamps::tone(&store, id),
                        size,
                        colour,
                        slender,
                        half: picture_half(&store, id),
                        bound: 1.0,
                        fire: pyreal_engine::body_fire::fire_picture(&store, id),
                        glow: None,
                        soft: false,
                        beam: None,
                        spark: pyreal_engine::bolts::lightning_picture(&store, id),
                    }),
                );
            }
            let none = (Vec::new(), Vec::new());
            let eye = glam::Vec3::new(30.0, 35.0, 13.0);
            // Four seconds of frames, each gathered and collected as the game does (collecting drops
            // the arcs that are over): the frame with the most lamps, and the arcs thrown in all.
            let (mut most, mut fires, mut drawn) = (Vec::new(), 0, 0);
            let mut arcs = std::collections::HashSet::new();
            for _ in 0..120 {
                p.clock += 1.0 / 30.0;
                (p.glow_lamps, p.fires, p.external) = Default::default();
                p.gather(&d, OUTSIDE, glam::Vec3::ZERO, eye, false, false, &none);
                (fires, drawn) = (p.fires.len(), p.external.len());
                assert!(p.strikes.len() <= pyreal_engine::spell_lightning::WORN_MOST);
                arcs.extend(p.strikes.keys().copied());
                if p.glow_lamps.len() > most.len() {
                    most.clone_from(&p.glow_lamps);
                }
                p.collect(eye, &[], |_| true);
            }
            (most, fires, drawn, arcs.len())
        };
    let (steady, fires, drawn, arcs) = run(0x0200_0D60, false);
    assert!(steady.len() == pyreal_engine::glow::WORN_LAMPS && fires == 0 && drawn > 0);
    assert_eq!(arcs, 0);
    let (storm, _, sparks, arcs) = run(0x0200_0D60, true);
    assert!(
        arcs > pyreal_engine::spell_lightning::WORN_MOST,
        "{arcs} arcs"
    );
    assert!(storm.len() > steady.len(), "{} lamps", storm.len());
    assert_eq!(sparks, drawn, "retail's sparks stay");
    assert!(storm
        .iter()
        .all(|l| l.colour.z > l.colour.x && l.colour.x > l.colour.y));
    let (burning, fires, drawn, arcs) = run(0x0200_1483, true);
    assert_eq!(arcs, 0);
    assert!(burning.len() == pyreal_engine::glow::WORN_LAMPS && fires == 0 && drawn > 0);
    assert!(burning
        .iter()
        .all(|l| l.colour.x > l.colour.y && l.colour.y > l.colour.z));
    let (archer, fires, ..) = run(0x0200_12D1, true);
    assert!(archer.is_empty() && fires == 1, "{} {fires}", archer.len());
}

/// A Festival Stone's haze, one broad ball of light held still, is retail's picture and not a
/// body of fire, though its picture passes for a flame's; its light is steady. A torch's smaller
/// glow burns, and so does the haze's picture in a stream of puffs.
#[test]
fn a_festival_stones_haze_is_no_fire() {
    use pyreal_engine::lamps::{self, Flicker};
    use pyreal_engine::roles::{role_of, Role};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let sprite = |id: DataId| pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 1.0,
        tone: lamps::tone(&store, id),
        size: 1.0,
        colour: glam::Vec3::ONE,
        slender: false,
        half: pyreal_engine::puffs::picture_half(&store, id),
        bound: 1.0,
        fire: pyreal_engine::body_fire::fire_picture(&store, id),
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let role = |e: &pyreal_animation::data::ParticleEmitterInfo| {
        let id = pyreal_engine::particles::sprite_of(e);
        let s = sprite(id);
        assert!(s.fire.is_some(), "{:#X} passes for a flame", id.0);
        role_of(id.0, &s, e)
    };
    let haze = assets.emitter_info(DataId(0x3200_03E7)).expect("the haze");
    assert_eq!(role(&haze), Role::Picture);
    let glow = assets.emitter_info(DataId(0x3200_0141)).expect("a torch's");
    assert!(matches!(role(&glow), Role::Fire(_)));
    let mut puffs = *haze;
    puffs.max_particles = 20;
    assert!(matches!(role(&puffs), Role::Fire(_)));

    let stone = lamps::examine(&store, DataId(0x0200_0642));
    assert!(!stone.is_empty());
    assert!(
        stone.iter().all(|l| l.flicker == Flicker::Steady),
        "{stone:?}"
    );
    let torch = lamps::examine(&store, DataId(0x0200_01E5));
    assert!(torch.iter().any(|l| l.flicker == Flicker::Flame));
}

/// A Festival Stone's blue light, a soft ball drawn a little off its card's middle, is a ball in
/// each era; the small stars that rise with it stay stars.
#[test]
fn a_festival_stones_blue_lights_are_soft_balls() {
    use pyreal_engine::glow::{glow_of, GlowKind};
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        let kind = |id: u32| glow_of(&store, DataId(id)).map(|g| g.kind);
        assert_eq!(kind(0x0100_1925), Some(GlowKind::Ball));
        assert_eq!(kind(0x0100_10ED), Some(GlowKind::Star));
    }
}

/// An Acid Stream (setup 0x020003F6) flies as retail's glob and streams its bubbles by the metre
/// (0x3200018D to 0x3200018F, by its level): its cloud. Its impact (0x32000162 to 0x32000164)
/// bursts in liquid. Torrential Acid's strike (0x320004C0) streams another picture and stays
/// retail's. In each era.
#[test]
fn an_acid_stream_is_a_glob_streaming_bubbles() {
    use pyreal_engine::particles::sprite_of;
    use pyreal_engine::spell_acid::{liquid, stream, GLOB};
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        let assets = DatAnimAssets::new(Arc::new(store));
        let glob = assets.setup(DataId(0x0200_03F6)).expect("the glob");
        assert_eq!(glob.parts, [DataId(GLOB)]);
        let emitter = |id: u32| assets.emitter_info(DataId(id)).expect("the emitter");
        for id in 0x3200_018D..=0x3200_018F {
            let e = emitter(id);
            assert!(stream(sprite_of(&e).0, &e), "{id:#010X}");
        }
        for id in 0x3200_0162..=0x3200_0164 {
            let e = emitter(id);
            let picture = sprite_of(&e).0;
            assert!(liquid(picture, &e) && !stream(picture, &e), "{id:#010X}");
        }
        if let Some(e) = assets.emitter_info(DataId(0x3200_04C0)) {
            assert!(!liquid(sprite_of(&e).0, &e));
        }
    }
}
