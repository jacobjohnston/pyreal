//! The names of a crowd drawn one behind another: the more of the nearer ones lie over a name, the
//! fainter and greyer it is, with its bar, debuffs and quest mark, so the nearest read clearly.

use std::collections::HashMap;
use std::ops::Range;

use pyreal_primitives::num::math::powf;
use pyreal_primitives::ObjectId;

use crate::draw::Rect;
use crate::ui::paint::Painter;

/// What was drawn over one body: its name with what goes with it, and the marks over that.
#[derive(Debug, Clone)]
pub struct Plate {
    pub id: ObjectId,
    pub boxes: [Rect; 2],
    /// Its quads, in the list.
    pub quads: Range<usize>,
}

/// How strongly a name shows and how much of its colour it keeps for each one over it, and the
/// least it shows.
const SHOWN: f32 = 0.6;
const COLOUR: f32 = 0.4;
const LEAST: f32 = 0.25;
/// How far two may touch before one counts as over the other, and how wide and how high it lies
/// over it when it counts in full, in layout units.
const TOUCH: f32 = 2.0;
const FULL: (f32, f32) = (48.0, 8.0);
/// How long a name takes to go one further back, in seconds.
const EASE: f32 = 0.2;

/// How many of the others lie over each name now.
#[derive(Debug, Default)]
pub struct Receding {
    behind: HashMap<ObjectId, f32>,
}

impl Receding {
    /// Fades and greys the `plates` drawn, the farthest first, by how many of the later ones lie
    /// over each.
    pub fn draw(&mut self, p: &mut Painter<'_>, plates: &[Plate], dt: f64) {
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a frame's seconds.
        let step = dt as f32 / EASE;
        let before = std::mem::take(&mut self.behind);
        for (i, plate) in plates.iter().enumerate() {
            let to: f32 = plates[i + 1..]
                .iter()
                .map(|o| over(o, plate, p.scale))
                .sum();
            // One just come is there at once.
            let was = before.get(&plate.id).copied().unwrap_or(to);
            let behind = was + (to - was).clamp(-step, step);
            self.behind.insert(plate.id, behind);
            if behind > 0.0 {
                let shown = powf(SHOWN, behind).max(LEAST);
                p.list
                    .recede(plate.quads.clone(), shown, 1.0 - powf(COLOUR, behind));
            }
        }
    }
}

/// How far `nearer` lies over `plate` (0..1).
fn over(nearer: &Plate, plate: &Plate, scale: f32) -> f32 {
    let mut most = 0.0f32;
    for a in &nearer.boxes {
        for b in &plate.boxes {
            let w = a.right().min(b.right()) - a.x.max(b.x);
            let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
            let share =
                |over: f32, full: f32| ((over / scale - TOUCH) / (full - TOUCH)).clamp(0.0, 1.0);
            most = most.max(share(w, FULL.0) * share(h, FULL.1));
        }
    }
    most
}
