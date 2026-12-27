//! The marks over quest givers, medallions in Horizon's gold: a ! over teal for a quest to take, a
//! check over green for one to turn in and a quiet silver ? for one being done. The first two float
//! in a breathing glow with slow rays, rising sparkles and a glint that runs down the metal, and
//! flash as they come or change. A mark is one size however far its giver is, as the target marker
//! is. The pictures are pieces of the interface's own atlas (`tools/ui-icons/quest_marks.py`), so
//! a mark gives the device nothing new.

use std::collections::HashMap;

use pyreal_client_model::server_feed::quest_givers::{QuestGiver, QuestMark};
use pyreal_primitives::num::math::{expf, powf, sinf};
use pyreal_primitives::ObjectId;

use crate::art::{Family, Sprite};
use crate::draw::{with_alpha, Argb, Rect, WHITE};
use crate::ui::paint::{Painter, TextStyle};

/// A mark's side, in layout units: its picture's own.
const SIDE: f32 = 48.0;
/// The room a mark takes over what it stands on, floating at its highest, in layout units.
pub const ROOM: (f32, f32) = (SIDE, SIDE + 7.0);
/// How long a mark's flash takes to die down, in seconds.
const FLASH: f64 = 0.9;
/// How often the glint runs down a mark and how long it takes, in seconds.
const GLINT_EVERY: f64 = 4.0;
const GLINT: f64 = 0.8;
/// The slices the glint is drawn in, and the sparkles in the air at once.
const SLICES: u8 = 32;
const SPARKLES: u8 = 4;
/// How long a sparkle rises, in seconds.
const RISE: f64 = 2.2;
const TURN: f64 = std::f64::consts::TAU;

/// The colour of a quest giver's mark's glow and what the mark means.
#[must_use]
pub const fn quest_sign(mark: QuestMark) -> (Argb, &'static str) {
    match mark {
        QuestMark::Available => (0xFFFF_C83C, "Quest available"),
        QuestMark::InProgress => (0xFFB9_C2CC, "Quest in progress"),
        QuestMark::TurnIn => (0xFF46_E67E, "Quest ready to turn in"),
    }
}

/// The picture of `mark`'s medallion.
#[must_use]
pub const fn medallion(mark: QuestMark) -> &'static str {
    match mark {
        QuestMark::Available => "quest.available",
        QuestMark::InProgress => "quest.doing",
        QuestMark::TurnIn => "quest.complete",
    }
}

/// When each mark in view came or last changed.
#[derive(Debug, Default)]
pub struct QuestMarks {
    since: HashMap<ObjectId, (QuestMark, f64)>,
    /// The pieces found this frame, each looked up once however many marks there are.
    pieces: Vec<(&'static str, Option<Sprite>)>,
}

impl QuestMarks {
    /// Once a frame: forgets the marks of those who no longer have one.
    pub fn follow(&mut self, givers: &HashMap<ObjectId, QuestGiver>) {
        self.since.retain(|id, _| givers.contains_key(id));
        self.pieces.clear();
    }

    fn piece(&mut self, p: &Painter<'_>, name: &'static str) -> Option<Sprite> {
        if let Some((_, found)) = self.pieces.iter().find(|(n, _)| *n == name) {
            return *found;
        }
        let found = p.piece(name);
        self.pieces.push((name, found));
        found
    }

    /// `g`'s mark standing on `(middle, top)`, over its quest's title while it is the selection;
    /// where the top of what was drawn is.
    pub fn draw(
        &mut self,
        p: &mut Painter<'_>,
        (id, g): (ObjectId, &QuestGiver),
        (middle, top): (f32, f32),
        selected: bool,
        time: f64,
    ) -> f32 {
        let k = p.scale;
        let (colour, _) = quest_sign(g.mark);
        let mut top = top;
        if selected && !g.title.is_empty() {
            let style = TextStyle::new(Family::Body, 13.0, colour).edge(0xFF00_0000);
            top -= p.line_height(&style);
            let x = middle - p.measure(&style, &g.title) / 2.0;
            p.text(&style, x.round(), top.round(), &g.title);
        }
        let size = (SIDE * k).round();
        // Marks beside each other do not move as one.
        let own = f64::from(id.0 % 97) / 97.0;
        let float = if g.mark == QuestMark::InProgress {
            0.0
        } else {
            1.5 * k
        };
        let up = float * (1.0 + narrow((time / 2.8 + own) * TURN, sinf));
        let foot = top - 4.0 * k;
        let whole = Rect::new(
            (middle - size / 2.0).round(),
            (foot - up - size).round(),
            size,
            size,
        );
        let since = self.since.entry(id).or_insert((g.mark, time));
        if since.0 != g.mark {
            *since = (g.mark, time);
        }
        let age = time - since.1;
        self.light(p, g.mark, whole, (time, own, age));
        // The target marker over a mark does not float with it.
        foot - size - 2.0 * float
    }

    /// `mark` over `whole`, with its glow behind it and its lights over it, at `time`, `own` of a
    /// turn apart from the others, `age` seconds after it came.
    fn light(
        &mut self,
        p: &mut Painter<'_>,
        mark: QuestMark,
        whole: Rect,
        (time, own, age): (f64, f64, f64),
    ) {
        let (colour, _) = quest_sign(mark);
        let size = whole.h;
        let centre = (whole.x + size / 2.0, whole.y + size / 2.0);
        let about = |side: f32| Rect::new(centre.0 - side / 2.0, centre.1 - side / 2.0, side, side);
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: within 0..1.
        let flash = (1.0 - age / FLASH).clamp(0.0, 1.0) as f32;
        let breath = 0.5 + 0.5 * narrow((time / 2.2 + own) * TURN, sinf);
        let shine = match mark {
            QuestMark::Available => Some("quest.shine-available"),
            QuestMark::InProgress => None,
            QuestMark::TurnIn => Some("quest.shine-complete"),
        };
        if shine.is_some() {
            if let Some(rays) = self.piece(p, "quest.rays") {
                let side = size * (2.0 + 0.15 * breath + 0.8 * flash);
                let a = 0.40 + 0.16 * breath + 0.4 * flash;
                for (period, share) in [(26.0, 1.0), (-37.0, 0.7)] {
                    let turn = narrow((time / period + own) * TURN, |a| a);
                    p.sprite_turned(&rays, about(side), with_alpha(colour, a * share), turn);
                }
            }
        }
        if let Some(glow) = self.piece(p, "quest.glow") {
            let a = if shine.is_some() {
                0.55 + 0.35 * breath
            } else {
                0.18 + 0.08 * breath
            };
            let c = with_alpha(colour, (a + 0.4 * flash).min(1.0));
            p.sprite_stretched(&glow, about(size * 5.0 / 3.0), c);
        }
        if let Some(metal) = self.piece(p, medallion(mark)) {
            p.sprite(&metal, whole, WHITE);
        }
        let Some(shine) = shine else {
            return;
        };
        let glint = ((time + own * GLINT_EVERY) % GLINT_EVERY) / GLINT;
        let shine = (glint < 1.0).then(|| self.piece(p, shine)).flatten();
        if let Some(shine) = shine {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: within 0..1.
            let at = glint as f32 * 1.5 - 0.25;
            for i in 0..SLICES {
                let (from, share) = (f32::from(i) / f32::from(SLICES), 1.0 / f32::from(SLICES));
                let a = 0.7 * expf(-powf((from + share / 2.0 - at) / 0.13, 2.0));
                if a > 0.02 {
                    let slice = shine.sub(0.0, from * shine.h, shine.w, share * shine.h);
                    let r = Rect::new(whole.x, whole.y + from * size, size, share * size);
                    p.sprite_stretched(&slice, r, with_alpha(WHITE, a));
                }
            }
        }
        if let Some(star) = self.piece(p, "quest.sparkle") {
            for i in 0..SPARKLES {
                let turns = time / RISE + own + f64::from(i) / f64::from(SPARKLES);
                let (nth, on) = (turns.floor(), turns.fract());
                // Each rise is at a place of its own beside the mark.
                let place = (nth * 0.618 + f64::from(i) * 0.37).fract();
                let side_of = if i % 2 == 0 { -1.0 } else { 1.0 };
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: within 0..1.
                let (on, place) = (on as f32, place as f32);
                let x = centre.0 + side_of * size * (0.32 + 0.24 * place);
                let y = whole.bottom() - size * (0.05 + 0.25 * place + 0.75 * on);
                let bright = sinf(on * std::f32::consts::PI);
                let s = size * (0.18 + 0.12 * place) * (0.5 + 0.5 * bright);
                let r = Rect::new(x - s / 2.0, y - s / 2.0, s, s);
                p.sprite_stretched(&star, r, with_alpha(pale(colour), bright));
            }
        }
    }
}

/// `wave` of `angle`, which may be large.
fn narrow(angle: f64, wave: fn(f32) -> f32) -> f32 {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: within one turn.
    wave((angle % TURN) as f32)
}

/// `colour` halfway to white.
fn pale(colour: Argb) -> Argb {
    (((colour >> 1) & 0x007F_7F7F) + 0x0080_8080) | 0xFF00_0000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn giver(mark: QuestMark) -> QuestGiver {
        QuestGiver {
            mark,
            title: String::new(),
            hint: String::new(),
        }
    }

    /// Marks flashing and gleaming are drawn from the interface's own atlas, with no picture made
    /// for them, in a few dozen quads each.
    #[test]
    fn the_marks_give_the_device_no_picture_of_their_own() {
        let pieces = crate::pieces::Pieces::built_in();
        let art = crate::art::Art::new(std::sync::Arc::new(pieces));
        let marks = [
            QuestMark::Available,
            QuestMark::InProgress,
            QuestMark::TurnIn,
        ];
        let givers: HashMap<_, _> = (1u32..).map(ObjectId).zip(marks.map(giver)).collect();
        let mut marks = QuestMarks::default();
        let mut drawn = 0;
        for frame in 0..600u16 {
            let mut list = crate::draw::DrawList::default();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale: 2.0,
                screen: (1920.0, 1080.0),
                fade: 1.0,
            };
            let marker = p.piece("target.marker").map(|s| s.tex);
            marks.follow(&givers);
            for (id, g) in &givers {
                let time = f64::from(frame) / 60.0;
                marks.draw(&mut p, (*id, g), (500.0, 500.0), false, time);
            }
            assert!(list.quads.iter().all(|q| q.tex == marker));
            // Those made at their drawn size are as large as their pictures.
            let plain = list.quads.iter().filter(|q| !q.stretched && q.turn == 0.0);
            assert!(plain.clone().count() == 3);
            assert!(plain
                .clone()
                .all(|q| q.src.w == q.dst.w && q.src.h == q.dst.h));
            drawn = drawn.max(list.quads.len());
        }
        assert!((12..=80).contains(&drawn), "{drawn} quads");
    }

    #[test]
    fn a_mark_s_time_starts_again_when_it_changes_and_goes_with_it() {
        let mut marks = QuestMarks::default();
        let id = ObjectId(7);
        marks.since.insert(id, (QuestMark::Available, 1.0));
        marks.follow(&HashMap::from([(id, giver(QuestMark::TurnIn))]));
        assert!(marks.since.contains_key(&id));
        marks.follow(&HashMap::new());
        assert!(marks.since.is_empty());
    }
}
