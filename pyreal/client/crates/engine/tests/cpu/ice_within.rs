//! A moving clear body with a light of its own (a Frost Bolt's star) glows with it from inside.

use pyreal_engine::renderer::source;

/// The ice shader asks for its object's own lamps, only for a clear body that moves, and adds
/// their light at one brightness on screen: never through the exposure.
#[test]
fn a_moving_clear_body_glows_with_its_own_lamps() {
    let forward = source::forward();
    assert!(forward.contains("fn lamp_within(own: u32"));
    let ice = &forward[forward
        .find("fn fs_ice(")
        .expect("the ice's fragment stage")..];
    let at = ice
        .find("lamp_within(in.object - 1u")
        .expect("its own lamps");
    let gate = &ice[at.saturating_sub(200)..at];
    assert!(gate.contains("(in.fade >> 31u) != 0u") && gate.contains("has(F_LAMPS)"));
    let adds = &ice[at..at + 400];
    assert!(adds.contains("* ICE_WITHIN") && !adds.contains("glow_of("));
    // Its own lamps alone, whatever way its faces turn.
    let within = &forward[forward.find("fn lamp_within(").expect("it")..];
    let within = &within[..within.find("fn lamp_light(").expect("the next")];
    assert!(within.contains("(l.object & 0xFFFFFFu) != own") && !within.contains("dot(n"));
}
