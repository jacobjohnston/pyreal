//! The icons against RynthAi's own drawing: `rynthai_keys.json` is what RynthAi's icon code
//! (RynthSuite `rc/2026.11.next` at `88a02e28`, run outside the game with a recording stand-in
//! for its draw list and the Pyreal colours swapped in) drew for each key state, frame by frame
//! (every 7th frame of a 30 fps run, at most six a state). Each frame here must draw the same
//! shapes in the same order, with the same colours and segment counts, to a hundredth of a pixel.
//!
//! Set `PYREAL_RYNTHAI_ORACLE` to a fuller recording (every frame) to check against that instead.

use serde_json::Value;

use super::{buff_halo, combat_crossed, loot_chest, meta_states, nav_trail, sort_grid};
use super::{Canvas, Pt};
use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::vector::Op;

const TEXT: Argb = 0xFFEE_E1C5;
const FAINT: Argb = 0xFF8A_806A;
const KEY: Argb = 0xFF30_3030;
const BG: Argb = 0xFF20_1C18;
const CENTRE: Pt = (13.5, 15.0);
const EM: f32 = 15.0;
const SMALL: f32 = 11.0;

/// Draws state `id` at `now` (the recording's clock), as the recording did.
#[allow(clippy::too_many_lines)]
fn draw(id: &str, now: f64, c: &mut Canvas) -> bool {
    use combat_crossed::{Look as CL, Stance};
    use nav_trail::{Kind, Look as NL};
    let parts: Vec<&str> = id.split('.').collect();
    match parts.as_slice() {
        ["combat", weapon, look] => {
            let stance = match *weapon {
                "bow" => Stance::Missile,
                "wand" => Stance::Magic,
                _ => Stance::Melee,
            };
            let (colour, look) = match *look {
                "off" => (FAINT, CL::Off),
                "on" => (TEXT, CL::On),
                _ => (TEXT, CL::Fighting),
            };
            combat_crossed::draw(c, CENTRE, EM, colour, look, stance, true, now);
        }
        ["buff", look] => {
            let (colour, look) = match *look {
                "off" => (FAINT, buff_halo::Look::Off),
                "on" => (TEXT, buff_halo::Look::On),
                _ => (TEXT, buff_halo::Look::Casting),
            };
            buff_halo::draw(c, CENTRE, EM, colour, look, true, now);
        }
        ["nav", kind, look] => {
            let kind = match *kind {
                "loop" => Kind::Circular,
                "linear" => Kind::Linear,
                "once" => Kind::Once,
                "follow" => Kind::Follow,
                "patrol" => Kind::Patrol,
                "hunt" => Kind::Hunt,
                _ => Kind::None,
            };
            let (colour, look, boost) = match *look {
                "off" => (FAINT, NL::Off, false),
                "on" => (TEXT, NL::On, false),
                "run" => (TEXT, NL::Moving, false),
                "boost" => (TEXT, NL::On, true),
                _ => (TEXT, NL::Moving, true),
            };
            nav_trail::draw(c, CENTRE, EM, colour, look, kind, boost, true, now);
        }
        ["loot", look] => {
            use loot_chest::Look as L;
            let (colour, look, boost, ground) = match *look {
                "off" => (FAINT, L::Off, false, BG),
                "on" => (TEXT, L::On, false, KEY),
                "run" => (TEXT, L::Looting, false, KEY),
                "boost" => (TEXT, L::On, true, KEY),
                _ => (TEXT, L::Looting, true, KEY),
            };
            loot_chest::draw(c, CENTRE, EM, colour, look, boost, ground, true, now);
        }
        ["meta", look] => {
            use meta_states::Look as L;
            let (colour, look, ground) = match *look {
                "off" => (FAINT, L::Off, BG),
                "empty" => (TEXT, L::Empty, KEY),
                "on" => (TEXT, L::On, KEY),
                _ => (TEXT, L::Running, KEY),
            };
            let (mut node, mut flash) = (0, -1.0);
            if parts[1] == "change" {
                // The recording's own clock for this state: a change every 2.4 seconds.
                #[allow(clippy::cast_possible_truncation)]
                // LINT-OK: a frame count under 300.
                let i = ((now - 720.0) * 30.0).round() as i32;
                let t = pyreal_ui_kit::narrow(f64::from(i) / 30.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // LINT-OK: 0..3.
                let n = (t / 2.4) as usize;
                node = (n + 1) % meta_states::NODES;
                let f = (t % 2.4) / 0.8;
                flash = if f < 1.0 { f } else { -1.0 };
            }
            meta_states::draw(c, CENTRE, EM, colour, look, node, flash, ground, true, now);
        }
        ["sort", look] => {
            let (colour, look) = match *look {
                "off" => (FAINT, sort_grid::Look::Off),
                "on" => (TEXT, sort_grid::Look::On),
                _ => (TEXT, sort_grid::Look::Sorting),
            };
            sort_grid::draw(c, CENTRE, EM, colour, look, true, now);
        }
        ["act", "combat"] => combat_crossed::draw(
            c,
            CENTRE,
            SMALL,
            super::accent::RED,
            CL::Fighting,
            Stance::Melee,
            false,
            now,
        ),
        ["act", "loot"] => loot_chest::draw(
            c,
            CENTRE,
            SMALL,
            super::accent::GOLD,
            loot_chest::Look::Looting,
            false,
            0xFF20_1810,
            false,
            now,
        ),
        ["act", "nav"] => nav_trail::draw(
            c,
            CENTRE,
            SMALL,
            TEXT,
            NL::Moving,
            Kind::Circular,
            false,
            false,
            now,
        ),
        ["act", "buff"] => buff_halo::draw(
            c,
            CENTRE,
            SMALL,
            super::accent::VIOLET,
            buff_halo::Look::Casting,
            false,
            now,
        ),
        ["big", "buff", "run"] => buff_halo::draw(
            c,
            (CENTRE.0 * 1.5, CENTRE.1 * 1.5),
            EM * 1.5,
            TEXT,
            buff_halo::Look::Casting,
            true,
            now,
        ),
        ["big", "loot", "run"] => loot_chest::draw(
            c,
            (CENTRE.0 * 1.5, CENTRE.1 * 1.5),
            EM * 1.5,
            TEXT,
            loot_chest::Look::Looting,
            false,
            KEY,
            true,
            now,
        ),
        _ => return false,
    }
    true
}

/// An op as the recording writes it: its kind, colour, the numbers ahead of the points, the
/// points.
fn flatten(op: &Op) -> (char, Argb, Vec<f32>, Vec<Pt>) {
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a segment count.
    let n = |s: u32| s as f32;
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    match op {
        Op::Line {
            a,
            b,
            colour,
            width,
        } => ('L', *colour, vec![*width], vec![*a, *b]),
        Op::Polyline {
            pts,
            closed,
            colour,
            width,
        } => ('P', *colour, vec![*width, flag(*closed)], pts.clone()),
        Op::Fill { pts, colour } => ('F', *colour, vec![], pts.clone()),
        Op::Disc {
            c,
            r,
            segments,
            colour,
        } => ('C', *colour, vec![*r, n(*segments)], vec![*c]),
        Op::Ring {
            c,
            r,
            segments,
            colour,
            width,
        } => ('O', *colour, vec![*width, *r, n(*segments)], vec![*c]),
        Op::Frame {
            min,
            max,
            rounding,
            colour,
            width,
        } => ('R', *colour, vec![*width, *rounding], vec![*min, *max]),
        Op::Box {
            min,
            max,
            rounding,
            colour,
        } => ('B', *colour, vec![*rounding], vec![*min, *max]),
    }
}

/// How many numbers ahead of the points each kind has.
const fn head(kind: char) -> usize {
    match kind {
        'L' | 'B' => 1,
        'P' | 'C' | 'R' => 2,
        'O' => 3,
        _ => 0,
    }
}

fn close_colour(a: Argb, b: Argb) -> bool {
    let alpha = |c: Argb| i64::from(c >> 24);
    (a & 0x00FF_FFFF) == (b & 0x00FF_FFFF) && (alpha(a) - alpha(b)).abs() <= 1
}

/// Every difference between the recording `oracle` and the icons here, as lines.
fn compare(oracle: &Value, tolerance: f32) -> (usize, Vec<String>) {
    let mut wrong = Vec::new();
    let mut frames = 0;
    let states = oracle.as_object().expect("states");
    for (id, state) in states {
        let nows = state["now"].as_array().expect("now");
        let all = state["frames"].as_array().expect("frames");
        for (now, want) in nows.iter().zip(all) {
            let now = now.as_f64().expect("a time");
            let want = want.as_array().expect("ops");
            let mut c = Canvas::new();
            if !draw(id, now, &mut c) {
                wrong.push(format!("{id}: no such state here"));
                break;
            }
            frames += 1;
            let at = format!("{id} @ {now:.3}");
            if c.ops.len() != want.len() {
                wrong.push(format!(
                    "{at}: {} shapes, RynthAi {}",
                    c.ops.len(),
                    want.len()
                ));
                continue;
            }
            for (k, (op, w)) in c.ops.iter().zip(want).enumerate() {
                let w = w.as_array().expect("op");
                let (kind, colour, nums, pts) = flatten(op);
                let wkind = w[0].as_str().unwrap_or("?");
                let wcol = u32::from_str_radix(w[1].as_str().unwrap_or("0"), 16).unwrap_or(0);
                if !wkind.starts_with(kind) {
                    wrong.push(format!("{at} #{k}: {kind}, RynthAi {wkind}"));
                    continue;
                }
                if !close_colour(colour, wcol) {
                    wrong.push(format!(
                        "{at} #{k} {kind}: colour {colour:08X}, RynthAi {wcol:08X}"
                    ));
                }
                #[allow(clippy::cast_possible_truncation)]
                // LINT-OK: pixel numbers.
                let got: Vec<f32> = w[2..]
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(f64::NAN) as f32)
                    .collect();
                let mine: Vec<f32> = nums
                    .iter()
                    .copied()
                    .chain(pts.iter().flat_map(|p| [p.0, p.1]))
                    .collect();
                if got.len() != mine.len() || got.len() < head(kind) {
                    wrong.push(format!(
                        "{at} #{k} {kind}: {} numbers, RynthAi {}",
                        mine.len(),
                        got.len()
                    ));
                    continue;
                }
                if let Some((j, (a, b))) = mine
                    .iter()
                    .zip(&got)
                    .enumerate()
                    .find(|(_, (a, b))| (*a - *b).abs() > tolerance)
                {
                    wrong.push(format!("{at} #{k} {kind}: number {j} is {a}, RynthAi {b}"));
                }
            }
        }
    }
    (frames, wrong)
}

fn check(json: &str) {
    let oracle: Value = serde_json::from_str(json).expect("the recording reads");
    let (frames, wrong) = compare(&oracle, 0.01);
    assert!(frames > 100, "only {frames} frames compared");
    assert!(
        wrong.is_empty(),
        "{} differences from RynthAi's drawing over {frames} frames; the first:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn every_key_state_draws_as_rynthai_draws_it() {
    check(include_str!("rynthai_keys.json"));
}

#[test]
fn every_frame_of_the_full_recording_when_given() {
    if let Ok(path) = std::env::var("PYREAL_RYNTHAI_ORACLE") {
        check(&std::fs::read_to_string(path).expect("the full recording"));
    }
}
