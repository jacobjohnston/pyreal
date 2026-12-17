//! Two spells landing on one body: the second's slot-1 emitter does not cut the first short.
//! Fixture: the shipped retail DAT records.

use super::common;

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::MotionDriver;
use pyreal_primitives::{DataId, ServerTime};

const ALUVIAN_MALE_SETUP: DataId = DataId(0x0200_0001);
/// The player's script table.
const PLAYER_SCRIPTS: DataId = DataId(0x3400_0004);
/// Two spell landing types; at 1.0 each plays one slot-1 emitter of 100 particles.
const FIRST: u32 = 0x6;
const SECOND: u32 = 0x8;
const STEP: f64 = 1.0 / 30.0;

fn driver() -> MotionDriver {
    let assets = Arc::new(common::open());
    let setup = AnimAssets::setup(assets.as_ref(), ALUVIAN_MALE_SETUP).expect("the setup decodes");
    let mut d = MotionDriver::new(assets as Arc<dyn AnimAssets>);
    assert!(d.set_setup(setup), "the part array is built");
    d.script_table = Some(PLAYER_SCRIPTS);
    d.env.in_cell = true;
    d
}

fn tick(d: &mut MotionDriver, now: f64) {
    d.cur_time = ServerTime(now);
    d.update_scripts();
    d.update_particles(true);
}

/// When the last particle of the emitter in slot 1 dies, played alone.
fn played_alone(script_type: u32) -> f64 {
    let mut d = driver();
    d.cur_time = ServerTime(0.0);
    assert!(d.play_script_type(script_type, 1.0));
    let mut t = 0.0;
    tick(&mut d, t);
    assert!(d.particles.get(1).is_some(), "the spell made its emitter");
    while d.particles.get(1).is_some() {
        t += STEP;
        tick(&mut d, t);
        assert!(t < 30.0, "it never ends");
    }
    t
}

/// The first spell's particles stay after the second lands and its effect ends when it would have
/// alone; the second plays in slot 1 beside it.
#[test]
fn a_second_spell_does_not_cut_the_first_short() {
    let alone = played_alone(FIRST);

    let mut d = driver();
    d.cur_time = ServerTime(0.0);
    assert!(d.play_script_type(FIRST, 1.0));
    let mut t = 0.0;
    tick(&mut d, t);
    let first_info = Arc::clone(&d.particles.get(1).expect("first").info);
    let total = first_info.total_particles;
    while t < 1.0 {
        t += STEP;
        tick(&mut d, t);
    }
    let live = d.particles.get(1).expect("first").num_particles;
    assert!(live > 0, "the first's particles are still in the air");

    assert!(d.play_script_type(SECOND, 1.0));
    tick(&mut d, t);
    let second = d.particles.get(1).expect("second takes slot 1");
    assert!(
        !Arc::ptr_eq(&second.info, &first_info),
        "slot 1 is the second's"
    );
    let first = d
        .particles
        .iter()
        .find(|e| Arc::ptr_eq(&e.info, &first_info))
        .expect("the first keeps going beside the second");
    assert_eq!(
        first.num_particles, live,
        "none of its particles were dropped"
    );
    let first = first.id;
    assert_eq!(d.particles.len(), 2);

    let mut ended = None;
    while ended.is_none() {
        t += STEP;
        tick(&mut d, t);
        match d.particles.get(first) {
            Some(e) => assert!(e.total_emitted <= total),
            None => ended = Some(t),
        }
        assert!(t < 30.0, "the first never ends");
    }
    let ended = ended.unwrap_or_default();
    println!("first alone ends at {alone:.2} s, beside the second at {ended:.2} s");
    assert!(
        (ended - alone).abs() <= 2.0 * STEP,
        "the first ends at {ended:.2} s, alone at {alone:.2} s"
    );
}
