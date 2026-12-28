//! A creature's smoke as lit cards (`pyreal_engine::smoke_cards`): which kinds are cards, their
//! bodies' place in the balls' table and its shader's entries.

use pyreal_engine::puffs;
use pyreal_engine::renderer::source;
use pyreal_engine::smoke_cards::{drawn, plan, Plan, GROUPS};

/// A creature's smoke is cards whatever the run; dust, whirls and the other vapours are not.
#[test]
fn smoke_alone_is_drawn_as_cards_in_the_small_picture() {
    assert!(drawn(puffs::SMOKE));
    for kind in puffs::kinds().filter(|&k| k != puffs::SMOKE) {
        assert!(!drawn(kind), "kind {kind}");
    }
}

/// With no smoke the plan is the sum's own: every held body in the sum's groups.
#[test]
fn a_frame_without_cards_is_all_summed() {
    let runs = [(0, 3, 40.0), (3, 2, 30.0), (5, 4, 10.0)];
    let p = plan(
        &runs,
        &[3, 2, 4],
        &[true, false, true],
        &[false; 3],
        &[false; 3],
        &[20.0],
    );
    assert_eq!(
        p,
        Plan {
            mapped: vec![(0, 3), (5, 4)],
            draws: vec![(0, 3), (3, 7)],
            cards_from: 2,
            inner_from: vec![3, 7],
            order: vec![0, 2],
            runs: vec![Some(0), None, Some(1)],
        }
    );
}

/// A group's steam is drawn as cards over its summed bodies, so it stands after them in the
/// table: the group's columns part where the cards begin.
#[test]
fn a_groups_steam_cards_stand_after_its_summed_bodies() {
    let runs = [(0, 3, 40.0), (3, 2, 30.0), (5, 4, 20.0)];
    let p = plan(
        &runs,
        &[3, 2, 4],
        &[true; 3],
        &[false; 3],
        &[true, false, true],
        &[],
    );
    assert_eq!(p.mapped, [(3, 2), (0, 3), (5, 4)]);
    assert_eq!(p.order, [1, 0, 2]);
    assert_eq!(p.draws, [(0, 9)]);
    assert_eq!(p.inner_from, [2]);
    assert_eq!(p.runs, [Some(0), Some(0), Some(0)]);
    // All steam: the sum has no column of the group to draw.
    let p = plan(&runs, &[3, 2, 4], &[true; 3], &[false; 3], &[true; 3], &[]);
    assert_eq!((p.draws[0].0, p.inner_from[0]), (0, 0));
}

/// The cards' bodies take the table's last columns and groups of their own, parted by the summed
/// bodies between them as by any other draw.
#[test]
fn the_cards_bodies_stand_after_the_summed_in_groups_of_their_own() {
    let runs = [(0, 3, 40.0), (3, 2, 30.0), (5, 4, 20.0), (9, 1, 10.0)];
    let p = plan(
        &runs,
        &[3, 2, 4, 1],
        &[true; 4],
        &[true, false, true, true],
        &[false; 4],
        &[],
    );
    assert_eq!(p.mapped, [(3, 2), (0, 3), (5, 4), (9, 1)]);
    assert_eq!(p.draws, [(0, 2), (2, 5), (5, 10)]);
    assert_eq!(p.cards_from, 1);
    assert_eq!(p.runs, [Some(1), Some(0), Some(2), Some(2)]);
    // Never more groups than the cards' share: the farthest go together.
    let many: Vec<_> = (0..6u32).map(|k| (k, 1, 60.0 - 10.0 * k as f32)).collect();
    let between = [55.0, 45.0, 35.0, 25.0, 15.0];
    let p = plan(
        &many,
        &[1; 6],
        &[true; 6],
        &[true; 6],
        &[false; 6],
        &between,
    );
    assert_eq!(p.draws.len(), GROUPS);
    assert_eq!(p.cards_from, 0);
}

/// The cards' shader holds together in the forward module, and no pixel of a card loops over balls.
#[test]
fn the_cards_shader_has_its_entries_and_no_loop_over_balls_a_pixel() {
    let wgsl = source::forward();
    for entry in [
        "fn vs_smoke_card(",
        "fn fs_smoke_card(",
        "fn fs_smoke_cards_laid(",
    ] {
        assert!(wgsl.contains(entry), "{entry}");
    }
    let cards = include_str!("../../src/shaders/smoke_cards.wgsl");
    let seen = cards
        .split("fn smoke_card_seen(")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("smoke_card_seen");
    assert!(!seen.contains("for (") && !seen.contains("while"));
    assert_eq!(seen.matches("vapour_noise_at(").count(), 3);
}

/// A crown's cards stand at the frame's own size, and a pixel of one reads the noise once and loops
/// over nothing.
#[test]
fn the_crowns_cards_read_the_noise_once_a_pixel() {
    let wgsl = source::forward();
    assert!(wgsl.contains("fn vs_crown_card(") && wgsl.contains("fn fs_crown_card("));
    let seen = include_str!("../../src/shaders/crown_cards.wgsl")
        .split("fn fs_crown_card(")
        .nth(1)
        .expect("fs_crown_card");
    assert!(!seen.contains("for (") && !seen.contains("while") && !seen.contains("pow("));
    assert_eq!(seen.matches("vapour_noise_at(").count(), 1);
}
