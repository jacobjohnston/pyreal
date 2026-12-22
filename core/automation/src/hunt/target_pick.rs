//! Which of several same-named objects a route's portal or person step means (RynthAi's
//! `NavTargetPick`). Tou-Tou has four people named "Royal Guard", two of them 2.4 m apart, and a
//! step that used the one nearest the character often used another than the one it was made at.
//! An object named exactly as the step beats one whose name only holds it; then, where the step
//! kept its object's spot, the one nearest that spot (one whose place is unknown after any whose
//! place is known); then the one nearest the character. A step with one match uses it.

use crate::world::Place;

/// One object a step's name matches (`NavTargetPick.Candidate`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub id: u32,
    /// Its name is the step's name, any case, not just one holding it.
    pub exact: bool,
    /// Metres from the character; `f64::MAX` when unknown.
    pub from_player: f64,
    /// Metres across the ground from the step's object spot; `None` when the step has none or
    /// the object's place can't be read.
    pub from_spot: Option<f64>,
}

impl Candidate {
    /// `id`, its name `exact` or not, seen at `at` (when its place is known) by a character at
    /// `player`, for a step that kept its object at `spot`.
    #[must_use]
    pub fn new(
        id: u32,
        exact: bool,
        from_player: f64,
        at: Option<&Place>,
        spot: Option<&Place>,
    ) -> Self {
        Self {
            id,
            exact,
            from_player,
            from_spot: spot.zip(at).map(|(s, a)| f64::from(s.across(a))),
        }
    }
}

/// Whether `seen` is a name the step named `wanted` uses, and if so whether it is exactly that
/// name (`Some(true)`) or one holding it (`Some(false)`), any case (`NameMatches`).
#[must_use]
pub fn name_match(seen: &str, wanted: &str) -> Option<bool> {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return None;
    }
    if seen.eq_ignore_ascii_case(wanted) {
        return Some(true);
    }
    seen.to_lowercase()
        .contains(&wanted.to_lowercase())
        .then_some(false)
}

/// Whether a route file's object spot, north-south and east-west, is one: an all-zero spot is a
/// step written without one (`HasSpot`).
#[must_use]
pub fn has_spot(ns: f64, ew: f64) -> bool {
    ns.is_finite() && ew.is_finite() && (ns != 0.0 || ew != 0.0)
}

/// The index of the candidate the step means, `None` for none (`Pick`).
#[must_use]
pub fn pick(candidates: &[Candidate]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, c) in candidates.iter().enumerate() {
        if best.is_none_or(|b| better(c, &candidates[b])) {
            best = Some(i);
        }
    }
    best
}

fn better(a: &Candidate, b: &Candidate) -> bool {
    if a.exact != b.exact {
        return a.exact;
    }
    match (a.from_spot, b.from_spot) {
        (Some(_), None) => return true,
        (None, Some(_)) => return false,
        (Some(x), Some(y)) if x != y => return x < y,
        _ => {}
    }
    a.from_player < b.from_player
}

#[cfg(test)]
mod tests {
    //! `NavTargetPickTests.cs`: Tou-Tou's four "Royal Guard"s (landblock 0xF559, metres).

    use super::*;

    const GUARDS: [(u32, f64, f64); 4] = [
        (0x7F55_90A8, 184.9, 115.5),
        (0x7F55_90A9, 189.4, 108.8),
        (0x7F55_90AA, 183.9, 117.7),
        (0x7F55_90AB, 182.0, 121.6),
    ];

    fn dist(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
        ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt()
    }

    /// The four guards seen from (px, py), for a step made at guard `spot` (`None`: no spot).
    fn guards_from(px: f64, py: f64, spot: Option<usize>) -> Vec<Candidate> {
        GUARDS
            .iter()
            .map(|&(id, x, y)| Candidate {
                id,
                exact: true,
                from_player: dist(x, y, px, py),
                from_spot: spot.map(|s| dist(x, y, GUARDS[s].1, GUARDS[s].2)),
            })
            .collect()
    }

    fn picked(c: &[Candidate]) -> u32 {
        pick(c).map_or(0, |i| c[i].id)
    }

    #[test]
    fn the_guard_at_the_steps_spot_not_the_nearest() {
        // Standing at (186.0, 116.5): 0x..A8 is 1.5 m away, 0x..AA (the step's guard) 2.4 m.
        let c = guards_from(186.0, 116.5, Some(2));
        let nearest = c
            .iter()
            .min_by(|a, b| a.from_player.total_cmp(&b.from_player))
            .unwrap();
        assert_eq!(nearest.id, 0x7F55_90A8, "the old pick");
        assert_eq!(picked(&c), 0x7F55_90AA, "the step's own guard");
    }

    #[test]
    fn each_step_of_a_two_guard_route_keeps_its_guard() {
        // The character stands between them both times.
        assert_eq!(picked(&guards_from(184.4, 116.6, Some(2))), 0x7F55_90AA);
        assert_eq!(picked(&guards_from(184.4, 116.6, Some(0))), 0x7F55_90A8);
    }

    #[test]
    fn no_spot_picks_the_nearest_as_before() {
        assert_eq!(picked(&guards_from(186.0, 116.5, None)), 0x7F55_90A8);
    }

    #[test]
    fn the_exact_name_beats_one_holding_it() {
        let c = [
            // "Royal Guard Captain" for a "Royal Guard" step.
            Candidate {
                id: 1,
                exact: false,
                from_player: 1.0,
                from_spot: Some(0.2),
            },
            Candidate {
                id: 2,
                exact: true,
                from_player: 6.0,
                from_spot: Some(3.0),
            },
        ];
        assert_eq!(picked(&c), 2);
    }

    #[test]
    fn an_unread_place_comes_after_a_read_one() {
        let c = [
            Candidate {
                id: 1,
                exact: true,
                from_player: 1.0,
                from_spot: None,
            },
            Candidate {
                id: 2,
                exact: true,
                from_player: 5.0,
                from_spot: Some(4.0),
            },
        ];
        assert_eq!(picked(&c), 2, "the one whose spot distance is known");
        let tie = [
            Candidate {
                id: 1,
                exact: true,
                from_player: 3.0,
                from_spot: Some(0.5),
            },
            Candidate {
                id: 2,
                exact: true,
                from_player: 1.0,
                from_spot: Some(0.5),
            },
        ];
        assert_eq!(
            picked(&tie),
            2,
            "same spot distance: the nearer to the character"
        );
    }

    #[test]
    fn one_match_or_none() {
        assert_eq!(pick(&[]), None);
        let one = [Candidate {
            id: 7,
            exact: false,
            from_player: f64::MAX,
            from_spot: None,
        }];
        assert_eq!(
            pick(&one),
            Some(0),
            "one match is used, nothing known about it"
        );
    }

    #[test]
    fn a_spot_of_zero_or_nan_is_no_spot() {
        assert!(!has_spot(0.0, 0.0), "a step written without one");
        assert!(!has_spot(f64::NAN, 95.8));
        assert!(has_spot(-33.6, 95.8), "Tou-Tou's coordinates");
        assert!(has_spot(0.0, 12.5), "on the equator still counts");
    }

    #[test]
    fn name_matching() {
        assert_eq!(name_match("Royal Guard", "royal guard"), Some(true));
        assert_eq!(
            name_match("Royal Guard Captain", "Royal Guard"),
            Some(false)
        );
        assert_eq!(name_match("Umbral Guard", "Royal Guard"), None);
        assert_eq!(
            name_match("Royal Guard", "  "),
            None,
            "an empty name matches nothing"
        );
    }

    #[test]
    fn the_spot_is_measured_across_the_ground() {
        let spot = Place {
            cell: 0xF559_0001,
            x: 10.0,
            y: 10.0,
            z: 0.0,
        };
        let at = Place { z: 30.0, ..spot };
        let c = Candidate::new(1, true, 2.0, Some(&at), Some(&spot));
        assert_eq!(c.from_spot, Some(0.0));
        assert_eq!(
            Candidate::new(1, true, 2.0, None, Some(&spot)).from_spot,
            None
        );
        assert_eq!(
            Candidate::new(1, true, 2.0, Some(&at), None).from_spot,
            None
        );
    }
}
