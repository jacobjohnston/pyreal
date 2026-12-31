//! The top right line: the player's clock, the server's name and the ping, and the tooltips of its
//! parts, the world's date and time over the clock and the connection's over the rest.

use pyreal_horizon::art::Family;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::hud::WORLD_TIME;

use crate::Harness;

/// The line as drawn: what it reads (spaces draw nothing, so they are not read) and where each of
/// its letters is, left to right, in screen pixels.
#[derive(Debug)]
struct Line {
    text: String,
    glyphs: Vec<Rect>,
}

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        local_time: Some("8:42 PM".into()),
        world: Some("Dereth".into()),
        ping_ms: Some(45.2),
        link_quiet: Some(0.4),
        game_time: Some(("Morningthaw 17, 124 P.Y.".into(), "Foredawn".into())),
        ..GameState::default()
    }
}

/// The line read from its white letters at the screen's top right, without their dark edges.
fn line(h: &mut Harness, state: &GameState) -> Line {
    h.move_to(900.0, 500.0);
    h.frame(state);
    let face = h.ui.art.font(Family::Body, 12.0).expect("the face");
    let letters: Vec<(Option<_>, Rect, char)> = (' '..='~')
        .filter_map(|ch| {
            let g = *face.font.glyph(ch)?;
            let [x, y, w, height] = [g.x.into(), g.y.into(), g.w.into(), g.h.into()];
            let src = Rect::new(x, y, w, height);
            Some((h.ui.art.font_page(&face, g.page), src, ch))
        })
        .collect();
    let within = Rect::new(1200.0, 0.0, 720.0, 26.0);
    let mut read: Vec<(char, Rect)> = h
        .list
        .quads
        .iter()
        .filter(|q| q.colour == 0xFFFF_FFFF && within.contains(q.dst.x, q.dst.y))
        .filter_map(|q| {
            let of = |(tex, src, _): &&(Option<_>, Rect, char)| *tex == q.tex && *src == q.src;
            letters.iter().find(of).map(|(_, _, ch)| (*ch, q.dst))
        })
        .collect();
    read.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    let (text, glyphs) = read.into_iter().unzip();
    Line { text, glyphs }
}

/// The line reads the time, a bar, the server and its ping; a part not known takes its bar or dash
/// with it.
#[test]
fn the_line_reads_the_time_the_server_and_the_ping_and_a_part_missing_leaves_no_mark() {
    let mut h = Harness::with_built_in_art();
    for (clock, world, ping, want) in [
        (true, true, true, "8:42PM|Dereth-45ms"),
        (false, true, true, "Dereth-45ms"),
        (true, false, true, "8:42PM|45ms"),
        (true, true, false, "8:42PM|Dereth"),
        (true, false, false, "8:42PM"),
        (false, true, false, "Dereth"),
        (false, false, true, "45ms"),
        (false, false, false, ""),
    ] {
        let mut state = in_world();
        if !clock {
            state.local_time = None;
        }
        if !world {
            state.world = None;
        }
        if !ping {
            state.ping_ms = None;
        }
        assert_eq!(line(&mut h, &state).text, want);
    }
}

/// The tooltip with the pointer at `x` on the line.
fn tip_at(h: &mut Harness, state: &GameState, x: f32) -> Option<(String, Vec<String>)> {
    h.move_to(x, 14.0);
    h.frame(state);
    h.frame(state);
    h.ui.hud
        .shown_tip()
        .map(|(title, lines)| (title.to_owned(), lines.to_vec()))
}

/// The clock's tooltip gives the world's date and time alone; the server's name, the ping and the
/// lamp give the connection alone; the bar between them gives nothing.
#[test]
fn the_clock_tells_the_world_s_date_and_time_and_the_server_and_ping_tell_the_connection() {
    let mut h = Harness::with_built_in_art();
    let state = in_world();
    let drawn = line(&mut h, &state);
    let at = |i: usize| drawn.glyphs[i].x + drawn.glyphs[i].w / 2.0;
    let bar = drawn.text.find('|').expect("the bar");
    let dash = drawn.text.find('-').expect("the dash");
    let world_time = Some((
        WORLD_TIME.to_owned(),
        vec![
            "Date: Morningthaw 17, 124 P.Y.".to_owned(),
            "Time: Foredawn".to_owned(),
        ],
    ));
    for i in [0, bar - 1] {
        assert_eq!(tip_at(&mut h, &state, at(i)), world_time, "letter {i}");
    }
    assert_eq!(tip_at(&mut h, &state, at(bar)), None, "between the two");
    let connection = Some((
        "Connection".to_owned(),
        vec![
            "Round trip: 45 ms".to_owned(),
            "Packet loss: 0.0%".to_owned(),
            "Last heard: 0.4 s ago".to_owned(),
        ],
    ));
    for x in [at(bar + 1), at(dash - 1), at(dash + 1), 1900.0] {
        assert_eq!(tip_at(&mut h, &state, x), connection, "at {x}");
    }
    // The line stands clear of the lamp.
    let last = drawn.glyphs.last().expect("letters");
    assert!(last.right() <= 1920.0 - 24.0);
}

/// A world that has given no date or time yet has no tooltip on the clock, and one of the two
/// missing leaves no empty line.
#[test]
fn a_world_with_no_date_or_time_has_no_tooltip_on_the_clock() {
    let mut h = Harness::with_built_in_art();
    let mut state = in_world();
    let x = line(&mut h, &state).glyphs[0].x + 4.0;
    for none in [None, Some((" ".to_owned(), " ".to_owned()))] {
        state.game_time = none;
        assert_eq!(tip_at(&mut h, &state, x), None);
    }
    state.game_time = Some((" ".into(), "Foredawn".into()));
    let (_, lines) = tip_at(&mut h, &state, x).expect("the time alone");
    assert_eq!(lines, ["Time: Foredawn"]);
}
