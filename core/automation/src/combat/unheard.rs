//! Attack spells cast at a monster that nothing was heard of after: no hit, no miss, no resist and
//! no kill. Each goes into the log with where both bodies stood, by the client and by the server's
//! last word, so a cast the walls took can be told from one at a body the server had elsewhere.

use std::time::Duration;

use super::{Field, Monster};
use crate::world::Place;

/// How long after its answer a cast has to bring word: the longest flight, and the server's line.
const WORD_WITHIN: Duration = Duration::from_secs(2);

/// How far the server's last word of a body is from the client's place for it before the log
/// gives both, metres.
const APART: f32 = 0.5;

/// Where a body is as the client has it, and as the server last said.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Body {
    here: Option<Place>,
    told: Option<Place>,
}

impl Body {
    fn words(&self) -> String {
        let at = |p: Place| format!("0x{:08X} [{:.1} {:.1} {:.1}]", p.cell, p.x, p.y, p.z);
        match (self.here, self.told) {
            (Some(h), Some(t)) if h.distance(&t) > APART => format!(
                "{} (the server last said {}, {:.1} meters away)",
                at(h),
                at(t),
                h.distance(&t)
            ),
            (Some(p), _) | (None, Some(p)) => at(p),
            (None, None) => "a place not known".to_owned(),
        }
    }
}

/// A cast on its way.
#[derive(Debug, Clone, PartialEq)]
struct Cast {
    target: u32,
    name: String,
    spell: String,
    metres: f32,
    in_sight: Option<bool>,
    lob: Option<bool>,
    /// Where the monster was as the cast was sent.
    aimed: Option<Place>,
    /// When it was answered, and where the character and the monster were then.
    answered: Option<(Duration, Body, Body)>,
}

/// The casts nothing was heard of yet.
#[derive(Debug, Clone, Default)]
pub(super) struct Unheard {
    casts: Vec<Cast>,
}

impl Unheard {
    /// `spell` is sent at `m`.
    pub fn sent(&mut self, m: &Monster, spell: &str) {
        self.casts.retain(|c| c.answered.is_some());
        self.casts.push(Cast {
            target: m.id,
            name: m.name.clone(),
            spell: spell.to_owned(),
            metres: m.distance,
            in_sight: m.in_sight,
            lob: m.lob,
            aimed: m.place,
            answered: None,
        });
    }

    /// The server answered the cast sent last: it is on its way, or (`went` false) it never was.
    pub fn answered(&mut self, went: bool, field: &Field, here: Option<Place>, now: Duration) {
        let Some(i) = self.casts.iter().rposition(|c| c.answered.is_none()) else {
            return;
        };
        if !went {
            self.casts.remove(i);
            return;
        }
        let c = &mut self.casts[i];
        let its = Body {
            here: field.monster(c.target).and_then(|m| m.place),
            told: field.told.get(&c.target).copied(),
        };
        let mine = Body {
            here,
            told: field.told_here,
        };
        c.answered = Some((now, mine, its));
    }

    /// Something was heard of monster `id`.
    pub fn heard(&mut self, id: u32) {
        // Word of one that is on its way says nothing of the next, still being cast.
        let flying = |c: &Cast| c.target == id && c.answered.is_some();
        if self.casts.iter().any(flying) {
            self.casts.retain(|c| !flying(c));
        } else {
            self.casts.retain(|c| c.target != id);
        }
    }

    /// The lines for the casts whose time to bring word is over at `now`.
    pub fn due(&mut self, field: Option<&Field>, now: Duration) -> Vec<String> {
        let mut lines = Vec::new();
        self.casts.retain(|c| {
            let Some((at, mine, its)) = c.answered else {
                return true;
            };
            if now < at + WORD_WITHIN {
                return true;
            }
            let gone = field.is_some_and(|f| f.monster(c.target).is_none());
            lines.push(c.line(&mine, &its, gone));
            false
        });
        lines
    }
}

impl Cast {
    fn line(&self, mine: &Body, its: &Body, gone: bool) -> String {
        let looked = |v: Option<bool>| match v {
            Some(true) => "clear",
            Some(false) => "blocked",
            None => "not looked at",
        };
        let moved = match (self.aimed, its.here) {
            (Some(a), Some(b)) if a.distance(&b) > APART => {
                format!(" It moved {:.1} meters during the cast.", a.distance(&b))
            }
            _ => String::new(),
        };
        let gone = if gone {
            " The monster is no longer there."
        } else {
            ""
        };
        format!(
            "Nothing was heard of {} cast at {} (0x{:08X}), {:.1} meters off. The straight line \
             was {} and the arc {}. You were at {} and the monster at {}.{moved}{gone}",
            self.spell,
            self.name,
            self.target,
            self.metres,
            looked(self.in_sight),
            looked(self.lob),
            mine.words(),
            its.words(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_combat::monster;

    /// Word of a cast in the air leaves the one still being cast, and a refused cast is no miss.
    #[test]
    fn only_a_cast_that_went_and_brought_no_word_is_due() {
        let field = Field {
            monsters: vec![monster(1, "Drudge Skulker", 9.0)],
            ..Field::default()
        };
        let at = Duration::from_secs;
        let mut u = Unheard::default();
        u.sent(&field.monsters[0], "Flame Arc I");
        u.answered(true, &field, None, at(3));
        u.sent(&field.monsters[0], "Flame Arc II");
        u.heard(1);
        u.answered(true, &field, None, at(6));
        assert!(u.due(Some(&field), at(7)).is_empty());
        let lines = u.due(Some(&Field::default()), at(8));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("Nothing was heard of Flame Arc II cast at"));
        assert!(lines[0].ends_with("The monster is no longer there."));
        u.sent(&field.monsters[0], "Flame Arc I");
        u.answered(false, &field, None, at(9));
        assert!(u.due(Some(&field), at(20)).is_empty());
    }
}
