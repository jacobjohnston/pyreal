//! The panel's small line icons: RynthAi draws these from an icon font (Phosphor) Pyreal doesn't
//! carry, so each is drawn here in a few strokes on a 16-unit square, in the same places and
//! sizes, after the icon it stands for.

use std::f32::consts::{PI, TAU};

use pyreal_ui_kit::draw::Argb;

use crate::icons::{add, dir, mul, Canvas, Pt};

/// The icons, by the Phosphor icon each stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Lock,
    LockOpen,
    DotsThree,
    ArrowsIn,
    ArrowsOut,
    ArrowsClockwise,
    /// One arrow turning clockwise, its head at the top clear of a key's corner light: Rotate.
    ArrowClockwise,
    FileCode,
    Skull,
    Gear,
    MapPin,
    Globe,
    Backpack,
    Footprints,
    Crosshair,
    User,
    Warning,
    Ruler,
    Files,
    SquaresFour,
    /// A window with its title bar: a script's own window.
    AppWindow,
    Sliders,
    X,
    Plus,
    /// An outlined medical cross: Replenish Vitals.
    Cross,
    Minus,
    CaretDown,
    CaretLeft,
    CaretRight,
    CaretUp,
    Copy,
    Trash,
    Desktop,
    Star,
    TreasureChest,
    Sparkle,
    Magnifier,
    Scroll,
    ArrowSquareOut,
    /// The same frame with the arrow coming in: Dock.
    ArrowSquareIn,
    Info,
    Flask,
    Battery,
    MapTrifold,
    Hourglass,
    Coins,
    Knife,
    ArrowLeft,
    ArrowRight,
    Heart,
    /// A heart with a pulse across it: the vitals' bars.
    Heartbeat,
    Drop,
    Lightning,
    Bag,
    Sneaker,
    Sword,
    Code,
    SortAscending,
    Pin,
    /// A turned-back arrow: Undo.
    Undo,
    /// A tick: Saved, OK.
    Check,
    FloppyDisk,
    PencilSimple,
    /// A box with a tick, and an empty box: a thing on and off.
    CheckSquare,
    Square,
    ArrowUp,
    ArrowDown,
    /// Two columns of three dots: a row's handle to drag it by.
    DotsSixVertical,
    /// Two letters A: a name.
    TextAa,
    Play,
    Stop,
    /// A flight of steps: the Navigation map's Dungeon.
    Stairs,
    /// A ring with four ticks and a dot in it: the Navigation map's Here.
    Locate,
    Sun,
    /// A crescent open to the upper right.
    Moon,
    /// A robot's head: RynthAi on RynthCore's bar.
    Robot,
    Eye,
    Hammer,
}

/// `g` centred in the box at `min` of `size`, `px` pixels across, in `colour`.
pub fn glyph(c: &mut Canvas, g: Glyph, min: Pt, size: Pt, px: f32, colour: Argb) {
    let s = px / 16.0;
    let o = (
        (min.0 + (size.0 - px) * 0.5).round(),
        (min.1 + (size.1 - px) * 0.5).round(),
    );
    let at = |x: f32, y: f32| add(o, (x * s, y * s));
    let w = (1.4 * s).max(1.0);
    let line = |c: &mut Canvas, a: (f32, f32), b: (f32, f32)| {
        c.add_line(at(a.0, a.1), at(b.0, b.1), colour, w);
    };
    let poly = |c: &mut Canvas, pts: &[(f32, f32)], closed: bool| {
        let pts: Vec<Pt> = pts.iter().map(|p| at(p.0, p.1)).collect();
        c.add_polyline(&pts, colour, closed, w);
    };
    let fill = |c: &mut Canvas, pts: &[(f32, f32)]| {
        let pts: Vec<Pt> = pts.iter().map(|p| at(p.0, p.1)).collect();
        c.add_concave_poly_filled(&pts, colour);
    };
    let ring = |c: &mut Canvas, x: f32, y: f32, r: f32| {
        c.add_circle(at(x, y), r * s, colour, 20, w);
    };
    let dot = |c: &mut Canvas, x: f32, y: f32, r: f32| {
        c.add_circle_filled(at(x, y), r * s, colour, 12);
    };
    let rect = |c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        c.add_rect(at(x0, y0), at(x1, y1), colour, r * s, w);
    };
    let arc = |c: &mut Canvas, x: f32, y: f32, r: f32, a0: f32, a1: f32| {
        c.path_arc_to(at(x, y), r * s, a0, a1, 12);
        c.path_stroke(colour, false, w);
    };
    match g {
        Glyph::Lock | Glyph::LockOpen => {
            rect(c, 3.0, 7.0, 13.0, 14.5, 1.5);
            if g == Glyph::Lock {
                arc(c, 8.0, 6.5, 3.0, PI, TAU);
                line(c, (5.0, 6.5), (5.0, 7.0));
                line(c, (11.0, 6.5), (11.0, 7.0));
            } else {
                arc(c, 11.0, 5.0, 3.0, PI, TAU);
                line(c, (8.0, 5.0), (8.0, 7.0));
            }
            dot(c, 8.0, 10.8, 1.1);
        }
        Glyph::DotsThree => {
            for x in [3.5, 8.0, 12.5] {
                dot(c, x, 8.0, 1.4);
            }
        }
        Glyph::ArrowsIn => {
            line(c, (2.0, 8.0), (14.0, 8.0));
            poly(c, &[(5.5, 1.5), (8.0, 4.5), (10.5, 1.5)], false);
            line(c, (8.0, 0.5), (8.0, 4.5));
            poly(c, &[(5.5, 14.5), (8.0, 11.5), (10.5, 14.5)], false);
            line(c, (8.0, 15.5), (8.0, 11.5));
        }
        Glyph::ArrowsOut => {
            line(c, (2.0, 8.0), (14.0, 8.0));
            poly(c, &[(5.5, 3.5), (8.0, 1.0), (10.5, 3.5)], false);
            line(c, (8.0, 1.0), (8.0, 5.5));
            poly(c, &[(5.5, 12.5), (8.0, 15.0), (10.5, 12.5)], false);
            line(c, (8.0, 15.0), (8.0, 10.5));
        }
        Glyph::ArrowsClockwise => {
            arc(c, 8.0, 8.0, 5.5, -PI * 0.95, -PI * 0.1);
            poly(c, &[(10.5, 2.2), (13.3, 4.9), (13.6, 1.5)], false);
            arc(c, 8.0, 8.0, 5.5, PI * 0.05, PI * 0.9);
            poly(c, &[(5.5, 13.8), (2.7, 11.1), (2.4, 14.5)], false);
        }
        Glyph::ArrowClockwise => {
            c.path_arc_to(at(8.0, 8.6), 5.0 * s, -0.52, 4.10, 24);
            c.path_stroke(colour, false, w);
            fill(c, &[(3.3, 1.9), (8.6, 2.1), (7.0, 7.1)]);
        }
        Glyph::FileCode => {
            poly(
                c,
                &[
                    (3.0, 1.5),
                    (10.0, 1.5),
                    (13.0, 4.5),
                    (13.0, 14.5),
                    (3.0, 14.5),
                ],
                true,
            );
            poly(c, &[(6.5, 7.5), (5.0, 9.5), (6.5, 11.5)], false);
            poly(c, &[(9.5, 7.5), (11.0, 9.5), (9.5, 11.5)], false);
        }
        Glyph::Skull => {
            arc(c, 8.0, 7.0, 5.5, PI * 0.8, PI * 2.2);
            poly(
                c,
                &[
                    (2.8, 8.8),
                    (4.5, 11.0),
                    (4.5, 14.0),
                    (11.5, 14.0),
                    (11.5, 11.0),
                    (13.2, 8.8),
                ],
                false,
            );
            dot(c, 5.9, 8.0, 1.4);
            dot(c, 10.1, 8.0, 1.4);
            line(c, (8.0, 11.5), (8.0, 14.0));
        }
        Glyph::Gear => {
            ring(c, 8.0, 8.0, 2.3);
            for i in 0..8u8 {
                let a = f32::from(i) * TAU / 8.0;
                let (p0, p1) = (mul(dir(a), 4.6), mul(dir(a), 6.8));
                line(c, (8.0 + p0.0, 8.0 + p0.1), (8.0 + p1.0, 8.0 + p1.1));
            }
            ring(c, 8.0, 8.0, 4.8);
        }
        Glyph::MapPin => {
            arc(c, 8.0, 6.5, 4.5, PI * 0.8, PI * 2.2);
            poly(c, &[(3.8, 8.3), (8.0, 14.8), (12.2, 8.3)], false);
            ring(c, 8.0, 6.5, 1.6);
        }
        Glyph::Globe => {
            ring(c, 8.0, 8.0, 6.5);
            line(c, (1.5, 8.0), (14.5, 8.0));
            arc(c, 14.0, 8.0, 8.5, PI * 0.79, PI * 1.21);
            arc(c, 2.0, 8.0, 8.5, -PI * 0.21, PI * 0.21);
        }
        Glyph::Backpack | Glyph::Bag => {
            rect(c, 3.0, 4.5, 13.0, 14.5, 2.5);
            arc(c, 8.0, 4.5, 2.5, PI, TAU);
            if g == Glyph::Backpack {
                rect(c, 5.5, 9.0, 10.5, 12.5, 0.8);
            }
        }
        Glyph::Footprints | Glyph::Sneaker => {
            c.add_circle(at(5.0, 5.5), 2.2 * s, colour, 12, w);
            c.add_circle(at(11.0, 10.0), 2.2 * s, colour, 12, w);
            line(c, (4.0, 9.5), (6.0, 9.5));
            line(c, (10.0, 14.0), (12.0, 14.0));
        }
        Glyph::Crosshair => {
            ring(c, 8.0, 8.0, 5.5);
            line(c, (8.0, 0.5), (8.0, 4.5));
            line(c, (8.0, 11.5), (8.0, 15.5));
            line(c, (0.5, 8.0), (4.5, 8.0));
            line(c, (11.5, 8.0), (15.5, 8.0));
        }
        Glyph::User => {
            ring(c, 8.0, 5.5, 3.2);
            arc(c, 8.0, 16.0, 6.5, PI * 1.12, PI * 1.88);
        }
        Glyph::Warning => {
            poly(c, &[(8.0, 1.5), (15.0, 14.0), (1.0, 14.0)], true);
            line(c, (8.0, 6.0), (8.0, 9.8));
            dot(c, 8.0, 11.9, 0.9);
        }
        Glyph::Ruler => {
            poly(
                c,
                &[(1.5, 11.0), (11.0, 1.5), (14.5, 5.0), (5.0, 14.5)],
                true,
            );
            for i in 0..4u8 {
                let t = 3.5 + 2.2 * f32::from(i);
                line(c, (t, 12.5 - t + 3.5), (t + 1.4, 12.5 - t + 4.9));
            }
        }
        Glyph::Files => {
            poly(
                c,
                &[
                    (5.0, 1.5),
                    (11.0, 1.5),
                    (14.0, 4.5),
                    (14.0, 11.5),
                    (5.0, 11.5),
                ],
                true,
            );
            poly(c, &[(2.0, 4.5), (2.0, 14.5), (11.0, 14.5)], false);
        }
        Glyph::SquaresFour => {
            rect(c, 2.0, 2.0, 7.0, 7.0, 0.8);
            rect(c, 9.0, 2.0, 14.0, 7.0, 0.8);
            rect(c, 2.0, 9.0, 7.0, 14.0, 0.8);
            rect(c, 9.0, 9.0, 14.0, 14.0, 0.8);
        }
        Glyph::AppWindow => {
            rect(c, 1.5, 2.5, 14.5, 13.5, 1.0);
            dot(c, 4.0, 5.2, 0.8);
            dot(c, 6.8, 5.2, 0.8);
        }
        Glyph::Sliders => {
            for (y, x) in [(4.0, 10.0), (8.0, 5.0), (12.0, 11.5)] {
                line(c, (1.5, y), (14.5, y));
                dot(c, x, y, 1.8);
            }
        }
        Glyph::X => {
            line(c, (3.5, 3.5), (12.5, 12.5));
            line(c, (12.5, 3.5), (3.5, 12.5));
        }
        Glyph::Plus => {
            line(c, (8.0, 2.5), (8.0, 13.5));
            line(c, (2.5, 8.0), (13.5, 8.0));
        }
        Glyph::Cross => poly(
            c,
            &[
                (6.0, 2.5),
                (10.0, 2.5),
                (10.0, 6.0),
                (13.5, 6.0),
                (13.5, 10.0),
                (10.0, 10.0),
                (10.0, 13.5),
                (6.0, 13.5),
                (6.0, 10.0),
                (2.5, 10.0),
                (2.5, 6.0),
                (6.0, 6.0),
            ],
            true,
        ),
        Glyph::Minus => line(c, (2.5, 8.0), (13.5, 8.0)),
        Glyph::CaretDown => poly(c, &[(3.0, 6.0), (8.0, 11.0), (13.0, 6.0)], false),
        Glyph::CaretLeft => poly(c, &[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)], false),
        Glyph::CaretRight => poly(c, &[(6.0, 3.0), (11.0, 8.0), (6.0, 13.0)], false),
        Glyph::CaretUp => poly(c, &[(3.0, 10.0), (8.0, 5.0), (13.0, 10.0)], false),
        Glyph::Desktop => {
            rect(c, 1.5, 2.5, 14.5, 11.0, 1.5);
            line(c, (8.0, 11.0), (8.0, 13.5));
            line(c, (5.0, 13.5), (11.0, 13.5));
        }
        Glyph::Copy => {
            rect(c, 5.5, 5.5, 14.0, 14.0, 1.5);
            poly(
                c,
                &[
                    (10.5, 5.5),
                    (10.5, 2.0),
                    (2.0, 2.0),
                    (2.0, 10.5),
                    (5.5, 10.5),
                ],
                false,
            );
        }
        Glyph::Trash => {
            line(c, (2.0, 4.0), (14.0, 4.0));
            poly(
                c,
                &[(6.0, 4.0), (6.0, 2.0), (10.0, 2.0), (10.0, 4.0)],
                false,
            );
            poly(
                c,
                &[(3.5, 4.0), (4.5, 14.5), (11.5, 14.5), (12.5, 4.0)],
                false,
            );
            line(c, (6.5, 7.0), (6.5, 11.5));
            line(c, (9.5, 7.0), (9.5, 11.5));
        }
        Glyph::Sun => {
            ring(c, 8.0, 8.0, 3.4);
            for i in 0..8u8 {
                let a = f32::from(i) * TAU / 8.0;
                let (p0, p1) = (mul(dir(a), 5.4), mul(dir(a), 7.3));
                line(c, (8.0 + p0.0, 8.0 + p0.1), (8.0 + p1.0, 8.0 + p1.1));
            }
        }
        Glyph::Moon => {
            // A round of 6 less one of 5.2 up and right of it, from one point they meet at to the
            // other and back.
            c.path_arc_to(at(8.0, 8.0), 6.0 * s, 0.227, 4.485, 24);
            c.path_arc_to(at(11.0, 5.0), 5.2 * s, 3.721, 0.992, 16);
            c.path_stroke(colour, true, w);
        }
        Glyph::Robot => {
            rect(c, 1.8, 4.2, 14.2, 13.4, 1.8);
            line(c, (8.0, 1.4), (8.0, 4.2));
            dot(c, 5.4, 7.4, 1.0);
            dot(c, 10.6, 7.4, 1.0);
            rect(c, 4.6, 9.8, 11.4, 11.8, 0.9);
        }
        Glyph::Eye => {
            // Two rounds of 8.2 that meet at the corners.
            arc(c, 8.0, 12.4, 8.2, PI * 1.182, PI * 1.818);
            arc(c, 8.0, 3.6, 8.2, PI * 0.182, PI * 0.818);
            ring(c, 8.0, 8.0, 2.4);
        }
        Glyph::Hammer => {
            poly(
                c,
                &[
                    (4.2, 6.2),
                    (8.0, 2.4),
                    (11.4, 2.4),
                    (14.4, 6.4),
                    (12.4, 8.4),
                    (10.2, 6.8),
                    (7.6, 9.4),
                ],
                true,
            );
            line(c, (6.0, 8.0), (1.8, 12.2));
            line(c, (7.6, 9.4), (3.4, 13.6));
            line(c, (1.8, 12.2), (3.4, 13.6));
        }
        Glyph::Star => {
            let pts: Vec<(f32, f32)> = (0..10u8)
                .map(|i| {
                    let r = if i % 2 == 0 { 7.0 } else { 3.0 };
                    let d = mul(dir(-PI / 2.0 + f32::from(i) * PI / 5.0), r);
                    (8.0 + d.0, 8.5 + d.1)
                })
                .collect();
            poly(c, &pts, true);
        }
        Glyph::TreasureChest => {
            rect(c, 2.0, 7.0, 14.0, 14.0, 1.0);
            arc(c, 8.0, 7.0, 6.0, PI, TAU);
            rect(c, 6.8, 6.0, 9.2, 9.5, 0.4);
        }
        Glyph::Sparkle => {
            let pts: Vec<(f32, f32)> = (0..8u8)
                .map(|i| {
                    let r = if i % 2 == 0 { 7.0 } else { 1.8 };
                    let d = mul(dir(-PI / 2.0 + f32::from(i) * PI / 4.0), r);
                    (8.0 + d.0, 8.0 + d.1)
                })
                .collect();
            fill(c, &pts);
        }
        Glyph::Magnifier => {
            ring(c, 7.0, 7.0, 4.8);
            line(c, (10.5, 10.5), (14.5, 14.5));
        }
        Glyph::Scroll => {
            poly(c, &[(4.0, 2.0), (13.0, 2.0), (13.0, 12.0)], false);
            poly(c, &[(4.0, 2.0), (4.0, 14.0), (11.0, 14.0)], false);
            line(c, (6.5, 6.0), (10.5, 6.0));
            line(c, (6.5, 9.0), (10.5, 9.0));
        }
        Glyph::ArrowSquareOut => {
            poly(
                c,
                &[
                    (9.0, 2.0),
                    (2.0, 2.0),
                    (2.0, 14.0),
                    (14.0, 14.0),
                    (14.0, 7.0),
                ],
                false,
            );
            line(c, (7.0, 9.0), (14.5, 1.5));
            poly(c, &[(10.0, 1.5), (14.5, 1.5), (14.5, 6.0)], false);
        }
        Glyph::ArrowSquareIn => {
            poly(
                c,
                &[
                    (9.0, 2.0),
                    (2.0, 2.0),
                    (2.0, 14.0),
                    (14.0, 14.0),
                    (14.0, 7.0),
                ],
                false,
            );
            line(c, (7.0, 9.0), (14.5, 1.5));
            poly(c, &[(7.0, 4.5), (7.0, 9.0), (11.5, 9.0)], false);
        }
        Glyph::Info => {
            ring(c, 8.0, 8.0, 6.5);
            line(c, (8.0, 7.0), (8.0, 11.5));
            dot(c, 8.0, 4.8, 0.9);
        }
        Glyph::Flask => {
            poly(
                c,
                &[
                    (6.0, 1.5),
                    (6.0, 6.0),
                    (2.0, 14.0),
                    (14.0, 14.0),
                    (10.0, 6.0),
                    (10.0, 1.5),
                ],
                false,
            );
            line(c, (5.0, 1.5), (11.0, 1.5));
            line(c, (4.0, 10.0), (12.0, 10.0));
        }
        Glyph::Battery => {
            rect(c, 1.5, 4.5, 13.0, 11.5, 1.2);
            line(c, (14.5, 6.5), (14.5, 9.5));
            poly(c, &[(7.8, 5.5), (5.5, 8.3), (8.5, 8.3), (6.6, 10.8)], false);
        }
        Glyph::MapTrifold => {
            poly(
                c,
                &[
                    (1.5, 3.0),
                    (5.5, 1.5),
                    (10.5, 3.0),
                    (14.5, 1.5),
                    (14.5, 13.0),
                    (10.5, 14.5),
                    (5.5, 13.0),
                    (1.5, 14.5),
                ],
                true,
            );
            line(c, (5.5, 1.5), (5.5, 13.0));
            line(c, (10.5, 3.0), (10.5, 14.5));
        }
        Glyph::Hourglass => {
            line(c, (3.0, 1.5), (13.0, 1.5));
            line(c, (3.0, 14.5), (13.0, 14.5));
            poly(
                c,
                &[(4.0, 1.5), (4.0, 4.0), (12.0, 12.0), (12.0, 14.5)],
                false,
            );
            poly(
                c,
                &[(12.0, 1.5), (12.0, 4.0), (4.0, 12.0), (4.0, 14.5)],
                false,
            );
        }
        Glyph::Coins => {
            ring(c, 6.0, 6.0, 4.3);
            arc(c, 10.0, 10.0, 4.3, -PI * 0.6, PI * 0.95);
            arc(c, 10.0, 10.0, 4.3, PI * 0.95, PI * 1.05);
        }
        Glyph::Knife => {
            poly(
                c,
                &[
                    (2.0, 14.0),
                    (10.0, 6.0),
                    (14.0, 2.0),
                    (12.0, 8.0),
                    (7.0, 13.0),
                ],
                false,
            );
            line(c, (5.0, 11.0), (2.0, 14.0));
        }
        Glyph::ArrowLeft => {
            line(c, (2.5, 8.0), (13.5, 8.0));
            poly(c, &[(7.0, 3.5), (2.5, 8.0), (7.0, 12.5)], false);
        }
        Glyph::ArrowRight => {
            line(c, (2.5, 8.0), (13.5, 8.0));
            poly(c, &[(9.0, 3.5), (13.5, 8.0), (9.0, 12.5)], false);
        }
        Glyph::Heart => {
            arc(c, 5.0, 6.0, 3.0, PI * 0.75, TAU);
            arc(c, 11.0, 6.0, 3.0, PI, PI * 2.25);
            poly(c, &[(2.9, 8.1), (8.0, 14.0), (13.1, 8.1)], false);
        }
        Glyph::Heartbeat => {
            arc(c, 5.0, 6.0, 3.0, PI, TAU);
            arc(c, 11.0, 6.0, 3.0, PI, PI * 2.25);
            poly(c, &[(3.8, 10.0), (8.0, 14.0), (13.1, 8.1)], false);
            poly(
                c,
                &[(0.5, 8.3), (4.5, 8.3), (6.2, 5.8), (8.2, 10.2), (9.5, 8.3)],
                false,
            );
        }
        Glyph::Drop => {
            arc(c, 8.0, 10.0, 4.2, -PI * 0.2, PI * 1.2);
            poly(c, &[(4.6, 7.5), (8.0, 1.5), (11.4, 7.5)], false);
        }
        Glyph::Lightning => {
            poly(
                c,
                &[
                    (10.0, 1.5),
                    (4.0, 9.0),
                    (8.5, 9.0),
                    (6.0, 14.5),
                    (12.0, 7.0),
                    (7.5, 7.0),
                ],
                true,
            );
        }
        Glyph::Sword => {
            line(c, (2.5, 13.5), (13.5, 2.5));
            line(c, (3.0, 9.5), (6.5, 13.0));
            line(c, (1.5, 14.5), (3.5, 12.5));
        }
        Glyph::Code => {
            poly(c, &[(5.0, 4.0), (1.5, 8.0), (5.0, 12.0)], false);
            poly(c, &[(11.0, 4.0), (14.5, 8.0), (11.0, 12.0)], false);
            line(c, (9.5, 2.5), (6.5, 13.5));
        }
        Glyph::SortAscending => {
            line(c, (2.0, 4.0), (8.0, 4.0));
            line(c, (2.0, 8.0), (7.0, 8.0));
            line(c, (2.0, 12.0), (6.0, 12.0));
            line(c, (12.0, 2.5), (12.0, 13.5));
            poly(c, &[(9.5, 5.0), (12.0, 2.5), (14.5, 5.0)], false);
        }
        Glyph::Pin => {
            poly(
                c,
                &[
                    (6.0, 1.5),
                    (10.0, 1.5),
                    (10.0, 6.5),
                    (12.5, 9.0),
                    (3.5, 9.0),
                    (6.0, 6.5),
                ],
                true,
            );
            line(c, (8.0, 9.0), (8.0, 14.5));
        }
        Glyph::Undo => {
            poly(c, &[(6.0, 2.5), (2.5, 6.0), (6.0, 9.5)], false);
            line(c, (2.5, 6.0), (10.0, 6.0));
            arc(c, 10.0, 9.5, 3.5, -PI * 0.5, PI * 0.5);
            line(c, (10.0, 13.0), (7.0, 13.0));
        }
        Glyph::Check => {
            poly(c, &[(2.5, 8.5), (6.0, 12.0), (13.5, 4.0)], false);
        }
        Glyph::FloppyDisk => {
            poly(
                c,
                &[
                    (2.0, 2.0),
                    (11.5, 2.0),
                    (14.0, 4.5),
                    (14.0, 14.0),
                    (2.0, 14.0),
                ],
                true,
            );
            poly(
                c,
                &[(5.0, 2.0), (5.0, 5.5), (10.5, 5.5), (10.5, 2.0)],
                false,
            );
            rect(c, 4.5, 9.0, 11.5, 14.0, 0.5);
        }
        Glyph::PencilSimple => {
            poly(
                c,
                &[
                    (2.5, 13.5),
                    (2.5, 10.5),
                    (10.5, 2.5),
                    (13.5, 5.5),
                    (5.5, 13.5),
                ],
                true,
            );
            line(c, (8.5, 4.5), (11.5, 7.5));
        }
        Glyph::CheckSquare | Glyph::Square => {
            rect(c, 2.0, 2.0, 14.0, 14.0, 1.5);
            if g == Glyph::CheckSquare {
                poly(c, &[(4.8, 8.3), (7.0, 10.5), (11.2, 5.8)], false);
            }
        }
        Glyph::ArrowUp => {
            line(c, (8.0, 2.5), (8.0, 13.5));
            poly(c, &[(3.5, 7.0), (8.0, 2.5), (12.5, 7.0)], false);
        }
        Glyph::ArrowDown => {
            line(c, (8.0, 2.5), (8.0, 13.5));
            poly(c, &[(3.5, 9.0), (8.0, 13.5), (12.5, 9.0)], false);
        }
        Glyph::DotsSixVertical => {
            for y in [3.5, 8.0, 12.5] {
                dot(c, 5.8, y, 1.2);
                dot(c, 10.2, y, 1.2);
            }
        }
        Glyph::TextAa => {
            poly(c, &[(1.0, 13.0), (4.75, 3.0), (8.5, 13.0)], false);
            line(c, (2.4, 9.5), (7.1, 9.5));
            ring(c, 12.0, 10.5, 2.5);
            line(c, (14.5, 7.5), (14.5, 13.0));
        }
        Glyph::Play => {
            fill(c, &[(4.0, 2.5), (13.0, 8.0), (4.0, 13.5)]);
        }
        Glyph::Stop => {
            fill(c, &[(3.5, 3.5), (12.5, 3.5), (12.5, 12.5), (3.5, 12.5)]);
        }
        Glyph::Stairs => {
            poly(
                c,
                &[
                    (1.5, 14.5),
                    (1.5, 11.0),
                    (5.0, 11.0),
                    (5.0, 7.5),
                    (8.5, 7.5),
                    (8.5, 4.0),
                    (12.0, 4.0),
                    (12.0, 1.5),
                    (14.5, 1.5),
                ],
                false,
            );
            line(c, (1.5, 14.5), (14.5, 14.5));
        }
        Glyph::Locate => {
            ring(c, 8.0, 8.0, 5.0);
            line(c, (8.0, 0.8), (8.0, 3.2));
            line(c, (8.0, 12.8), (8.0, 15.2));
            line(c, (0.8, 8.0), (3.2, 8.0));
            line(c, (12.8, 8.0), (15.2, 8.0));
            dot(c, 8.0, 8.0, 1.6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_keys_glyphs_draw_something() {
        for g in [
            Glyph::CaretUp,
            Glyph::Copy,
            Glyph::Trash,
            Glyph::Desktop,
            Glyph::Undo,
            Glyph::ArrowClockwise,
            Glyph::Check,
            Glyph::FloppyDisk,
            Glyph::PencilSimple,
            Glyph::CheckSquare,
            Glyph::Square,
            Glyph::ArrowUp,
            Glyph::ArrowDown,
            Glyph::DotsSixVertical,
            Glyph::TextAa,
            Glyph::Play,
            Glyph::Stop,
            Glyph::Stairs,
            Glyph::Locate,
        ] {
            let mut c = Canvas::new();
            glyph(&mut c, g, (0.0, 0.0), (16.0, 16.0), 16.0, 0xFFFF_FFFF);
            assert!(!c.ops.is_empty(), "{g:?}");
        }
    }
}
